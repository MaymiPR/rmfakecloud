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

/// The layer of a PDF page that holds highlights of the PDF's text, for the strokes a notebook page adds to it.
pub const FROM_NOTEBOOK: &str = "From the notebook";

/// A notebook page with the strokes of a PDF page (`number`, from 1) in the layer named after that page, scaled to
/// the notebook page's width. A PDF page without strokes leaves the page as it is.
pub fn onto(page: &[u8], pdf_page: &[u8], size: (f64, f64), number: usize, author: Uuid) -> Result<Vec<u8>> {
    let strokes = forward(pdf_page, size, &Frame::of_page(page))?;
    if strokes.is_empty() {
        return Ok(page.to_vec());
    }
    Ok(write_strokes(page, &layer(number), &strokes, author)?)
}

/// The page without its strokes: every layer that holds one is emptied, as erasing does on the tablet. Typed text
/// stays; a hidden layer keeps its strokes. A page without strokes comes back as it is.
pub fn without_ink(page: &[u8], author: Uuid) -> Result<Vec<u8>> {
    let mut layers: Vec<String> = Vec::new();
    for s in read_strokes(page)? {
        if !layers.contains(&s.layer) {
            layers.push(s.layer);
        }
    }
    let mut out = page.to_vec();
    for l in &layers {
        out = write_strokes(&out, l, &[], author)?;
    }
    if !read_strokes(&out)?.is_empty() {
        anyhow::bail!("its handwriting could not be taken off the page");
    }
    Ok(out)
}

/// [`back`] for a PDF page that may hold highlights of the PDF's text. A page without highlights is written as
/// `back` writes it. On a page with highlights nothing of the PDF's own is written over: the strokes added on the
/// notebook page go into the layer [`FROM_NOTEBOOK`], and a stroke erased there leaves that layer too. Returns also
/// how many strokes erased on the notebook page stay on the PDF page, because they share a layer with highlights.
pub fn back_keeping(added: &[u8], pdf_page: &[u8], size: (f64, f64), author: Uuid) -> Result<(Back, usize)> {
    let highlights = rmapi::lines::parse(pdf_page).is_ok_and(|p| !p.rects.is_empty() || !p.highlights.is_empty());
    if !highlights {
        return Ok((back(added, pdf_page, size, author)?, 0));
    }
    let paper = Frame::of_page(added);
    let now = read_strokes(added)?;
    let raw = read_strokes(pdf_page)?;
    // the PDF page's strokes as the notebook page showed them, one for one with `raw`
    let was = forward(pdf_page, size, &paper)?;
    let mut used = vec![false; now.len()];
    let mut kept = vec![false; was.len()];
    for (i, w) in was.iter().enumerate() {
        if let Some(j) = (0..now.len()).find(|j| !used[*j] && same(std::slice::from_ref(w), std::slice::from_ref(&now[*j]))) {
            used[j] = true;
            kept[i] = true;
        }
    }
    let t = paper.onto(&Frame::pdf_page(size.0, size.1));
    let new: Vec<Stroke> = now.iter().zip(&used).filter(|(_, u)| !**u).map(|(s, _)| s.transformed(t)).collect();
    let ours = |s: &&Stroke| s.layer == FROM_NOTEBOOK;
    let before = raw.iter().filter(ours).count();
    let mut mine: Vec<Stroke> = raw.iter().zip(&kept).filter(|(s, k)| ours(s) && **k).map(|(s, _)| s.clone()).collect();
    let stay = raw.iter().zip(&kept).filter(|(s, k)| !ours(s) && !**k).count();
    if new.is_empty() && mine.len() == before {
        return Ok((Back::Same, stay));
    }
    mine.extend(new);
    Ok((Back::Changed(write_strokes(pdf_page, FROM_NOTEBOOK, &mine, author)?), stay))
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
        std::fs::read(format!("{}/../../tests/fixtures/rm6/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    fn author() -> Uuid {
        Uuid::parse_str("aaaaaaaa-0000-4000-8000-00000000000a").unwrap()
    }

    /// The page with a highlight of the word "word" of its PDF page in its first layer, as the tablet stores one
    /// (a glyph item: its colour, its text and the rectangle it covers).
    fn with_highlight(page: &[u8]) -> Vec<u8> {
        fn varuint(out: &mut Vec<u8>, mut v: u64) {
            loop {
                let b = (v & 0x7f) as u8;
                v >>= 7;
                if v == 0 {
                    out.push(b);
                    return;
                }
                out.push(b | 0x80);
            }
        }
        let id = |out: &mut Vec<u8>, index: u64, (a, b): (u8, u64)| {
            varuint(out, (index << 4) | 0xf);
            out.push(a);
            varuint(out, b);
        };
        let sub = |out: &mut Vec<u8>, index: u64, body: &[u8]| {
            varuint(out, (index << 4) | 0xc);
            out.extend((body.len() as u32).to_le_bytes());
            out.extend(body);
        };
        let int = |out: &mut Vec<u8>, index: u64, v: u32| {
            varuint(out, (index << 4) | 0x4);
            out.extend(v.to_le_bytes());
        };
        let mut v = vec![0x01];
        int(&mut v, 4, 3);
        let mut text = Vec::new();
        varuint(&mut text, 4);
        text.push(1);
        text.extend(b"word");
        sub(&mut v, 5, &text);
        let mut rect = vec![1];
        for x in [10.0f64, 20.0, 30.0, 40.0] {
            rect.extend(x.to_le_bytes());
        }
        sub(&mut v, 6, &rect);
        let mut b = Vec::new();
        id(&mut b, 1, (0, 11));
        id(&mut b, 2, (2, 9999));
        id(&mut b, 3, (0, 0));
        id(&mut b, 4, (0, 0));
        int(&mut b, 5, 0);
        sub(&mut b, 6, &v);
        let mut out = page.to_vec();
        out.extend((b.len() as u32).to_le_bytes());
        out.extend([0, 1, 1, 0x03]);
        out.extend(b);
        out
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

    #[test]
    fn a_notebook_page_takes_a_pdf_page_s_strokes_and_gives_them_back_without_a_trace() {
        let written = fixture("writing_tools.rm");
        let own = read_strokes(&written).unwrap();
        let text_page = fixture("abcd.text.rm");
        let with = onto(&text_page, &written, A4, 3, author()).unwrap();
        let on_it = read_strokes(&with).unwrap();
        assert!(on_it.len() == own.len() && on_it.iter().all(|s| s.layer == "From the PDF, page 3"));
        // the typed text is still there, and a PDF page without strokes changes nothing
        assert_eq!(rmapi::lines::parse(&with).unwrap().text.len(), rmapi::lines::parse(&text_page).unwrap().text.len());
        assert_eq!(onto(&text_page, &blank_page(1404, 1872, author()), A4, 1, author()).unwrap(), text_page);
        // what was carried comes back as it was
        assert_eq!(back_keeping(&with, &written, A4, author()).unwrap(), (Back::Same, 0));
        // taking the ink off leaves the text
        let clean = without_ink(&with, author()).unwrap();
        assert!(read_strokes(&clean).unwrap().is_empty());
        assert_eq!(rmapi::lines::parse(&clean).unwrap().text.len(), rmapi::lines::parse(&text_page).unwrap().text.len());
        assert_eq!(without_ink(&text_page, author()).unwrap(), text_page);
    }

    #[test]
    fn a_pdf_page_with_highlights_keeps_them_and_gets_the_notebook_s_strokes_in_a_layer_of_their_own() {
        let highlighted = with_highlight(&fixture("writing_tools.rm"));
        let page = rmapi::lines::parse(&highlighted).unwrap();
        assert!(page.highlights == ["word"] && page.rects.len() == 1, "{:?}", page.highlights);
        let own = read_strokes(&highlighted).unwrap();
        let text_page = fixture("abcd.text.rm");
        let with = onto(&text_page, &highlighted, A4, 1, author()).unwrap();
        assert_eq!(back_keeping(&with, &highlighted, A4, author()).unwrap(), (Back::Same, 0));
        // a stroke drawn in the notebook goes into its own layer; the highlights stay
        let mut drawn = read_strokes(&fixture("writing_tools.rm")).unwrap()[0].clone();
        drawn.layer = "Layer 1".into();
        let more = write_strokes(&with, "Layer 1", std::slice::from_ref(&drawn), author()).unwrap();
        let (Back::Changed(now), 0) = back_keeping(&more, &highlighted, A4, author()).unwrap() else { panic!("a stroke drawn is a change") };
        let after = rmapi::lines::parse(&now).unwrap();
        assert!(after.rects.len() == page.rects.len() && after.highlights == page.highlights);
        let strokes = read_strokes(&now).unwrap();
        assert!(strokes.len() == own.len() + 1 && strokes.iter().filter(|s| s.layer == FROM_NOTEBOOK).count() == 1, "{:?}", strokes.iter().map(|s| &s.layer).collect::<Vec<_>>());
        // erased again in the notebook: it leaves the layer, the page's own strokes stay
        let (Back::Changed(again), 0) = back_keeping(&with, &now, A4, author()).unwrap() else { panic!("an erased stroke is a change") };
        assert_eq!(read_strokes(&again).unwrap().len(), own.len());
        if !own.is_empty() {
            // a stroke of the PDF page's own erased in the notebook stays, and is counted
            let fewer = write_strokes(&with, &layer(1), &read_strokes(&with).unwrap()[1..], author()).unwrap();
            assert_eq!(back_keeping(&fewer, &highlighted, A4, author()).unwrap(), (Back::Same, 1));
        }
    }
}

/// A v6 page with its strokes moved from "Layer 1" into a group of their own inside it, as software 3.29 writes a
/// page whose strokes were grouped: `read_strokes` reads them in "Layer 1", and emptying that layer takes them too.
/// For tests, here and in the server.
#[doc(hidden)]
pub fn nested_page(page: &[u8]) -> Vec<u8> {
    let block = |typ: u8, cur: u8, body: &[u8]| {
        let mut b = (body.len() as u32).to_le_bytes().to_vec();
        b.extend([0, 1, cur, typ]);
        b.extend(body);
        b
    };
    let (node, item): (&[u8], &[u8]) = (&[0x1f, 0, 0xc8, 1], &[0x2f, 0, 0xc9, 1]);
    let mut out = page[..43].to_vec();
    let mut p = 43;
    while p < page.len() {
        let len = u32::from_le_bytes(page[p..p + 4].try_into().unwrap()) as usize;
        let (cur, typ) = (page[p + 6], page[p + 7]);
        let mut body = page[p + 8..p + 8 + len].to_vec();
        // a stroke of "Layer 1" (node 0:11) goes into the new group (node 0:200)
        if typ == 5 && body.starts_with(&[0x1f, 0, 0x0b]) {
            body.splice(..3, node.iter().copied());
        }
        out.extend(block(typ, cur, &body));
        if typ == 2 && body.windows(7).any(|w| w == b"Layer 1") {
            // the group's tree node, with no label
            let mut n = node.to_vec();
            n.extend([0x2c, 0x0a, 0, 0, 0, 0x1f, 0, 0, 0x2c, 2, 0, 0, 0, 0, 0, 1, 0x3c, 5, 0, 0, 0, 0x1f, 0, 0, 0x21, 1]);
            out.extend(block(2, 1, &n));
        }
        if typ == 4 {
            // the group, an item of "Layer 1"
            let mut g = vec![0x1f, 0, 0x0b];
            g.extend(item);
            g.extend([0x3f, 0, 0, 0x4f, 0, 0, 0x54, 0, 0, 0, 0, 0x6c, 5, 0, 0, 0, 2, 0x2f, 0, 0xc8, 1]);
            out.extend(block(4, 1, &g));
        }
        p += 8 + len;
    }
    out
}

#[cfg(test)]
mod nested {
    /// Software 3.29 keeps grouped strokes in a group inside their layer. Emptying the layer reaches them too, so the
    /// handwriting comes off such a page whole and the rest of the page stays.
    #[test]
    fn strokes_in_a_nested_group_are_taken_off_the_page() {
        let raw = std::fs::read(format!("{}/../../tests/fixtures/rm6/writing_tools.rm", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let page = super::nested_page(&raw);
        let strokes = rmapi::ink::read_strokes(&page).unwrap();
        assert!(strokes.len() == rmapi::ink::read_strokes(&raw).unwrap().len() && strokes.iter().all(|s| s.layer == "Layer 1"));
        let bare = super::without_ink(&page, uuid::Uuid::new_v4()).unwrap();
        assert!(rmapi::ink::read_strokes(&bare).unwrap().is_empty());
        assert!(super::without_ink(&raw, uuid::Uuid::new_v4()).is_ok());
    }
}
