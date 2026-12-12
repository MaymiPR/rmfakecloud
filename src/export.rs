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

const DEVICE_WIDTH: f64 = 1404.0;
const DEVICE_HEIGHT: f64 = 1872.0;
const NOTEBOOK_PAGE: (f64, f64) = (445.0, 594.0);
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

/// A piece of typed text on one line; `y` is the baseline. Font bits: 1 bold, 2 italic.
#[derive(Debug, PartialEq)]
pub struct TextRun {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub font: u8,
    pub text: String,
}

/// What is drawn on a page, in device units (1404 wide, y down), bottom layer first.
#[derive(Debug, PartialEq, Default)]
pub struct Page {
    pub lines: Vec<Line>,
    pub rects: Vec<Rect>,
    pub text: Vec<TextRun>,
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
            lines.push(Line { brush, color, rgb: None, scale, points });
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

    fn add_file(&mut self, name: &str, data: Vec<u8>) {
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
            let name = f.name().to_string();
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
}

impl Map {
    fn new(ox: f64, oy: f64, w: f64, h: f64) -> Map {
        let turned = w > h;
        let scale = if turned {
            w / DEVICE_HEIGHT
        } else if h / w < 1.33 {
            w / DEVICE_WIDTH
        } else {
            h / DEVICE_HEIGHT
        };
        Map { ox, oy, h, scale, turned }
    }
    fn at(&self, x: f64, y: f64) -> (f64, f64) {
        if self.turned {
            (self.ox + (DEVICE_HEIGHT - y) * self.scale, self.oy + self.h - x * self.scale)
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
        (_, 1) => [144, 144, 144],
        (_, 2) => [255, 255, 255],
        (_, 3) => [251, 247, 25],
        (_, 4) => [0, 255, 0],
        (_, 5) => [255, 192, 203],
        (_, 6) => [78, 105, 201],
        (_, 7) => [179, 62, 57],
        (_, 8) => [125, 125, 125],
        (_, 10) => [161, 216, 125],
        (_, 11) => [139, 208, 229],
        (_, 12) => [183, 130, 205],
        (_, 13) => [247, 232, 81],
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
/// thicker and darker with pressure, a marker and a calligraphy pen follow the tilt, a paintbrush
/// thins out when it moves fast, and pencils leave graphite grain instead of a solid line.
fn paint(t: Tool, line: &Line, p: &Point, last_width: f64, base: Rgb) -> Paint {
    let (w, pressure, tilt, speed) = (p.width as f64, p.pressure.clamp(0.0, 1.0) as f64, p.tilt as f64, p.speed as f64);
    let scale = if line.scale > 0.0 { line.scale as f64 } else { 2.0 };
    let solid = |width: f64, color: Rgb| Paint { width, color, grain: None };
    match t {
        Tool::Ballpoint => {
            let ink = -0.1 * speed / 35.0 + 1.2 * pressure + 0.5;
            solid(0.5 + pressure + w - 0.5 * speed / 50.0, thin(base, ink, 0.76))
        }
        Tool::Marker => solid(0.9 * (w - 0.4 * tilt) + 0.1 * last_width, base),
        Tool::Calligraphy => solid(0.9 * ((1.0 + pressure) * w - 0.3 * tilt) + 0.1 * last_width, base),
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
        let (gs, cap) = if t == Tool::Shader { ("RmShade", 1) } else { ("RmHighlight", 0) };
        s.push_str(&format!("/{gs} gs {cap} J {r:.3} {g:.3} {b:.3} RG {:.2} w\n", mean.max(20.0) * scale));
        path(s, &line.points);
        s.push_str("1 J\n");
        return;
    }
    let base = pen_rgb(line, false);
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
    let scale = m.scale;
    let mut s = String::from("q 1 J 1 j\n");
    for r in &page.rects {
        let line = Line { brush: 5, color: r.color, rgb: None, scale: 0.0, points: vec![] };
        let (cr, cg, cb) = pen_rgb(&line, true);
        s.push_str(&format!("/RmHighlight gs {cr:.3} {cg:.3} {cb:.3} rg\n"));
        let corners = [(r.x, r.y), (r.x + r.w, r.y), (r.x + r.w, r.y + r.h), (r.x, r.y + r.h)];
        for (i, (x, y)) in corners.iter().enumerate() {
            let (x, y) = m.at(*x as f64, *y as f64);
            s.push_str(&format!("{x:.2} {y:.2} {}\n", if i == 0 { "m" } else { "l" }));
        }
        s.push_str("f\n");
    }
    if !page.text.is_empty() {
        s.push_str("/RmInk gs 0 0 0 rg BT\n");
        for t in &page.text {
            let (x, y) = m.at(t.x as f64, t.y as f64);
            let matrix = if m.turned { "0 -1 1 0" } else { "1 0 0 1" };
            s.push_str(&format!("/RmF{} {:.2} Tf {matrix} {x:.2} {y:.2} Tm {} Tj\n", t.font & 3, t.size as f64 * scale, win_ansi(&t.text)));
        }
        s.push_str("ET\n");
    }
    for line in &page.lines {
        stroke_ops(line, m, &mut s);
    }
    s.push_str("Q\n");
    s
}

/// The background of a notebook page, drawn from the template's name. `height` is the page's height in
/// device units. The names are the tablet's ("P Lines medium", "P Grid small", "LS Dots S" ...); the
/// families ruled here are lines, margin, checklist, grid and dots. Anything else stays blank.
fn template_ops(name: &str, height: f64, scale: f64, page_h: f64) -> String {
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
            hline(&mut s, y, 0.0, DEVICE_WIDTH);
        }
        for x in steps(pitch, pitch, DEVICE_WIDTH) {
            vline(&mut s, x);
        }
    } else if n.contains("dots") {
        let pitch = size(39.0, 52.0, 78.0);
        let r = 1.6 * scale;
        for y in steps(pitch, pitch, height) {
            for x in steps(pitch, pitch, DEVICE_WIDTH) {
                let (px, py) = pt(x, y);
                s.push_str(&format!("{:.2} {:.2} {:.2} {:.2} re f\n", px - r / 2.0, py - r / 2.0, r, r));
            }
        }
    } else if n.contains("checklist") {
        let pitch = 94.0;
        for y in steps(234.0, pitch, height - 60.0) {
            hline(&mut s, y, 190.0, DEVICE_WIDTH - 100.0);
            let b = 40.0;
            let (x, top) = (110.0, y - b - 8.0);
            let (p0, p1) = (pt(x, top + b), pt(x + b, top));
            s.push_str(&format!("{:.2} {:.2} {:.2} {:.2} re S\n", p0.0, p0.1, p1.0 - p0.0, p1.1 - p0.1));
        }
    } else if n.contains("lines") || n.contains("lined") || n.contains("margin") {
        let pitch = size(52.0, 70.0, 94.0);
        for y in steps(164.0, pitch, height - 30.0) {
            hline(&mut s, y, 0.0, DEVICE_WIDTH);
        }
        if n.contains("margin") {
            vline(&mut s, size(160.0, 220.0, 300.0));
        }
    } else {
        if !n.is_empty() && n != "blank" {
            tracing::info!("page template {name:?} is not one this server can draw, the page stays blank");
        }
        return String::new();
    }
    s.push_str("Q\n");
    s
}

fn fonts() -> Dictionary {
    let font = |base: &str| dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base, "Encoding" => "WinAnsiEncoding" };
    dictionary! {
        "RmF0" => font("Helvetica"),
        "RmF1" => font("Helvetica-Bold"),
        "RmF2" => font("Helvetica-Oblique"),
        "RmF3" => font("Helvetica-BoldOblique"),
    }
}

fn ext_gstates() -> Dictionary {
    dictionary! {
        "RmInk" => dictionary! { "Type" => "ExtGState", "CA" => 1.0, "ca" => 1.0 },
        "RmHighlight" => dictionary! { "Type" => "ExtGState", "CA" => 0.4, "ca" => 0.4 },
        "RmShade" => dictionary! { "Type" => "ExtGState", "CA" => 0.25, "ca" => 0.25 },
    }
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

/// A notebook: one page per entry, each with its template and what was drawn (None: an empty page).
fn notebook_pdf(pages: Vec<(String, Option<Page>)>, landscape: bool) -> Result<Vec<u8>> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut resources = Dictionary::new();
    for (key, d) in drawing_resources(&mut doc) {
        resources.set(key, Object::Dictionary(d));
    }
    let mut kids = Vec::new();
    for (template, drawn) in pages {
        let (mut w, mut h) = if landscape { (NOTEBOOK_PAGE.1, NOTEBOOK_PAGE.0) } else { NOTEBOOK_PAGE };
        let mut ops = String::new();
        if landscape {
            if let Some(p) = &drawn {
                ops = draw_ops(p, &Map::new(0.0, 0.0, w, h));
            }
        } else {
            // a page that was scrolled further down than the screen gets a longer sheet
            let scale = w / DEVICE_WIDTH;
            let height = drawn.as_ref().map(|p| p.bottom() + 60.0).unwrap_or(0.0).clamp(DEVICE_HEIGHT, DEVICE_HEIGHT * 20.0);
            h = height * scale;
            w = DEVICE_WIDTH * scale;
            ops = template_ops(&template, height, scale, h);
            if let Some(p) = &drawn {
                ops.push_str(&draw_ops(p, &Map { ox: 0.0, oy: 0.0, h, scale, turned: false }));
            }
        }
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
    let mut parsed: Vec<(String, Option<usize>, Option<Page>)> = Vec::new();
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
        parsed.push((a.template(i, id).to_string(), *target, page));
    }
    if unsupported > 0 {
        tracing::warn!("{unsupported} page(s) use an unknown .rm format and are exported without ink");
    }
    if has_pdf {
        let payload = a.payload.as_ref().unwrap();
        if parsed.iter().all(|p| p.2.is_none()) {
            return Ok(payload.clone());
        }
        let mut doc = Document::load_mem(payload).map_err(|e| anyhow!("cannot read the pdf: {e}"))?;
        let page_ids: Vec<ObjectId> = doc.get_pages().into_values().collect();
        let resources = drawing_resources(&mut doc);
        for (_, target, drawn) in parsed {
            let (Some(target), Some(drawn)) = (target, drawn) else { continue };
            // every pdf page is kept; ink lands on the page it was drawn on (upstream #228, #236)
            let Some(page) = page_ids.get(target).copied() else { continue };
            let (ox, oy, w, h) = media_box(&doc, page);
            overlay(&mut doc, page, draw_ops(&drawn, &Map::new(ox, oy, w, h)), &resources)?;
        }
        return save(doc);
    }
    if parsed.iter().all(|p| p.2.is_none()) {
        if unsupported > 0 {
            bail!("this notebook uses an .rm format that can not be rendered to pdf yet");
        }
        bail!("the document has no pages");
    }
    notebook_pdf(parsed.into_iter().map(|p| (p.0, p.2)).collect(), a.landscape)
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
        let line = Page { lines: vec![Line { brush: 17, color: 0, rgb: None, scale: 2.0, points: vec![Point { x: 0.0, y: 0.0, width: 2.0, ..Default::default() }] }], ..Default::default() };
        // portrait: the device's top left is the page's top left
        assert!(draw_ops(&line, &Map::new(0.0, 0.0, 445.0, 594.0)).contains("0.00 594.00 m"));
        // landscape: the device's top left is the page's top right
        assert!(draw_ops(&line, &Map::new(0.0, 0.0, 792.0, 612.0)).contains("792.00 612.00 m"));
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
        assert!(plain.contains("BT") && plain.contains("/RmF1 ") && plain.contains("/RmF0 "), "{plain}");
        assert!(!plain.contains("0.78 0.78 0.78 RG"));
        assert!((593.0..595.0).contains(&h));
        let count = |t: &str| first_page(&render_pdf(&v6_notebook("dot.stroke", t)).unwrap()).0.matches(" l S\n").count();
        assert_eq!(count("Blank"), 0);
        let (lines, grid) = (count("P Lines medium"), count("P Grid medium"));
        assert!((20..30).contains(&lines), "{lines} ruled lines");
        assert!(grid > 50 && grid > count("P Grid large"));
        assert!(first_page(&render_pdf(&v6_notebook("dot.stroke", "P Dots S")).unwrap()).0.contains(" re f"));
        assert_eq!(count("Some planner nobody knows"), 0);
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
            let line = Line { brush, color: 0, rgb: None, scale: 2.0, points: (0..12).map(|i| pt(i as f32 * 10.0, i as f32 / 12.0)).collect() };
            let mut s = String::new();
            stroke_ops(&line, &Map::new(0.0, 0.0, 445.0, 594.0), &mut s);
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
    fn long_pages_get_a_longer_sheet() {
        let tall = Page { lines: vec![Line { brush: 17, color: 0, rgb: None, scale: 2.0, points: vec![Point { x: 10.0, y: 3000.0, width: 2.0, ..Default::default() }] }], ..Default::default() };
        let (content, h) = first_page(&notebook_pdf(vec![("P Lines medium".into(), Some(tall))], false).unwrap());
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
