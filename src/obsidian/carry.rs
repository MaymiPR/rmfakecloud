//! Carrying handwriting between a note's two forms as real strokes.
//!
//! A note's PDF and its notebook are two documents. The PDF has the pages its layout cut; the notebook is one page
//! of typed text. So what is written on a page of the PDF has no place of its own in the notebook: at Edit as
//! notebook each written-on PDF page becomes a page added after the text, holding only that page's strokes in a
//! layer named after it ("From the PDF, page 2"). At Back to PDF the strokes go back onto their PDF page, with what
//! was added or erased on the added page, and the added pages are left out of the PDF.
//!
//! This module is the one place that reads and writes strokes for that, with the rmapi library (`rmapi::ink`). The
//! scale between a PDF page and a notebook page is the library's: nothing here names a number of units.

use anyhow::Result;
use rmapi::ink::{blank_page, read_strokes, write_strokes, Frame, Stroke};
use uuid::Uuid;

/// The layer an added page's strokes are in, which the reMarkable's layers menu shows.
pub fn layer(pdf_page: usize) -> String {
    format!("From the PDF, page {pdf_page}")
}

/// The strokes of a PDF page (`size`: the page in points) as they lie on a notebook page of the paper `like` has.
fn forward(pdf_page: &[u8], size: (f64, f64), paper: &Frame) -> Result<Vec<Stroke>> {
    let t = Frame::pdf_page(size.0, size.1).onto(paper);
    Ok(read_strokes(pdf_page)?.into_iter().map(|s| s.transformed(t)).collect())
}

/// The page added to a notebook for page `number` of the PDF: a blank page of the paper the notebook's page `like`
/// has, holding the PDF page's strokes scaled to its width. None when the PDF page holds no strokes.
pub fn added_page(pdf_page: &[u8], size: (f64, f64), number: usize, like: &[u8], author: Uuid) -> Result<Option<Vec<u8>>> {
    let paper = Frame::of_page(like);
    let strokes = forward(pdf_page, size, &paper)?;
    if strokes.is_empty() {
        return Ok(None);
    }
    let blank = blank_page(paper.w.round() as u32, paper.h.round() as u32, author);
    Ok(Some(write_strokes(&blank, &layer(number), &strokes, author)?))
}

/// What became of a PDF page's handwriting on the page added for it.
#[derive(Debug, PartialEq)]
pub enum Back {
    /// nothing was added or erased: the PDF page's own file stays as it is
    Same,
    /// the PDF page's file as it is now: what the added page shows, in the PDF page's place and size
    Changed(Vec<u8>),
    /// every stroke was erased
    Erased,
}

/// Reads an added page back for its PDF page. `pdf_page` is the page's file as it was when the page was added.
pub fn back(added: &[u8], pdf_page: &[u8], size: (f64, f64), author: Uuid) -> Result<Back> {
    let paper = Frame::of_page(added);
    let now = read_strokes(added)?;
    if same(&now, &forward(pdf_page, size, &paper)?) {
        return Ok(Back::Same);
    }
    if now.is_empty() {
        return Ok(Back::Erased);
    }
    let on_pdf = Frame::of_page(pdf_page);
    let t = paper.onto(&Frame::pdf_page(size.0, size.1));
    let moved: Vec<Stroke> = now.iter().map(|s| s.transformed(t)).collect();
    let blank = blank_page(on_pdf.w.round() as u32, on_pdf.h.round() as u32, author);
    Ok(Back::Changed(write_strokes(&blank, "Layer 1", &moved, author)?))
}

/// True when two lists hold the same strokes in the same places (to half a unit: a page stores less exactly than
/// the scaling computes).
fn same(a: &[Stroke], b: &[Stroke]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.tool == y.tool && x.color == y.color && x.points.len() == y.points.len() && x.points.iter().zip(&y.points).all(|(p, q)| (p.x - q.x).abs() < 0.5 && (p.y - q.y).abs() < 0.5)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!("{}/tests/fixtures/rm6/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    fn author() -> Uuid {
        Uuid::parse_str("aaaaaaaa-0000-4000-8000-00000000000a").unwrap()
    }

    /// A4 in points.
    const A4: (f64, f64) = (595.0, 842.0);

    #[test]
    fn a_pdf_page_goes_onto_an_added_page_and_back() {
        let written = fixture("writing_tools.rm");
        let own = read_strokes(&written).unwrap();
        assert!(own.len() > 3);
        // the notebook's page of typed text gives the paper; the added page holds the strokes and nothing else
        let text_page = fixture("abcd.text.rm");
        let added = added_page(&written, A4, 2, &text_page, author()).unwrap().unwrap();
        let on_it = read_strokes(&added).unwrap();
        assert!(on_it.len() == own.len() && on_it.iter().all(|s| s.layer == "From the PDF, page 2"), "{:?}", on_it.iter().map(|s| &s.layer).collect::<Vec<_>>());
        assert_eq!(Frame::of_page(&added), Frame::of_page(&text_page));
        for (a, b) in on_it.iter().zip(&own) {
            assert!(a.tool == b.tool && a.color == b.color && a.points.len() == b.points.len());
        }
        // a page with nothing drawn on it gets no added page
        assert!(added_page(&blank_page(1404, 1872, author()), A4, 1, &text_page, author()).unwrap().is_none());
        // untouched, the PDF page's own file stays
        assert_eq!(back(&added, &written, A4, author()).unwrap(), Back::Same);
        // a stroke erased on the added page (the first one), and one drawn there in another layer
        let mut fewer: Vec<Stroke> = on_it[1..].to_vec();
        let erased = write_strokes(&added, &layer(2), &fewer, author()).unwrap();
        let Back::Changed(page) = back(&erased, &written, A4, author()).unwrap() else { panic!("an erased stroke is a change") };
        let now = read_strokes(&page).unwrap();
        assert_eq!(now.len(), own.len() - 1);
        for (a, b) in now.iter().zip(&own[1..]) {
            for (p, q) in a.points.iter().zip(&b.points) {
                assert!((p.x - q.x).abs() < 1.0 && (p.y - q.y).abs() < 1.0, "back where it was: {} {} against {} {}", p.x, p.y, q.x, q.y);
            }
        }
        assert_eq!(Frame::of_page(&page), Frame::of_page(&written));
        let mut drawn = fewer[0].clone();
        drawn.layer = "Layer 1".into();
        let with_more = write_strokes(&erased, "Layer 1", std::slice::from_ref(&drawn), author()).unwrap();
        let Back::Changed(page) = back(&with_more, &written, A4, author()).unwrap() else { panic!("a stroke drawn is a change") };
        assert_eq!(read_strokes(&page).unwrap().len(), own.len());
        // everything erased
        fewer.clear();
        let empty = write_strokes(&added, &layer(2), &fewer, author()).unwrap();
        assert_eq!(back(&empty, &written, A4, author()).unwrap(), Back::Erased);
    }
}
