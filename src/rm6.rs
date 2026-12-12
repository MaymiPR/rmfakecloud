//! Reader for `.rm` version 6 pages (reMarkable software 3.x).
//!
//! The file is a list of blocks; each has a small header and tagged values. Read here: the scene tree
//! (layers and groups, their order and visibility), pen strokes, highlighted pdf text, and the typed
//! text with its paragraph styles. The typed text is laid out with approximated font metrics, so line
//! breaks can differ slightly from the tablet's.

use crate::export::{Line, Page, Point, Rect, TextRun};
use anyhow::{anyhow, bail, Result};
use std::collections::{BTreeSet, HashMap};

const HEADER_LEN: usize = 43;
const BLOCK_TREE_NODE: u8 = 0x02;
const BLOCK_GLYPH_ITEM: u8 = 0x03;
const BLOCK_GROUP_ITEM: u8 = 0x04;
const BLOCK_LINE_ITEM: u8 = 0x05;
const BLOCK_ROOT_TEXT: u8 = 0x07;
const BLOCK_SCENE_INFO: u8 = 0x0D;
const ITEM_GLYPH: u8 = 0x01;
const ITEM_GROUP: u8 = 0x02;
const ITEM_LINE: u8 = 0x03;
/// The paper of the first two tablets, for pages that do not state their size. v6 puts x = 0 in the
/// middle of the paper.
const DEFAULT_PAPER: (f32, f32) = (1404.0, 1872.0);

const TAG_ID: u8 = 0xF;
const TAG_LENGTH4: u8 = 0xC;
const TAG_BYTE8: u8 = 0x8;
const TAG_BYTE4: u8 = 0x4;
const TAG_BYTE1: u8 = 0x1;

type Id = (u8, u64);
const END: Id = (0, 0);
const ROOT: Id = (0, 1);
/// Anchors of groups that hang on the top and the bottom of the text instead of a character.
const ANCHOR_TOP: Id = (0, 281474976710654);
const ANCHOR_BOTTOM: Id = (0, 281474976710655);

struct Reader<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.p.checked_add(n).filter(|e| *e <= self.d.len()).ok_or_else(|| anyhow!("rm v6: truncated"))?;
        let s = &self.d[self.p..end];
        self.p = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.u32()?))
    }
    fn f64(&mut self) -> Result<f64> {
        let b = self.take(8)?;
        Ok(f64::from_le_bytes(b.try_into().unwrap()))
    }
    fn varuint(&mut self) -> Result<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let b = self.u8()?;
            v |= ((b & 0x7F) as u64) << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        bail!("rm v6: bad varuint")
    }
    fn remaining(&self) -> usize {
        self.d.len() - self.p
    }
    /// Consumes the tag when it is the expected one.
    fn has_tag(&mut self, index: u64, typ: u8) -> bool {
        let start = self.p;
        match self.varuint() {
            Ok(t) if t >> 4 == index && (t & 0xF) as u8 == typ => true,
            _ => {
                self.p = start;
                false
            }
        }
    }
    fn tag(&mut self, index: u64, typ: u8) -> Result<()> {
        if self.has_tag(index, typ) {
            Ok(())
        } else {
            bail!("rm v6: expected tag {index}/{typ:#x}")
        }
    }
    fn raw_id(&mut self) -> Result<Id> {
        Ok((self.u8()?, self.varuint()?))
    }
    fn id(&mut self, index: u64) -> Result<Id> {
        self.tag(index, TAG_ID)?;
        self.raw_id()
    }
    fn int(&mut self, index: u64) -> Result<u32> {
        self.tag(index, TAG_BYTE4)?;
        self.u32()
    }
    fn float(&mut self, index: u64) -> Result<f32> {
        self.tag(index, TAG_BYTE4)?;
        self.f32()
    }
    fn double(&mut self, index: u64) -> Result<f64> {
        self.tag(index, TAG_BYTE8)?;
        self.f64()
    }
    fn has_subblock(&mut self, index: u64) -> Result<Option<Reader<'a>>> {
        if !self.has_tag(index, TAG_LENGTH4) {
            return Ok(None);
        }
        let len = self.u32()? as usize;
        Ok(Some(Reader { d: self.take(len)?, p: 0 }))
    }
    fn subblock(&mut self, index: u64) -> Result<Reader<'a>> {
        self.has_subblock(index)?.ok_or_else(|| anyhow!("rm v6: expected subblock {index}"))
    }
    /// A length-prefixed string as stored inside a subblock.
    fn string(&mut self) -> Result<String> {
        let len = self.varuint()? as usize;
        let _is_ascii = self.u8()?;
        Ok(String::from_utf8_lossy(self.take(len)?).into_owned())
    }
}

/// The position of an item in the sequence of its parent.
struct Seq {
    parent: Id,
    id: Id,
    left: Id,
    right: Id,
}

enum Item {
    Group(Id),
    Line(Line),
    Glyph(Vec<Rect>),
}

#[derive(Default)]
struct Node {
    hidden: bool,
    anchor: Option<Id>,
    anchor_x: f32,
}

/// The common head of scene items; the value reader is None for deleted items.
fn item_head<'a>(r: &mut Reader<'a>) -> Result<(Seq, Option<Reader<'a>>)> {
    let seq = Seq { parent: r.id(1)?, id: r.id(2)?, left: r.id(3)?, right: r.id(4)? };
    let _deleted_length = r.int(5)?;
    Ok((seq, r.has_subblock(6)?))
}

fn line_value(mut v: Reader, version: u8) -> Result<Line> {
    let brush = v.int(1)? as i32;
    let color = v.int(2)? as i32;
    let scale = v.double(3)? as f32;
    let _starting_length = v.float(4)?;
    let mut pts = v.subblock(5)?;
    let point_size = if version == 1 { 24 } else { 14 };
    let n = pts.remaining() / point_size;
    let mut points = Vec::with_capacity(n);
    for _ in 0..n {
        let x = pts.f32()?;
        let y = pts.f32()?;
        let (speed, tilt, width, pressure) = if version == 1 {
            (pts.f32()?, pts.f32()?, pts.f32()?, pts.f32()?)
        } else {
            // the compact form: quarter units, the tilt as a byte around the circle, pressure as a byte
            let speed = pts.u16()? as f32 / 4.0;
            let width = pts.u16()? as f32 / 4.0;
            let tilt = pts.u8()? as f32 * std::f32::consts::TAU / 255.0;
            let pressure = pts.u8()? as f32 / 255.0;
            (speed, tilt, width, pressure)
        };
        points.push(Point { x, y, width, speed, tilt, pressure });
    }
    // optional tail: timestamp, move id, and the exact colour the colour tablets store (b, g, r, a)
    let mut rgb = None;
    if v.id(6).is_ok() {
        let _ = v.id(7);
        if v.has_tag(8, TAG_BYTE4) {
            let c = v.take(4)?;
            rgb = Some([c[2], c[1], c[0]]);
        }
    }
    Ok(Line { brush, color, rgb, scale, points })
}

/// Highlighted text of a pdf: the rectangles around it.
fn glyph_value(mut v: Reader) -> Result<Vec<Rect>> {
    if v.has_tag(2, TAG_BYTE4) {
        v.u32()?;
    }
    if v.has_tag(3, TAG_BYTE4) {
        v.u32()?;
    }
    let color = v.int(4)? as i32;
    let _text = v.subblock(5)?;
    let mut r = v.subblock(6)?;
    let n = r.varuint()? as usize;
    let mut rects = Vec::new();
    for _ in 0..n.min(r.remaining() / 32) {
        let (x, y, w, h) = (r.f64()?, r.f64()?, r.f64()?, r.f64()?);
        rects.push(Rect { x: x as f32, y: y as f32, w: w as f32, h: h as f32, color });
    }
    Ok(rects)
}

/// The paper size a page states (tablets other than the first two write it).
fn scene_info(mut r: Reader) -> Result<Option<(f32, f32)>> {
    let _current_layer = r.subblock(1)?;
    let _background_visible = r.has_subblock(2)?;
    let _root_document_visible = r.has_subblock(3)?;
    let Some(mut size) = r.has_subblock(5)? else { return Ok(None) };
    let (w, h) = (size.u32()?, size.u32()?);
    Ok(((200..20000).contains(&w) && (200..40000).contains(&h)).then_some((w as f32, h as f32)))
}

fn tree_node(mut r: Reader) -> Result<(Id, Node)> {
    let id = r.id(1)?;
    let mut node = Node::default();
    let _label = r.subblock(2)?;
    let mut vis = r.subblock(3)?;
    vis.id(1)?;
    vis.tag(2, TAG_BYTE1)?;
    node.hidden = vis.u8()? == 0;
    if let Some(mut a) = r.has_subblock(7)? {
        a.id(1)?;
        node.anchor = Some(a.id(2)?);
        let _type = r.has_subblock(8)?;
        let _threshold = r.has_subblock(9)?;
        if let Some(mut x) = r.has_subblock(10)? {
            x.id(1)?;
            node.anchor_x = x.float(2)?;
        }
    }
    Ok((id, node))
}

/// Puts the items of a CRDT sequence in order: each item names its left and right neighbour.
/// Returns indexes into `items`. Follows rmscene: layer by layer, ids ascending within a layer.
fn sequence(items: &[(Id, Id, Id)]) -> Vec<usize> {
    let index: HashMap<Id, usize> = items.iter().enumerate().map(|(i, it)| (it.0, i)).collect();
    let mut waiting = vec![0usize; items.len()];
    let mut after: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, (_, left, right)) in items.iter().enumerate() {
        // an unknown neighbour holds nothing back
        if *left != END {
            if let Some(&l) = index.get(left) {
                if l != i {
                    after.entry(l).or_default().push(i);
                    waiting[i] += 1;
                }
            }
        }
        if *right != END {
            if let Some(&r) = index.get(right) {
                if r != i {
                    after.entry(i).or_default().push(r);
                    waiting[r] += 1;
                }
            }
        }
    }
    let mut out = Vec::with_capacity(items.len());
    let mut done = vec![false; items.len()];
    let mut layer: BTreeSet<(Id, usize)> = (0..items.len()).filter(|i| waiting[*i] == 0).map(|i| (items[i].0, i)).collect();
    while !layer.is_empty() {
        let mut next = BTreeSet::new();
        for (_, i) in layer {
            if done[i] {
                continue;
            }
            done[i] = true;
            out.push(i);
            for &n in after.get(&i).map(|v| v.as_slice()).unwrap_or(&[]) {
                waiting[n] = waiting[n].saturating_sub(1);
                if waiting[n] == 0 && !done[n] {
                    next.insert((items[n].0, n));
                }
            }
        }
        layer = next;
    }
    // a cycle can only come from a damaged file: keep what is left in file order
    out.extend((0..items.len()).filter(|i| !done[*i]));
    out
}

// ---------------------------------------------------------------- typed text

#[derive(Clone, Copy, PartialEq, Debug)]
enum Glyph {
    Char(char),
    /// Inline format switch: 1/2 bold on/off, 3/4 italic on/off.
    Format(u32),
    Deleted,
}

struct RootText {
    /// (id, left, right, glyph), one entry per character
    chars: Vec<(Id, Id, Id, Glyph)>,
    /// paragraph style by the id of the newline before the paragraph (END for the first)
    /// (when it was set, style code, list depth)
    styles: HashMap<Id, (Id, u8, u8)>,
    x: f32,
    y: f32,
    width: f32,
}

fn root_text(mut r: Reader) -> Result<RootText> {
    r.id(1)?;
    let mut outer = r.subblock(2)?;
    let mut t = RootText { chars: Vec::new(), styles: HashMap::new(), x: -468.0, y: 234.0, width: 936.0 };
    let mut items = outer.subblock(1)?.subblock(1)?;
    let n = items.varuint()?;
    for _ in 0..n {
        let mut it = items.subblock(0)?;
        let (id, left, right) = (it.id(2)?, it.id(3)?, it.id(4)?);
        let deleted = it.int(5)? as u64;
        let mut glyphs: Vec<Glyph> = Vec::new();
        if let Some(mut v) = it.has_subblock(6)? {
            glyphs.extend(v.string()?.chars().map(Glyph::Char));
            if v.has_tag(2, TAG_BYTE4) {
                glyphs = vec![Glyph::Format(v.u32()?)];
            }
        }
        if glyphs.is_empty() {
            glyphs = vec![Glyph::Deleted; deleted.clamp(1, 1 << 20) as usize];
        }
        // a run of characters is a chain: every character has the id after the one before it
        let last = glyphs.len() - 1;
        for (i, g) in glyphs.into_iter().enumerate() {
            let cid = (id.0, id.1 + i as u64);
            let l = if i == 0 { left } else { (id.0, id.1 + i as u64 - 1) };
            let rr = if i == last { right } else { (id.0, id.1 + i as u64 + 1) };
            t.chars.push((cid, l, rr, g));
        }
    }
    if let Some(mut fm) = outer.has_subblock(2)? {
        let mut f = fm.subblock(1)?;
        let n = f.varuint()?;
        for _ in 0..n {
            let char_id = f.raw_id()?;
            let stamp = f.id(1)?;
            let mut v = f.subblock(2)?;
            v.tag(1, TAG_BYTE1)?;
            let code = v.u8()?;
            // indented list items carry two more values; the low four bits of the second are the depth
            let mut depth = 0;
            if v.has_tag(2, TAG_BYTE1) {
                v.u8()?;
                if v.has_tag(3, TAG_BYTE4) {
                    depth = (v.u32()? & 0xF) as u8;
                }
            }
            // the newest write wins
            if t.styles.get(&char_id).is_none_or(|(old, _, _)| stamp >= *old) {
                t.styles.insert(char_id, (stamp, code, depth));
            }
        }
    }
    if let Some(mut pos) = r.has_subblock(3)? {
        t.x = pos.f64()? as f32;
        t.y = pos.f64()? as f32;
    }
    if let Ok(w) = r.float(4) {
        t.width = w;
    }
    Ok(t)
}

const STYLE_HEADING: u8 = 2;
const STYLE_BOLD: u8 = 3;

/// What stands in front of a paragraph. Codes 4 to 7 are in rmscene; 8 to 11 were read off a page
/// written on a Paper Pro Move with software 3.29, where each list kind has a second code for
/// indented items.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Marker {
    None,
    Bullet,
    Checkbox(bool),
    Number,
}

fn marker(code: u8) -> Option<Marker> {
    Some(match code {
        0..=3 => Marker::None,
        4 | 5 => Marker::Bullet,
        6 | 8 => Marker::Checkbox(false),
        7 | 9 => Marker::Checkbox(true),
        10 | 11 => Marker::Number,
        _ => return None,
    })
}

/// The label of a numbered item: 1. 2. 3. on the first level, a. b. c. on the second, i. ii. iii. below.
fn number_label(depth: usize, n: usize) -> String {
    match depth {
        0 => format!("{n}."),
        1 => {
            let mut n = n;
            let mut s = String::new();
            while n > 0 {
                s.insert(0, (b'a' + ((n - 1) % 26) as u8) as char);
                n = (n - 1) / 26;
            }
            s + "."
        }
        _ => {
            let mut n = n.min(3999);
            let mut s = String::new();
            for (v, r) in [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
                while n >= v {
                    s.push_str(r);
                    n -= v;
                }
            }
            s + "."
        }
    }
}

/// Where the first line starts above the text's own y, and the line pitch of the tablet (from rmc).
const TEXT_TOP_Y: f32 = -88.0;
const LINE_HEIGHT: f32 = 70.0;
const HEADING_HEIGHT: f32 = 150.0;
const TEXT_SIZE: f32 = 40.0;
const HEADING_SIZE: f32 = 64.0;
const INDENT: f32 = 48.0;

/// Helvetica advance widths for the printable ascii characters, in 1/1000 of the font size.
const WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556,
    556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778,
    722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222,
    500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

fn advance(c: char, size: f32, bold: bool) -> f32 {
    let w = if (' '..='~').contains(&c) { WIDTHS[c as usize - 32] } else { 556 };
    w as f32 / 1000.0 * size * if bold { 1.07 } else { 1.0 }
}

struct Cell {
    id: Id,
    c: char,
    font: u8,
}

/// Lays the text out. Returns the text runs, drawn decorations (check boxes) and, for every character,
/// the top of its line: strokes written next to text are stored relative to that.
fn layout(t: &RootText) -> (Vec<TextRun>, Vec<Line>, HashMap<Id, f32>) {
    let seq: Vec<(Id, Id, Id)> = t.chars.iter().map(|c| (c.0, c.1, c.2)).collect();
    // paragraphs: (id of the newline before it, cells)
    let mut paragraphs: Vec<(Id, Vec<Cell>)> = vec![(END, Vec::new())];
    let (mut bold, mut italic) = (false, false);
    for i in sequence(&seq) {
        let (id, _, _, g) = t.chars[i];
        match g {
            Glyph::Deleted => {}
            Glyph::Format(1) => bold = true,
            Glyph::Format(2) => bold = false,
            Glyph::Format(3) => italic = true,
            Glyph::Format(4) => italic = false,
            Glyph::Format(_) => {}
            Glyph::Char('\n') => paragraphs.push((id, Vec::new())),
            Glyph::Char(c) => paragraphs.last_mut().unwrap().1.push(Cell { id, c, font: bold as u8 | (italic as u8) << 1 }),
        }
    }
    let mut runs = Vec::new();
    let mut marks = Vec::new();
    let mut anchors = HashMap::new();
    let left = t.x;
    let mut top = t.y + TEXT_TOP_Y;
    anchors.insert(ANCHOR_TOP, top);
    let has_text = paragraphs.iter().any(|p| !p.1.is_empty());
    let mut counters: Vec<usize> = Vec::new();
    for (start, cells) in &paragraphs {
        let (style, depth) = t.styles.get(start).map(|s| (s.1, s.2 as usize)).unwrap_or((1, 0));
        let kind = marker(style).unwrap_or_else(|| {
            tracing::info!("text style code {style} is not known to this server, the paragraph is drawn as plain text");
            Marker::None
        });
        // the odd list codes are the indented ones; a depth they do not state is one level
        let depth = if kind != Marker::None && matches!(style, 5 | 8 | 9 | 11) { depth.clamp(1, 8) } else { 0 };
        if kind == Marker::Number {
            counters.resize(depth + 1, 0);
            counters[depth] += 1;
        } else if kind == Marker::None {
            counters.clear();
        }
        let (size, pitch) = if style == STYLE_HEADING { (HEADING_SIZE, HEADING_HEIGHT) } else { (TEXT_SIZE, LINE_HEIGHT) };
        let forced_bold = matches!(style, STYLE_HEADING | STYLE_BOLD);
        // where the marker sits, and where the text starts
        let slot = left + depth as f32 * INDENT;
        let indent = if kind == Marker::None { 0.0 } else { (depth + 1) as f32 * INDENT };
        anchors.insert(*start, top);
        // break into lines at spaces
        let room = (t.width - indent).max(size * 4.0);
        let mut lines: Vec<&[Cell]> = Vec::new();
        let (mut from, mut width, mut last_space, mut i) = (0usize, 0.0f32, None::<usize>, 0usize);
        while i < cells.len() {
            let a = advance(cells[i].c, size, forced_bold || cells[i].font & 1 != 0);
            if cells[i].c == ' ' {
                last_space = Some(i);
            }
            if width + a > room && i > from && cells[i].c != ' ' {
                let cut = last_space.filter(|s| *s >= from).map(|s| s + 1).unwrap_or(i);
                lines.push(&cells[from..cut]);
                from = cut;
                width = cells[from..=i].iter().map(|c| advance(c.c, size, forced_bold || c.font & 1 != 0)).sum();
                last_space = None;
            } else {
                width += a;
            }
            i += 1;
        }
        lines.push(&cells[from..]);
        for (n, line) in lines.iter().enumerate() {
            let baseline = top + pitch * 0.74;
            if n == 0 && has_text {
                let cy = baseline - size * 0.3;
                let pt = |x, y| Point { x, y, width: 2.5, pressure: 0.5, ..Default::default() };
                let mark = |points| Line { brush: 17, color: 0, rgb: None, scale: 2.0, points };
                match kind {
                    // a filled dot, then a ring
                    Marker::Bullet if depth == 0 => marks.push(mark(vec![Point { x: slot + INDENT * 0.42, y: cy, width: 11.0, pressure: 0.5, ..Default::default() }])),
                    // the tablet draws the third level and below as a dash
                    Marker::Bullet if depth >= 2 => marks.push(mark(vec![pt(slot + INDENT * 0.42 - 8.0, cy), pt(slot + INDENT * 0.42 + 8.0, cy)])),
                    Marker::Bullet => {
                        let (cx, r) = (slot + INDENT * 0.42, 5.5);
                        marks.push(mark((0..=12).map(|i| {
                            let a = i as f32 * std::f32::consts::TAU / 12.0;
                            pt(cx + r * a.cos(), cy + r * a.sin())
                        }).collect()));
                    }
                    Marker::Checkbox(checked) => {
                        let (x, s) = (slot + 2.0, 28.0);
                        let (y0, y1) = (cy - s / 2.0, cy + s / 2.0);
                        marks.push(mark(vec![pt(x, y0), pt(x + s, y0), pt(x + s, y1), pt(x, y1), pt(x, y0)]));
                        if checked {
                            marks.push(mark(vec![pt(x + 6.0, cy + 1.0), pt(x + 12.0, y1 - 7.0), pt(x + s - 5.0, y0 + 7.0)]));
                        }
                    }
                    Marker::Number => runs.push(TextRun { x: slot, y: baseline, size, font: 0, text: number_label(depth, counters[depth]) }),
                    Marker::None => {}
                }
            }
            let mut x = left + indent;
            let mut run: Option<TextRun> = None;
            for cell in line.iter() {
                anchors.insert(cell.id, top);
                let font = cell.font | forced_bold as u8;
                if run.as_ref().is_some_and(|r| r.font != font) {
                    runs.extend(run.take());
                }
                run.get_or_insert_with(|| TextRun { x, y: baseline, size, font, text: String::new() }).text.push(cell.c);
                x += advance(cell.c, size, font & 1 != 0);
            }
            runs.extend(run.filter(|r| !r.text.trim().is_empty()));
            top += pitch;
        }
    }
    anchors.insert(ANCHOR_BOTTOM, top);
    (runs, marks, anchors)
}

// ---------------------------------------------------------------- page

struct Tree {
    nodes: HashMap<Id, Node>,
    children: HashMap<Id, Vec<usize>>,
    anchors: HashMap<Id, f32>,
}

impl Tree {
    /// Draws a group: its strokes and sub groups in sequence order, moved by the group's anchor.
    fn walk(&self, group: Id, dx: f32, dy: f32, depth: u8, items: &mut [Option<Item>], page: &mut Page) {
        for &i in self.children.get(&group).map(|v| v.as_slice()).unwrap_or(&[]) {
            match items[i].take() {
                Some(Item::Line(mut l)) => {
                    for p in &mut l.points {
                        p.x += dx;
                        p.y += dy;
                    }
                    page.lines.push(l);
                }
                Some(Item::Glyph(rects)) => page.rects.extend(rects.into_iter().map(|mut r| {
                    r.x += dx;
                    r.y += dy;
                    r
                })),
                Some(Item::Group(id)) => {
                    let node = self.nodes.get(&id);
                    if depth >= 16 || node.is_some_and(|n| n.hidden) {
                        continue;
                    }
                    let (mut x, mut y) = (dx, dy);
                    if let Some(a) = node.and_then(|n| n.anchor) {
                        x += node.map(|n| n.anchor_x).unwrap_or(0.0);
                        y += self.anchors.get(&a).copied().unwrap_or(0.0);
                    }
                    self.walk(id, x, y, depth + 1, items, page);
                }
                None => {}
            }
        }
    }
}

/// Everything drawn on a v6 page: layers from bottom to top, hidden layers left out, strokes moved to
/// the text line they belong to.
pub fn parse(data: &[u8]) -> Result<Page> {
    if data.len() < HEADER_LEN {
        bail!("rm v6: too short");
    }
    let mut r = Reader { d: data, p: HEADER_LEN };
    let mut nodes: HashMap<Id, Node> = HashMap::new();
    let mut items: Vec<(Seq, Item)> = Vec::new();
    let mut text: Option<RootText> = None;
    let mut paper: Option<(f32, f32)> = None;
    while r.remaining() >= 8 {
        let len = r.u32()? as usize;
        let _unknown = r.u8()?;
        let _min_version = r.u8()?;
        let version = r.u8()?;
        let block_type = r.u8()?;
        let mut body = Reader { d: r.take(len)?, p: 0 };
        // a block this reader does not understand is skipped, the rest of the page still renders
        let res: Result<()> = (|| {
            match block_type {
                BLOCK_TREE_NODE => {
                    let (id, node) = tree_node(body)?;
                    nodes.insert(id, node);
                }
                BLOCK_ROOT_TEXT => text = Some(root_text(body)?),
                BLOCK_SCENE_INFO => paper = scene_info(body)?.or(paper),
                BLOCK_GROUP_ITEM | BLOCK_LINE_ITEM | BLOCK_GLYPH_ITEM => {
                    let (seq, value) = item_head(&mut body)?;
                    let Some(mut v) = value else { return Ok(()) };
                    let item = match (block_type, v.u8()?) {
                        (BLOCK_GROUP_ITEM, ITEM_GROUP) => Item::Group(v.id(2)?),
                        (BLOCK_LINE_ITEM, ITEM_LINE) => Item::Line(line_value(v, version)?),
                        (BLOCK_GLYPH_ITEM, ITEM_GLYPH) => Item::Glyph(glyph_value(v)?),
                        _ => return Ok(()),
                    };
                    items.push((seq, item));
                }
                _ => {}
            }
            Ok(())
        })();
        if let Err(e) = res {
            tracing::debug!("skipping a block of type {block_type}: {e}");
        }
    }

    let mut page = Page { size: paper, ..Default::default() };
    let (paper_w, paper_h) = paper.unwrap_or(DEFAULT_PAPER);
    let mut anchors = HashMap::new();
    match &text {
        Some(t) => {
            let (runs, marks, a) = layout(t);
            page.text = runs;
            page.lines = marks;
            anchors = a;
        }
        None => {
            anchors.insert(ANCHOR_TOP, 0.0);
            anchors.insert(ANCHOR_BOTTOM, paper_h);
        }
    }

    // children of every group, in sequence order
    let mut children: HashMap<Id, Vec<usize>> = HashMap::new();
    for (i, (seq, _)) in items.iter().enumerate() {
        children.entry(seq.parent).or_default().push(i);
    }
    for list in children.values_mut() {
        let seq: Vec<(Id, Id, Id)> = list.iter().map(|i| (items[*i].0.id, items[*i].0.left, items[*i].0.right)).collect();
        *list = sequence(&seq).into_iter().map(|n| list[n]).collect();
    }
    let mut taken: Vec<Option<Item>> = Vec::with_capacity(items.len());
    taken.extend(items.into_iter().map(|i| Some(i.1)));
    let tree = Tree { nodes, children, anchors };
    tree.walk(ROOT, 0.0, 0.0, 0, &mut taken, &mut page);
    // from "x = 0 is the middle" to "x = 0 is the left edge"
    let half = paper_w / 2.0;
    page.lines.iter_mut().flat_map(|l| l.points.iter_mut()).for_each(|p| p.x += half);
    page.rects.iter_mut().for_each(|r| r.x += half);
    page.text.iter_mut().for_each(|t| t.x += half);
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(name: &str) -> Page {
        parse(&std::fs::read(format!("{}/tests/fixtures/rm6/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
    }

    fn fixture(name: &str) -> Vec<Line> {
        page(name).lines
    }

    fn words(p: &Page) -> String {
        p.text.iter().map(|r| r.text.trim()).collect::<Vec<_>>().join("|")
    }

    fn extent(lines: &[Line]) -> (f32, f32, f32, f32) {
        let pts = || lines.iter().flat_map(|l| l.points.iter());
        (
            pts().map(|p| p.x).fold(f32::MAX, f32::min),
            pts().map(|p| p.x).fold(f32::MIN, f32::max),
            pts().map(|p| p.y).fold(f32::MAX, f32::min),
            pts().map(|p| p.y).fold(f32::MIN, f32::max),
        )
    }

    #[test]
    fn reads_real_pages() {
        let dot = fixture("dot.stroke.rm");
        assert_eq!(dot.len(), 1);
        assert!(!dot[0].points.is_empty());

        let lines = fixture("Lines_v2.rm");
        assert!(lines.len() >= 2, "{} strokes", lines.len());
        assert!(lines.iter().all(|l| !l.points.is_empty()));

        let two_layers = fixture("Normal_A_stroke_2_layers.rm");
        assert!(!two_layers.is_empty());

        let tools = fixture("writing_tools.rm");
        let brushes: std::collections::BTreeSet<i32> = tools.iter().map(|l| l.brush).collect();
        assert!(brushes.len() >= 5, "pen types {brushes:?}");
        assert!(tools.iter().flat_map(|l| l.points.iter()).all(|p| p.width.is_finite() && p.width >= 0.0 && p.width < 200.0));
    }

    #[test]
    fn page_coordinates_fit_the_screen() {
        // a page drawn up to its edges: after shifting x the strokes span the 1404 x 1872 screen
        let (x0, x1, y0, y1) = extent(&fixture("page_limits.rm"));
        assert!((-5.0..120.0).contains(&x0) && (1280.0..1410.0).contains(&x1), "x {x0}..{x1}");
        assert!((-5.0..120.0).contains(&y0) && (1750.0..1880.0).contains(&y1), "y {y0}..{y1}");
    }

    #[test]
    fn garbage_is_an_error_or_empty_never_a_panic() {
        assert!(parse(b"short").is_err());
        let mut d = std::fs::read(format!("{}/tests/fixtures/rm6/dot.stroke.rm", env!("CARGO_MANIFEST_DIR"))).unwrap();
        d.truncate(d.len() - 7);
        let _ = parse(&d);
        let mut bad = d[..43].to_vec();
        bad.extend([0xff, 0xff, 0xff, 0x7f, 0, 1, 1, 5]);
        assert!(parse(&bad).is_err());
    }

    #[test]
    fn typed_text_is_read_in_order() {
        assert_eq!(words(&page("abcd.text.rm")), "abc");
        let p = page("Normal_AB.rm");
        assert_eq!(words(&p), "AB");
        // first line of text sits near the top of the page, left of the middle
        assert!((100.0..300.0).contains(&p.text[0].y) && (150.0..400.0).contains(&p.text[0].x), "{:?}", p.text[0]);
        let p = page("text_multiple_lines.rm");
        assert!(p.text.len() >= 2, "{}", words(&p));
        assert!(p.text.windows(2).all(|w| w[1].y > w[0].y));
    }

    #[test]
    fn paragraph_styles() {
        let p = page("Bold_Heading_Bullet_Normal.rm");
        let w = words(&p);
        assert_eq!(w, "A|new line|B is a letter of the alphabet|C");
        assert!(p.text.iter().any(|r| r.size > TEXT_SIZE), "a heading is bigger");
        assert!(p.text.iter().any(|r| r.font & 1 == 1) && p.text.iter().any(|r| r.font & 1 == 0));
        // the bullet is drawn as a mark
        assert!(!p.lines.is_empty());
        let boxes = page("keyboard-checkboxes-and-bullets.rm");
        assert_eq!(boxes.lines.iter().filter(|l| l.points.len() == 5).count(), 3, "check boxes are drawn");
        assert_eq!(boxes.lines.iter().filter(|l| l.points.len() == 1 && l.points[0].width > 8.0).count(), 1, "the bullet is a dot");
        assert_eq!(boxes.lines.iter().filter(|l| l.points.len() == 3).count(), 2, "two are ticked");
    }

    #[test]
    fn long_paragraphs_wrap_inside_the_text_width() {
        let chars: Vec<(Id, Id, Id, Glyph)> = "word ".repeat(60).chars().enumerate().map(|(i, c)| ((1, 10 + i as u64), END, END, Glyph::Char(c))).collect();
        let chars = chars.iter().enumerate().map(|(i, c)| (c.0, if i == 0 { END } else { (1, 9 + i as u64) }, END, c.3)).collect();
        let t = RootText { chars, styles: HashMap::new(), x: -468.0, y: 234.0, width: 936.0 };
        let (runs, _, anchors) = layout(&t);
        assert!(runs.len() > 3, "{} lines", runs.len());
        for r in &runs {
            let w: f32 = r.text.chars().map(|c| advance(c, r.size, false)).sum();
            assert!(r.x + w <= -468.0 + 936.0 + 1.0, "line too wide: {}", r.text);
        }
        // a character on the third line is anchored two lines below the first
        assert_eq!(anchors[&(1, 10)], 234.0 + TEXT_TOP_Y);
        assert!(anchors.values().any(|y| *y == 234.0 + TEXT_TOP_Y + 2.0 * LINE_HEIGHT));
    }

    #[test]
    fn numbered_paragraphs_count_up_and_restart() {
        let text = "one\ntwo\nplain\nagain";
        let chars: Vec<(Id, Id, Id, Glyph)> = text.chars().enumerate().map(|(i, c)| ((1, 10 + i as u64), if i == 0 { END } else { (1, 9 + i as u64) }, END, Glyph::Char(c))).collect();
        let newline = |n: usize| (1, 10 + text.match_indices('\n').nth(n).unwrap().0 as u64);
        let mut styles = HashMap::new();
        styles.insert(END, ((1, 1), 10, 0));
        styles.insert(newline(0), ((1, 2), 10, 0));
        styles.insert(newline(2), ((1, 3), 10, 0));
        let t = RootText { chars, styles, x: -468.0, y: 234.0, width: 936.0 };
        let (runs, _, _) = layout(&t);
        let shown: Vec<&str> = runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(shown, ["1.", "one", "2.", "two", "plain", "1.", "again"]);
        // the number sits in the indent, the text right of it
        assert!(runs[0].x < runs[1].x && runs[1].x > runs[4].x);
    }

    /// A page written on a Paper Pro Move (software 3.29) with every list kind at three depths.
    #[test]
    fn lists_of_a_paper_pro_move() {
        let p = page("move_lists.rm");
        assert_eq!(p.size, Some((820.0, 1458.0)));
        let line = |word: &str| p.text.iter().find(|r| r.text == word).unwrap_or_else(|| panic!("no {word} in {}", words(&p)));
        // bullets: each depth starts further right
        assert!(line("Fcd").x < line("Gbfg").x && line("Gbfg").x < line("Gvb").x);
        // the three bullet marks: a dot, a ring, a dash, each on the line of its text
        let mark_at = |word: &str, points: usize| p.lines.iter().any(|l| l.brush == 17 && l.points.len() == points && (l.points[0].y - (line(word).y - 12.0)).abs() < 8.0 && l.points[0].x < line(word).x);
        assert!(mark_at("Fcd", 1) && mark_at("Gbfg", 13) && mark_at("Gvb", 2));
        // numbered: 1. then a. then i., each in front of its text
        for (label, text) in [("1.", "Fg"), ("a.", "Fff"), ("i.", "V")] {
            let (l, t) = (line(label), line(text));
            assert!(l.y == t.y && l.x < t.x, "{label} {text}");
        }
        // check boxes: three boxes, and the text of the indented ones moves right
        assert_eq!(p.lines.iter().filter(|l| l.points.len() == 5 && l.brush == 17 && l.points[0] == l.points[4]).count(), 3);
        assert!(line("Gdg").x < line("Bgfd").x && line("Bgfd").x < line("Cgfb").x);
        // everything is on the paper
        assert!(p.text.iter().all(|r| r.x >= 0.0 && r.x < 820.0), "{:?}", p.text.iter().map(|r| r.x).collect::<Vec<_>>());
        assert_eq!(number_label(1, 27), "aa.");
        assert_eq!(number_label(2, 4), "iv.");
    }

    #[test]
    fn pages_that_state_their_paper_are_centred_on_it() {
        // a page with one stroke at x = 0 (the middle) and a scene info block giving the paper size
        let mut d = std::fs::read(format!("{}/tests/fixtures/rm6/dot.stroke.rm", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let before = parse(&d).unwrap();
        assert_eq!(before.size, None);
        let body: Vec<u8> = [&[0x1c, 4, 0, 0, 0, 0x1f, 0, 0, 0x2f][..0], &[0x1c, 6, 0, 0, 0, 0x1f, 0, 0, 0x2f, 0, 0x0b][..], &[0x5c, 8, 0, 0, 0][..], &954u32.to_le_bytes()[..], &1696u32.to_le_bytes()[..]].concat();
        d.extend((body.len() as u32).to_le_bytes());
        d.extend([0, 0, 1, BLOCK_SCENE_INFO]);
        d.extend(body);
        let after = parse(&d).unwrap();
        assert_eq!(after.size, Some((954.0, 1696.0)));
        let shift = before.lines[0].points[0].x - after.lines[0].points[0].x;
        assert_eq!(shift, 702.0 - 477.0);
    }

    #[test]
    fn sequences_follow_their_neighbours() {
        // c names b as its left neighbour, b names a: file order does not matter
        let items = [((1, 3), (1, 2), END), ((1, 1), END, END), ((1, 2), (1, 1), END)];
        let order: Vec<Id> = sequence(&items).into_iter().map(|i| items[i].0).collect();
        assert_eq!(order, vec![(1, 1), (1, 2), (1, 3)]);
        // a loop does not hang
        let looped = [((1, 1), (1, 2), END), ((1, 2), (1, 1), END)];
        assert_eq!(sequence(&looped).len(), 2);
    }

    #[test]
    fn layers_and_text_with_strokes() {
        let layers = page("layers.stroke.rm");
        assert!(layers.lines.len() > 3);
        let mixed = page("text_and_strokes.rm");
        assert!(!mixed.text.is_empty() && !mixed.lines.is_empty());
        // strokes anchored to text land on the page, not above it
        let ys: Vec<f32> = mixed.lines.iter().flat_map(|l| l.points.iter().map(|p| p.y)).collect();
        assert!(ys.iter().all(|y| (-50.0..4000.0).contains(y)), "{:?}", ys.iter().cloned().fold(f32::MAX, f32::min));
        let hl = page("Highlighter.rm");
        assert!(!hl.lines.is_empty() || !hl.rects.is_empty());
    }
}
