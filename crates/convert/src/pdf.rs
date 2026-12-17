//! A PDF as a convert reads it: the size each page is shown at, and each page's text.

use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;

/// A PDF as a switch reads it: the size each page is shown at, in points, and each page's text.
pub struct PdfPages {
    pub sizes: Vec<(f64, f64)>,
    pub texts: Vec<String>,
}

/// Reads a PDF for a switch, its text too when `text`. A PDF that needs a password, or that cannot be read, is
/// refused.
pub fn read_pdf(pdf: &[u8], text: bool) -> Result<PdfPages> {
    let mut doc = lopdf::Document::load_mem(pdf).map_err(|e| anyhow!("this PDF cannot be read ({e}); nothing is changed"))?;
    if doc.is_encrypted() && doc.decrypt("").is_err() {
        bail!("this PDF is locked with a password; nothing is changed");
    }
    let pages = doc.get_pages();
    if pages.is_empty() {
        bail!("this PDF has no pages; nothing is changed");
    }
    let mut out = PdfPages { sizes: Vec::new(), texts: Vec::new() };
    for page in pages.values() {
        out.sizes.push(shown_size(&doc, *page));
        out.texts.push(if text { page_text(&doc, *page) } else { String::new() });
    }
    Ok(out)
}

/// The text of a PDF page, in the order it is written, one line of the page to a line. A move to a new line (by `Td`,
/// `TD`, `T*`, `Tm`, `'` or `"`) starts one, a gap of more than about two lines leaves an empty line between, and
/// text written further along the same line (a bold word, the next run) joins it. lopdf's `extract_text` starts a
/// line only at `T*` and at the end of a text object, so a page that writes each line with `Tm` (as the reMarkable's
/// export and this server's do) came out as one line.
pub fn page_text(doc: &lopdf::Document, page: lopdf::ObjectId) -> String {
    use lopdf::content::Content;
    use lopdf::Object;
    let Ok(fonts) = doc.get_page_fonts(page) else { return String::new() };
    let encodings: HashMap<Vec<u8>, lopdf::Encoding> = fonts.into_iter().filter_map(|(name, font)| Some((name, font.get_font_encoding(doc).ok()?))).collect();
    let Ok(data) = doc.get_page_content_with_limit(page, 64 << 20) else { return String::new() };
    let Ok(content) = Content::decode(&data) else { return String::new() };
    let num = |o: &Object| o.as_float().map(f64::from).ok();
    let (mut out, mut enc, mut size) = (String::new(), None, 12.0_f64);
    // the line matrix's place across its direction and its scale (user space), and where text was last shown
    let (mut at, mut scale, mut shown): (f64, f64, Option<f64>) = (0.0, 1.0, None);
    // text shown at `at`: on the line of the text before it, or on a new line (an empty one between after a gap)
    let place = |out: &mut String, shown: Option<f64>, at: f64, size: f64| {
        let Some(was) = shown else { return };
        let gap = (was - at).abs();
        if gap > 0.3 * size && !out.ends_with('\n') {
            out.push('\n');
            if gap > 2.2 * size {
                out.push('\n');
            }
        }
    };
    for op in &content.operations {
        let o = &op.operands;
        match op.operator.as_str() {
            "Tf" => {
                enc = o.first().and_then(|n| n.as_name().ok()).and_then(|n| encodings.get(n));
                size = o.get(1).and_then(num).map(f64::abs).filter(|s| *s > 0.0).unwrap_or(size);
            }
            // a text object starts at the page's origin
            "BT" => (at, scale) = (0.0, 1.0),
            "Tm" => {
                let v: Vec<f64> = o.iter().filter_map(num).collect();
                if v.len() == 6 {
                    scale = v[0].hypot(v[1]).max(1e-9);
                    at = (-v[1] * v[4] + v[0] * v[5]) / scale;
                }
            }
            "Td" | "TD" => at += o.get(1).and_then(num).unwrap_or(0.0) * scale,
            // to the next line, by a leading that is not followed here
            "T*" | "'" | "\"" => {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                shown = None;
            }
            _ => {}
        }
        let Some(e) = enc else { continue };
        let mut show = |out: &mut String, bytes: &[u8]| {
            if let Ok(t) = lopdf::Document::decode_text(e, bytes) {
                place(out, shown, at, size * scale);
                shown = Some(at);
                out.push_str(&t);
            }
        };
        match op.operator.as_str() {
            "Tj" | "'" => {
                if let Some(Object::String(b, _)) = o.last() {
                    show(&mut out, b);
                }
            }
            "\"" => {
                if let Some(Object::String(b, _)) = o.get(2) {
                    show(&mut out, b);
                }
            }
            "TJ" => {
                for item in o.first().and_then(|a| a.as_array().ok()).into_iter().flatten() {
                    match item {
                        Object::String(b, _) => show(&mut out, b),
                        // a wide step back is a space the PDF did not write as one
                        x => {
                            if num(x).is_some_and(|n| n < -200.0) && !out.is_empty() && !out.ends_with([' ', '\n']) {
                                out.push(' ');
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out.trim_end().to_string()
}

/// A key of a page, or of a page tree node above it: what a page does not state it takes from its parents.
fn inherited<'a>(doc: &'a lopdf::Document, page: lopdf::ObjectId, key: &[u8]) -> Option<&'a lopdf::Object> {
    let mut d = doc.get_dictionary(page).ok()?;
    for _ in 0..64 {
        if let Ok(v) = d.get(key) {
            return doc.dereference(v).ok().map(|x| x.1);
        }
        d = doc.get_dictionary(d.get(b"Parent").ok()?.as_reference().ok()?).ok()?;
    }
    None
}

/// The size a page is shown at, in points: its crop box, else its media box, turned by its /Rotate.
pub fn shown_size(doc: &lopdf::Document, page: lopdf::ObjectId) -> (f64, f64) {
    let rect = |k: &[u8]| -> Option<(f64, f64)> {
        let a = inherited(doc, page, k)?.as_array().ok()?;
        let v: Vec<f64> = a.iter().filter_map(|x| doc.dereference(x).ok()?.1.as_float().ok().map(f64::from)).collect();
        (v.len() == 4).then(|| ((v[2] - v[0]).abs(), (v[3] - v[1]).abs()))
    };
    let (w, h) = rect(b"CropBox").or_else(|| rect(b"MediaBox")).unwrap_or((612.0, 792.0));
    let turned = inherited(doc, page, b"Rotate").and_then(|r| r.as_i64().ok()).unwrap_or(0).rem_euclid(180) == 90;
    if turned {
        (h, w)
    } else {
        (w, h)
    }
}

/// A PDF page's text as typed text, never read as Markdown: a line that would start a heading, a list or a check
/// box has a no-break space after its first mark, and a line whose `*` or `_` would set bold or italic has
/// look-alikes of them.
pub fn literal_text(text: &str) -> String {
    text.lines()
        .map(|l| {
            let mut out = l.trim_end().to_string();
            let m = crate::mdline::parse_line(&out);
            if m.heading.is_some() || m.check.is_some() || m.bullet || m.number {
                let start = m.indent.len();
                if let Some(at) = out[start..].find(' ').map(|i| start + i) {
                    out.replace_range(at..at + 1, "\u{a0}");
                }
            }
            if crate::mdline::styled_chars(&out).len() != out.chars().count() || crate::mdline::strip_inline(&out) != out {
                out = out.replace('*', "\u{2217}").replace('_', "\u{ff3f}");
            }
            out
        })
        .collect::<Vec<_>>()
        .join("\n")
}
