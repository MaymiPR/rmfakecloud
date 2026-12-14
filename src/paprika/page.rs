//! The pantry and the grocery lists as one PDF for the library: the pantry first, then one section per grocery list.
//!
//! The page is the size of the Paper Pro Move's screen (91.8 x 163.2 mm), so it shows edge to edge without zooming.
//! Rows have a fixed height and every tick box has a known place; `render` returns those places (the layout), so the
//! marks made with the pen can be read back: a tick in a box, a line through an item, a line of writing in the
//! write-in area. Coordinates in the layout are PDF points from the page's top-left corner.

use super::model::{Mark, Section};
use crate::fonts::{self, Face};
use anyhow::Result;
use lopdf::{dictionary, Dictionary, Document, Object, Stream};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

const MM: f32 = 72.0 / 25.4;
pub const PAGE_W: f32 = 91.8 * MM;
pub const PAGE_H: f32 = 163.2 * MM;
const MARGIN_X: f32 = 16.0;
const MARGIN_TOP: f32 = 20.0;
const MARGIN_BOTTOM: f32 = 24.0;
/// The row height: 7.4 mm, a comfortable target for a tick with the pen.
pub const ROW: f32 = 21.0;
/// The side of a tick box: 3.5 mm.
const BOX: f32 = 10.0;
const GUTTER: f32 = 10.0;
const MIN_WRITE_LINES: f32 = 5.0;
type Rgb = (f32, f32, f32);
const INK: Rgb = (0.0, 0.0, 0.0);
const GREY: Rgb = (0.45, 0.45, 0.45);
const LIGHT: Rgb = (0.72, 0.72, 0.72);
/// Changes when the drawing changes, so every page is drawn again once.
pub const LAYOUT_VERSION: u32 = 1;

/// Where the PDF sits on the reMarkable's page, in its units (226 per inch, x = 0 in the middle): as measured with
/// ink on a Paper Pro Move, 0.4 % wider than the 817 units of the page and 1 unit down.
const PDF_UNITS_WIDE: f64 = 817.0 * 1.004;
const PDF_OFFSET_Y: f64 = 1.0;

/// One pen stroke: its points as (x, y, pressure 0..1).
pub type Stroke = Vec<(f64, f64, f64)>;

/// A tick box on a page: whose it is, the box and its whole row, each as [x0, y0, x1, y1].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub uid: String,
    pub section: String,
    #[serde(rename = "box")]
    pub rect: [f32; 4],
    pub row: [f32; 4],
}

/// What one drawn page holds, for reading the pen marks on it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PageLayout {
    pub section: String,
    pub boxes: Vec<Spot>,
    pub write_area: Option<[f32; 4]>,
}

/// One row with a tick box.
struct Item<'a> {
    uid: &'a str,
    text: &'a str,
    detail: &'a str,
    dim: bool,
    checked: bool,
    bold: bool,
}

enum Row<'a> {
    Aisle(&'a str),
    Item(Item<'a>),
}

struct Writer {
    pages: Vec<String>,
    layout: Vec<PageLayout>,
    glyphs: HashMap<(Face, char), String>,
    glyph_list: Vec<(String, Face, char)>,
    stamp: String,
}

/// The text, shortened with an ellipsis when it is wider than `width`.
fn fit(text: &str, face: Face, size: f32, width: f32) -> String {
    if fonts::width(face, text, size) <= width {
        return text.to_string();
    }
    let mut t: Vec<char> = text.chars().collect();
    while !t.is_empty() && fonts::width(face, &format!("{}…", t.iter().collect::<String>()), size) > width {
        t.pop();
    }
    format!("{}…", t.iter().collect::<String>().trim_end())
}

impl Writer {
    fn ops(&mut self) -> &mut String {
        self.pages.last_mut().expect("a page is open")
    }

    fn page(&mut self) -> &mut PageLayout {
        self.layout.last_mut().expect("a page is open")
    }

    fn new_page(&mut self, section: &str) {
        if !self.pages.is_empty() {
            self.footer();
        }
        self.pages.push(String::new());
        self.layout.push(PageLayout { section: section.to_string(), ..Default::default() });
    }

    fn footer(&mut self) {
        let stamp = format!("Updated {}", self.stamp);
        self.text(MARGIN_X, PAGE_H - 12.0, &stamp, Face::Sans, 6.5, LIGHT);
    }

    /// Text with its baseline `top` points below the page's top edge.
    fn text(&mut self, x: f32, top: f32, text: &str, face: Face, size: f32, colour: Rgb) {
        let base = PAGE_H - top;
        let mut s = format!("{:.3} {:.3} {:.3} rg\n", colour.0, colour.1, colour.2);
        let mut cx = x;
        for c in text.chars() {
            if !c.is_whitespace() {
                let (_, upm) = fonts::outline(face, c);
                let next = self.glyphs.len();
                let name = self.glyphs.entry((face, c)).or_insert_with(|| format!("G{next}")).clone();
                if self.glyph_list.len() < self.glyphs.len() {
                    self.glyph_list.push((name.clone(), face, c));
                }
                let k = size / upm;
                let _ = writeln!(s, "q {k:.5} 0 0 {k:.5} {cx:.2} {base:.2} cm /{name} Do Q");
            }
            cx += fonts::advance(face, c, size);
        }
        self.ops().push_str(&s);
    }

    fn line(&mut self, x0: f32, x1: f32, top: f32, width: f32, colour: Rgb) {
        let y = PAGE_H - top;
        let _ = writeln!(self.ops(), "{:.3} {:.3} {:.3} RG {width} w {x0:.2} {y:.2} m {x1:.2} {y:.2} l S", colour.0, colour.1, colour.2);
    }

    /// A tick box with its top edge at `top`, and its place in the layout.
    fn tick_box(&mut self, x: f32, top: f32, item: &Item, section: &str, row: [f32; 4]) {
        let colour = if item.dim { LIGHT } else { INK };
        let (r, y) = (1.6, PAGE_H - top - BOX);
        let k = r * 0.4477;
        let (x1, y1) = (x + BOX, y + BOX);
        let mut s = format!("{:.3} {:.3} {:.3} RG 0.9 w\n{:.2} {y:.2} m\n", colour.0, colour.1, colour.2, x + r);
        let _ = writeln!(s, "{:.2} {y:.2} l {:.2} {y:.2} {x1:.2} {:.2} {x1:.2} {:.2} c", x1 - r, x1 - k, y + k, y + r);
        let _ = writeln!(s, "{x1:.2} {:.2} l {x1:.2} {:.2} {:.2} {y1:.2} {:.2} {y1:.2} c", y1 - r, y1 - k, x1 - k, x1 - r);
        let _ = writeln!(s, "{:.2} {y1:.2} l {:.2} {y1:.2} {x:.2} {:.2} {x:.2} {:.2} c", x + r, x + k, y1 - k, y1 - r);
        let _ = writeln!(s, "{x:.2} {:.2} l {x:.2} {:.2} {:.2} {y:.2} {:.2} {y:.2} c h S", y + r, y + k, x + k, x + r);
        if item.checked {
            let at = |dy: f32| PAGE_H - top - dy;
            let _ = writeln!(s, "{:.3} {:.3} {:.3} RG 1.3 w {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l S", GREY.0, GREY.1, GREY.2, x + 2.0, at(5.2), x + 4.2, at(7.8), x + 8.4, at(2.2));
        }
        self.ops().push_str(&s);
        let round = |v: f32| (v * 100.0).round() / 100.0;
        self.page().boxes.push(Spot { uid: item.uid.to_string(), section: section.to_string(), rect: [x, top, x + BOX, top + BOX].map(round), row: row.map(round) });
    }

    fn heading(&mut self, sec: &Section, continued: bool) -> f32 {
        let mut top = MARGIN_TOP;
        if continued {
            self.text(MARGIN_X, top + 11.0, &format!("{} (continued)", sec.title), Face::SansBold, 11.0, GREY);
            return top + 24.0;
        }
        let title = fit(&sec.title, Face::SansBold, 18.0, PAGE_W - 2.0 * MARGIN_X);
        self.text(MARGIN_X, top + 17.0, &title, Face::SansBold, 18.0, INK);
        top += 25.0;
        if !sec.subtitle.is_empty() {
            let line = fit(&sec.subtitle, Face::Sans, 7.5, PAGE_W - 2.0 * MARGIN_X);
            self.text(MARGIN_X, top + 8.0, &line, Face::Sans, 7.5, GREY);
            top += 14.0;
        }
        top + 4.0
    }

    fn entry(&mut self, item: &Item, section: &str, x: f32, top: f32, width: f32) {
        self.tick_box(x, top + (ROW - BOX) / 2.0, item, section, [x, top, x + width, top + ROW]);
        let tx = x + BOX + 7.0;
        let room = width - BOX - 7.0;
        let colour = if item.dim || item.checked { LIGHT } else { INK };
        let (face, size) = if item.bold { (Face::SansBold, 9.5) } else { (Face::Sans, 10.5) };
        let name = fit(item.text, face, size, room);
        self.text(tx, top + ROW / 2.0 + 3.8, &name, face, size, colour);
        let used = fonts::width(face, &name, size);
        if item.checked {
            self.line(tx - 1.0, tx + used + 1.0, top + ROW / 2.0, 0.7, GREY);
        }
        if !item.detail.is_empty() && room - used > 24.0 {
            let detail = fit(item.detail, Face::Sans, 8.0, room - used - 5.0);
            self.text(tx + used + 5.0, top + ROW / 2.0 + 3.8, &detail, Face::Sans, 8.0, GREY);
        }
    }

    fn section(&mut self, sec: &Section) {
        let pantry = sec.kind == "pantry";
        let cols = if pantry { 2 } else { 1 };
        let col_w = (PAGE_W - 2.0 * MARGIN_X - GUTTER * (cols - 1) as f32) / cols as f32;
        let bottom = PAGE_H - MARGIN_BOTTOM;
        let mut rows = Vec::new();
        for g in sec.groups.iter().filter(|g| !g.items.is_empty()) {
            rows.push(Row::Aisle(&g.name));
            rows.extend(g.items.iter().map(|e| Row::Item(Item { uid: &e.uid, text: &e.text, detail: &e.detail, dim: e.dim, checked: e.checked, bold: false })));
        }

        self.new_page(&sec.key);
        let mut top0 = self.heading(sec, false);
        // the action rows run across the page under the title
        for a in &sec.actions {
            let item = Item { uid: &a.uid, text: &a.text, detail: "", dim: false, checked: false, bold: true };
            self.entry(&item, &sec.key, MARGIN_X, top0, PAGE_W - 2.0 * MARGIN_X);
            top0 += ROW;
        }
        if !sec.actions.is_empty() {
            top0 += 4.0;
        }
        let (mut col, mut top) = (0, top0);
        if rows.is_empty() {
            self.text(MARGIN_X, top + 12.0, if pantry { "The pantry is empty." } else { "Nothing to buy." }, Face::Sans, 10.0, GREY);
            top += ROW;
        }
        let (mut i, mut aisle, mut repeat) = (0, None, false);
        while i < rows.len() {
            if let Row::Aisle(name) = &rows[i] {
                aisle = Some(*name);
            }
            // an aisle heading never sits alone at the bottom of a column
            let heading = repeat || matches!(rows[i], Row::Aisle(_));
            if top + ROW * if heading { 2.0 } else { 1.0 } > bottom {
                col += 1;
                if col >= cols {
                    self.new_page(&sec.key);
                    top0 = self.heading(sec, true);
                    col = 0;
                }
                top = top0;
                // the aisle's name is repeated at the top of the column
                repeat = matches!(rows[i], Row::Item(_)) && aisle.is_some();
                continue;
            }
            let x = MARGIN_X + col as f32 * (col_w + GUTTER);
            if heading {
                let name = fit(&aisle.unwrap_or("").to_uppercase(), Face::SansBold, 7.5, col_w);
                self.text(x, top + 14.0, &name, Face::SansBold, 7.5, GREY);
                self.line(x, x + col_w, top + 17.0, 0.5, LIGHT);
            } else if let Row::Item(item) = &rows[i] {
                self.entry(item, &sec.key, x, top, col_w);
            }
            top += ROW;
            if repeat {
                repeat = false;
            } else {
                i += 1;
            }
        }

        if sec.write_in {
            // the write-in area runs across the page: it starts below the lowest column used
            if col != 0 && cols != 1 {
                top = bottom;
            }
            if ((bottom - top) / ROW).floor() < MIN_WRITE_LINES + 1.0 {
                self.new_page(&sec.key);
                top = self.heading(sec, true);
            }
            self.text(MARGIN_X, top + 14.0, "WRITE NEW ITEMS HERE", Face::SansBold, 7.5, GREY);
            top += ROW;
            let area_top = top;
            while top + ROW <= bottom {
                top += ROW;
                self.line(MARGIN_X, PAGE_W - MARGIN_X, top, 0.5, LIGHT);
            }
            let round = |v: f32| (v * 100.0).round() / 100.0;
            self.page().write_area = Some([MARGIN_X, area_top, PAGE_W - MARGIN_X, top].map(round));
        }
    }
}

/// The lists as a PDF, and what each of its pages holds. `stamp` is the time printed at the foot of every page.
pub fn render(sections: &[Section], stamp: &str) -> Result<(Vec<u8>, Vec<PageLayout>)> {
    let mut w = Writer { pages: Vec::new(), layout: Vec::new(), glyphs: HashMap::new(), glyph_list: Vec::new(), stamp: stamp.to_string() };
    for sec in sections {
        w.section(sec);
    }
    if w.pages.is_empty() {
        w.new_page("");
    }
    w.footer();

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut xobjects = Dictionary::new();
    for (name, face, c) in &w.glyph_list {
        let (path, upm) = fonts::outline(*face, *c);
        let bbox: Vec<Object> = vec![(-upm).into(), (-upm).into(), (upm * 3.0).into(), (upm * 3.0).into()];
        let mut s = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => bbox }, format!("{path}f\n").into_bytes());
        let _ = s.compress();
        xobjects.set(name.as_str(), Object::Reference(doc.add_object(s)));
    }
    let resources = doc.add_object(dictionary! { "XObject" => xobjects });
    let mut kids = Vec::new();
    for ops in &w.pages {
        let mut content = Stream::new(Dictionary::new(), format!("1 J 1 j\n{ops}").into_bytes());
        let _ = content.compress();
        let content = doc.add_object(content);
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), Object::Real(PAGE_W), Object::Real(PAGE_H)],
            "Resources" => resources, "Contents" => content,
        });
        kids.push(Object::Reference(page));
    }
    let count = kids.len() as i64;
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }));
    let info = doc.add_object(dictionary! { "Title" => Object::string_literal("Pantry and groceries"), "Producer" => "rmfakecloud-rs" });
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    doc.trailer.set("Info", info);
    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    Ok((out, w.layout))
}

/// What the pages show, without the time printed on them: they are drawn again only when this changes.
pub fn fingerprint(sections: &[Section]) -> String {
    use sha1::{Digest, Sha1};
    hex::encode(Sha1::digest(serde_json::to_vec(&(LAYOUT_VERSION, sections)).unwrap_or_default()))
}

/// The pen strokes on every drawn page that has any: (PDF page, strokes in PDF points from the top-left corner).
/// Erasers, highlighters and shaders are left out, and so are pages added on the reMarkable.
pub fn strokes(files: &HashMap<String, Vec<u8>>, id: &str) -> Vec<(usize, Vec<Stroke>)> {
    let content: Value = files.get(&format!("{id}.content")).and_then(|c| serde_json::from_slice(c).ok()).unwrap_or(Value::Null);
    let k = PAGE_W as f64 / PDF_UNITS_WIDE;
    let mut out = Vec::new();
    for (page_id, index) in crate::obsidian::account::pdf_pages(&content) {
        let (Some(index), Some(raw)) = (index, files.get(&format!("{id}/{page_id}.rm"))) else { continue };
        let page = match crate::export::parse_rm(raw) {
            Ok(crate::export::RmPage::Lines(p)) => p,
            Ok(crate::export::RmPage::Unsupported(v)) => {
                tracing::warn!("paprika: a page of the library document has pen strokes in a format that is not read (version {})", v as char);
                continue;
            }
            Err(e) => {
                tracing::warn!("paprika: a page of the library document could not be read: {e}");
                continue;
            }
        };
        // the parser measures x from the left edge of the paper the page states (1404 units when it states none)
        let half = page.size.map_or(702.0, |s| s.0 as f64 / 2.0);
        let found: Vec<Stroke> = page
            .lines
            .iter()
            .filter(|l| crate::export::is_writing(l.brush) && !l.points.is_empty())
            .map(|l| l.points.iter().map(|p| ((p.x as f64 - half + PDF_UNITS_WIDE / 2.0) * k, (p.y as f64 - PDF_OFFSET_Y) * k, (p.pressure as f64).clamp(0.0, 1.0))).collect())
            .collect();
        if !found.is_empty() {
            out.push((index, found));
        }
    }
    out
}

/// Strokes in PDF points turned back into the reMarkable's units, as the handwriting recognition expects them.
pub fn in_units(strokes: &[Stroke]) -> Vec<Stroke> {
    let k = PDF_UNITS_WIDE / PAGE_W as f64;
    strokes.iter().map(|st| st.iter().map(|p| (p.0 * k, p.1 * k, p.2)).collect()).collect()
}

/// One page's strokes sorted into what they mean.
#[derive(Default)]
pub struct Marks {
    /// a mark in or at a tick box
    pub ticks: BTreeSet<Mark>,
    /// a line through an item
    pub strikes: BTreeSet<Mark>,
    /// the writing in the write-in area, by ruled line from the top
    pub lines: BTreeMap<usize, Vec<Stroke>>,
    /// the rest, as short descriptions for the log
    pub stray: Vec<String>,
}

pub fn classify(strokes: &[Stroke], page: &PageLayout) -> Marks {
    let mut m = Marks::default();
    let row_h = ROW as f64;
    for st in strokes {
        let fold = |f: fn(&(f64, f64, f64)) -> f64, pick: fn(f64, f64) -> f64, start: f64| st.iter().map(f).fold(start, pick);
        let (x0, x1) = (fold(|p| p.0, f64::min, f64::INFINITY), fold(|p| p.0, f64::max, f64::NEG_INFINITY));
        let (y0, y1) = (fold(|p| p.1, f64::min, f64::INFINITY), fold(|p| p.1, f64::max, f64::NEG_INFINITY));
        let (cx, cy, w, h) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, x1 - x0, y1 - y0);
        if let Some(a) = page.write_area.map(|a| a.map(|v| v as f64)) {
            if a[1] <= cy && cy <= a[3] && a[0] - 10.0 <= cx && cx <= a[2] + 10.0 {
                m.lines.entry(((cy - a[1]) / row_h) as usize).or_default().push(st.clone());
                continue;
            }
        }
        let hit = page.boxes.iter().find(|b| {
            let r = b.row.map(|v| v as f64);
            r[1] - 3.0 <= cy && cy <= r[3] + 3.0 && r[0] - 12.0 <= cx && cx <= r[2] + 12.0
        });
        let place = format!("{w:.0}x{h:.0} pt at ({cx:.0}, {cy:.0})");
        match hit {
            None => m.stray.push(format!("{place}, not on a row")),
            Some(b) => {
                let right = b.rect[2] as f64;
                let mark = (b.section.clone(), b.uid.clone());
                if w >= 20.0 && w >= 2.0 * h && h <= row_h * 0.9 && x1 > right + 4.0 {
                    m.strikes.insert(mark);
                } else if x0 <= right + 6.0 && w < 45.0 && h < row_h * 1.8 {
                    m.ticks.insert(mark);
                } else {
                    m.stray.push(format!("{place}, on a row but neither a tick nor a line through it"));
                }
            }
        }
    }
    m
}

/// Fits a document's page list to a redrawn PDF of `pages` pages.
///
/// The page list (`cPages` in the .content file) is a CRDT: every value carries a timestamp "author:counter", and
/// `uuids` says which device each author number is. The server adds itself as an author, points the first pages at
/// the new PDF's pages, marks the pages that are no longer needed as deleted and adds new ones at the end. A document
/// the reMarkable has not opened yet has no such list: the reMarkable makes one from the PDF.
pub fn fit_pages(content: &mut Value, pages: usize, author: &str, size: usize) {
    if !content.is_object() {
        *content = json!({});
    }
    content["pageCount"] = pages.into();
    content["sizeInBytes"] = size.to_string().into();
    if content.get("originalPageCount").is_some() {
        content["originalPageCount"] = pages.into();
    }
    if !content.pointer("/cPages/pages").is_some_and(Value::is_array) {
        for key in ["cPages", "pages", "redirectionPageMap"] {
            content.as_object_mut().map(|c| c.remove(key));
        }
        return;
    }
    let cp = &mut content["cPages"];
    if !cp["uuids"].is_array() {
        cp["uuids"] = json!([]);
    }
    let authors = cp["uuids"].as_array_mut().expect("an array");
    let me = match authors.iter().find(|a| a["first"] == author).and_then(|a| a["second"].as_u64()) {
        Some(n) => n,
        None => {
            let n = authors.iter().filter_map(|a| a["second"].as_u64()).max().unwrap_or(1).max(1) + 1;
            authors.push(json!({"first": author, "second": n}));
            n
        }
    };
    fn newest(v: &Value) -> u64 {
        match v {
            Value::Object(o) => {
                let own = o.get("timestamp").and_then(Value::as_str).and_then(|t| t.split_once(':')).and_then(|t| t.1.parse().ok()).unwrap_or(0);
                o.values().map(newest).max().unwrap_or(0).max(own)
            }
            Value::Array(a) => a.iter().map(newest).max().unwrap_or(0),
            _ => 0,
        }
    }
    let mut clock = newest(cp) + 1;
    let mut stamp = || {
        clock += 1;
        format!("{me}:{}", clock - 1)
    };
    let list = cp["pages"].as_array_mut().expect("an array");
    let idx = |p: &Value| p.pointer("/idx/value").and_then(Value::as_str).unwrap_or("").to_string();
    let mut live: Vec<usize> = (0..list.len()).filter(|i| list[*i].get("deleted").is_none()).collect();
    live.sort_by_key(|i| idx(&list[*i]));
    for (n, i) in live.iter().enumerate() {
        let page = &mut list[*i];
        if n >= pages {
            page["deleted"] = json!({"timestamp": stamp(), "value": 1});
        } else if page.pointer("/redir/value").and_then(Value::as_u64) != Some(n as u64) {
            page["redir"] = json!({"timestamp": stamp(), "value": n});
        }
    }
    let mut last = list.iter().map(idx).max().unwrap_or_default();
    for n in live.len()..pages {
        last = crate::obsidian::account::next_idx(&last);
        let t = stamp();
        list.push(json!({"id": uuid::Uuid::new_v4().to_string(), "idx": {"timestamp": t, "value": last}, "redir": {"timestamp": t, "value": n}}));
    }
}

/// A point of a page in PDF points, as a pen stroke of an old-format page has it (x from the left of 1404 units).
#[cfg(test)]
pub fn to_units(x: f32, y: f32) -> (f32, f32) {
    let k = PDF_UNITS_WIDE / PAGE_W as f64;
    ((x as f64 * k - PDF_UNITS_WIDE / 2.0 + 702.0) as f32, (y as f64 * k + PDF_OFFSET_Y) as f32)
}
