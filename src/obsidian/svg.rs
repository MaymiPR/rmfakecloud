//! A notebook page as an SVG image for Obsidian: the PDF exporter draws the page (template, typed text, ink with the
//! same pen models) and its drawing is written out as SVG, so a page looks the same in the vault as in an exported
//! PDF. Pencil grain is shown as lighter ink.

use rmapi::export::Paper;
use rmapi::lines::Page;
use anyhow::Result;
use std::fmt::Write;

/// The page's image, and whether anything is drawn on it (ink or typed text).
pub fn page_svg(rm: Option<&[u8]>, template: &str, document_paper: Option<Paper>) -> Result<(String, bool)> {
    let page: Option<Page> = match rm.map(rmapi::lines::parse).transpose() {
        Ok(p) => p,
        // a page in a format that is not read is shown blank, a broken one is an error
        Err(e) if rm.and_then(rmapi::lines::version).is_some_and(|v| !matches!(v, 3 | 5 | 6)) => {
            tracing::debug!("page not drawn: {e}");
            None
        }
        Err(e) => return Err(e.into()),
    };
    let drawn = page.as_ref().is_some_and(|p| !p.lines.is_empty() || !p.text.is_empty() || !p.rects.is_empty());
    let paper = crate::pages::paper_of(page.as_ref(), document_paper);
    let (w, h, ops) = crate::pages::sheet_ops(template, paper, page.as_ref(), false);
    Ok((to_svg(w, h, &ops), drawn))
}

#[derive(Clone)]
struct Gs {
    ctm: [f64; 6],
    stroke: (f64, f64, f64),
    fill: (f64, f64, f64),
    width: f64,
    cap: u8,
    join: u8,
    stroke_alpha: f64,
    fill_alpha: f64,
    grain: Option<usize>,
}

fn mul(m: [f64; 6], n: [f64; 6]) -> [f64; 6] {
    // m then n (PDF: the new matrix is m × n)
    [
        m[0] * n[0] + m[1] * n[2],
        m[0] * n[1] + m[1] * n[3],
        m[2] * n[0] + m[3] * n[2],
        m[2] * n[1] + m[3] * n[3],
        m[4] * n[0] + m[5] * n[2] + n[4],
        m[4] * n[1] + m[5] * n[3] + n[5],
    ]
}

fn rgb(c: (f64, f64, f64)) -> String {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c.0), b(c.1), b(c.2))
}

fn win_ansi(hex: &str) -> String {
    let bytes = hex::decode(hex.trim_start_matches('<').trim_end_matches('>')).unwrap_or_default();
    bytes
        .into_iter()
        .map(|b| match b {
            0x80 => '€',
            0x85 => '…',
            0x91 => '‘',
            0x92 => '’',
            0x93 => '“',
            0x94 => '”',
            0x95 => '•',
            0x96 => '–',
            0x97 => '—',
            b => b as char,
        })
        .collect()
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The opacity a graphics state of the exporter's (`/RmHighlight`) is drawn with, None for a name this does not know.
/// A highlighter's Darken blend is imitated by a see-through colour.
pub fn gs_alpha(name: &str) -> Option<f64> {
    match name {
        "/RmInk" => Some(1.0),
        "/RmHighlight" => Some(0.4),
        "/RmShade" | "/RmOver" => Some(0.25),
        name if name.starts_with("/RmA") => name[4..].parse::<f64>().ok().filter(|k| (1.0..=16.0).contains(k)).map(|k| k / 16.0),
        _ => None,
    }
}

/// Content stream operators (as the exporter writes them) as an SVG document of `w` x `h` points.
pub fn to_svg(w: f64, h: f64, ops: &str) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.2} {h:.2}" width="{:.0}" height="{:.0}"><rect width="{w:.2}" height="{h:.2}" fill="white"/><g transform="matrix(1 0 0 -1 0 {h:.2})">"#,
        w * 4.0 / 3.0,
        h * 4.0 / 3.0
    );
    let mut gs = Gs { ctm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], stroke: (0.0, 0.0, 0.0), fill: (0.0, 0.0, 0.0), width: 1.0, cap: 0, join: 0, stroke_alpha: 1.0, fill_alpha: 1.0, grain: None };
    let mut stack: Vec<Gs> = Vec::new();
    let mut operands: Vec<&str> = Vec::new();
    let mut path = String::new();
    let mut in_text = false;
    let (mut font_size, mut render_mode, mut tm) = (12.0f64, 0u8, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let num = |s: &str| s.parse::<f64>().unwrap_or(0.0);
    let emit = |out: &mut String, path: &str, gs: &Gs, fill: bool, stroke: bool| {
        if path.is_empty() {
            return;
        }
        let mut a = String::new();
        if gs.ctm != [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] {
            let m = gs.ctm;
            let _ = write!(a, r#" transform="matrix({:.5} {:.5} {:.5} {:.5} {:.2} {:.2})""#, m[0], m[1], m[2], m[3], m[4], m[5]);
        }
        if fill {
            let _ = write!(a, r#" fill="{}""#, rgb(gs.fill));
            if gs.fill_alpha < 1.0 {
                let _ = write!(a, r#" fill-opacity="{:.3}""#, gs.fill_alpha);
            }
        } else {
            a.push_str(r#" fill="none""#);
        }
        if stroke {
            let grain = gs.grain.map(|g| [0.55, 0.72, 0.88][g.min(2)]).unwrap_or(1.0);
            let _ = write!(a, r#" stroke="{}" stroke-width="{:.3}""#, rgb(gs.stroke), gs.width);
            if gs.stroke_alpha * grain < 1.0 {
                let _ = write!(a, r#" stroke-opacity="{:.3}""#, gs.stroke_alpha * grain);
            }
            a.push_str(match gs.cap {
                1 => r#" stroke-linecap="round""#,
                2 => r#" stroke-linecap="square""#,
                _ => "",
            });
            a.push_str(match gs.join {
                1 => r#" stroke-linejoin="round""#,
                2 => r#" stroke-linejoin="bevel""#,
                _ => "",
            });
        }
        let _ = write!(out, r#"<path d="{}"{a}/>"#, path.trim());
    };
    for tok in ops.split_ascii_whitespace() {
        let is_operand = tok.starts_with('/') || tok.starts_with('<') || tok.parse::<f64>().is_ok();
        if is_operand {
            operands.push(tok);
            continue;
        }
        let o = &operands;
        let n = |k: usize| o.get(k).map(|s| num(s)).unwrap_or(0.0);
        match tok {
            "q" => stack.push(gs.clone()),
            "Q" => {
                if let Some(g) = stack.pop() {
                    gs = g;
                }
            }
            "cm" => gs.ctm = mul([n(0), n(1), n(2), n(3), n(4), n(5)], gs.ctm),
            "w" => gs.width = n(0),
            "J" => gs.cap = n(0) as u8,
            "j" => gs.join = n(0) as u8,
            "gs" => {
                let name = o.first().copied().unwrap_or("");
                let a = gs_alpha(name).unwrap_or_else(|| {
                    tracing::warn!("a page image: the graphics state {name} is not known here, drawn opaque");
                    1.0
                });
                gs.stroke_alpha = a;
                gs.fill_alpha = a;
            }
            "RG" | "SC" => {
                gs.stroke = (n(0), n(1), n(2));
                gs.grain = None;
            }
            "SCN" => {
                gs.stroke = (n(0), n(1), n(2));
                gs.grain = o.get(3).and_then(|p| p.strip_prefix("/RmG")).and_then(|g| g.parse().ok());
            }
            "rg" | "sc" => gs.fill = (n(0), n(1), n(2)),
            "CS" | "cs" => {}
            "m" => {
                let _ = write!(path, "M{} {}", o.first().unwrap_or(&"0"), o.get(1).unwrap_or(&"0"));
            }
            "l" => {
                let _ = write!(path, "L{} {}", o.first().unwrap_or(&"0"), o.get(1).unwrap_or(&"0"));
            }
            "c" if o.len() >= 6 => {
                let _ = write!(path, "C{} {} {} {} {} {}", o[0], o[1], o[2], o[3], o[4], o[5]);
            }
            "h" => path.push('Z'),
            "re" => {
                let _ = write!(path, "M{:.2} {:.2}h{:.2}v{:.2}h{:.2}Z", n(0), n(1), n(2), n(3), -n(2));
            }
            "S" => {
                emit(&mut out, &path, &gs, false, true);
                path.clear();
            }
            "f" | "f*" => {
                emit(&mut out, &path, &gs, true, false);
                path.clear();
            }
            "B" | "B*" => {
                emit(&mut out, &path, &gs, true, true);
                path.clear();
            }
            "n" => path.clear(),
            "BT" => {
                in_text = true;
                tm = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
            }
            "ET" => in_text = false,
            "Tf" => font_size = n(1),
            "Tr" => render_mode = n(0) as u8,
            "Tm" => tm = [n(0), n(1), n(2), n(3), n(4), n(5)],
            "Tj" if in_text && render_mode != 3 => {
                let text = win_ansi(o.first().unwrap_or(&"<>"));
                let m = mul(tm, gs.ctm);
                let _ = write!(
                    out,
                    r#"<text transform="matrix({:.5} {:.5} {:.5} {:.5} {:.2} {:.2})" font-family="Helvetica, Arial, sans-serif" font-size="{font_size:.2}" fill="{}"{}>{}</text>"#,
                    m[0],
                    m[1],
                    -m[2],
                    -m[3],
                    m[4],
                    m[5],
                    rgb(gs.fill),
                    if gs.fill_alpha < 1.0 { format!(r#" fill-opacity="{:.3}""#, gs.fill_alpha) } else { String::new() },
                    esc(&text)
                );
            }
            _ => {}
        }
        operands.clear();
    }
    out.push_str("</g></svg>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_with_ink_and_text() {
        let raw = std::fs::read(format!("{}/tests/fixtures/rm6/writing_tools_with_text.rm", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let (svg, drawn) = page_svg(Some(&raw), "P Lines medium", None).unwrap();
        assert!(drawn);
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert!(svg.matches("<path").count() > 100, "{}", &svg[..400]);
        // a blank page is white with its template
        let (blank, drawn) = page_svg(None, "P Grid small", None).unwrap();
        assert!(!drawn && blank.contains("<path"));
        let (plain, _) = page_svg(None, "Blank", None).unwrap();
        assert!(!plain.contains("<path"));
    }

    #[test]
    fn operators() {
        let svg = to_svg(100.0, 50.0, "q 1 0 0 1 RG 2 w 1 J 0 0 m 10 10 l S Q /RmHighlight gs 0 0 1 rg 0 0 5 5 re f");
        assert!(svg.contains(r##"<path d="M0 0L10 10" fill="none" stroke="#ff0000" stroke-width="2.000" stroke-linecap="round"/>"##), "{svg}");
        assert!(svg.contains(r##"fill="#0000ff" fill-opacity="0.400""##), "{svg}");
    }
}

#[cfg(test)]
mod graphics_states {
    /// Every graphics state the exporter defines is known here, so none is drawn opaque by mistake: a highlighter of
    /// colour id 8 (`/RmOver`) came out solid black when it was new.
    #[test]
    fn every_graphics_state_of_the_exporter_is_known() {
        let raw = std::fs::read(format!("{}/tests/fixtures/rm6/writing_tools.rm", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let (id, pid) = ("d0000000-0000-4000-8000-000000000000", "e0000000-0000-4000-8000-000000000000");
        let content = serde_json::json!({"fileType": "notebook", "formatVersion": 2, "cPages": {"pages": [{"id": pid, "idx": {"timestamp": "1:2", "value": "ba"}}]}});
        let files: std::collections::HashMap<String, Vec<u8>> = [(format!("{id}.content"), content.to_string().into_bytes()), (format!("{id}/{pid}.rm"), raw)].into_iter().collect();
        let pdf = crate::pages::render_pdf(&rmapi::export::Archive::from_files(&files)).unwrap();
        let doc = lopdf::Document::load_mem(&pdf).unwrap();
        let mut names = Vec::new();
        for page in doc.get_pages().values() {
            let (res, ids) = doc.get_page_resources(*page).unwrap();
            let dicts = res.into_iter().cloned().chain(ids.into_iter().filter_map(|i| doc.get_dictionary(i).ok().cloned()));
            for d in dicts {
                let Ok(gs) = d.get(b"ExtGState") else { continue };
                let gs = match gs {
                    lopdf::Object::Reference(r) => doc.get_dictionary(*r).unwrap().clone(),
                    o => o.as_dict().unwrap().clone(),
                };
                names.extend(gs.iter().map(|(k, _)| format!("/{}", String::from_utf8_lossy(k))));
            }
        }
        assert!(names.contains(&"/RmOver".to_string()), "the exporter's states: {names:?}");
        let unknown: Vec<&String> = names.iter().filter(|n| super::gs_alpha(n).is_none()).collect();
        assert!(unknown.is_empty(), "graphics states the page images do not know: {unknown:?}");
        assert_eq!(super::gs_alpha("/RmOver"), Some(0.25));
    }
}

#[cfg(test)]
mod look {
    /// RM_SVG_OUT=<folder>: writes a few fixture pages as SVG to look at.
    #[test]
    #[ignore]
    fn write_samples() {
        let Ok(dir) = std::env::var("RM_SVG_OUT") else { return };
        for (name, template) in [("writing_tools_with_text", "P Lines medium"), ("move_lists", "Blank"), ("keyboard-checkboxes-and-bullets", "P Dots S")] {
            let raw = std::fs::read(format!("{}/tests/fixtures/rm6/{name}.rm", env!("CARGO_MANIFEST_DIR"))).unwrap();
            std::fs::write(format!("{dir}/{name}.svg"), super::page_svg(Some(&raw), template, None).unwrap().0).unwrap();
        }
    }

    /// RM_TEST_SVG_OUT=<file>: a page with wrapped paragraphs, to look at.
    #[test]
    #[ignore]
    fn wrapped_paragraphs() {
        let Ok(out) = std::env::var("RM_TEST_SVG_OUT") else { return };
        let md = "Create an ios app that track workouts for between two people\nPeer to Peer\nEnd to End encryption\nPhotos for evidence or a less intrusive way for evidence.\nGuided workouts. Like the app I use to use";
        let page = super::super::rmtext::page_with_text(md, &uuid::Uuid::new_v4()).unwrap();
        let (svg, _) = super::page_svg(Some(&page), "Blank", Some(rmapi::export::Paper::of(954.0, 1696.0))).unwrap();
        std::fs::write(out, svg).unwrap();
    }
}

