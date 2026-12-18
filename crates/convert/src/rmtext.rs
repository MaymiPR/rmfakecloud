//! The typed text of a reMarkable page (`.rm`, format v6): read as Markdown, and changed to match Markdown.
//!
//! Only the page's text layer changes. Ink, layers, templates and every other block are written back byte for
//! byte as read. The text is a CRDT sequence of items, each a run of characters with consecutive ids; deleted
//! characters stay as tombstones (an empty item with a deleted length). Paragraph styles are keyed by the id of the
//! newline that starts the paragraph (the first paragraph uses 0:0). Text changes the way the reMarkable makes
//! them: unchanged characters keep their ids, removed ones become tombstones (items split exactly where the
//! reMarkable's own files split them), and new characters come from an author of their own, so their ids never clash
//! with the reMarkable's.
//!
//! The block format follows rmscene (github.com/ricklupton/rmscene); the extra values that software 3.29 stores
//! with list and heading styles were measured on a Paper Pro Move (rMObsidian).

use super::difflib::{self, Tag};
use super::mdline::{self, char_code, code_char};
use rmapi::lines::{sequence, Id};
use anyhow::{anyhow, bail, Result};
use std::collections::{HashMap, HashSet};

pub const END: Id = (0, 0);
/// Ids from here up are the page's special anchors (top and bottom), not counters.
const ANCHOR_LIMIT: u64 = 0xFFFF_FFFF_0000;
const HEADER: &[u8] = b"reMarkable .lines file, version=6";
const HEADER_LEN: usize = 43;

const T_ID: u8 = 0xF;
const T_LEN4: u8 = 0xC;
const T_BYTE8: u8 = 0x8;
const T_BYTE4: u8 = 0x4;
const T_BYTE1: u8 = 0x1;

const B_MIGRATION: u8 = 0x00;
const B_SCENE_TREE: u8 = 0x01;
const B_ROOT_TEXT: u8 = 0x07;
const B_AUTHORS: u8 = 0x09;
const B_PAGE_INFO: u8 = 0x0A;
const B_SCENE_INFO: u8 = 0x0D;

// ------------------------------------------------------------------ bytes

struct R<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let b = self.d.get(self.p..self.p.checked_add(n).ok_or_else(|| anyhow!("too long"))?).ok_or_else(|| anyhow!("page truncated"))?;
        self.p += n;
        Ok(b)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn f64(&mut self) -> Result<f64> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into()?))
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
        bail!("varuint too long")
    }
    fn left(&self) -> usize {
        self.d.len() - self.p
    }
    fn raw_id(&mut self) -> Result<Id> {
        Ok((self.u8()?, self.varuint()?))
    }
    fn peek_tag(&self) -> Option<(u64, u8)> {
        let mut c = R { d: self.d, p: self.p };
        let t = c.varuint().ok()?;
        Some((t >> 4, (t & 0xF) as u8))
    }
    fn has(&self, index: u64, typ: u8) -> bool {
        self.peek_tag() == Some((index, typ))
    }
    fn tag(&mut self, index: u64, typ: u8) -> Result<()> {
        let t = self.varuint()?;
        if (t >> 4, (t & 0xF) as u8) != (index, typ) {
            bail!("expected tag {index}/{typ}, found {}/{}", t >> 4, t & 0xF);
        }
        Ok(())
    }
    fn id(&mut self, index: u64) -> Result<Id> {
        self.tag(index, T_ID)?;
        self.raw_id()
    }
    fn int(&mut self, index: u64) -> Result<u32> {
        self.tag(index, T_BYTE4)?;
        self.u32()
    }
    fn sub(&mut self, index: u64) -> Result<R<'a>> {
        self.tag(index, T_LEN4)?;
        let n = self.u32()? as usize;
        Ok(R { d: self.take(n)?, p: 0 })
    }
    fn opt_sub(&mut self, index: u64) -> Result<Option<R<'a>>> {
        if self.has(index, T_LEN4) {
            Ok(Some(self.sub(index)?))
        } else {
            Ok(None)
        }
    }
}

#[derive(Default)]
struct W {
    d: Vec<u8>,
}

impl W {
    fn varuint(&mut self, mut v: u64) {
        loop {
            let b = (v & 0x7F) as u8;
            v >>= 7;
            if v == 0 {
                self.d.push(b);
                return;
            }
            self.d.push(b | 0x80);
        }
    }
    fn tag(&mut self, index: u64, typ: u8) {
        self.varuint(index << 4 | typ as u64);
    }
    fn raw_id(&mut self, id: Id) {
        self.d.push(id.0);
        self.varuint(id.1);
    }
    fn id(&mut self, index: u64, id: Id) {
        self.tag(index, T_ID);
        self.raw_id(id);
    }
    fn int(&mut self, index: u64, v: u32) {
        self.tag(index, T_BYTE4);
        self.d.extend(v.to_le_bytes());
    }
    fn sub(&mut self, index: u64, f: impl FnOnce(&mut W)) {
        let mut inner = W::default();
        f(&mut inner);
        self.tag(index, T_LEN4);
        self.d.extend((inner.d.len() as u32).to_le_bytes());
        self.d.extend(inner.d);
    }
}

// ------------------------------------------------------------------ the file

#[derive(Clone, Debug)]
pub struct Block {
    /// unknown byte, minimum version, current version, block type
    pub head: [u8; 4],
    pub body: Vec<u8>,
}

impl Block {
    pub fn typ(&self) -> u8 {
        self.head[3]
    }
}

#[derive(Clone, Debug)]
pub struct RmFile {
    header: Vec<u8>,
    pub blocks: Vec<Block>,
}

impl RmFile {
    pub fn parse(data: &[u8]) -> Result<RmFile> {
        if data.len() < HEADER_LEN || !data.starts_with(HEADER) {
            bail!("not a reMarkable page of format v6");
        }
        let mut r = R { d: data, p: HEADER_LEN };
        let mut blocks = Vec::new();
        while r.left() >= 8 {
            let len = r.u32()? as usize;
            let head: [u8; 4] = r.take(4)?.try_into()?;
            blocks.push(Block { head, body: r.take(len)?.to_vec() });
        }
        if r.left() != 0 {
            bail!("page ends inside a block");
        }
        Ok(RmFile { header: data[..HEADER_LEN].to_vec(), blocks })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.header.clone();
        for b in &self.blocks {
            out.extend((b.body.len() as u32).to_le_bytes());
            out.extend(b.head);
            out.extend(&b.body);
        }
        out
    }

    pub fn text(&self) -> Result<Option<Text>> {
        match self.blocks.iter().find(|b| b.typ() == B_ROOT_TEXT) {
            Some(b) => Ok(Some(Text::parse(&b.body)?)),
            None => Ok(None),
        }
    }

    pub fn set_text(&mut self, t: &Text) {
        let body = t.to_bytes();
        if let Some(b) = self.blocks.iter_mut().find(|b| b.typ() == B_ROOT_TEXT) {
            b.body = body;
            return;
        }
        // a page with only ink (or nothing) has no text area yet: added where the reMarkable puts it, after the
        // scene's own blocks
        let at = self.blocks.iter().rposition(|b| matches!(b.typ(), B_SCENE_TREE | B_SCENE_INFO | B_PAGE_INFO | B_MIGRATION)).map(|i| i + 1).unwrap_or(0);
        self.blocks.insert(at, Block { head: [0, 1, 1, B_ROOT_TEXT], body });
    }

    /// (author number, uuid as stored: little-endian fields)
    pub fn authors(&self) -> Result<Vec<(u16, [u8; 16])>> {
        let Some(b) = self.blocks.iter().find(|b| b.typ() == B_AUTHORS) else { return Ok(Vec::new()) };
        let mut r = R { d: &b.body, p: 0 };
        let n = r.varuint()?;
        let mut out = Vec::new();
        for _ in 0..n {
            let mut s = r.sub(0)?;
            if s.varuint()? != 16 {
                bail!("an author id is not a uuid");
            }
            let id: [u8; 16] = s.take(16)?.try_into()?;
            out.push((s.u16()?, id));
        }
        Ok(out)
    }

    fn set_authors(&mut self, authors: &[(u16, [u8; 16])]) {
        let mut w = W::default();
        w.varuint(authors.len() as u64);
        for (n, id) in authors {
            w.sub(0, |w| {
                w.varuint(16);
                w.d.extend(id);
                w.d.extend(n.to_le_bytes());
            });
        }
        match self.blocks.iter_mut().find(|b| b.typ() == B_AUTHORS) {
            Some(b) => b.body = w.d,
            None => self.blocks.insert(0, Block { head: [0, 1, 1, B_AUTHORS], body: w.d }),
        }
    }

    /// The author number of `uuid` on this page, added when the page does not have it.
    pub fn author_number(&mut self, uuid: &uuid::Uuid) -> Result<u8> {
        let mut authors = self.authors()?;
        // the page keeps the uuid's 16 bytes in the order .content writes them (as rmapi's ink does)
        let bytes = *uuid.as_bytes();
        // an id holds its author's number in one byte, while the table may name any number up to 65535: a number
        // above 255 is never cut down to another author's, neither the one the page has for `uuid` nor a new one
        if let Some((n, _)) = authors.iter().find(|(_, u)| *u == bytes) {
            return u8::try_from(*n).map_err(|_| anyhow!("the page has too many authors"));
        }
        let Some(n) = authors.iter().map(|a| a.0).max().unwrap_or(0).checked_add(1).and_then(|n| u8::try_from(n).ok()) else {
            bail!("the page has too many authors");
        };
        authors.push((u16::from(n), bytes));
        self.set_authors(&authors);
        Ok(n)
    }

    fn find_author(&self, uuid: &str) -> Option<u8> {
        let bytes = *uuid::Uuid::parse_str(uuid).ok()?.as_bytes();
        self.authors().ok()?.into_iter().find(|(_, u)| *u == bytes).and_then(|(n, _)| u8::try_from(n).ok())
    }

    /// The reMarkable keeps a count of the page's characters and lines: kept right after an edit.
    fn set_counts(&mut self, chars: u32, lines: u32) {
        let Some(b) = self.blocks.iter_mut().find(|b| b.typ() == B_PAGE_INFO) else { return };
        let mut r = R { d: &b.body, p: 0 };
        let mut patches = Vec::new();
        while let Some((index, typ)) = r.peek_tag() {
            if typ != T_BYTE4 || r.varuint().is_err() {
                break;
            }
            match index {
                3 => patches.push((r.p, chars)),
                4 => patches.push((r.p, lines)),
                _ => {}
            }
            if r.take(4).is_err() {
                break;
            }
        }
        for (at, v) in patches {
            b.body[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
    }

    /// The largest id counter used anywhere on the page, so new ids and timestamps come after it.
    pub fn max_clock(&self) -> u64 {
        let mut best = 0;
        for b in &self.blocks {
            match b.typ() {
                B_AUTHORS | B_PAGE_INFO => {}
                B_ROOT_TEXT => {
                    if let Ok(t) = Text::parse(&b.body) {
                        best = best.max(t.max_clock());
                    }
                }
                _ => scan_ids(&b.body, 0, &mut best),
            }
        }
        best
    }

    /// The page's highest counter, the last character of every text run included.
    pub fn clock(&self) -> u64 {
        self.max_clock()
    }
}

/// Ids in tagged values, one level of sub-blocks deep (deeper ones hold point data and the like, not ids).
fn scan_ids(d: &[u8], depth: u8, best: &mut u64) {
    let mut r = R { d, p: 0 };
    while let Some((_, typ)) = r.peek_tag() {
        if r.varuint().is_err() {
            return;
        }
        let ok = match typ {
            T_ID => match r.raw_id() {
                Ok(id) => {
                    if id.1 < ANCHOR_LIMIT {
                        *best = (*best).max(id.1);
                    }
                    true
                }
                Err(_) => false,
            },
            T_BYTE1 => r.take(1).is_ok(),
            T_BYTE4 => r.take(4).is_ok(),
            T_BYTE8 => r.take(8).is_ok(),
            T_LEN4 => match r.u32().ok().and_then(|n| r.take(n as usize).ok()) {
                Some(inner) => {
                    if depth == 0 {
                        scan_ids(inner, 1, best);
                    }
                    true
                }
                None => false,
            },
            _ => false,
        };
        if !ok {
            return;
        }
    }
}

// ------------------------------------------------------------------ the text

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Text(String),
    Code(u32),
    /// a tombstone (deleted characters) or an empty item
    Empty,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: Id,
    pub left: Id,
    pub right: Id,
    pub deleted: u32,
    pub val: Val,
}

impl Item {
    fn len(&self) -> u64 {
        match &self.val {
            _ if self.deleted > 0 => self.deleted as u64,
            Val::Text(s) => s.chars().count().max(1) as u64,
            _ => 1,
        }
    }
    /// The id of the item's last character.
    fn last_id(&self) -> Id {
        (self.id.0, self.id.1 + self.len() - 1)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StyleEntry {
    pub char_id: Id,
    pub stamp: Id,
    /// the style sub-block: 0x11, the style code, then the extra values of software 3.29
    pub raw: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Text {
    block_id: Id,
    pub items: Vec<Item>,
    pub styles: Vec<StyleEntry>,
    pub x: f64,
    pub y: f64,
    pub width: f32,
    tail: Vec<u8>,
}

/// The most deleted characters of one page that [`Text::chars`] lays out one by one: far more than a page holds.
pub const DELETED_BUDGET: u64 = 1 << 18;

/// One character in reading order: `c` for a letter, `code` for a formatting code, neither for a deleted one.
#[derive(Clone, Copy, Debug)]
pub struct Ch {
    pub id: Id,
    pub c: Option<char>,
    pub code: Option<u32>,
}

/// A paragraph: the id that starts it (END or its newline) and its runs of (text, bold, italic, ids).
pub struct Para {
    pub start: Id,
    pub spans: Vec<(String, bool, bool)>,
}

impl Para {
    pub fn plain(&self) -> String {
        self.spans.iter().map(|s| s.0.as_str()).collect()
    }
}

/// The extra values stored with a style (tag byte: field << 4 | type; type 1 one byte, type 4 four).
pub fn parse_fields(raw: &[u8]) -> HashMap<u8, u32> {
    let mut out = HashMap::new();
    let mut i = 0;
    while i < raw.len() {
        let (field, kind) = (raw[i] >> 4, raw[i] & 0x0F);
        let n = match kind {
            1 => 1,
            4 => 4,
            _ => break,
        };
        let Some(b) = raw.get(i + 1..i + 1 + n) else { break };
        let v = if n == 1 { b[0] as u32 } else { u32::from_le_bytes(b.try_into().unwrap()) };
        out.insert(field, v);
        i += 1 + n;
    }
    out
}

fn extra_bytes(fields: &[(u8, u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    for &(field, value) in fields {
        if value > 255 || field == 3 {
            out.push(field << 4 | 4);
            out.extend(value.to_le_bytes());
        } else {
            out.push(field << 4 | 1);
            out.push(value as u8);
        }
    }
    out
}

impl Text {
    pub fn empty(x: f64, y: f64, width: f32) -> Text {
        Text { block_id: END, items: Vec::new(), styles: Vec::new(), x, y, width, tail: Vec::new() }
    }

    pub fn parse(body: &[u8]) -> Result<Text> {
        let mut r = R { d: body, p: 0 };
        let block_id = r.id(1)?;
        let mut outer = r.sub(2)?;
        let mut t = Text::empty(-468.0, 234.0, 936.0);
        t.block_id = block_id;
        {
            let mut a = outer.sub(1)?;
            let mut items = a.sub(1)?;
            let n = items.varuint()?;
            for _ in 0..n {
                let mut it = items.sub(0)?;
                let (id, left, right) = (it.id(2)?, it.id(3)?, it.id(4)?);
                let deleted = it.int(5)?;
                let mut val = Val::Empty;
                if let Some(mut v) = it.opt_sub(6)? {
                    let len = v.varuint()? as usize;
                    let _ascii = v.u8()?;
                    let s = String::from_utf8(v.take(len)?.to_vec())?;
                    if v.has(2, T_BYTE4) {
                        val = Val::Code(v.int(2)?);
                    } else if !s.is_empty() {
                        val = Val::Text(s);
                    }
                }
                t.items.push(Item { id, left, right, deleted, val });
            }
        }
        if let Some(mut fm) = outer.opt_sub(2)? {
            let mut f = fm.sub(1)?;
            let n = f.varuint()?;
            for _ in 0..n {
                let char_id = f.raw_id()?;
                let stamp = f.id(1)?;
                let s = f.sub(2)?;
                t.styles.push(StyleEntry { char_id, stamp, raw: s.d.to_vec() });
            }
        }
        let mut pos = r.sub(3)?;
        t.x = pos.f64()?;
        t.y = pos.f64()?;
        r.tag(4, T_BYTE4)?;
        t.width = r.f32()?;
        t.tail = r.d[r.p..].to_vec();
        Ok(t)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = W::default();
        w.id(1, self.block_id);
        w.sub(2, |w| {
            w.sub(1, |w| {
                w.sub(1, |w| {
                    w.varuint(self.items.len() as u64);
                    for it in &self.items {
                        w.sub(0, |w| {
                            w.id(2, it.id);
                            w.id(3, it.left);
                            w.id(4, it.right);
                            w.int(5, it.deleted);
                            let (s, code) = match &it.val {
                                Val::Text(s) if !s.is_empty() => (s.as_str(), None),
                                Val::Code(c) => ("", Some(*c)),
                                _ => return,
                            };
                            w.sub(6, |w| {
                                w.varuint(s.len() as u64);
                                w.d.push(1);
                                w.d.extend(s.as_bytes());
                                if let Some(c) = code {
                                    w.int(2, c);
                                }
                            });
                        });
                    }
                });
            });
            w.sub(2, |w| {
                w.sub(1, |w| {
                    w.varuint(self.styles.len() as u64);
                    for s in &self.styles {
                        w.raw_id(s.char_id);
                        w.id(1, s.stamp);
                        w.sub(2, |w| w.d.extend(&s.raw));
                    }
                });
            });
        });
        w.sub(3, |w| {
            w.d.extend(self.x.to_le_bytes());
            w.d.extend(self.y.to_le_bytes());
        });
        w.tag(4, T_BYTE4);
        w.d.extend(self.width.to_le_bytes());
        w.d.extend(&self.tail);
        w.d
    }

    fn max_clock(&self) -> u64 {
        let mut best = self.block_id.1;
        for it in &self.items {
            for id in [it.last_id(), it.left, it.right] {
                if id.1 < ANCHOR_LIMIT {
                    best = best.max(id.1);
                }
            }
        }
        for s in &self.styles {
            for id in [s.char_id, s.stamp] {
                if id.1 < ANCHOR_LIMIT {
                    best = best.max(id.1);
                }
            }
        }
        best
    }

    /// Every character in reading order, deleted ones included. Deleted characters take one entry each up to
    /// [`DELETED_BUDGET`] for the page; past it a deleted run is one entry, so a damaged page can not take the memory.
    pub fn chars(&self) -> Vec<Ch> {
        let mut flat: Vec<(Id, Id, Id, Ch)> = Vec::new();
        let mut budget = DELETED_BUDGET;
        for it in &self.items {
            let glyphs: Vec<(Option<char>, Option<u32>)> = match &it.val {
                _ if it.deleted > 0 => {
                    let n = u64::from(it.deleted).min(budget).max(1);
                    budget = budget.saturating_sub(n);
                    vec![(None, None); n as usize]
                }
                Val::Text(s) => s.chars().map(|c| (Some(c), None)).collect(),
                Val::Code(c) => vec![(None, Some(*c))],
                Val::Empty => vec![(None, None)],
            };
            let last = glyphs.len() - 1;
            for (k, (c, code)) in glyphs.into_iter().enumerate() {
                let id = (it.id.0, it.id.1 + k as u64);
                let left = if k == 0 { it.left } else { (it.id.0, it.id.1 + k as u64 - 1) };
                let right = if k == last { it.right } else { (it.id.0, it.id.1 + k as u64 + 1) };
                flat.push((id, left, right, Ch { id, c, code }));
            }
        }
        let order = sequence(&flat.iter().map(|f| (f.0, f.1, f.2)).collect::<Vec<_>>());
        order.into_iter().map(|i| flat[i].3).collect()
    }

    /// The text in order, formatting codes as private-use characters, deleted characters left out.
    pub fn visible(&self) -> Vec<(char, Id)> {
        self.chars()
            .into_iter()
            .filter_map(|ch| match (ch.c, ch.code) {
                (Some(c), _) => Some((c, ch.id)),
                (None, Some(code)) => Some((code_char(code), ch.id)),
                _ => None,
            })
            .collect()
    }

    /// Paragraphs as rmscene reads them: a newline at the start of what is left begins the next paragraph;
    /// bold and italic carry on from one paragraph to the next.
    pub fn paragraphs(&self) -> Vec<Para> {
        let chars = self.chars();
        let (mut bold, mut italic) = (false, false);
        let mut out = Vec::new();
        let mut k = 0;
        while k < chars.len() {
            let start = if chars[k].c == Some('\n') {
                k += 1;
                chars[k - 1].id
            } else {
                END
            };
            let mut spans: Vec<(String, bool, bool)> = Vec::new();
            while k < chars.len() {
                let ch = chars[k];
                match (ch.c, ch.code) {
                    (_, Some(code)) => match code {
                        1 => bold = true,
                        2 => bold = false,
                        3 => italic = true,
                        4 => italic = false,
                        _ => {}
                    },
                    (Some('\n'), _) => break,
                    (Some(c), _) => match spans.last_mut() {
                        Some(last) if last.1 == bold && last.2 == italic => last.0.push(c),
                        _ => spans.push((c.to_string(), bold, italic)),
                    },
                    _ => {}
                }
                k += 1;
            }
            out.push(Para { start, spans });
        }
        out
    }

    /// The style of the paragraph that starts at `start`: (code, extra values).
    pub fn style(&self, start: Id) -> Option<(u8, HashMap<u8, u32>, Vec<u8>)> {
        let s = self.styles.iter().filter(|s| s.char_id == start).max_by_key(|s| s.stamp)?;
        let code = *s.raw.get(1)?;
        let extra = s.raw.get(2..).unwrap_or(&[]).to_vec();
        Some((code, parse_fields(&extra), extra))
    }

    /// The text as Markdown, the way rMObsidian writes page notes.
    pub fn markdown(&self) -> String {
        let mut lines = Vec::new();
        let mut counters: std::collections::BTreeMap<u32, u32> = std::collections::BTreeMap::new();
        for para in self.paragraphs() {
            let (code, extra, _) = self.style(para.start).unwrap_or((if para.start == END { 0 } else { 1 }, HashMap::new(), Vec::new()));
            let body: String = para.spans.iter().map(|(t, b, i)| mdline::span_md(t, *b, *i)).collect();
            let mut prefix = match code {
                2 => "# ".to_string(),
                3 => "## ".to_string(),
                4 | 5 => "- ".to_string(),
                6 | 8 => "- [ ] ".to_string(),
                7 | 9 => "- [x] ".to_string(),
                10 | 11 => "1. ".to_string(),
                0 | 1 => String::new(),
                other => {
                    tracing::info!("obsidian: unknown paragraph style {other}, kept as body text");
                    String::new()
                }
            };
            let mut indent = 0u32;
            if extra.get(&2) == Some(&3) {
                indent = extra.get(&3).copied().unwrap_or(0) & 0x0F;
            } else if matches!(code, 5 | 8 | 9 | 11) {
                indent = 1;
            }
            if code == 3 && !(extra.get(&2) == Some(&2) && extra.get(&3) == Some(&3)) {
                prefix = "### ".into();
            }
            if matches!(code, 6 | 8) && extra.get(&2) == Some(&3) && (extra.get(&3).copied().unwrap_or(0) >> 8) & 1 == 1 {
                prefix = "- [x] ".into();
            }
            // the reMarkable stores "a numbered item", not its number: counted here as it shows them
            if body.trim().is_empty() {
                counters.clear();
            } else if matches!(code, 10 | 11) {
                *counters.entry(indent).or_insert(0) += 1;
                counters.retain(|k, _| *k <= indent);
                prefix = format!("{}. ", counters[&indent]);
            } else {
                counters.retain(|k, _| *k < indent);
            }
            if body.trim().is_empty() {
                lines.push(String::new());
            } else {
                lines.push(format!("{}{prefix}{body}", "\t".repeat(indent as usize)));
            }
        }
        lines.join("\n").trim_matches('\n').to_string()
    }

    /// The page's check boxes now: (text, level) -> (ticked on its own, shown ticked).
    fn checklist(&self) -> HashMap<(String, usize), (bool, bool)> {
        let mut out = HashMap::new();
        for para in self.paragraphs() {
            let Some((code, extra, _)) = self.style(para.start) else { continue };
            if !(6..=9).contains(&code) {
                continue;
            }
            let field3 = if extra.get(&2) == Some(&3) { extra.get(&3).copied().unwrap_or(0) } else { 0 };
            let (level, state) = ((field3 & 0x0F) as usize, (field3 >> 8) & 0xFF);
            let own = matches!(code, 7 | 9);
            out.insert((mdline::strip_inline(&para.plain()), level), (own, own || state & 1 == 1));
        }
        out
    }
}

// ------------------------------------------------------------------ Markdown to paragraphs

const LIST_BULLET: u32 = 0;
const LIST_CHECK: u32 = 1;
const LIST_NUMBER: u32 = 2;

fn list_extra(kind: u32, indent: usize) -> Vec<u8> {
    if indent == 0 {
        Vec::new()
    } else {
        extra_bytes(&[(2, 3), (3, kind * 16 + indent as u32)])
    }
}

/// Check box details (software 3.29, measured): field 3 = state * 256 + 16 + indent, where state 0 is unticked,
/// 1 ticked, 2 "partly done" (some items below are ticked), 3 shown ticked through a box above or below it. A top
/// level box only carries details when it is not plainly ticked or unticked.
fn check_extra(level: usize, state: u32) -> Vec<u8> {
    if level == 0 && state <= 1 {
        Vec::new()
    } else {
        extra_bytes(&[(2, 3), (3, state * 256 + LIST_CHECK * 16 + level as u32)])
    }
}

struct MdLine {
    level: usize,
    text: String,
    raw: String,
    indent: String,
    heading: Option<usize>,
    bullet: bool,
    number: bool,
    check: Option<bool>,
    explicit: bool,
    touched: bool,
    inherited: bool,
    all_below: bool,
    state: u32,
}

/// The reMarkable's check list rules applied to the ticks set in Obsidian (measured on software 3.29): ticking a
/// box ticks everything below it (through it), unticking it unticks everything below. `base` is the page's check
/// list now, so boxes that were not touched keep exactly how the reMarkable stored them.
fn checklist_states(lines: &mut [MdLine], base: &HashMap<(String, usize), (bool, bool)>) {
    let checks: Vec<usize> = (0..lines.len()).filter(|i| lines[*i].check.is_some()).collect();
    let below = |lines: &[MdLine], n: usize| -> Vec<usize> {
        let mut out = Vec::new();
        for &o in &checks[n + 1..] {
            if lines[o].level <= lines[checks[n]].level {
                break;
            }
            out.push(o);
        }
        out
    };
    let above = |lines: &[MdLine], n: usize| -> Vec<usize> {
        let mut out = Vec::new();
        let mut level = lines[checks[n]].level;
        for &o in checks[..n].iter().rev() {
            if lines[o].level < level {
                out.push(o);
                level = lines[o].level;
            }
        }
        out
    };
    for &i in &checks {
        let ticked = lines[i].check.unwrap();
        let (own, shown) = base.get(&(lines[i].text.clone(), lines[i].level)).copied().unwrap_or((false, false));
        if ticked == shown {
            lines[i].explicit = own;
            lines[i].touched = false;
        } else {
            lines[i].explicit = ticked;
            lines[i].touched = true;
        }
    }
    for n in 0..checks.len() {
        if lines[checks[n]].touched {
            for o in below(lines, n) {
                lines[o].explicit = false;
            }
        }
    }
    for n in 0..checks.len() {
        let inherited = above(lines, n).iter().any(|a| lines[*a].explicit);
        lines[checks[n]].inherited = inherited;
    }
    for n in (0..checks.len()).rev() {
        let kids = below(lines, n);
        let shown_kids: Vec<bool> = kids.iter().map(|k| lines[*k].explicit || lines[*k].inherited || lines[*k].all_below).collect();
        let i = checks[n];
        lines[i].all_below = lines[i].level == 0 && !kids.is_empty() && shown_kids.iter().all(|x| *x);
        lines[i].state = if lines[i].explicit || lines[i].inherited || lines[i].all_below {
            if lines[i].explicit {
                1
            } else {
                3
            }
        } else if lines[i].level == 0 && shown_kids.iter().any(|x| *x) {
            2
        } else {
            0
        };
    }
}

/// Page-note text as one (text, style code, extra values) per paragraph.
fn markdown_to_paragraphs(md: &str, base: &HashMap<(String, usize), (bool, bool)>) -> Vec<(String, u8, Vec<u8>)> {
    let mut lines: Vec<MdLine> = md
        .split('\n')
        .map(|l| {
            let m = mdline::parse_line(l);
            MdLine {
                level: mdline::indent_level(m.indent),
                text: mdline::strip_inline(m.text),
                raw: m.text.to_string(),
                indent: m.indent.to_string(),
                heading: m.heading,
                bullet: m.bullet,
                number: m.number,
                check: m.check,
                explicit: false,
                touched: false,
                inherited: false,
                all_below: false,
                state: 0,
            }
        })
        .collect();
    checklist_states(&mut lines, base);
    lines
        .into_iter()
        .map(|l| {
            let level = l.level;
            if let Some(n) = l.heading {
                let extra = if n == 2 { extra_bytes(&[(2, 2), (3, 3)]) } else { Vec::new() };
                (l.raw, if n == 1 { 2 } else { 3 }, extra)
            } else if l.check.is_some() {
                let code = match (l.explicit, level > 0) {
                    (true, true) => 9,
                    (true, false) => 7,
                    (false, true) => 8,
                    (false, false) => 6,
                };
                (l.raw, code, check_extra(level, l.state))
            } else if l.bullet {
                (l.raw, if level > 0 { 5 } else { 4 }, list_extra(LIST_BULLET, level))
            } else if l.number {
                (l.raw, if level > 0 { 11 } else { 10 }, list_extra(LIST_NUMBER, level))
            } else if level == 0 {
                (format!("{}{}", l.indent, l.raw), 1, Vec::new())
            } else {
                (l.raw, 1, Vec::new())
            }
        })
        .collect()
}

/// The page's new text with formatting codes. A line whose Markdown matches one of the reMarkable's paragraphs keeps
/// that paragraph's codes exactly as stored; other lines get codes from their Markdown.
fn new_text(old: &str, paras: &[(String, u8, Vec<u8>)]) -> String {
    let mut keep: HashMap<String, String> = HashMap::new();
    let mut state = (false, false);
    for para in old.split('\n') {
        let (chars, end) = mdline::tokens_state(para, state.0, state.1);
        if state == (false, false) && end == (false, false) {
            keep.entry(mdline::chars_to_md(&chars)).or_insert_with(|| para.to_string());
        }
        state = end;
    }
    paras.iter().map(|(md, _, _)| keep.get(md).cloned().unwrap_or_else(|| mdline::md_to_tokens(md))).collect::<Vec<_>>().join("\n")
}

/// Lines and the newlines between them as separate tokens, so a line keeps matching when one is added after it.
fn tokens(text: &[char]) -> Vec<Vec<char>> {
    let mut out = vec![Vec::new()];
    for &c in text {
        if c == '\n' {
            out.push(vec!['\n']);
            out.push(Vec::new());
        } else {
            out.last_mut().unwrap().push(c);
        }
    }
    out
}

/// Character edits from `old` to `new`, worked out line by line: unchanged lines are kept, an edited line keeps the
/// characters that stayed, and added or removed lines are whole insertions or deletions.
pub fn flat_opcodes(old: &[char], new: &[char]) -> Vec<difflib::Opcode> {
    let (a, b) = (tokens(old), tokens(new));
    let pos = |t: &[Vec<char>]| {
        let mut p = vec![0];
        for x in t {
            p.push(p.last().unwrap() + x.len());
        }
        p
    };
    let (pa, pb) = (pos(&a), pos(&b));
    let mut ops = Vec::new();
    let edit = |ops: &mut Vec<difflib::Opcode>, i: usize, j: usize| {
        for (t, x1, x2, y1, y2) in difflib::opcodes(&a[i], &b[j]) {
            ops.push((t, pa[i] + x1, pa[i] + x2, pb[j] + y1, pb[j] + y2));
        }
    };
    for (tag, i1, i2, j1, j2) in difflib::opcodes(&a, &b) {
        if tag != Tag::Replace {
            ops.push((tag, pa[i1], pa[i2], pb[j1], pb[j2]));
            continue;
        }
        // pair the changed lines in order: a line is an edit of another when at least half of it is the same
        let (n, m) = (i2 - i1, j2 - j1);
        let sim: Vec<Vec<bool>> = (0..n).map(|x| (0..m).map(|y| difflib::ratio(&a[i1 + x], &b[j1 + y]) >= 0.5).collect()).collect();
        let mut best = vec![vec![0usize; m + 1]; n + 1];
        for x in (0..n).rev() {
            for y in (0..m).rev() {
                best[x][y] = best[x + 1][y].max(best[x][y + 1]).max(if sim[x][y] { best[x + 1][y + 1] + 1 } else { 0 });
            }
        }
        let (mut x, mut y) = (0, 0);
        while x < n || y < m {
            if x < n && y < m && sim[x][y] && best[x][y] == best[x + 1][y + 1] + 1 {
                edit(&mut ops, i1 + x, j1 + y);
                x += 1;
                y += 1;
            } else if x < n && (y == m || best[x][y] == best[x + 1][y]) {
                ops.push((Tag::Delete, pa[i1 + x], pa[i1 + x + 1], pb[j1 + y], pb[j1 + y]));
                x += 1;
            } else {
                ops.push((Tag::Insert, pa[i1 + x], pa[i1 + x], pb[j1 + y], pb[j1 + y + 1]));
                y += 1;
            }
        }
    }
    ops
}

// ------------------------------------------------------------------ changing a page

/// The page area typed text starts in on a Paper Pro Move (x, y, width).
const TEXT_AREA: (f64, f64, f32) = (-370.0, 234.0, 740.0);

/// Changes the page's typed text to match `md`. Returns a short summary, or None when nothing had to change.
pub fn apply_text(file: &mut RmFile, md: &str, author: &uuid::Uuid) -> Result<Option<String>> {
    let (mut text, created) = match file.text()? {
        Some(t) => (t, false),
        None if md.trim().is_empty() => return Ok(None),
        None => (Text::empty(TEXT_AREA.0, TEXT_AREA.1, TEXT_AREA.2), true),
    };
    let old = text.visible();
    let old_str: String = old.iter().map(|c| c.0).collect();
    let paras = markdown_to_paragraphs(md, &text.checklist());
    let new_str = new_text(&old_str, &paras);
    let me = file.author_number(author)?;
    // ids of a run are its first id plus the position in the run, so the highest id in use is its last character
    let last_char = text.items.iter().map(|i| i.last_id().1).filter(|c| *c < ANCHOR_LIMIT).max().unwrap_or(0);
    let mut clock = file.max_clock().max(last_char) + 1;
    let mut tick = |n: u64| {
        let start = clock;
        clock += n;
        start
    };

    let old_chars: Vec<char> = old_str.chars().collect();
    let new_chars: Vec<char> = new_str.chars().collect();
    let ops = flat_opcodes(&old_chars, &new_chars);
    let mut deleted: HashSet<Id> = HashSet::new();
    for &(tag, i1, i2, _, _) in &ops {
        if matches!(tag, Tag::Delete | Tag::Replace) {
            deleted.extend(old[i1..i2].iter().map(|c| c.1));
        }
    }
    let kept_before = |mut i: usize| {
        while i > 0 {
            i -= 1;
            if !deleted.contains(&old[i].1) {
                return old[i].1;
            }
        }
        END
    };
    let kept_from = |mut i: usize| {
        while i < old.len() {
            if !deleted.contains(&old[i].1) {
                return old[i].1;
            }
            i += 1;
        }
        END
    };

    // new text attaches to the nearest characters that stay; pieces of new text in the same gap are one run
    struct Piece {
        left: Id,
        right: Id,
        chunk: Vec<char>,
        first: usize,
        count: usize,
    }
    enum NewId {
        Old(Id),
        New(usize),
    }
    let mut pieces: Vec<Piece> = Vec::new();
    let mut new_ids: Vec<NewId> = Vec::new();
    for &(tag, i1, i2, j1, j2) in &ops {
        if tag == Tag::Equal {
            new_ids.extend(old[i1..i2].iter().map(|c| NewId::Old(c.1)));
            continue;
        }
        if matches!(tag, Tag::Insert | Tag::Replace) {
            let (left, right) = (kept_before(i1), kept_from(i2));
            let joins = pieces.last().is_some_and(|p| p.left == left && p.right == right && p.first == new_ids.len() - p.count);
            if joins {
                pieces.last_mut().unwrap().chunk.extend(&new_chars[j1..j2]);
            } else {
                pieces.push(Piece { left, right, chunk: new_chars[j1..j2].to_vec(), first: new_ids.len(), count: 0 });
            }
            let p = pieces.last_mut().unwrap();
            p.count = new_ids.len() + (j2 - j1) - p.first;
            let n = pieces.len() - 1;
            new_ids.extend((0..j2 - j1).map(|_| NewId::New(n)));
        }
    }
    let mut inserts: Vec<Item> = Vec::new();
    let mut run_start = Vec::new();
    let mut groups: Vec<Vec<Item>> = Vec::new();
    for p in &pieces {
        let start = tick(p.chunk.len() as u64);
        run_start.push(start);
        // letters in a row are one item; each formatting code is an item of its own
        let mut group = Vec::new();
        let mut k = 0u64;
        let mut prev = p.left;
        let mut i = 0;
        while i < p.chunk.len() {
            let (val, n) = match char_code(p.chunk[i]) {
                Some(code) => (Val::Code(code), 1),
                None => {
                    let mut j = i;
                    while j < p.chunk.len() && char_code(p.chunk[j]).is_none() {
                        j += 1;
                    }
                    (Val::Text(p.chunk[i..j].iter().collect()), j - i)
                }
            };
            group.push(Item { id: (me, start + k), left: prev, right: p.right, deleted: 0, val });
            k += n as u64;
            prev = (me, start + k - 1);
            i += n;
        }
        inserts.extend(group.iter().cloned());
        if !group.is_empty() {
            groups.push(group);
        }
    }
    let mut offsets: HashMap<usize, u64> = HashMap::new();
    let resolved: Vec<Id> = new_ids
        .iter()
        .map(|n| match n {
            NewId::Old(id) => *id,
            NewId::New(p) => {
                let k = offsets.entry(*p).or_insert(0);
                *k += 1;
                (me, run_start[*p] + *k - 1)
            }
        })
        .collect();

    let changed_text = !deleted.is_empty() || !inserts.is_empty();
    // the reMarkable links text only to the edges of items: every left id the last character of an item, every
    // right id the first. Items are split wherever new text attaches.
    let mut must_start: HashSet<Id> = HashSet::new();
    for g in &groups {
        let first = &g[0];
        if first.left != END {
            must_start.insert((first.left.0, first.left.1 + 1));
        }
        if first.right != END {
            must_start.insert(first.right);
        }
    }
    if changed_text {
        let mut items: Vec<Item> = Vec::new();
        for item in &text.items {
            if let Val::Code(_) = item.val {
                if item.deleted == 0 && deleted.contains(&item.id) {
                    items.push(Item { deleted: 1, val: Val::Empty, ..item.clone() });
                    continue;
                }
            }
            let Val::Text(s) = &item.val else {
                items.push(item.clone());
                continue;
            };
            if item.deleted > 0 {
                items.push(item.clone());
                continue;
            }
            let mut parts: Vec<(bool, Id, String)> = Vec::new();
            for (k, c) in s.chars().enumerate() {
                let cid = (item.id.0, item.id.1 + k as u64);
                let gone = deleted.contains(&cid);
                match parts.last_mut() {
                    Some(last) if last.0 == gone && !must_start.contains(&cid) => last.2.push(c),
                    _ => parts.push((gone, cid, c.to_string())),
                }
            }
            if parts.len() == 1 && !parts[0].0 {
                items.push(item.clone());
                continue;
            }
            let mut left = item.left;
            for (gone, cid, chars) in parts {
                let n = chars.chars().count() as u64;
                if gone {
                    items.push(Item { id: cid, left, right: item.right, deleted: n as u32, val: Val::Empty });
                } else {
                    items.push(Item { id: cid, left, right: item.right, deleted: 0, val: Val::Text(chars) });
                }
                left = (cid.0, cid.1 + n - 1);
            }
        }
        // runs are stored in reading order: each new run goes right after the run ending with the character it follows
        let mut ordered = items;
        let inserted: HashSet<Id> = inserts.iter().map(|i| i.id).collect();
        for group in groups {
            let first = &group[0];
            let mut at = if first.left == END {
                0
            } else {
                ordered.iter().position(|it| it.last_id() == first.left).map(|k| k + 1).ok_or_else(|| anyhow!("text to attach to is missing"))?
            };
            while at < ordered.len() && inserted.contains(&ordered[at].id) {
                at += 1;
            }
            for (k, it) in group.into_iter().enumerate() {
                ordered.insert(at + k, it);
            }
        }
        text.items = ordered;
    }

    // paragraph styles: the first paragraph is keyed by 0:0, the others by the newline before them
    let mut keys = vec![END];
    keys.extend(new_chars.iter().zip(&resolved).filter(|(c, _)| **c == '\n').map(|(_, id)| *id));
    let mut restyled = 0;
    for (key, (_, code, extra)) in keys.iter().zip(&paras) {
        let same = text.style(*key).is_some_and(|(c, _, raw)| c == *code && &raw == extra);
        if same {
            continue;
        }
        let mut raw = vec![0x11, *code];
        raw.extend(extra);
        let stamp = (me, tick(1));
        // a style already there is changed where it stands (the order of the file stays)
        match text.styles.iter().position(|s| s.char_id == *key) {
            Some(k) => {
                text.styles[k] = StyleEntry { char_id: *key, stamp, raw };
                text.styles.retain({
                    let mut seen = false;
                    move |s| s.char_id != *key || !std::mem::replace(&mut seen, true)
                });
            }
            None => text.styles.push(StyleEntry { char_id: *key, stamp, raw }),
        }
        restyled += 1;
    }
    if !changed_text && restyled == 0 {
        return Ok(None);
    }
    file.set_text(&text);
    let plain: String = new_chars.iter().filter(|c| char_code(**c).is_none()).collect();
    file.set_counts(plain.chars().count() as u32 + 1, plain.matches('\n').count() as u32 + 1);
    let added: usize = inserts.iter().map(|i| if let Val::Text(s) = &i.val { s.chars().count() } else { 0 }).sum();
    Ok(Some(if created {
        format!("text area added, {added} characters, {restyled} styles set")
    } else {
        format!("{} characters removed, {added} added, {restyled} styles set", deleted.len())
    }))
}

/// A new, empty page as the reMarkable makes one: one layer, "Layer 1", and the page size a Paper Pro Move stores
/// (820 x 1458), with `author` as its author (rmapi's `ink::blank_page`, byte for byte the Move's own).
pub fn blank_page(author: &uuid::Uuid) -> RmFile {
    RmFile::parse(&rmapi::ink::blank_page(820, 1458, *author)).expect("rmapi's blank page parses")
}

/// A new page holding this text.
pub fn page_with_text(md: &str, author: &uuid::Uuid) -> Result<Vec<u8>> {
    let mut page = blank_page(author);
    if !md.trim().is_empty() {
        apply_text(&mut page, md, author)?;
    }
    Ok(page.to_bytes())
}

/// (typed text as Markdown, whether there is ink) of a page.
pub fn page_text(raw: &[u8]) -> Result<(String, bool)> {
    let f = RmFile::parse(raw)?;
    let text = f.text()?.map(|t| t.markdown()).unwrap_or_default();
    let ink = match rmapi::lines::parse_with(raw, rmapi::fonts::Fonts::free()) {
        Ok(p) => p.lines.iter().any(|l| !l.points.is_empty() && l.brush != 6 && l.brush != 8) || !p.rects.is_empty(),
        Err(_) => false,
    };
    Ok((text, ink))
}

/// What the reMarkable shows for this text when nothing was edited: written to a page and read back, so bullets,
/// numbers and indents are spelled the way the reMarkable spells them.
pub fn shown_text(md: &str) -> Result<String> {
    Ok(page_text(&page_with_text(md, &uuid::Uuid::new_v4())?)?.0)
}

/// Counters of the text on a page that someone other than `author` wrote, above `low` (and not above `high`).
/// With `low` the page's clock before the server wrote and `high` the clock after, that is text written without
/// having seen what the server wrote.
pub fn apart_ids(raw: &[u8], author: &str, low: u64, high: Option<u64>) -> Result<Vec<u64>> {
    let f = RmFile::parse(raw)?;
    let me = f.find_author(author);
    let mut found: Vec<u64> = f
        .text()?
        .map(|t| t.items)
        .unwrap_or_default()
        .into_iter()
        .filter(|i| matches!(&i.val, Val::Text(s) if !s.is_empty()) && i.deleted == 0 && Some(i.id.0) != me)
        .map(|i| i.id.1)
        .filter(|c| low < *c && high.is_none_or(|h| *c <= h))
        .collect();
    found.sort();
    Ok(found)
}

/// The page's text without what `author` wrote after the clock stood at `low` (with `everyone`, without what anybody
/// wrote since).
pub fn without_ours(raw: &[u8], author: &str, low: u64, everyone: bool) -> Result<String> {
    let mut f = RmFile::parse(raw)?;
    let me = f.find_author(author);
    let Some(mut t) = f.text()? else { return Ok(String::new()) };
    for it in t.items.iter_mut() {
        let ours = (everyone || Some(it.id.0) == me) && low < it.id.1 && it.id.1 < ANCHOR_LIMIT;
        if ours && it.deleted == 0 {
            let n = it.len() as u32;
            it.deleted = n.max(1);
            it.val = Val::Empty;
        }
    }
    f.set_text(&t);
    Ok(page_text(&f.to_bytes())?.0)
}

#[cfg(test)]
mod tests {
    /// Deleted runs as long as the format allows, many times over, take no more than the budget.
    #[test]
    fn long_deleted_runs_stay_within_the_budget() {
        let mut items: Vec<super::Item> = (0..64u64)
            .map(|k| super::Item { id: (1, 1 + k * (1 << 32)), left: super::END, right: super::END, deleted: u32::MAX, val: super::Val::Empty })
            .collect();
        items.push(super::Item { id: (2, 1), left: super::END, right: super::END, deleted: 0, val: super::Val::Text("kept".into()) });
        let t = super::Text { block_id: (0, 0), items, styles: Vec::new(), x: 0.0, y: 0.0, width: 0.0, tail: Vec::new() };
        let chars = t.chars();
        assert!(chars.len() as u64 <= super::DELETED_BUDGET + 64 + 4, "{} entries", chars.len());
        assert_eq!(t.visible().iter().map(|c| c.0).collect::<String>(), "kept");
    }

    use super::*;

    const AUTHOR: &str = "0f0e0d0c-0b0a-0908-0706-050403020100";

    fn author() -> uuid::Uuid {
        uuid::Uuid::parse_str(AUTHOR).unwrap()
    }

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!("{}/../../tests/fixtures/rm6/{name}.rm", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    #[test]
    fn a_text_block_reads_and_writes_back_byte_for_byte() {
        // rmscene's simple_text_document("Hi"): its RootTextBlock
        let body = hex::decode("1f00002c3e0000001c220000001c1d000000010c170000002f01103f00004f000054000000006c04000000020148692c120000001c0d0000000100001f010f2c0200000011013c100000000000000000407dc00000000000406d404400006a44").unwrap();
        let t = Text::parse(&body).unwrap();
        assert_eq!(t.items.len(), 1);
        assert_eq!(t.markdown(), "Hi");
        assert_eq!(t.to_bytes(), body);
    }

    #[test]
    fn markdown_as_rmobsidian_reads_it() {
        // as rMObsidian's own text_to_markdown reads these pages
        let want = [
            ("Bold_Heading_Bullet_Normal", "### A\n# new line\n- B is a letter of the alphabet\nC"),
            ("Normal_AB", "AB"),
            ("abcd.text", "abc"),
            ("keyboard-checkboxes-and-bullets", "# This is a text test file\n- [ ] checkbox\n- bullet\nsmall\n### medium\n# large\n- [x] crossed check"),
            ("move_lists", "Lists, 3 levels\n- Fcd\n\t- Gbfg\n\t\t- Gvb\n1. Fg\n\t1. Fff\n\t\t1. V\n- [ ] Gdg\n\t- [ ] Bgfd\n\t\t- [ ] Cgfb"),
            ("text_and_strokes", "abed"),
            ("text_multiple_lines", "# text 1\ntext 2\ntext 3\n        text 4\ntext 5\n\n\ntext 8\n\n\n\n\ntext 13"),
            ("writing_tools_with_text", "# text"),
            ("writing_tools", ""),
        ];
        for (name, md) in want {
            let raw = fixture(name);
            assert_eq!(page_text(&raw).unwrap().0, md, "{name}");
            let f = RmFile::parse(&raw).unwrap();
            assert_eq!(f.to_bytes(), raw, "{name}: written back as read");
            if let Some(t) = f.text().unwrap() {
                let blk = f.blocks.iter().find(|b| b.typ() == B_ROOT_TEXT).unwrap();
                assert_eq!(t.to_bytes(), blk.body, "{name}: the text block");
            }
        }
    }

    /// Prints each page of a chain of edits as hex, for tests/livesync's comparison with rMObsidian's Python code:
    /// RM_XC_CHAIN=<json list of Markdown texts> RM_XC_AUTHOR=<uuid>, from a blank page or the page RM_XC_START.
    #[test]
    #[ignore]
    fn chain_for_comparison() {
        let Ok(path) = std::env::var("RM_XC_CHAIN") else { return };
        let author = uuid::Uuid::parse_str(&std::env::var("RM_XC_AUTHOR").unwrap()).unwrap();
        let texts: Vec<String> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let mut f = match std::env::var("RM_XC_START") {
            Ok(p) => RmFile::parse(&std::fs::read(p).unwrap()).unwrap(),
            Err(_) => blank_page(&author),
        };
        for md in texts {
            apply_text(&mut f, &md, &author).unwrap();
            println!("XC {}", hex::encode(f.to_bytes()));
        }
    }

    #[test]
    fn a_blank_page_is_a_move_page_by_its_author() {
        let a = author();
        let raw = blank_page(&a).to_bytes();
        assert_eq!(raw, rmapi::ink::blank_page(820, 1458, a), "the page is written back as rmapi made it");
        let p = rmapi::lines::parse(&raw).unwrap();
        assert_eq!(p.size, Some((820.0, 1458.0)));
        assert_eq!(p.authors, [(1, a.to_string())], "one author, read back as the uuid it was made with");
        assert!(p.lines.is_empty() && p.text.is_empty());
        // the bytes are the uuid's own order, the one .content writes
        assert_eq!(blank_page(&a).authors().unwrap(), [(1, *a.as_bytes())]);
    }

    #[test]
    fn typed_text_on_a_blank_page_keeps_one_author() {
        let a = author();
        let raw = page_with_text("Hello\n- one", &a).unwrap();
        let p = rmapi::lines::parse(&raw).unwrap();
        assert_eq!(p.authors, [(1, a.to_string())], "the page's author is found, not added a second time");
        let mut f = RmFile::parse(&raw).unwrap();
        assert_eq!(f.author_number(&a).unwrap(), 1);
        assert_eq!(f.authors().unwrap().len(), 1);
        // another author is added as the second
        let b = uuid::Uuid::parse_str("01234567-89ab-cdef-0123-456789abcdef").unwrap();
        assert_eq!(f.author_number(&b).unwrap(), 2);
        assert_eq!(rmapi::lines::parse(&f.to_bytes()).unwrap().authors, [(1, a.to_string()), (2, b.to_string())]);
    }

    #[test]
    fn a_blank_page_takes_text_and_reads_it_back() {
        let md = "# Title\nBody with **bold** and *italic*\n- one\n\t- two\n- [ ] open\n- [x] done\n1. first\n2. second\n## Sub one\n### Sub two";
        let raw = page_with_text(md, &author()).unwrap();
        // the page's own parser reads it as well
        rmapi::lines::parse(&raw).unwrap();
        let (text, ink) = page_text(&raw).unwrap();
        assert!(!ink);
        // formatting codes arrive with the words when the page is made in one go
        assert_eq!(text, md);
    }

    #[test]
    fn edits_keep_what_did_not_change() {
        let first = "Hello world\nSecond line";
        let mut f = RmFile::parse(&page_with_text(first, &author()).unwrap()).unwrap();
        let before: HashMap<char, Id> = f.text().unwrap().unwrap().visible().into_iter().collect();
        let summary = apply_text(&mut f, "Hello there world\nSecond line\nThird", &author()).unwrap().unwrap();
        assert!(summary.contains("added"), "{summary}");
        let t = f.text().unwrap().unwrap();
        assert_eq!(t.markdown(), "Hello there world\nSecond line\nThird");
        // the letters that stayed kept their ids
        let after: HashMap<char, Id> = t.visible().into_iter().collect();
        assert_eq!(before[&'H'], after[&'H']);
        assert_eq!(before[&'S'], after[&'S']);
        // nothing to do the second time
        assert!(apply_text(&mut f, "Hello there world\nSecond line\nThird", &author()).unwrap().is_none());
        // a deletion leaves a tombstone
        apply_text(&mut f, "Hello world\nThird", &author()).unwrap().unwrap();
        let t = f.text().unwrap().unwrap();
        assert_eq!(t.markdown(), "Hello world\nThird");
        assert!(t.items.iter().any(|i| i.deleted > 0));
        // and the page still parses for the exporter
        rmapi::lines::parse(&f.to_bytes()).unwrap();
        // the clock moved past everything
        assert!(f.max_clock() >= 10);
    }

    #[test]
    fn check_boxes_follow_the_remarkables_rules() {
        let md = "- [ ] parent\n\t- [ ] child one\n\t- [ ] child two";
        let mut f = RmFile::parse(&page_with_text(md, &author()).unwrap()).unwrap();
        // ticking the parent ticks the children through it
        apply_text(&mut f, "- [x] parent\n\t- [ ] child one\n\t- [ ] child two", &author()).unwrap();
        let t = f.text().unwrap().unwrap();
        assert_eq!(t.markdown(), "- [x] parent\n\t- [x] child one\n\t- [x] child two");
        // one child ticked on its own: the parent is partly done
        let mut g = RmFile::parse(&page_with_text(md, &author()).unwrap()).unwrap();
        apply_text(&mut g, "- [ ] parent\n\t- [x] child one\n\t- [ ] child two", &author()).unwrap();
        let t = g.text().unwrap().unwrap();
        let paras = t.paragraphs();
        let (code, extra, _) = t.style(paras[0].start).unwrap();
        assert_eq!((code, extra.get(&3).map(|v| v >> 8)), (6, Some(2)));
        assert_eq!(t.markdown(), "- [ ] parent\n\t- [x] child one\n\t- [ ] child two");
    }

    #[test]
    fn whose_text_is_whose() {
        let raw = page_with_text("Base", &author()).unwrap();
        let low = RmFile::parse(&raw).unwrap().max_clock();
        // someone else (the tablet) adds a word
        let other = uuid::Uuid::new_v4();
        let mut f = RmFile::parse(&raw).unwrap();
        apply_text(&mut f, "Base tablet", &other).unwrap();
        let raw2 = f.to_bytes();
        assert!(!apart_ids(&raw2, AUTHOR, low, None).unwrap().is_empty());
        assert_eq!(without_ours(&raw2, &other.to_string(), low, false).unwrap(), "Base");
        assert_eq!(without_ours(&raw2, AUTHOR, low, true).unwrap(), "Base");
        assert_eq!(without_ours(&raw2, AUTHOR, low, false).unwrap(), "Base tablet");
    }

    #[test]
    fn a_page_with_ink_takes_text_and_keeps_its_ink() {
        let raw = fixture("writing_tools");
        let before = rmapi::lines::parse(&raw).unwrap();
        let mut f = RmFile::parse(&raw).unwrap();
        apply_text(&mut f, "Typed on top", &author()).unwrap();
        let out = f.to_bytes();
        let after = rmapi::lines::parse(&out).unwrap();
        assert_eq!(before.lines.len(), after.lines.len());
        assert_eq!(page_text(&out).unwrap(), ("Typed on top".to_string(), true));
    }

    #[test]
    fn opcodes_by_line() {
        let a: Vec<char> = "one\ntwo\nthree".chars().collect();
        let b: Vec<char> = "one\ntwo!\nfour\nthree".chars().collect();
        let ops = flat_opcodes(&a, &b);
        // every old and new character is accounted for, in order
        let (mut i, mut j) = (0, 0);
        for (_, i1, i2, j1, j2) in &ops {
            assert_eq!((*i1, *j1), (i, j));
            i = *i2;
            j = *j2;
        }
        assert_eq!((i, j), (a.len(), b.len()));
    }
    /// A page whose author table already holds the largest number takes no new author, and says so.
    #[test]
    fn a_page_with_the_largest_author_number_takes_no_other() {
        let mut file = RmFile { header: Vec::new(), blocks: Vec::new() };
        file.set_authors(&[(u16::MAX, [7; 16])]);
        let ours = uuid::Uuid::from_bytes([1; 16]);
        assert_eq!(file.author_number(&ours).unwrap_err().to_string(), "the page has too many authors");
        assert_eq!(file.authors().unwrap(), vec![(u16::MAX, [7; 16])], "the table is as it was");
        // the one the page already names keeps its number, and a page with room gives the next one
        let mut roomy = RmFile { header: Vec::new(), blocks: Vec::new() };
        roomy.set_authors(&[(254, [7; 16])]);
        assert_eq!(roomy.author_number(&ours).unwrap(), 255);
        assert_eq!(roomy.author_number(&ours).unwrap(), 255);
        assert!(roomy.author_number(&uuid::Uuid::from_bytes([2; 16])).is_err());
        // an author the page names by a number above 255 is not taken for the author of number 44 (300 cut to a byte)
        let mut wide = RmFile { header: Vec::new(), blocks: Vec::new() };
        wide.set_authors(&[(300, *ours.as_bytes()), (44, [7; 16])]);
        assert_eq!(wide.author_number(&ours).unwrap_err().to_string(), "the page has too many authors");
        assert_eq!(wide.find_author(&ours.to_string()), None);
        assert_eq!(wide.find_author(&uuid::Uuid::from_bytes([7; 16]).to_string()), Some(44));
        assert_eq!(wide.authors().unwrap().len(), 2, "the table is as it was");
        // the input the fuzzer found is read and changed without a panic
        let found = include_bytes!("../../../fuzz/seeds/page_text/author-number-at-its-limit");
        let mut page = RmFile::parse(found).unwrap();
        assert_eq!(page.authors().unwrap().iter().map(|a| a.0).max(), Some(u16::MAX));
        assert!(page.author_number(&ours).is_err());
        let _ = apply_text(&mut page, "# A\n\n- b\n", &ours);
    }

}
