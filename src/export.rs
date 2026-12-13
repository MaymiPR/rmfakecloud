//! PDF export: draws the handwriting (`.rm` lines, format v3/v5) on top of the document's pdf,
//! or on blank pages for notebooks.
//!
//! `.rm` v6 pages (software 3.x) are read by `crate::rm6`: layers, strokes, highlights and typed text.
//! Notebook pages get the page template (lines, grid, dots ...) drawn from its name; the tablet's own
//! template images are not part of what it syncs.
//! A page in a format this exporter does not know is skipped and the rest of the document is exported.

use crate::storage::blob::UserBlobs;
use crate::storage::tree::{HashDoc, CONTENT_EXT};
use crate::storage::{EPUB_EXT, PAGE_EXT, PDF_EXT, RM_EXT};
use anyhow::{anyhow, bail, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

/// The paper of a tablet, in the units pages are drawn in, with the density of its screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paper {
    pub w: f64,
    pub h: f64,
    pub dpi: f64,
}

impl Paper {
    /// reMarkable 1 and 2; also what pages without a stated size are taken to be.
    pub const CLASSIC: Paper = Paper { w: 1404.0, h: 1872.0, dpi: 226.0 };

    pub(crate) fn of(w: f64, h: f64) -> Paper {
        let dpi = match (w.min(h) as u32, w.max(h) as u32) {
            (1620, 2160) => 229.0, // Paper Pro
            (954, 1696) => 264.0,  // Paper Pro Move
            _ => 226.0,
        };
        Paper { w, h, dpi }
    }

    /// `RM_PAGE_SIZE=954x1696`: the paper assumed for pages and documents that do not state theirs.
    fn configured() -> Option<Paper> {
        let v = std::env::var("RM_PAGE_SIZE").ok()?;
        let (w, h) = v.trim().split_once(['x', 'X'])?;
        let (w, h) = (w.trim().parse::<f64>().ok()?, h.trim().parse::<f64>().ok()?);
        (w >= 200.0 && h >= 200.0).then(|| Paper::of(w, h))
    }

    /// Size in pdf points of a sheet as large as the tablet's screen.
    fn sheet(&self) -> (f64, f64) {
        (self.w / self.dpi * 72.0, self.h / self.dpi * 72.0)
    }
}
const HEADER_LEN: usize = 43;

#[derive(Default)]
pub struct Archive {
    pub payload: Option<Vec<u8>>,
    pub payload_ext: String,
    /// Page ids in document order, with the pdf page each one shows (None for inserted pages).
    pub pages: Vec<(String, Option<usize>)>,
    /// page id -> raw `.rm` file
    pub rm: HashMap<String, Vec<u8>>,
    pub landscape: bool,
    /// page id -> template name ("P Lines medium", "Blank" ...)
    pub templates: HashMap<String, String>,
    /// old documents: one template name per page, in page order
    pagedata: Vec<String>,
    /// the paper the document was laid out for, when its settings say
    pub paper: Option<Paper>,
}

#[derive(Debug, PartialEq, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    /// how fast the pen moved, in the unit the pen models expect
    pub speed: f32,
    /// tilt of the pen in radians
    pub tilt: f32,
    /// 0 to 1
    pub pressure: f32,
}

#[derive(Debug, PartialEq)]
pub struct Line {
    pub brush: i32,
    pub color: i32,
    /// exact colour, stored by the colour tablets for some pens
    pub rgb: Option<[u8; 3]>,
    /// the opacity stored with that colour (0 to 255); the shader is drawn with it
    pub alpha: Option<u8>,
    /// the stroke's id in the page's scene (author, counter), for pages of software 3.x
    pub id: Option<(u8, u64)>,
    /// the thickness setting of the pen
    pub scale: f32,
    pub points: Vec<Point>,
}

/// A highlighted area (marked text of a pdf).
#[derive(Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: i32,
}

/// A piece of typed text on one line, in one face; `y` is the baseline. Its letters follow each other by their
/// advance in that face (see `fonts`).
#[derive(Debug, PartialEq)]
pub struct TextRun {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub face: crate::fonts::Face,
    pub text: String,
}

/// What is drawn on a page, in device units (1404 wide, y down), bottom layer first.
#[derive(Debug, PartialEq, Default)]
pub struct Page {
    /// the paper size the page itself states
    pub size: Option<(f32, f32)>,
    pub lines: Vec<Line>,
    pub rects: Vec<Rect>,
    pub text: Vec<TextRun>,
    /// marks of typed text: bullets, check boxes, the line through a ticked item
    pub shapes: Vec<crate::templates::Shape>,
    /// who wrote on the page: the author numbers of the stroke ids, and the uuid each stands for
    pub authors: Vec<(u16, String)>,
}

impl Page {
    /// The lowest point drawn: pages of software 3.x can be scrolled beyond the screen.
    fn bottom(&self) -> f64 {
        let ink = self.lines.iter().flat_map(|l| l.points.iter().map(|p| p.y));
        let text = self.text.iter().map(|t| t.y + t.size * 0.3);
        ink.chain(text).fold(0.0f32, f32::max) as f64
    }
}

#[derive(Debug, PartialEq)]
pub enum RmPage {
    Lines(Page),
    /// A format this exporter can not draw yet (v6).
    Unsupported(u8),
}


struct Cursor<'a> {
    d: &'a [u8],
    p: usize,
}
impl Cursor<'_> {
    fn bytes4(&mut self) -> Result<[u8; 4]> {
        let b = self.d.get(self.p..self.p + 4).ok_or_else(|| anyhow!("rm file truncated"))?;
        self.p += 4;
        Ok([b[0], b[1], b[2], b[3]])
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.bytes4()?))
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.bytes4()?))
    }
    fn count(&mut self, what: &str, item_size: usize) -> Result<usize> {
        let n = self.i32()?;
        // every item takes at least `item_size` bytes, so a count beyond the remaining data is corrupt
        if n < 0 || (n as usize).saturating_mul(item_size) > self.d.len() - self.p {
            bail!("rm file: bad {what} count {n}");
        }
        Ok(n as usize)
    }
}

/// Parses a `.rm` lines file (versions 3, 5 and 6).
pub fn parse_rm(data: &[u8]) -> Result<RmPage> {
    const PREFIX: &[u8] = b"reMarkable .lines file, version=";
    if data.len() < HEADER_LEN || !data.starts_with(PREFIX) {
        bail!("not a .rm lines file");
    }
    let version = data[PREFIX.len()];
    if version == b'6' {
        return Ok(RmPage::Lines(crate::rm6::parse(data)?));
    }
    if version != b'3' && version != b'5' {
        return Ok(RmPage::Unsupported(version));
    }
    let mut c = Cursor { d: data, p: HEADER_LEN };
    let mut lines = Vec::new();
    let layers = c.count("layer", 4)?;
    for _ in 0..layers {
        let nlines = c.count("line", 20)?;
        for _ in 0..nlines {
            let brush = c.i32()?;
            let color = c.i32()?;
            let _padding = c.i32()?;
            let scale = c.f32()?;
            if version == b'5' {
                let _unknown = c.f32()?;
            }
            let npoints = c.count("point", 24)?;
            let mut points = Vec::with_capacity(npoints);
            for _ in 0..npoints {
                let x = c.f32()?;
                let y = c.f32()?;
                let speed = c.f32()?;
                let tilt = c.f32()?;
                let width = c.f32()?;
                let pressure = c.f32()?;
                points.push(Point { x, y, width, speed, tilt, pressure });
            }
            lines.push(Line { brush, color, rgb: None, alpha: None, id: None, scale, points });
        }
    }
    Ok(RmPage::Lines(Page { lines, ..Default::default() }))
}

fn stem(name: &str) -> &str {
    let base = name.rsplit('/').next().unwrap_or(name);
    base.rsplit_once('.').map(|x| x.0).unwrap_or(base)
}

impl Archive {
    fn read_content(&mut self, content: &[u8]) {
        let v: Value = serde_json::from_slice(content).unwrap_or(Value::Null);
        self.landscape = v.get("orientation").and_then(|o| o.as_str()) == Some("landscape");
        let side = |k: &str| v.get(k).and_then(|n| n.as_f64()).filter(|n| *n >= 200.0);
        if let (Some(w), Some(h)) = (side("customZoomPageWidth"), side("customZoomPageHeight")) {
            self.paper = Some(Paper::of(w, h));
        }
        if let Some(pages) = v.pointer("/cPages/pages").and_then(|p| p.as_array()) {
            // current format: page objects, `redir.value` is the page of the source pdf
            for p in pages {
                if p.get("deleted").is_some() {
                    continue;
                }
                if let Some(id) = p.get("id").and_then(|i| i.as_str()) {
                    if let Some(t) = p.pointer("/template/value").and_then(|t| t.as_str()) {
                        self.templates.insert(id.to_string(), t.to_string());
                    }
                    let redir = p.pointer("/redir/value").and_then(|r| r.as_u64()).map(|r| r as usize);
                    self.pages.push((id.to_string(), redir));
                }
            }
            // documents without redirections map pages one to one
            if self.pages.iter().all(|p| p.1.is_none()) {
                for (i, p) in self.pages.iter_mut().enumerate() {
                    p.1 = Some(i);
                }
            }
        } else if let Some(pages) = v.get("pages").and_then(|p| p.as_array()) {
            self.pages = pages.iter().filter_map(|p| p.as_str()).enumerate().map(|(i, id)| (id.to_string(), Some(i))).collect();
        }
    }

    pub(crate) fn add_file(&mut self, name: &str, data: Vec<u8>) {
        if name.ends_with(CONTENT_EXT) {
            self.read_content(&data);
        } else if name.ends_with(PDF_EXT) || name.ends_with(EPUB_EXT) {
            self.payload_ext = if name.ends_with(PDF_EXT) { PDF_EXT.into() } else { EPUB_EXT.into() };
            self.payload = Some(data);
        } else if name.ends_with(RM_EXT) {
            self.rm.insert(stem(name).to_string(), data);
        } else if name.ends_with(PAGE_EXT) {
            self.pagedata = String::from_utf8_lossy(&data).lines().map(|l| l.trim().to_string()).collect();
        }
    }

    /// Template of the page at `index`.
    fn template(&self, index: usize, id: &str) -> &str {
        self.templates.get(id).or_else(|| self.pagedata.get(index)).map(|s| s.as_str()).unwrap_or("")
    }

    pub fn from_hash_doc(doc: &HashDoc, blobs: &UserBlobs) -> Result<Archive> {
        let mut a = Archive::default();
        for f in &doc.files {
            let n = &f.entry_name;
            if [CONTENT_EXT, PDF_EXT, EPUB_EXT, RM_EXT, PAGE_EXT].iter().any(|e| n.ends_with(e)) {
                a.add_file(n, blobs.read(&f.hash)?);
            }
        }
        Ok(a)
    }

    /// A sync 1.0 document zip.
    pub fn from_zip(path: &Path) -> Result<Archive> {
        let mut zr = zip::ZipArchive::new(std::fs::File::open(path)?)?;
        let mut a = Archive::default();
        for i in 0..zr.len() {
            let mut f = zr.by_index(i)?;
            let name = f.name()?.to_string();
            if name.ends_with("-metadata.json") {
                continue;
            }
            let mut buf = Vec::new();
            f.read_to_end(&mut buf)?;
            a.add_file(&name, buf);
        }
        if a.pages.is_empty() {
            // very old notebooks number their pages
            let mut ids: Vec<String> = a.rm.keys().cloned().collect();
            ids.sort_by_key(|k| k.parse::<u32>().unwrap_or(u32::MAX));
            a.pages = ids.into_iter().enumerate().map(|(i, id)| (id, Some(i))).collect();
        }
        Ok(a)
    }
}

fn num(o: &Object) -> Option<f64> {
    match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r as f64),
        _ => None,
    }
}

/// (llx, lly, width, height) of a page, following inherited attributes.
fn media_box(doc: &Document, page: ObjectId) -> (f64, f64, f64, f64) {
    let mut id = page;
    for _ in 0..32 {
        let Ok(d) = doc.get_dictionary(id) else { break };
        let b = d.get(b"MediaBox").ok().and_then(|o| match o {
            Object::Reference(r) => doc.get_object(*r).ok(),
            o => Some(o),
        });
        if let Some(Object::Array(a)) = b {
            let v: Vec<f64> = a.iter().filter_map(num).collect();
            if v.len() == 4 {
                return (v[0].min(v[2]), v[1].min(v[3]), (v[2] - v[0]).abs(), (v[3] - v[1]).abs());
            }
        }
        match d.get(b"Parent").and_then(|p| p.as_reference()) {
            Ok(p) => id = p,
            Err(_) => break,
        }
    }
    (0.0, 0.0, 612.0, 792.0)
}

/// How device units land on a page of `w` x `h` points with origin (`ox`, `oy`).
///
/// A landscape page does not fit the portrait screen the right way up, so the tablet turns it a quarter
/// turn and the ink is written turned with it (upstream PR #483, issue #286).
struct Map {
    ox: f64,
    oy: f64,
    h: f64,
    scale: f64,
    turned: bool,
    /// height of the tablet's paper, for turned pages
    paper_h: f64,
}

impl Map {
    fn new(ox: f64, oy: f64, w: f64, h: f64, paper: Paper) -> Map {
        let turned = w > h;
        let scale = if turned {
            w / paper.h
        } else if h / w < paper.h / paper.w - 0.003 {
            w / paper.w
        } else {
            h / paper.h
        };
        Map { ox, oy, h, scale, turned, paper_h: paper.h }
    }
    fn at(&self, x: f64, y: f64) -> (f64, f64) {
        if self.turned {
            (self.ox + (self.paper_h - y) * self.scale, self.oy + self.h - x * self.scale)
        } else {
            (self.ox + x * self.scale, self.oy + self.h - y * self.scale)
        }
    }
}

type Rgb = (f64, f64, f64);

/// The colour a stroke is drawn in: the stored one, or the tablet's palette.
fn pen_rgb(line: &Line, highlighter: bool) -> Rgb {
    let c = match (line.rgb, line.color) {
        (Some(c), _) => c,
        (_, 0 | 9) if highlighter => [251, 247, 25],
        // the colours as a Paper Pro Move shows them, read off a screenshot of its screen (software 3.29.1)
        (_, 1 | 8) => [144, 144, 144],
        (_, 2) => [255, 255, 255],
        (_, 3 | 13) => [255, 255, 0],
        (_, 4 | 10) => [0, 255, 0],
        (_, 5) => [255, 192, 203],
        (_, 6) => [0, 0, 255],
        (_, 7) => [255, 0, 0],
        (_, 11) => [0, 255, 255],
        (_, 12) => [255, 0, 255],
        _ => [0, 0, 0],
    };
    (c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0)
}

/// Mixes a colour towards white: `ink` 1 keeps it, 0 leaves `least` of it.
fn thin(c: Rgb, ink: f64, least: f64) -> Rgb {
    let k = (1.0 - ink.clamp(0.0, 1.0)) * (1.0 - least);
    (c.0 + (1.0 - c.0) * k, c.1 + (1.0 - c.1) * k, c.2 + (1.0 - c.2) * k)
}

/// The writing tools, by the numbers the tablets store (two generations of ids each).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tool {
    Brush,
    Pencil,
    Ballpoint,
    Marker,
    Fineliner,
    Highlighter,
    MechanicalPencil,
    Calligraphy,
    Shader,
    Eraser,
}

/// Whether a stroke of this pen is writing (not a highlighter, a shader or the eraser).
pub fn is_writing(brush: i32) -> bool {
    !matches!(tool(brush), Tool::Highlighter | Tool::Shader | Tool::Eraser)
}

fn tool(brush: i32) -> Tool {
    match brush {
        0 | 12 => Tool::Brush,
        1 | 14 => Tool::Pencil,
        2 | 15 => Tool::Ballpoint,
        3 | 16 => Tool::Marker,
        5 | 18 => Tool::Highlighter,
        6 | 8 => Tool::Eraser,
        7 | 13 => Tool::MechanicalPencil,
        21 => Tool::Calligraphy,
        23 => Tool::Shader,
        _ => Tool::Fineliner,
    }
}

/// How a piece of a stroke is painted.
struct Paint {
    width: f64,
    color: Rgb,
    /// graphite grain: 0 light, 1 medium, 2 heavy
    grain: Option<usize>,
}

/// The character of each tool, after the pen models of rmc (and maxio before it): a ballpoint gets
/// thicker and darker with pressure, a paintbrush thins out when it moves fast, and pencils leave graphite grain
/// instead of a solid line. The calligraphy pen and the marker are drawn at the width the tablet stores, which
/// already holds the pressure and the angle of the nib (compared with a Paper Pro Move's screen).
fn paint(t: Tool, line: &Line, p: &Point, _last_width: f64, base: Rgb) -> Paint {
    let (w, pressure, tilt, speed) = (p.width as f64, p.pressure.clamp(0.0, 1.0) as f64, p.tilt as f64, p.speed as f64);
    let scale = if line.scale > 0.0 { line.scale as f64 } else { 2.0 };
    let solid = |width: f64, color: Rgb| Paint { width, color, grain: None };
    match t {
        Tool::Ballpoint => {
            let ink = -0.1 * speed / 35.0 + 1.2 * pressure + 0.5;
            solid(0.5 + pressure + w - 0.5 * speed / 50.0, thin(base, ink, 0.76))
        }
        // the stored width is wider than the line a marker leaves, less so the harder it is pressed (measured on a
        // Paper Pro Move: 0.75 of it at half pressure, 0.9 pressed firmly)
        Tool::Marker => solid(w * (0.57 + 0.385 * pressure), base),
        // the stored width already holds the pressure and the angle of the nib (measured on a Paper Pro Move)
        Tool::Calligraphy => solid(w.max(0.6), base),
        Tool::Brush => {
            let ink = (pressure.powf(1.5) - 0.2 * speed / 50.0) * 1.5;
            // the stored width already carries most of the pressure: never much wider than that
            solid((0.7 * ((1.0 + 1.4 * pressure) * w - 0.5 * tilt - speed / 50.0)).min(w * 1.15), thin(base, ink, 0.25))
        }
        Tool::Pencil => {
            let width = 0.7 * ((0.8 * scale + 0.5 * pressure) * w - 0.25 * tilt.max(0.0).powf(1.8) - 0.6 * speed / 50.0);
            let dark = (-0.1 * speed / 35.0 + pressure).clamp(0.0, 1.0) - 0.1;
            let grain = if dark < 0.35 { 0 } else if dark < 0.65 { 1 } else { 2 };
            Paint { width: width.min(scale * 10.0), color: base, grain: Some(grain) }
        }
        Tool::MechanicalPencil => Paint { width: w.max(1.2), color: base, grain: Some(2) },
        _ => solid(w, base),
    }
}

/// Points painted with one setting, per tool: short runs follow pressure and tilt closely.
fn run_length(t: Tool) -> usize {
    match t {
        Tool::Ballpoint => 5,
        Tool::Marker => 3,
        Tool::Pencil | Tool::Brush | Tool::Calligraphy => 2,
        _ => usize::MAX,
    }
}

fn stroke_ops(line: &Line, m: &Map, s: &mut String) {
    let t = tool(line.brush);
    if line.points.is_empty() || t == Tool::Eraser {
        return;
    }
    let scale = m.scale;
    let path = |s: &mut String, pts: &[Point]| {
        for (i, p) in pts.iter().enumerate() {
            let (x, y) = m.at(p.x as f64, p.y as f64);
            s.push_str(&format!("{x:.2} {y:.2} {}\n", if i == 0 { "m" } else { "l" }));
        }
        if pts.len() == 1 {
            let (x, y) = m.at(pts[0].x as f64, pts[0].y as f64);
            s.push_str(&format!("{x:.2} {y:.2} l\n"));
        }
        s.push_str("S\n");
    };
    if matches!(t, Tool::Highlighter | Tool::Shader) {
        // see-through tools are one path: pieces would show darker where they overlap
        let (r, g, b) = pen_rgb(line, true);
        let mean = line.points.iter().map(|p| p.width as f64).sum::<f64>() / line.points.len() as f64;
        // a shader of a chosen colour stores its opacity with it (a Paper Pro Move draws 128 at half)
        let (gs, cap) = match (t, line.rgb.and(line.alpha)) {
            (Tool::Shader, Some(a)) => (format!("RmA{}", ((a as f64 / 255.0 * 16.0).round() as u8).clamp(1, 16)), 1),
            (Tool::Shader, None) => ("RmShade".to_string(), 1),
            _ => ("RmHighlight".to_string(), 0),
        };
        s.push_str(&format!("/{gs} gs {cap} J {r:.3} {g:.3} {b:.3} RG {:.2} w\n", mean.max(20.0) * scale));
        path(s, &line.points);
        s.push_str("1 J\n");
        return;
    }
    let base = pen_rgb(line, false);
    let first = &line.points[0];
    if line.points.iter().all(|p| (p.x - first.x).abs() < 0.05 && (p.y - first.y).abs() < 0.05) {
        // a tap of the pen: a line of no length is skipped by some pdf viewers, a filled dot is not
        let ink = paint(t, line, first, 0.0, base);
        let r = (ink.width * scale).clamp(0.25, 30.0) / 2.0;
        let (x, y) = m.at(first.x as f64, first.y as f64);
        let k = r * 0.5523;
        let (cr, cg, cb) = ink.color;
        s.push_str(&format!(
            "/RmInk gs {cr:.3} {cg:.3} {cb:.3} rg\n{:.2} {y:.2} m\n{:.2} {:.2} {:.2} {:.2} {x:.2} {:.2} c\n{:.2} {:.2} {:.2} {:.2} {:.2} {y:.2} c\n{:.2} {:.2} {:.2} {:.2} {x:.2} {:.2} c\n{:.2} {:.2} {:.2} {:.2} {:.2} {y:.2} c\nf\n",
            x + r, x + r, y + k, x + k, y + r, y + r,
            x - k, y + r, x - r, y + k, x - r,
            x - r, y - k, x - k, y - r, y - r,
            x + k, y - r, x + r, y - k, x + r,
        ));
        return;
    }
    let step = run_length(t);
    let mut last_width = 0.0;
    let mut from = 0;
    s.push_str("/RmInk gs\n");
    while from < line.points.len() {
        // each run starts on the last point of the one before, so the stroke has no gaps
        let to = from.saturating_add(step).saturating_add(1).min(line.points.len());
        let ink = paint(t, line, &line.points[from], last_width, base);
        last_width = ink.width;
        let width = (ink.width * scale).clamp(0.25, 30.0);
        let (r, g, b) = ink.color;
        match ink.grain {
            Some(level) => s.push_str(&format!("/RmPcs CS {r:.3} {g:.3} {b:.3} /RmG{level} SCN {width:.2} w\n")),
            None => s.push_str(&format!("/DeviceRGB CS {r:.3} {g:.3} {b:.3} SC {width:.2} w\n")),
        }
        path(s, &line.points[from..to]);
        if to == line.points.len() {
            break;
        }
        from = to - 1;
    }
}

/// Text for a pdf string in WinAnsi encoding; characters outside it become `?`.
fn win_ansi(text: &str) -> String {
    let mut out = String::from("<");
    for c in text.chars() {
        let b = match c {
            ' '..='~' | '\u{a0}'..='\u{ff}' => c as u32 as u8,
            '€' => 0x80,
            '…' => 0x85,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            '–' => 0x96,
            '—' => 0x97,
            '\t' => b' ',
            _ => b'?',
        };
        out.push_str(&format!("{b:02x}"));
    }
    out.push('>');
    out
}

/// Content stream operators drawing a page's highlights, typed text and ink.
fn draw_ops(page: &Page, m: &Map) -> String {
    let mut s = String::from("q 1 J 1 j\n");
    for r in &page.rects {
        let line = Line { brush: 5, color: r.color, rgb: None, alpha: None, id: None, scale: 0.0, points: vec![] };
        let (cr, cg, cb) = pen_rgb(&line, true);
        s.push_str(&format!("/RmHighlight gs {cr:.3} {cg:.3} {cb:.3} rg\n"));
        let corners = [(r.x, r.y), (r.x + r.w, r.y), (r.x + r.w, r.y + r.h), (r.x, r.y + r.h)];
        for (i, (x, y)) in corners.iter().enumerate() {
            let (x, y) = m.at(*x as f64, *y as f64);
            s.push_str(&format!("{x:.2} {y:.2} {}\n", if i == 0 { "m" } else { "l" }));
        }
        s.push_str("f\n");
    }
    if !page.shapes.is_empty() {
        s.push_str(&shape_ops(&page.shapes, m));
    }
    if !page.text.is_empty() {
        s.push_str(&text_ops(&page.text, m));
    }
    for line in &page.lines {
        stroke_ops(line, m, &mut s);
    }
    s.push_str("Q\n");
    s
}

/// How dark a template's black is on the sheet: templates are a quiet background, as on the tablet.
const TEMPLATE_INK: f64 = 0.3;

/// A template drawn from the tablet's own `.template` file (see `templates`).
fn template_file_ops(d: &crate::templates::Drawn, scale: f64, page_h: f64) -> String {
    use crate::templates::Seg;
    let soft = |(r, g, b): (f64, f64, f64)| {
        let f = |c: f64| 1.0 - TEMPLATE_INK * (1.0 - c);
        (f(r), f(g), f(b))
    };
    let pt = |x: f64, y: f64| (x * scale, page_h - y * scale);
    let mut s = String::from("q 1 J 1 j\n");
    for shape in &d.shapes {
        if let Some(c) = shape.stroke {
            let (r, g, b) = soft(c);
            s.push_str(&format!("{r:.3} {g:.3} {b:.3} RG {:.2} w\n", (shape.width * scale).max(0.25)));
        }
        if let Some(c) = shape.fill {
            let (r, g, b) = soft(c);
            s.push_str(&format!("{r:.3} {g:.3} {b:.3} rg\n"));
        }
        for seg in &shape.segs {
            match *seg {
                Seg::M(x, y) => {
                    let (x, y) = pt(x, y);
                    s.push_str(&format!("{x:.2} {y:.2} m\n"));
                }
                Seg::L(x, y) => {
                    let (x, y) = pt(x, y);
                    s.push_str(&format!("{x:.2} {y:.2} l\n"));
                }
                Seg::C(a, b, c, d, e, f) => {
                    let ((a, b), (c, d), (e, f)) = (pt(a, b), pt(c, d), pt(e, f));
                    s.push_str(&format!("{a:.2} {b:.2} {c:.2} {d:.2} {e:.2} {f:.2} c\n"));
                }
                Seg::Z => s.push_str("h\n"),
            }
        }
        s.push_str(match (shape.stroke.is_some(), shape.fill.is_some()) {
            (true, true) => "B\n",
            (false, true) => "f\n",
            _ => "S\n",
        });
    }
    if !d.labels.is_empty() {
        let g = 1.0 - TEMPLATE_INK;
        s.push_str(&format!("{g:.3} {g:.3} {g:.3} rg BT\n"));
        for l in &d.labels {
            let (x, y) = pt(l.x, l.y);
            s.push_str(&format!("/RmF0 {:.2} Tf 1 0 0 1 {x:.2} {y:.2} Tm {} Tj\n", l.size * scale, win_ansi(&l.text)));
        }
        s.push_str("ET\n");
    }
    s.push_str("Q\n");
    s
}

/// The background of a notebook page. A template file of the tablet's is used when there is one (see
/// `templates`); otherwise the families lines, margin, checklist, grid and dots are ruled from the name
/// ("P Lines medium", "P Grid small", "LS Dots S" ...), and anything else stays blank. `height` is the page's
/// height in device units, `screen_h` the screen's.
fn template_ops(name: &str, width: f64, screen_h: f64, height: f64, scale: f64, page_h: f64) -> String {
    if let Some(d) = crate::templates::render(name, width, screen_h, height) {
        return template_file_ops(&d, scale, page_h);
    }
    let n = name.to_lowercase();
    let size = |small: f64, medium: f64, large: f64| {
        if n.contains("small") || n.ends_with(" s") {
            small
        } else if n.contains("large") || n.ends_with(" l") {
            large
        } else {
            medium
        }
    };
    let pt = |x: f64, y: f64| (x * scale, page_h - y * scale);
    let mut s = String::from("q 0.78 0.78 0.78 RG 0.78 0.78 0.78 rg 0.5 w\n");
    let hline = |s: &mut String, y: f64, x0: f64, x1: f64| {
        let (a, b) = (pt(x0, y), pt(x1, y));
        s.push_str(&format!("{:.2} {:.2} m {:.2} {:.2} l S\n", a.0, a.1, b.0, b.1));
    };
    let vline = |s: &mut String, x: f64| {
        let (a, b) = (pt(x, 0.0), pt(x, height));
        s.push_str(&format!("{:.2} {:.2} m {:.2} {:.2} l S\n", a.0, a.1, b.0, b.1));
    };
    let steps = |first: f64, pitch: f64, end: f64| (0..).map(move |i| first + i as f64 * pitch).take_while(move |v| *v < end);
    if n.contains("grid") {
        let pitch = size(39.0, 52.0, 78.0);
        for y in steps(pitch, pitch, height) {
            hline(&mut s, y, 0.0, width);
        }
        for x in steps(pitch, pitch, width) {
            vline(&mut s, x);
        }
    } else if n.contains("dots") {
        let pitch = size(39.0, 52.0, 78.0);
        let r = 1.6 * scale;
        for y in steps(pitch, pitch, height) {
            for x in steps(pitch, pitch, width) {
                let (px, py) = pt(x, y);
                s.push_str(&format!("{:.2} {:.2} {:.2} {:.2} re f\n", px - r / 2.0, py - r / 2.0, r, r));
            }
        }
    } else if n.contains("checklist") {
        let pitch = 94.0;
        for y in steps(234.0, pitch, height - 60.0) {
            hline(&mut s, y, 190.0, width - 100.0);
            let b = 40.0;
            let (x, top) = (110.0, y - b - 8.0);
            let (p0, p1) = (pt(x, top + b), pt(x + b, top));
            s.push_str(&format!("{:.2} {:.2} {:.2} {:.2} re S\n", p0.0, p0.1, p1.0 - p0.0, p1.1 - p0.1));
        }
    } else if n.contains("lines") || n.contains("lined") || n.contains("margin") {
        let pitch = size(52.0, 70.0, 94.0);
        for y in steps(164.0, pitch, height - 30.0) {
            hline(&mut s, y, 0.0, width);
        }
        if n.contains("margin") {
            vline(&mut s, size(160.0, 220.0, 300.0));
        }
    } else {
        if !n.is_empty() && n != "blank" {
            tracing::info!("page template {name:?} is not in the templates folder ({}), the page stays blank", crate::templates::dir().display());
        }
        return String::new();
    }
    s.push_str("Q\n");
    s
}

/// Shapes in device units (y down), in their own colours.
fn shape_ops(shapes: &[crate::templates::Shape], m: &Map) -> String {
    use crate::templates::Seg;
    let mut s = String::from("q 1 J 1 j\n");
    for shape in shapes {
        if let Some((r, g, b)) = shape.stroke {
            s.push_str(&format!("{r:.3} {g:.3} {b:.3} RG {:.2} w\n", (shape.width * m.scale).max(0.25)));
        }
        if let Some((r, g, b)) = shape.fill {
            s.push_str(&format!("{r:.3} {g:.3} {b:.3} rg\n"));
        }
        for seg in &shape.segs {
            let at = |x: f64, y: f64| m.at(x, y);
            match *seg {
                Seg::M(x, y) => {
                    let (x, y) = at(x, y);
                    s.push_str(&format!("{x:.2} {y:.2} m\n"));
                }
                Seg::L(x, y) => {
                    let (x, y) = at(x, y);
                    s.push_str(&format!("{x:.2} {y:.2} l\n"));
                }
                Seg::C(a, b, c, d, e, f) => {
                    let ((a, b), (c, d), (e, f)) = (at(a, b), at(c, d), at(e, f));
                    s.push_str(&format!("{a:.2} {b:.2} {c:.2} {d:.2} {e:.2} {f:.2} c\n"));
                }
                Seg::Z => s.push_str("h\n"),
            }
        }
        s.push_str(match (shape.stroke.is_some(), shape.fill.is_some()) {
            (true, true) => "B\n",
            (false, true) => "f\n",
            _ => "S\n",
        });
    }
    s.push_str("Q\n");
    s
}

/// Typed text: every letter drawn as its outline, and the same text invisible on top, so a viewer can search and
/// select it (in the standard font, where letters outside Western European ones are `?`).
fn text_ops(runs: &[TextRun], m: &Map) -> String {
    let mut s = String::from("q /RmInk gs 0.122 0.122 0.122 rg\n");
    for t in runs {
        let mut x = t.x;
        for c in t.text.chars() {
            if !c.is_whitespace() {
                let (path, upm) = crate::fonts::outline(t.face, c);
                if !path.is_empty() {
                    let (px, py) = m.at(x as f64, t.y as f64);
                    let k = t.size as f64 / upm as f64 * m.scale;
                    let matrix = if m.turned { format!("0 {:.5} {:.5} 0", -k, k) } else { format!("{k:.5} 0 0 {k:.5}") };
                    s.push_str(&format!("q {matrix} {px:.2} {py:.2} cm\n{path}f\nQ\n"));
                }
            }
            x += crate::fonts::advance(t.face, c, t.size);
        }
    }
    // the invisible copy, each run stretched to the width it is drawn at
    s.push_str("BT 3 Tr\n");
    for t in runs {
        let (x, y) = m.at(t.x as f64, t.y as f64);
        let size = t.size as f64 * m.scale;
        let drawn = crate::fonts::width(t.face, &t.text, t.size) as f64 * m.scale;
        let standard: f64 = t.text.chars().map(|c| helvetica_width(c) as f64).sum::<f64>() / 1000.0 * size;
        let stretch = if standard > 0.0 { (drawn / standard * 100.0).clamp(10.0, 1000.0) } else { 100.0 };
        let matrix = if m.turned { "0 -1 1 0" } else { "1 0 0 1" };
        s.push_str(&format!("/RmF0 {size:.2} Tf {stretch:.1} Tz {matrix} {x:.2} {y:.2} Tm {} Tj\n", win_ansi(&t.text)));
    }
    s.push_str("ET\nQ\n");
    s
}

/// Helvetica advance widths for the printable ascii characters, in 1/1000 of the font size.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556,
    556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778,
    722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222,
    500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

fn helvetica_width(c: char) -> u16 {
    if (' '..='~').contains(&c) { HELVETICA[c as usize - 32] } else { 556 }
}

fn fonts() -> Dictionary {
    let font = |base: &str| dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base, "Encoding" => "WinAnsiEncoding" };
    dictionary! {
        "RmF0" => font("Helvetica"),
    }
}

fn ext_gstates() -> Dictionary {
    let mut d = dictionary! {
        "RmInk" => dictionary! { "Type" => "ExtGState", "CA" => 1.0, "ca" => 1.0 },
        "RmHighlight" => dictionary! { "Type" => "ExtGState", "CA" => 0.4, "ca" => 0.4 },
        "RmShade" => dictionary! { "Type" => "ExtGState", "CA" => 0.25, "ca" => 0.25 },
    };
    // opacities in sixteenths, for shaders that store their own
    for k in 1..=16 {
        let a = k as f32 / 16.0;
        d.set(format!("RmA{k}"), dictionary! { "Type" => "ExtGState", "CA" => a, "ca" => a });
    }
    d
}

const GRAIN_TILE: i64 = 24;
const GRAIN_CELLS: usize = 64;

/// Graphite grain: a tile of random specks used as the "colour" of pencil strokes. It is a stencil,
/// so one tile serves every pencil colour. `cover` is the share of the tile that takes graphite.
fn grain_pattern(cover: f64, seed: u64) -> Stream {
    let mut state = seed;
    let mut hex = String::with_capacity(GRAIN_CELLS * GRAIN_CELLS / 4 + 1);
    for _ in 0..GRAIN_CELLS * GRAIN_CELLS / 4 {
        let mut nibble = 0u8;
        for _ in 0..4 {
            // xorshift; in an image mask a 0 bit is painted
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let painted = (state % 1000) as f64 / 1000.0 < cover;
            nibble = nibble << 1 | u8::from(!painted);
        }
        hex.push(char::from_digit(nibble as u32, 16).unwrap());
    }
    let content = format!("q {GRAIN_TILE} 0 0 {GRAIN_TILE} 0 0 cm\nBI /IM true /W {GRAIN_CELLS} /H {GRAIN_CELLS} /BPC 1 /F /AHx ID\n{hex}>\nEI\nQ\n");
    Stream::new(
        dictionary! {
            "Type" => "Pattern", "PatternType" => 1, "PaintType" => 2, "TilingType" => 1,
            "BBox" => vec![0.into(), 0.into(), GRAIN_TILE.into(), GRAIN_TILE.into()],
            "XStep" => GRAIN_TILE, "YStep" => GRAIN_TILE,
            "Resources" => Dictionary::new(),
        },
        content.into_bytes(),
    )
}

/// Everything the drawing operators refer to by name. The grain tiles are added to the document once.
fn drawing_resources(doc: &mut Document) -> Vec<(&'static str, Dictionary)> {
    let mut patterns = Dictionary::new();
    for (i, cover) in [0.3, 0.5, 0.72].into_iter().enumerate() {
        let id = doc.add_object(grain_pattern(cover, 0x9E37_79B9_7F4A_7C15 ^ ((i as u64 + 1) * 7919)));
        patterns.set(format!("RmG{i}"), Object::Reference(id));
    }
    let pattern_space: Vec<Object> = vec![Object::Name(b"Pattern".to_vec()), Object::Name(b"DeviceRGB".to_vec())];
    vec![
        ("ExtGState", ext_gstates()),
        ("Font", fonts()),
        ("Pattern", patterns),
        ("ColorSpace", dictionary! { "RmPcs" => pattern_space }),
    ]
}

/// Makes the graphics states, fonts and grain available on a page, leaving shared (inherited)
/// resources untouched.
fn add_resources(doc: &mut Document, page: ObjectId, ours: &[(&'static str, Dictionary)]) -> Result<()> {
    // resolve the effective resources (own or inherited) into a private copy
    let mut res: Dictionary = {
        let mut id = page;
        let mut found = None;
        for _ in 0..32 {
            let d = doc.get_dictionary(id)?;
            match d.get(b"Resources") {
                Ok(Object::Dictionary(r)) => {
                    found = Some(r.clone());
                    break;
                }
                Ok(Object::Reference(r)) => {
                    found = doc.get_dictionary(*r).ok().cloned();
                    break;
                }
                _ => {}
            }
            match d.get(b"Parent").and_then(|p| p.as_reference()) {
                Ok(p) => id = p,
                Err(_) => break,
            }
        }
        found.unwrap_or_default()
    };
    for (key, ours) in ours {
        let mut d: Dictionary = match res.get(key.as_bytes()) {
            Ok(Object::Dictionary(d)) => d.clone(),
            Ok(Object::Reference(r)) => doc.get_dictionary(*r).ok().cloned().unwrap_or_default(),
            _ => Dictionary::new(),
        };
        for (k, v) in ours.iter() {
            d.set(k.clone(), v.clone());
        }
        res.set(*key, Object::Dictionary(d));
    }
    doc.get_dictionary_mut(page)?.set("Resources", Object::Dictionary(res));
    Ok(())
}

fn overlay(doc: &mut Document, page: ObjectId, ops: String, resources: &[(&'static str, Dictionary)]) -> Result<()> {
    add_resources(doc, page, resources)?;
    let existing: Vec<Object> = match doc.get_dictionary(page)?.get(b"Contents") {
        Ok(Object::Reference(r)) => match doc.get_object(*r) {
            Ok(Object::Array(a)) => a.clone(),
            _ => vec![Object::Reference(*r)],
        },
        Ok(Object::Array(a)) => a.clone(),
        _ => vec![],
    };
    // isolate whatever graphics state the page leaves behind
    let open = doc.add_object(Stream::new(Dictionary::new(), b"q\n".to_vec()));
    let ours = doc.add_object(Stream::new(Dictionary::new(), format!("\nQ\n{ops}").into_bytes()));
    let mut contents = vec![Object::Reference(open)];
    contents.extend(existing);
    contents.push(Object::Reference(ours));
    doc.get_dictionary_mut(page)?.set("Contents", Object::Array(contents));
    Ok(())
}

fn save(mut doc: Document) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    Ok(out)
}

/// One notebook page drawn on a sheet as large as the tablet's screen: (width, height, content stream), in pdf
/// points with y up. A page scrolled further down than the screen gets a longer sheet.
pub(crate) fn sheet_ops(template: &str, paper: Paper, drawn: Option<&Page>, landscape: bool) -> (f64, f64, String) {
    let (mut w, mut h) = paper.sheet();
    let mut ops = String::new();
    if landscape {
        (w, h) = (h, w);
        if let Some(p) = drawn {
            ops = draw_ops(p, &Map::new(0.0, 0.0, w, h, paper));
        }
    } else {
        let scale = w / paper.w;
        let bottom = drawn.map(|p| p.bottom()).unwrap_or(0.0);
        let height = if bottom > paper.h + 1.0 { (bottom + 60.0).min(paper.h * 20.0) } else { paper.h };
        h = height * scale;
        ops = template_ops(template, paper.w, paper.h, height, scale, h);
        if let Some(p) = drawn {
            ops.push_str(&draw_ops(p, &Map { ox: 0.0, oy: 0.0, h, scale, turned: false, paper_h: paper.h }));
        }
    }
    (w, h, ops)
}

/// The paper of a page: what it states, else what the document says, else the configured default.
pub(crate) fn paper_of(page: Option<&Page>, document: Option<Paper>) -> Paper {
    match page.and_then(|p| p.size) {
        Some((w, h)) => Paper::of(w as f64, h as f64),
        None => document.or(Paper::configured()).unwrap_or(Paper::CLASSIC),
    }
}

/// A notebook: one sheet per page, as large as the screen of the tablet it was written on, with its
/// template and what was drawn (None: an empty page).
fn notebook_pdf(pages: Vec<(String, Paper, Option<Page>)>, landscape: bool) -> Result<Vec<u8>> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut resources = Dictionary::new();
    for (key, d) in drawing_resources(&mut doc) {
        resources.set(key, Object::Dictionary(d));
    }
    let mut kids = Vec::new();
    for (template, paper, drawn) in pages {
        let (w, h, ops) = sheet_ops(&template, paper, drawn.as_ref(), landscape);
        let content = doc.add_object(Stream::new(Dictionary::new(), ops.into_bytes()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), Object::Real(w as f32), Object::Real(h as f32)],
            "Resources" => resources.clone(),
            "Contents" => content,
        });
        kids.push(Object::Reference(page));
    }
    let count = kids.len() as i64;
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }));
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    doc.compress();
    save(doc)
}

pub fn render_pdf(a: &Archive) -> Result<Vec<u8>> {
    let has_pdf = a.payload.is_some() && a.payload_ext == PDF_EXT;
    if a.rm.is_empty() {
        // nothing drawn: hand out the payload as it is
        return a.payload.clone().ok_or_else(|| anyhow!("the document has no pages"));
    }
    let mut unsupported = 0;
    // the paper of each page: what the page states, else the document's settings, else the configured
    // default, else the classic tablets'
    let fallback = a.paper.map(|p| (p, "the document's settings")).or(Paper::configured().map(|p| (p, "RM_PAGE_SIZE"))).unwrap_or((Paper::CLASSIC, "the default"));
    let mut said = None;
    let mut parsed: Vec<(String, Paper, Option<usize>, Option<Page>)> = Vec::new();
    for (i, (id, target)) in a.pages.iter().enumerate() {
        let page = match a.rm.get(id).map(|d| parse_rm(d)) {
            Some(Ok(RmPage::Lines(p))) => Some(p),
            Some(Ok(RmPage::Unsupported(_))) => {
                unsupported += 1;
                None
            }
            Some(Err(e)) => {
                tracing::warn!("page {id}: {e}");
                None
            }
            None => None,
        };
        let (paper, from) = match page.as_ref().and_then(|p| p.size) {
            Some((w, h)) => (Paper::of(w as f64, h as f64), "the page"),
            None => fallback,
        };
        if page.is_some() && said != Some((paper, from)) {
            tracing::info!("page {}: paper {}x{} (from {from})", i + 1, paper.w, paper.h);
            said = Some((paper, from));
        }
        parsed.push((a.template(i, id).to_string(), paper, *target, page));
    }
    if unsupported > 0 {
        tracing::warn!("{unsupported} page(s) use an unknown .rm format and are exported without ink");
    }
    if has_pdf {
        let payload = a.payload.as_ref().unwrap();
        if parsed.iter().all(|p| p.3.is_none()) {
            return Ok(payload.clone());
        }
        let mut doc = Document::load_mem(payload).map_err(|e| anyhow!("cannot read the pdf: {e}"))?;
        let page_ids: Vec<ObjectId> = doc.get_pages().into_values().collect();
        let resources = drawing_resources(&mut doc);
        for (_, paper, target, drawn) in parsed {
            let (Some(target), Some(drawn)) = (target, drawn) else { continue };
            // every pdf page is kept; ink lands on the page it was drawn on (upstream #228, #236)
            let Some(page) = page_ids.get(target).copied() else { continue };
            let (ox, oy, w, h) = media_box(&doc, page);
            overlay(&mut doc, page, draw_ops(&drawn, &Map::new(ox, oy, w, h, paper)), &resources)?;
        }
        return save(doc);
    }
    if parsed.iter().all(|p| p.3.is_none()) {
        if unsupported > 0 {
            bail!("this notebook uses an .rm format that can not be rendered to pdf yet");
        }
        bail!("the document has no pages");
    }
    notebook_pdf(parsed.into_iter().map(|p| (p.0, p.1, p.3)).collect(), a.landscape)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn rm_v5(lines: &[(i32, &[(f32, f32)])]) -> Vec<u8> {
        let mut d = format!("{:<43}", "reMarkable .lines file, version=5").into_bytes();
        d.extend(1i32.to_le_bytes());
        d.extend((lines.len() as i32).to_le_bytes());
        for (brush, pts) in lines {
            d.extend(brush.to_le_bytes());
            d.extend(0i32.to_le_bytes());
            d.extend(0i32.to_le_bytes());
            d.extend(2.0f32.to_le_bytes());
            d.extend(0.0f32.to_le_bytes());
            d.extend((pts.len() as i32).to_le_bytes());
            for (x, y) in *pts {
                for v in [*x, *y, 0.0, 0.0, 2.0, 0.5] {
                    d.extend(v.to_le_bytes());
                }
            }
        }
        d
    }

    pub fn tiny_pdf(pages: usize) -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let kids: Vec<Object> = (0..pages)
            .map(|_| {
                let c = doc.add_object(Stream::new(Dictionary::new(), b"0 0 m 10 10 l S".to_vec()));
                Object::Reference(doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id, "Contents" => c }))
            })
            .collect();
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => pages as i64,
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()] }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        save(doc).unwrap()
    }

    #[test]
    fn parses_v5_and_flags_v6() {
        let d = rm_v5(&[(17, &[(1.0, 2.0), (3.0, 4.0)]), (6, &[(0.0, 0.0)])]);
        let RmPage::Lines(Page { lines: l, .. }) = parse_rm(&d).unwrap() else { panic!() };
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].points[1], Point { x: 3.0, y: 4.0, width: 2.0, pressure: 0.5, ..Default::default() });
        let v7 = format!("{:<43}", "reMarkable .lines file, version=7").into_bytes();
        assert_eq!(parse_rm(&v7).unwrap(), RmPage::Unsupported(b'7'));
        let v6 = format!("{:<43}", "reMarkable .lines file, version=6").into_bytes();
        assert_eq!(parse_rm(&v6).unwrap(), RmPage::Lines(Page::default()));
        assert!(parse_rm(b"garbage").is_err());
        // truncated and absurd counts are errors, not panics or huge allocations
        assert!(parse_rm(&d[..d.len() - 5]).is_err());
        let mut bad = d[..43].to_vec();
        bad.extend(i32::MAX.to_le_bytes());
        assert!(parse_rm(&bad).is_err());
    }

    #[test]
    fn annotated_pdf_keeps_all_pages() {
        let mut a = Archive { payload: Some(tiny_pdf(3)), payload_ext: PDF_EXT.into(), ..Default::default() };
        a.pages = vec![("p1".into(), Some(0)), ("p2".into(), Some(1)), ("p3".into(), Some(2))];
        a.rm.insert("p2".into(), rm_v5(&[(17, &[(100.0, 100.0), (200.0, 200.0)]), (18, &[(10.0, 10.0), (50.0, 10.0)])]));
        let out = render_pdf(&a).unwrap();
        let doc = Document::load_mem(&out).unwrap();
        let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
        assert_eq!(pages.len(), 3);
        let content = String::from_utf8_lossy(&doc.get_page_content(pages[1]).unwrap()).into_owned();
        assert!(content.contains("/RmInk gs") && content.contains("/RmHighlight gs"), "{content}");
        assert!(content.starts_with("q\n"));
        assert!(!String::from_utf8_lossy(&doc.get_page_content(pages[0]).unwrap()).contains("RmInk"));
    }

    #[test]
    fn notebook_and_passthrough() {
        let mut a = Archive { pages: vec![("p1".into(), Some(0)), ("p2".into(), Some(1))], ..Default::default() };
        a.rm.insert("p1".into(), rm_v5(&[(17, &[(1.0, 1.0)])]));
        let doc = Document::load_mem(&render_pdf(&a).unwrap()).unwrap();
        assert_eq!(doc.get_pages().len(), 2);

        let plain = Archive { payload: Some(b"raw".to_vec()), payload_ext: PDF_EXT.into(), ..Default::default() };
        assert_eq!(render_pdf(&plain).unwrap(), b"raw");
        assert!(render_pdf(&Archive::default()).is_err());

        // ink in an unknown format on a pdf: the pdf still comes out
        let mut v7 = Archive { payload: Some(tiny_pdf(1)), payload_ext: PDF_EXT.into(), pages: vec![("p".into(), Some(0))], ..Default::default() };
        v7.rm.insert("p".into(), format!("{:<43}", "reMarkable .lines file, version=7").into_bytes());
        assert_eq!(render_pdf(&v7).unwrap(), v7.payload.clone().unwrap());

        // a v6 notebook page renders
        let mut v6 = Archive { pages: vec![("p".into(), Some(0))], ..Default::default() };
        v6.rm.insert("p".into(), std::fs::read(format!("{}/tests/fixtures/rm6/writing_tools.rm", env!("CARGO_MANIFEST_DIR"))).unwrap());
        let out = render_pdf(&v6).unwrap();
        let doc = Document::load_mem(&out).unwrap();
        let page = *doc.get_pages().values().next().unwrap();
        assert!(String::from_utf8_lossy(&doc.get_page_content(page).unwrap()).matches(" l\n").count() > 100);
    }

    #[test]
    fn landscape_pages_turn_the_ink() {
        let pt = |x: f32, y: f32| Point { x, y, width: 2.0, ..Default::default() };
        let line = Page { lines: vec![Line { brush: 17, color: 0, rgb: None, alpha: None, id: None, scale: 2.0, points: vec![pt(0.0, 0.0), pt(5.0, 5.0)] }], ..Default::default() };
        // portrait: the device's top left is the page's top left
        assert!(draw_ops(&line, &Map::new(0.0, 0.0, 445.0, 594.0, Paper::CLASSIC)).contains("0.00 594.00 m"));
        // landscape: the device's top left is the page's top right
        assert!(draw_ops(&line, &Map::new(0.0, 0.0, 792.0, 612.0, Paper::CLASSIC)).contains("792.00 612.00 m"));
    }

    fn v6_notebook(fixture: &str, template: &str) -> Archive {
        let mut a = Archive { pages: vec![("p".into(), Some(0))], ..Default::default() };
        a.rm.insert("p".into(), std::fs::read(format!("{}/tests/fixtures/rm6/{fixture}.rm", env!("CARGO_MANIFEST_DIR"))).unwrap());
        a.templates.insert("p".into(), template.into());
        a
    }

    fn first_page(pdf: &[u8]) -> (String, f32) {
        let doc = Document::load_mem(pdf).unwrap();
        let page = *doc.get_pages().values().next().unwrap();
        let h = match doc.get_dictionary(page).unwrap().get(b"MediaBox").unwrap() {
            Object::Array(a) => a[3].as_float().unwrap(),
            _ => panic!(),
        };
        (String::from_utf8_lossy(&doc.get_page_content(page).unwrap()).into_owned(), h)
    }

    #[test]
    fn typed_text_and_templates_reach_the_pdf() {
        let (plain, h) = first_page(&render_pdf(&v6_notebook("Bold_Heading_Bullet_Normal", "Blank")).unwrap());
        // letters as outlines (curves, filled), and the text again, invisible, for search
        assert!(plain.matches(" cm\n").count() > 20 && plain.contains(" c\n") && plain.contains("BT 3 Tr"), "{plain}");
        assert!(plain.contains("<6e6577206c696e65>"), "the invisible copy holds the words: {plain}");
        assert!(!plain.contains("0.78 0.78 0.78 RG"));
        assert!((595.0..598.0).contains(&h), "{h}");
        let count = |t: &str| first_page(&render_pdf(&v6_notebook("dot.stroke", t)).unwrap()).0.matches(" l S\n").count();
        assert_eq!(count("Blank"), 0);
        let (lines, grid) = (count("P Lines medium"), count("P Grid medium"));
        assert!((20..30).contains(&lines), "{lines} ruled lines");
        assert!(grid > 50 && grid > count("P Grid large"));
        assert!(first_page(&render_pdf(&v6_notebook("dot.stroke", "P Dots S")).unwrap()).0.contains(" re f"));
        assert_eq!(count("Some planner nobody knows"), 0);
    }

    #[test]
    fn a_template_file_is_drawn_under_the_page() {
        crate::templates::test_folder();
        let (ops, _) = first_page(&render_pdf(&v6_notebook("Normal_A_stroke_2_layers", "Test lines")).unwrap());
        // the template's lines, its grey softened, with the colour set before each path
        assert!(ops.matches(" l\n").count() >= 26 && ops.contains("0.851 0.851 0.851 RG 0.64 w\n0.00 551.79 m"), "{}", &ops[..ops.len().min(400)]);
        // a name that is not there falls back to the ruled families, then to blank paper
        let (lined, _) = first_page(&render_pdf(&v6_notebook("Normal_A_stroke_2_layers", "P Lines medium")).unwrap());
        assert!(lined.contains("0.78 0.78 0.78 RG"));
    }

    #[test]
    fn templates_come_from_content_or_pagedata() {
        let mut a = Archive::default();
        a.read_content(br#"{"cPages":{"pages":[{"id":"a","template":{"value":"P Grid small"}},{"id":"b"}]}}"#);
        a.add_file("x.pagedata", b"Blank\nP Lines medium\n".to_vec());
        assert_eq!(a.template(0, "a"), "P Grid small");
        assert_eq!(a.template(1, "b"), "P Lines medium");
        assert_eq!(a.template(5, "zz"), "");
    }

    #[test]
    fn text_is_encoded_for_the_standard_fonts() {
        assert_eq!(win_ansi("Año"), "<41f16f>");
        assert_eq!(win_ansi("a\u{4e2d}"), "<613f>");
    }

    #[test]
    fn tools_have_their_character() {
        let pt = |x: f32, pressure: f32| Point { x, y: 100.0, width: 2.0, pressure, ..Default::default() };
        let stroke = |brush: i32| {
            let line = Line { brush, color: 0, rgb: None, alpha: None, id: None, scale: 2.0, points: (0..12).map(|i| pt(i as f32 * 10.0, i as f32 / 12.0)).collect() };
            let mut s = String::new();
            stroke_ops(&line, &Map::new(0.0, 0.0, 445.0, 594.0, Paper::CLASSIC), &mut s);
            s
        };
        let widths = |s: &str| s.lines().filter(|l| l.ends_with(" w")).map(|l| l.rsplit(' ').nth(1).unwrap().to_string()).collect::<std::collections::BTreeSet<_>>();
        // a fineliner is one even line; a ballpoint swells with pressure and gets darker
        assert_eq!(stroke(17).matches("S\n").count(), 1);
        let ball = stroke(15);
        assert!(widths(&ball).len() > 1, "{ball}");
        assert!(ball.contains("0.000 0.000 0.000 SC") && !ball.lines().next_back().unwrap().is_empty());
        assert!(ball.lines().any(|l| l.contains(" SC ") && !l.contains("0.000 0.000 0.000")), "light where the pen barely touched");
        // pencils are painted with grain, lighter grain for a light touch
        let pencil = stroke(14);
        assert!(pencil.contains("/RmPcs CS") && pencil.contains("/RmG0 SCN") && pencil.contains("/RmG2 SCN"), "{pencil}");
        assert!(stroke(13).contains("/RmG2 SCN"));
        // see-through tools stay one path so they do not darken where pieces meet
        assert_eq!(stroke(18).matches("S\n").count(), 1);
        assert!(stroke(23).contains("/RmShade gs"));
        // a shader of a chosen colour is as see-through as it says (128 of 255: half)
        let mut s = String::new();
        let shade = Line { brush: 23, color: 9, rgb: Some([145, 218, 113]), alpha: Some(128), id: None, scale: 2.0, points: (0..3).map(|i| pt(i as f32 * 10.0, 0.5)).collect() };
        stroke_ops(&shade, &Map::new(0.0, 0.0, 445.0, 594.0, Paper::CLASSIC), &mut s);
        assert!(s.contains("/RmA8 gs"), "{s}");
        assert!(ext_gstates().get(b"RmA8").is_ok());
        // a calligraphy pen is as wide as the tablet stores it, whatever the pressure
        assert_eq!(widths(&stroke(21)).len(), 1, "{}", stroke(21));
        // colours as a Paper Pro Move shows them
        let red = Line { brush: 17, color: 7, rgb: None, alpha: None, id: None, scale: 2.0, points: vec![] };
        assert_eq!(pen_rgb(&red, false), (1.0, 0.0, 0.0));
        assert!(stroke(6).is_empty() && stroke(8).is_empty());
        // consecutive runs share a point: no gaps in the line
        let runs: Vec<&str> = ball.split("S\n").collect();
        let end = runs[0].lines().rev().find(|l| l.ends_with(" l")).unwrap().trim_end_matches(" l").to_string();
        assert!(runs[1].contains(&format!("{end} m")), "{end}");
    }

    #[test]
    fn grain_is_a_stencil_tile_with_the_asked_cover() {
        let g = grain_pattern(0.3, 42);
        assert_eq!(g.dict.get(b"PaintType").unwrap().as_i64().unwrap(), 2);
        let text = String::from_utf8(g.content.clone()).unwrap();
        let hex = text.split("ID\n").nth(1).unwrap().split('>').next().unwrap();
        assert_eq!(hex.len(), 64 * 64 / 4);
        let painted: u32 = hex.chars().map(|c| 4 - c.to_digit(16).unwrap().count_ones()).sum();
        let share = painted as f64 / (64.0 * 64.0);
        assert!((0.25..0.35).contains(&share), "{share}");
        // every page that gets ink can name the grain
        let mut a = Archive { payload: Some(tiny_pdf(1)), payload_ext: PDF_EXT.into(), pages: vec![("p".into(), Some(0))], ..Default::default() };
        a.rm.insert("p".into(), rm_v5(&[(14, &[(100.0, 100.0), (200.0, 200.0)])]));
        let doc = Document::load_mem(&render_pdf(&a).unwrap()).unwrap();
        let page = *doc.get_pages().values().next().unwrap();
        let res = doc.get_dictionary(page).unwrap().get(b"Resources").unwrap().as_dict().unwrap();
        assert!(res.get(b"Pattern").unwrap().as_dict().unwrap().has(b"RmG1"));
        assert!(res.get(b"ColorSpace").unwrap().as_dict().unwrap().has(b"RmPcs"));
    }

    #[test]
    fn sheets_follow_the_tablet_the_page_was_written_on() {
        let dot = |size| Page { size, lines: vec![Line { brush: 17, color: 0, rgb: None, alpha: None, id: None, scale: 2.0, points: vec![Point { x: 0.0, y: 0.0, width: 2.0, ..Default::default() }, Point { x: 954.0, y: 1696.0, width: 2.0, ..Default::default() }] }], ..Default::default() };
        let sheet = |pdf: Vec<u8>| {
            let doc = Document::load_mem(&pdf).unwrap();
            let page = *doc.get_pages().values().next().unwrap();
            let Object::Array(b) = doc.get_dictionary(page).unwrap().get(b"MediaBox").unwrap().clone() else { panic!() };
            (b[2].as_float().unwrap(), b[3].as_float().unwrap(), String::from_utf8_lossy(&doc.get_page_content(page).unwrap()).into_owned())
        };
        // a Paper Pro Move page: 954 x 1696 at 264 dpi is a 260 x 463 point sheet, and the far corner of
        // the paper is the far corner of the sheet
        let (w, h, content) = sheet(notebook_pdf(vec![(String::new(), Paper::of(954.0, 1696.0), Some(dot(Some((954.0, 1696.0)))))], false).unwrap());
        assert!((259.0..261.5).contains(&w) && (461.0..464.0).contains(&h), "{w} x {h}");
        let end = content.lines().find(|l| l.ends_with(" 0.00 l")).unwrap_or_else(|| panic!("{content}"));
        assert!((end.split(' ').next().unwrap().parse::<f32>().unwrap() - w).abs() < 0.05, "{end}");
        assert_eq!(Paper::of(1620.0, 2160.0).dpi, 229.0);
        assert_eq!(Paper::of(1404.0, 1872.0), Paper::CLASSIC);
        // the document's settings are the fallback for pages that say nothing
        let mut a = Archive::default();
        a.read_content(br#"{"customZoomPageWidth":954,"customZoomPageHeight":1696,"pages":["p"]}"#);
        assert_eq!(a.paper, Some(Paper::of(954.0, 1696.0)));
        // ink on a pdf: a tall pdf page is fitted by the tablet's height, not the classic one
        let m = Map::new(0.0, 0.0, 300.0, 800.0, Paper::of(954.0, 1696.0));
        assert!((m.scale - 300.0 / 954.0).abs() < 1e-9 || (m.scale - 800.0 / 1696.0).abs() < 1e-9);
    }

    #[test]
    fn taps_are_dots_every_viewer_draws() {
        let tap = Line { brush: 17, color: 0, rgb: None, alpha: None, id: None, scale: 2.0, points: vec![Point { x: 100.0, y: 100.0, width: 8.0, ..Default::default() }] };
        let mut s = String::new();
        stroke_ops(&tap, &Map::new(0.0, 0.0, 445.0, 594.0, Paper::CLASSIC), &mut s);
        assert!(s.contains(" c\n") && s.trim_end().ends_with('f') && !s.contains("S\n"), "{s}");
    }

    #[test]
    fn long_pages_get_a_longer_sheet() {
        let tall = Page { lines: vec![Line { brush: 17, color: 0, rgb: None, alpha: None, id: None, scale: 2.0, points: vec![Point { x: 10.0, y: 3000.0, width: 2.0, ..Default::default() }] }], ..Default::default() };
        let (content, h) = first_page(&notebook_pdf(vec![("P Lines medium".into(), Paper::CLASSIC, Some(tall))], false).unwrap());
        assert!(h > 900.0, "{h}");
        assert!(content.matches(" l S\n").count() > 35);
    }

    #[test]
    fn content_page_lists() {
        let mut a = Archive::default();
        a.read_content(br#"{"orientation":"landscape","cPages":{"pages":[{"id":"a","redir":{"value":2}},{"id":"gone","deleted":{"value":1}},{"id":"b"}]}}"#);
        assert_eq!(a.pages, vec![("a".to_string(), Some(2)), ("b".to_string(), None)]);
        assert!(a.landscape);
        let mut b = Archive::default();
        b.read_content(br#"{"pages":["x","y"],"textScale":1.5}"#);
        assert_eq!(b.pages, vec![("x".to_string(), Some(0)), ("y".to_string(), Some(1))]);
    }
}

#[cfg(test)]
mod visual {
    use super::*;
    /// `RM_VISUAL_OUT=/tmp cargo test visual -- --ignored` writes the sample pages as pdf for a look.
    #[test]
    #[ignore]
    fn write_samples() {
        let out = std::env::var("RM_VISUAL_OUT").unwrap();
        let dir = format!("{}/tests/fixtures/rm6", env!("CARGO_MANIFEST_DIR"));
        let templates = ["P Lines medium", "P Grid medium", "P Dots S", "P Checklist", "P Margin medium", "Blank"];
        for (n, entry) in std::fs::read_dir(&dir).unwrap().flatten().enumerate() {
            let file = entry.file_name().to_string_lossy().into_owned();
            let Some(name) = file.strip_suffix(".rm") else { continue };
            let mut a = Archive { pages: vec![("p".into(), Some(0))], ..Default::default() };
            a.templates.insert("p".into(), templates[n % templates.len()].into());
            a.rm.insert("p".into(), std::fs::read(entry.path()).unwrap());
            std::fs::write(format!("{out}/{name}.pdf"), render_pdf(&a).unwrap()).unwrap();
        }
    }
}
