//! Carrying handwriting between a note's two forms as real strokes.
//!
//! A note's PDF and its notebook are two documents. What is written on one is shown in the note either way; this
//! module is the one place that puts it onto the other form as strokes the reMarkable can show, erase and move, with
//! the stroke reader and writer of the rmapi library (`rmapi::ink`).
//!
//! Nothing calls it yet. It is taken into the switch when the library's pin with the writer's author fix is in
//! and a reMarkable has shown the written layer: until then a switch keeps the other form with the note's record
//! and the handwriting stays on its own form.
#![allow(dead_code)]

use anyhow::Result;
use rmapi::ink::{blank_page, read_strokes, write_strokes, Frame, Stroke};
use uuid::Uuid;

/// The layer carried strokes are written to. Writing it again replaces what it held, so a second switch does not
/// double them; strokes read from it are never carried back.
pub const LAYER: &str = "Carried";

/// The paper the reMarkable gives a page of a PDF document.
const PDF_PAPER: (u32, u32) = (1404, 1872);

/// What is written on a page of a PDF document (`size`: that PDF page in points), put onto a notebook page: scaled
/// to the notebook page's width, top-left corners together. Returns the notebook page with the layer written, and
/// how many strokes it holds. The notebook page's own strokes and typed text stay as they are.
pub fn onto_notebook(pdf_page: &[u8], size: (f64, f64), notebook_page: &[u8], author: Uuid) -> Result<(Vec<u8>, usize)> {
    let t = Frame::pdf_page(size.0, size.1).onto(&Frame::of_page(notebook_page));
    let carried = own_strokes(pdf_page, t)?;
    Ok((write_strokes(notebook_page, LAYER, &carried, author)?, carried.len()))
}

/// What is written on a notebook page, put onto a page of a PDF document (`size`: that PDF page in points). With
/// no page of the document's own yet (`pdf_page` None), a blank one is made as the reMarkable makes it.
pub fn onto_pdf(notebook_page: &[u8], pdf_page: Option<&[u8]>, size: (f64, f64), author: Uuid) -> Result<(Vec<u8>, usize)> {
    let t = Frame::of_page(notebook_page).onto(&Frame::pdf_page(size.0, size.1));
    let carried = own_strokes(notebook_page, t)?;
    let blank;
    let target = match pdf_page {
        Some(p) => p,
        None => {
            blank = blank_page(PDF_PAPER.0, PDF_PAPER.1, author);
            &blank
        }
    };
    Ok((write_strokes(target, LAYER, &carried, author)?, carried.len()))
}

/// A page's strokes that were drawn on it, not carried onto it, moved by `t`.
fn own_strokes(page: &[u8], t: [f64; 6]) -> Result<Vec<Stroke>> {
    Ok(read_strokes(page)?.into_iter().filter(|s| s.layer != LAYER).map(|s| s.transformed(t)).collect())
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
    fn strokes_go_onto_the_other_form_and_are_not_doubled() {
        let written = fixture("writing_tools.rm");
        let own = read_strokes(&written).unwrap();
        assert!(own.len() > 3 && own.iter().all(|s| s.layer != LAYER));
        // onto a notebook page that has strokes of its own: they stay, the carried ones are in their layer
        let notebook = fixture("dot.stroke.rm");
        let before = read_strokes(&notebook).unwrap();
        let (page, n) = onto_notebook(&written, A4, &notebook, author()).unwrap();
        let after = read_strokes(&page).unwrap();
        assert_eq!(n, own.len());
        assert_eq!(after.iter().filter(|s| s.layer == LAYER).count(), own.len());
        assert_eq!(after.iter().filter(|s| s.layer != LAYER).count(), before.len());
        for (a, b) in after.iter().filter(|s| s.layer == LAYER).zip(&own) {
            assert!(a.tool == b.tool && a.color == b.color && a.points.len() == b.points.len());
        }
        // a second switch writes the layer again, in place of what it held
        let (again, _) = onto_notebook(&written, A4, &page, author()).unwrap();
        assert_eq!(read_strokes(&again).unwrap().len(), after.len());
        // and what was carried onto a page is not carried back from it
        let (back, n) = onto_pdf(&page, None, A4, author()).unwrap();
        assert_eq!(n, before.len());
        assert_eq!(read_strokes(&back).unwrap().iter().filter(|s| s.layer == LAYER).count(), before.len());
    }

    #[test]
    fn there_and_back_lands_where_it_was() {
        let written = fixture("writing_tools.rm");
        let own = read_strokes(&written).unwrap();
        let blank = blank_page(1404, 1872, author());
        let (on_notebook, _) = onto_notebook(&written, A4, &blank, author()).unwrap();
        // read from the notebook as if drawn there, and put back onto the PDF's page
        let moved: Vec<Stroke> = read_strokes(&on_notebook).unwrap();
        let t = Frame::of_page(&on_notebook).onto(&Frame::pdf_page(A4.0, A4.1));
        for (a, b) in moved.iter().map(|s| s.transformed(t)).zip(&own) {
            for (p, q) in a.points.iter().zip(&b.points) {
                assert!((p.x - q.x).abs() < 1.0 && (p.y - q.y).abs() < 1.0, "{} {} against {} {}", p.x, p.y, q.x, q.y);
            }
        }
    }
}
