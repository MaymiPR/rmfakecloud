//! Reader for `.rm` version 6 pages (reMarkable software 3.x): extracts the pen strokes.
//!
//! The file is a list of blocks; each has a small header and tagged values. Only line items are read.
//! Not handled yet: typed text, and the offset of strokes that are anchored to a text line (they are
//! drawn at their stored position).

use crate::export::{Line, Point};
use anyhow::{anyhow, bail, Result};

const HEADER_LEN: usize = 43;
const BLOCK_LINE_ITEM: u8 = 0x05;
const ITEM_LINE: u8 = 0x03;
/// v6 puts x = 0 in the middle of the page.
const HALF_WIDTH: f32 = 702.0;

const TAG_ID: u8 = 0xF;
const TAG_LENGTH4: u8 = 0xC;
const TAG_BYTE8: u8 = 0x8;
const TAG_BYTE4: u8 = 0x4;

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
    fn id(&mut self, index: u64) -> Result<()> {
        self.tag(index, TAG_ID)?;
        self.u8()?;
        self.varuint()?;
        Ok(())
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
        let b = self.take(8)?;
        Ok(f64::from_le_bytes(b.try_into().unwrap()))
    }
    fn subblock(&mut self, index: u64) -> Result<Reader<'a>> {
        self.tag(index, TAG_LENGTH4)?;
        let len = self.u32()? as usize;
        Ok(Reader { d: self.take(len)?, p: 0 })
    }
}

/// One line item block; None for deleted items and items that are not strokes.
fn line_item(mut r: Reader, version: u8) -> Result<Option<Line>> {
    r.id(1)?; // parent
    r.id(2)?; // item
    r.id(3)?; // left
    r.id(4)?; // right
    let _deleted_length = r.int(5)?;
    if !r.has_tag(6, TAG_LENGTH4) {
        return Ok(None);
    }
    let len = r.u32()? as usize;
    let mut v = Reader { d: r.take(len)?, p: 0 };
    if v.u8()? != ITEM_LINE {
        return Ok(None);
    }
    let brush = v.int(1)? as i32;
    let color = v.int(2)? as i32;
    let _thickness_scale = v.double(3)?;
    let _starting_length = v.float(4)?;
    let mut pts = v.subblock(5)?;
    let point_size = if version == 1 { 24 } else { 14 };
    let n = pts.remaining() / point_size;
    let mut points = Vec::with_capacity(n);
    for _ in 0..n {
        let x = pts.f32()?;
        let y = pts.f32()?;
        let width = if version == 1 {
            let _speed = pts.f32()?;
            let _direction = pts.f32()?;
            let w = pts.f32()?;
            let _pressure = pts.f32()?;
            w
        } else {
            let _speed = pts.u16()?;
            let w = pts.u16()?;
            let _direction = pts.u8()?;
            let _pressure = pts.u8()?;
            w as f32 / 4.0
        };
        points.push(Point { x: x + HALF_WIDTH, y, width });
    }
    Ok(Some(Line { brush, color, points }))
}

/// All strokes of a v6 page, in file order (which is drawing order within a layer).
pub fn parse(data: &[u8]) -> Result<Vec<Line>> {
    if data.len() < HEADER_LEN {
        bail!("rm v6: too short");
    }
    let mut r = Reader { d: data, p: HEADER_LEN };
    let mut lines = Vec::new();
    while r.remaining() >= 8 {
        let len = r.u32()? as usize;
        let _unknown = r.u8()?;
        let _min_version = r.u8()?;
        let version = r.u8()?;
        let block_type = r.u8()?;
        let body = r.take(len)?;
        if block_type == BLOCK_LINE_ITEM {
            // a block this reader does not understand is skipped, the rest of the page still renders
            match line_item(Reader { d: body, p: 0 }, version) {
                Ok(Some(l)) => lines.push(l),
                Ok(None) => {}
                Err(e) => tracing::debug!("skipping a line item: {e}"),
            }
        }
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<Line> {
        parse(&std::fs::read(format!("{}/tests/fixtures/rm6/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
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
}
