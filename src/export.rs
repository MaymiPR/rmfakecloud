//! PDF export: draws the handwriting (`.rm` lines, format v3/v5) on top of the document's pdf,
//! or on blank pages for notebooks.
//!
//! `.rm` v6 pages (software 3.x) are read by `crate::rm6`: strokes are drawn, typed text is not yet.
//! A page in a format this exporter does not know is skipped and the rest of the document is exported.

use crate::storage::blob::UserBlobs;
use crate::storage::tree::{HashDoc, CONTENT_EXT};
use crate::storage::{EPUB_EXT, PDF_EXT, RM_EXT};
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
}

#[derive(Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    pub width: f32,
}

#[derive(Debug, PartialEq)]
pub struct Line {
    pub brush: i32,
    pub color: i32,
    pub points: Vec<Point>,
}

#[derive(Debug, PartialEq)]
pub enum RmPage {
    Lines(Vec<Line>),
    /// A format this exporter can not draw yet (v6).
    Unsupported(u8),
}

const BRUSH_HIGHLIGHTER: i32 = 5;
const BRUSH_ERASER: i32 = 6;
const BRUSH_ERASE_AREA: i32 = 8;
const BRUSH_HIGHLIGHTER_V5: i32 = 18;
const BRUSH_SHADER: i32 = 23;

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
            let _brush_size = c.f32()?;
            if version == b'5' {
                let _unknown = c.f32()?;
            }
            let npoints = c.count("point", 24)?;
            let mut points = Vec::with_capacity(npoints);
            for _ in 0..npoints {
                let x = c.f32()?;
                let y = c.f32()?;
                let _speed = c.f32()?;
                let _direction = c.f32()?;
                let width = c.f32()?;
                let _pressure = c.f32()?;
                points.push(Point { x, y, width });
            }
            lines.push(Line { brush, color, points });
        }
    }
    Ok(RmPage::Lines(lines))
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
        }
    }

    pub fn from_hash_doc(doc: &HashDoc, blobs: &UserBlobs) -> Result<Archive> {
        let mut a = Archive::default();
        for f in &doc.files {
            let n = &f.entry_name;
            if n.ends_with(CONTENT_EXT) || n.ends_with(PDF_EXT) || n.ends_with(EPUB_EXT) || n.ends_with(RM_EXT) {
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

/// Content stream operators drawing the lines on a page of `w` x `h` points with origin (`ox`, `oy`).
///
/// A landscape page does not fit the portrait screen the right way up, so the tablet turns it a quarter
/// turn and the ink is written turned with it (upstream PR #483, issue #286).
fn draw_ops(lines: &[Line], ox: f64, oy: f64, w: f64, h: f64) -> String {
    let turned = w > h;
    let scale = if turned {
        w / DEVICE_HEIGHT
    } else if h / w < 1.33 {
        w / DEVICE_WIDTH
    } else {
        h / DEVICE_HEIGHT
    };
    let map = |p: &Point| -> (f64, f64) {
        if turned {
            (ox + (DEVICE_HEIGHT - p.y as f64) * scale, oy + h - p.x as f64 * scale)
        } else {
            (ox + p.x as f64 * scale, oy + h - p.y as f64 * scale)
        }
    };
    let mut s = String::from("q 1 J 1 j\n");
    for line in lines {
        if line.points.is_empty() || line.brush == BRUSH_ERASER || line.brush == BRUSH_ERASE_AREA {
            continue;
        }
        let highlighter = matches!(line.brush, BRUSH_HIGHLIGHTER | BRUSH_HIGHLIGHTER_V5 | BRUSH_SHADER);
        let mean = line.points.iter().map(|p| p.width as f64).sum::<f64>() / line.points.len() as f64;
        let width = if highlighter { mean.max(20.0) * scale } else { (mean * scale).clamp(0.3, 20.0) };
        // pen colors of the colour tablets; 0-2 are the classic black, grey, white
        let color = match line.color {
            1 | 8 => "0.5 0.5 0.5",
            2 => "1 1 1",
            3 | 9 | 13 => "0.98 0.9 0.2",
            4 | 10 => "0.3 0.7 0.35",
            5 | 12 => "0.93 0.45 0.65",
            6 => "0.2 0.4 0.85",
            7 => "0.85 0.2 0.2",
            11 => "0.25 0.75 0.8",
            _ if highlighter => "0.98 0.9 0.2",
            _ => "0 0 0",
        };
        let gs = if highlighter { "RmHighlight" } else { "RmInk" };
        s.push_str(&format!("/{gs} gs {color} RG {width:.2} w\n"));
        for (i, p) in line.points.iter().enumerate() {
            let (x, y) = map(p);
            s.push_str(&format!("{x:.2} {y:.2} {}\n", if i == 0 { "m" } else { "l" }));
        }
        if line.points.len() == 1 {
            let (x, y) = map(&line.points[0]);
            s.push_str(&format!("{x:.2} {y:.2} l\n"));
        }
        s.push_str("S\n");
    }
    s.push_str("Q\n");
    s
}

fn ext_gstates() -> Dictionary {
    dictionary! {
        "RmInk" => dictionary! { "Type" => "ExtGState", "CA" => 1.0, "ca" => 1.0 },
        "RmHighlight" => dictionary! { "Type" => "ExtGState", "CA" => 0.4, "ca" => 0.4 },
    }
}

/// Makes the two graphics states available on a page, leaving shared (inherited) resources untouched.
fn add_gstates(doc: &mut Document, page: ObjectId) -> Result<()> {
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
    let mut gs: Dictionary = match res.get(b"ExtGState") {
        Ok(Object::Dictionary(d)) => d.clone(),
        Ok(Object::Reference(r)) => doc.get_dictionary(*r).ok().cloned().unwrap_or_default(),
        _ => Dictionary::new(),
    };
    for (k, v) in ext_gstates().iter() {
        gs.set(k.clone(), v.clone());
    }
    res.set("ExtGState", Object::Dictionary(gs));
    doc.get_dictionary_mut(page)?.set("Resources", Object::Dictionary(res));
    Ok(())
}

fn overlay(doc: &mut Document, page: ObjectId, ops: String) -> Result<()> {
    add_gstates(doc, page)?;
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

fn notebook_pdf(pages: Vec<Option<Vec<Line>>>, landscape: bool) -> Result<Vec<u8>> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let (w, h) = if landscape { (NOTEBOOK_PAGE.1, NOTEBOOK_PAGE.0) } else { NOTEBOOK_PAGE };
    let mut kids = Vec::new();
    for lines in pages {
        let ops = lines.map(|l| draw_ops(&l, 0.0, 0.0, w, h)).unwrap_or_default();
        let content = doc.add_object(Stream::new(Dictionary::new(), ops.into_bytes()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), Object::Real(w as f32), Object::Real(h as f32)],
            "Resources" => dictionary! { "ExtGState" => ext_gstates() },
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
    let mut parsed: Vec<(usize, Option<usize>, Option<Vec<Line>>)> = Vec::new();
    for (i, (id, target)) in a.pages.iter().enumerate() {
        let lines = match a.rm.get(id).map(|d| parse_rm(d)) {
            Some(Ok(RmPage::Lines(l))) => Some(l),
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
        parsed.push((i, *target, lines));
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
        for (_, target, lines) in parsed {
            let (Some(target), Some(lines)) = (target, lines) else { continue };
            // every pdf page is kept; ink lands on the page it was drawn on (upstream #228, #236)
            let Some(page) = page_ids.get(target).copied() else { continue };
            let (ox, oy, w, h) = media_box(&doc, page);
            overlay(&mut doc, page, draw_ops(&lines, ox, oy, w, h))?;
        }
        return save(doc);
    }
    if parsed.iter().all(|p| p.2.is_none()) {
        if unsupported > 0 {
            bail!("this notebook uses an .rm format that can not be rendered to pdf yet");
        }
        bail!("the document has no pages");
    }
    notebook_pdf(parsed.into_iter().map(|p| p.2).collect(), a.landscape)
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
        let RmPage::Lines(l) = parse_rm(&d).unwrap() else { panic!() };
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].points[1], Point { x: 3.0, y: 4.0, width: 2.0 });
        let v7 = format!("{:<43}", "reMarkable .lines file, version=7").into_bytes();
        assert_eq!(parse_rm(&v7).unwrap(), RmPage::Unsupported(b'7'));
        let v6 = format!("{:<43}", "reMarkable .lines file, version=6").into_bytes();
        assert_eq!(parse_rm(&v6).unwrap(), RmPage::Lines(vec![]));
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
        let line = vec![Line { brush: 17, color: 0, points: vec![Point { x: 0.0, y: 0.0, width: 2.0 }] }];
        // portrait: the device's top left is the page's top left
        assert!(draw_ops(&line, 0.0, 0.0, 445.0, 594.0).contains("0.00 594.00 m"));
        // landscape: the device's top left is the page's top right
        assert!(draw_ops(&line, 0.0, 0.0, 792.0, 612.0).contains("792.00 612.00 m"));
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
        for name in ["writing_tools", "page_limits", "Lines_v2"] {
            let mut a = Archive { pages: vec![("p".into(), Some(0))], ..Default::default() };
            a.rm.insert("p".into(), std::fs::read(format!("{}/tests/fixtures/rm6/{name}.rm", env!("CARGO_MANIFEST_DIR"))).unwrap());
            std::fs::write(format!("{out}/{name}.pdf"), render_pdf(&a).unwrap()).unwrap();
        }
    }
}
