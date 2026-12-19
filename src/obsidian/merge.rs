//! A sent note as an editable reMarkable notebook, and back; and joining edits made on both sides.
//!
//! A notebook's typed text holds headings, lists, check boxes, bold and italic. A note holds much more: tables,
//! images, embedded notes, code, callouts, maths. So a note is split into pieces, one per reMarkable line: a text line
//! goes to the reMarkable as it is, anything else is one stand-in line, such as
//! "{table 1: shown in the PDF, edit it in Obsidian}". When the text comes back, only the lines changed on the
//! reMarkable change in the note; every other line and every block behind a stand-in is put back exactly as it was.

use super::difflib::{self, Tag};
use super::mdline::{edited_line, key};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
    };
}
re!(FRONT_MATTER, r"(?s)\A---\n.*?\n---[ \t]*(?:\n|\z)");
re!(FENCE, r"^\s*(`{3,}|~{3,})");
re!(TABLE_ROW, r"^\s*\|.*\|\s*$");
re!(QUOTE, r"^\s*>");
re!(CALLOUT, r"^\s*>\s*\[![\w-]+\]");
re!(EMBED_ONLY, r"^\s*!\[\[([^\]|#]+)[^\]]*\]\]\s*$");
re!(IMAGE_ONLY, r"^\s*!\[[^\]]*\]\([^)]*\)\s*$");
re!(RULE, r"^\s*(?:(?:-\s*){3,}|(?:\*\s*){3,}|(?:_\s*){3,})$");
re!(HTML, r"^\s*</?[A-Za-z][^>]*>");
re!(FOOTNOTE, r"^\[\^[^\]]+\]:");
re!(STAND_IN, r"^\{([a-z][a-z ]*) (\d+): shown in the PDF, edit it in Obsidian\}$");

pub const IMAGE_EXT: [&str; 7] = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".bmp"];

fn stand_in(kind: &str, n: usize) -> String {
    format!("{{{kind} {n}: shown in the PDF, edit it in Obsidian}}")
}

#[derive(Clone, Debug)]
pub struct Piece {
    pub kind: String,
    pub lines: Vec<String>,
    pub remarkable: String,
}

/// (front matter, pieces, whether the note ends with a line break)
pub fn split(md: &str) -> (String, Vec<Piece>, bool) {
    let front = FRONT_MATTER.find(md).map(|m| m.as_str().to_string()).unwrap_or_default();
    let body = &md[front.len()..];
    let trailing = body.ends_with('\n');
    let body = if trailing { &body[..body.len() - 1] } else { body };
    let lines: Vec<&str> = body.split('\n').collect();
    let mut pieces = Vec::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut block = |kind: &str, chunk: &[&str], pieces: &mut Vec<Piece>| {
        let n = counts.entry(kind.to_string()).or_insert(0);
        *n += 1;
        pieces.push(Piece { kind: kind.into(), lines: chunk.iter().map(|s| s.to_string()).collect(), remarkable: stand_in(kind, *n) });
    };
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if let Some(f) = FENCE.captures(line) {
            let fence = f.get(1).unwrap().as_str();
            let mut j = i + 1;
            while j < lines.len() && !lines[j].trim().starts_with(fence) {
                j += 1;
            }
            block("code", &lines[i..(j + 1).min(lines.len())], &mut pieces);
            i = j + 1;
        } else if t.starts_with("$$") {
            let mut j = i;
            if !(t.ends_with("$$") && t.len() > 2) {
                j = i + 1;
                while j < lines.len() && !lines[j].trim().ends_with("$$") {
                    j += 1;
                }
            }
            block("maths", &lines[i..(j + 1).min(lines.len())], &mut pieces);
            i = j + 1;
        } else if t.starts_with("%%") {
            let mut j = i;
            if t.matches("%%").count() < 2 {
                j = i + 1;
                while j < lines.len() && !lines[j].contains("%%") {
                    j += 1;
                }
            }
            block("comment", &lines[i..(j + 1).min(lines.len())], &mut pieces);
            i = j + 1;
        } else if QUOTE.is_match(line) {
            let mut j = i;
            while j < lines.len() && QUOTE.is_match(lines[j]) {
                j += 1;
            }
            block(if CALLOUT.is_match(line) { "callout" } else { "quote" }, &lines[i..j], &mut pieces);
            i = j;
        } else if TABLE_ROW.is_match(line) && i + 1 < lines.len() && TABLE_ROW.is_match(lines[i + 1]) {
            let mut j = i;
            while j < lines.len() && TABLE_ROW.is_match(lines[j]) {
                j += 1;
            }
            block("table", &lines[i..j], &mut pieces);
            i = j;
        } else if let Some(c) = EMBED_ONLY.captures(line) {
            let target = c.get(1).unwrap().as_str().trim().to_lowercase();
            block(if IMAGE_EXT.iter().any(|e| target.ends_with(e)) { "image" } else { "embedded note" }, &lines[i..i + 1], &mut pieces);
            i += 1;
        } else if IMAGE_ONLY.is_match(line) {
            block("image", &lines[i..i + 1], &mut pieces);
            i += 1;
        } else if RULE.is_match(line) {
            block("rule", &lines[i..i + 1], &mut pieces);
            i += 1;
        } else if FOOTNOTE.is_match(line) {
            block("footnote", &lines[i..i + 1], &mut pieces);
            i += 1;
        } else if HTML.is_match(line) {
            block("html", &lines[i..i + 1], &mut pieces);
            i += 1;
        } else {
            pieces.push(Piece { kind: "text".into(), lines: vec![line.to_string()], remarkable: line.to_string() });
            i += 1;
        }
    }
    (front, pieces, trailing)
}

/// The note as the Markdown that goes into the reMarkable's text, one line per piece.
pub fn remarkable_text(md: &str) -> String {
    split(md).1.iter().map(|p| p.remarkable.as_str()).collect::<Vec<_>>().join("\n")
}

/// The note after an edit on the reMarkable. `shown` is the reMarkable's text for the note at the last look (one
/// line per piece), `edited` its text now. Returns None when nothing was edited.
pub fn merge(md: &str, shown: &str, edited: &str, fresh: bool) -> Result<Option<String>, String> {
    let (front, pieces, trailing) = split(md);
    // one line per piece, an empty line too: an empty note is one empty piece, shown as ""
    let mut shown_lines: Vec<&str> = if shown.is_empty() && pieces.len() != 1 { Vec::new() } else { shown.split('\n').collect() };
    let mut new_lines: Vec<&str> = if edited.is_empty() && shown_lines.len() != 1 { Vec::new() } else { edited.split('\n').collect() };
    // the reMarkable leaves out empty lines at the end of a page: they are the note's, and stay as they are
    let missing = pieces.len().saturating_sub(shown_lines.len());
    if missing > 0 && pieces[shown_lines.len()..].iter().all(|p| p.kind == "text" && p.remarkable.trim().is_empty()) {
        shown_lines.extend(std::iter::repeat_n("", missing));
        new_lines.extend(std::iter::repeat_n("", missing));
    }
    if shown_lines.len() != pieces.len() {
        return Err(format!("the note has {} pieces but the reMarkable page was built from {} lines", pieces.len(), shown_lines.len()));
    }
    let a: Vec<String> = shown_lines.iter().map(|l| key(l)).collect();
    let b: Vec<String> = new_lines.iter().map(|l| key(l)).collect();
    let blocks: HashMap<&str, &Piece> = pieces.iter().filter(|p| p.kind != "text").map(|p| (p.remarkable.as_str(), p)).collect();
    let present: HashSet<&str> = new_lines.iter().map(|l| l.trim()).filter(|l| blocks.contains_key(l)).collect();
    let mut placed: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    let mut changed = false;
    let original = |p: &Piece, out: &mut Vec<String>, placed: &mut HashSet<String>| {
        if p.kind != "text" && !placed.insert(p.remarkable.clone()) {
            return;
        }
        out.extend(p.lines.iter().cloned());
    };
    for (tag, i1, i2, j1, j2) in difflib::opcodes(&a, &b) {
        if tag == Tag::Equal {
            for k in 0..i2 - i1 {
                let (p, before, now) = (&pieces[i1 + k], shown_lines[i1 + k], new_lines[j1 + k]);
                if p.kind == "text" && edited_line(before, now, fresh) {
                    out.push(now.to_string());
                    changed = true;
                } else {
                    original(p, &mut out, &mut placed);
                }
            }
            continue;
        }
        changed = true;
        for line in &new_lines[j1..j2] {
            let name = line.trim();
            if let Some(p) = blocks.get(name) {
                original(p, &mut out, &mut placed);
            } else if !STAND_IN.is_match(name) {
                out.push(line.to_string());
            }
        }
        for p in &pieces[i1..i2] {
            if p.kind != "text" && !present.contains(p.remarkable.as_str()) {
                original(p, &mut out, &mut placed);
            }
        }
    }
    if !changed {
        return Ok(None);
    }
    let body = out.join("\n");
    let end = if trailing && !body.is_empty() { "\n" } else { "" };
    Ok(Some(format!("{front}{body}{end}")))
}

/// Joins two edits of the same text: `base` what both started from, `ours` the Obsidian side, `theirs` the
/// reMarkable's. Returns None when both changed the same place in different ways.
pub fn merge3(base: &str, ours: &str, theirs: &str, fresh: bool) -> Option<String> {
    let bl: Vec<&str> = base.split('\n').collect();
    let ol: Vec<&str> = ours.split('\n').collect();
    let tl: Vec<&str> = theirs.split('\n').collect();
    let kb: Vec<String> = bl.iter().map(|l| key(l)).collect();
    type Hunks = Vec<(usize, usize, Vec<String>)>;
    let hunks_of = |lines: &[&str]| -> (Hunks, HashMap<usize, usize>) {
        let kx: Vec<String> = lines.iter().map(|l| key(l)).collect();
        let mut hunks = Vec::new();
        let mut same = HashMap::new();
        for (tag, i1, i2, j1, j2) in difflib::opcodes(&kb, &kx) {
            if tag == Tag::Equal {
                for k in 0..i2 - i1 {
                    same.insert(i1 + k, j1 + k);
                }
            } else {
                hunks.push((i1, i2, lines[j1..j2].iter().map(|s| s.to_string()).collect()));
            }
        }
        (hunks, same)
    };
    let (ho, same_o) = hunks_of(&ol);
    let (ht, same_t) = hunks_of(&tl);
    let mut drop_o = HashSet::new();
    for (x, (a1, a2, ra)) in ho.iter().enumerate() {
        for (b1, b2, rb) in &ht {
            let (a1, a2, b1, b2) = (*a1, *a2, *b1, *b2);
            let touching = (a1 < b2 && b1 < a2) || (a1 == b1 && (a1 == a2 || b1 == b2)) || (a1 == a2 && b1 < a1 && a1 < b2) || (b1 == b2 && a1 < b1 && b1 < a2);
            if !touching {
                continue;
            }
            if (a1, a2) == (b1, b2) && ra.iter().map(|l| key(l)).eq(rb.iter().map(|l| key(l))) {
                drop_o.insert(x);
            } else {
                return None;
            }
        }
    }
    let mut hunks: Vec<&(usize, usize, Vec<String>)> = ho.iter().enumerate().filter(|(x, _)| !drop_o.contains(x)).map(|(_, h)| h).chain(ht.iter()).collect();
    // at one place, added lines come first
    hunks.sort_by_key(|h| (h.0, h.0 != h.1));
    let pick = |i: usize| -> String {
        let o = same_o.get(&i).map(|j| ol[*j]).unwrap_or(bl[i]);
        let t = same_t.get(&i).map(|j| tl[*j]).unwrap_or(bl[i]);
        if t != bl[i] && o == bl[i] && edited_line(bl[i], t, fresh) {
            t.to_string()
        } else {
            o.to_string()
        }
    };
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    for (start, end, lines) in hunks {
        while i < *start {
            out.push(pick(i));
            i += 1;
        }
        out.extend(lines.iter().cloned());
        i = i.max(*end);
    }
    while i < bl.len() {
        out.push(pick(i));
        i += 1;
    }
    Some(out.join("\n"))
}

#[cfg(test)]
mod tests {

    #[test]
    fn empty_lines_at_the_end_are_kept() {
        assert_eq!(merge("Hello\n\n", "Hello", "Hello", false), Ok(None));
        assert_eq!(merge("Hello\n\n", "Hello", "Hello world", false), Ok(Some("Hello world\n\n".into())));
        assert_eq!(merge("Hello\n\n\n", "Hello", "Hi", false), Ok(Some("Hi\n\n\n".into())));
    }

    #[test]
    fn an_empty_note_is_one_empty_line() {
        assert_eq!(merge("", "", "", false), Ok(None));
        assert_eq!(merge("", "", "Hello", false), Ok(Some("Hello".into())));
    }

    use super::*;

    const NOTE: &str = "---\ntags: [a]\n---\n# Trip\nPack **bags**\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```\ncode\n```\n![[photo.png]]\nEnd\n";

    #[test]
    fn a_note_in_pieces() {
        let text = remarkable_text(NOTE);
        assert_eq!(
            text,
            "# Trip\nPack **bags**\n\n{table 1: shown in the PDF, edit it in Obsidian}\n\n{code 1: shown in the PDF, edit it in Obsidian}\n{image 1: shown in the PDF, edit it in Obsidian}\nEnd"
        );
        // nothing changed: nothing to merge
        assert_eq!(merge(NOTE, &text, &text, true).unwrap(), None);
        // a word changed on the reMarkable: only that line changes, the blocks stay
        let edited = text.replace("End", "The end");
        let got = merge(NOTE, &text, &edited, true).unwrap().unwrap();
        assert_eq!(got, NOTE.replace("End", "The end"));
        // a stand-in deleted on the reMarkable keeps its block
        let edited = text.replace("{code 1: shown in the PDF, edit it in Obsidian}\n", "");
        assert!(merge(NOTE, &text, &edited, true).unwrap().unwrap().contains("```\ncode\n```"));
        // bold dropped by the reMarkable right after a write is not an edit; bold added is
        assert_eq!(merge(NOTE, &text, &text.replace("**bags**", "bags"), true).unwrap(), None);
        assert!(merge(NOTE, &text, &text.replace("End", "**End**"), true).unwrap().unwrap().contains("**End**"));
    }

    #[test]
    fn edits_in_different_places_join() {
        let base = "a\nb\nc\nd";
        assert_eq!(merge3(base, "a\nB2\nc\nd", "a\nb\nc\nD2", true).as_deref(), Some("a\nB2\nc\nD2"));
        // the same line changed both ways: a conflict
        assert_eq!(merge3(base, "a\nX\nc\nd", "a\nY\nc\nd", true), None);
        // the same change on both sides is one change
        assert_eq!(merge3(base, "a\nX\nc\nd", "a\nX\nc\nd", true).as_deref(), Some("a\nX\nc\nd"));
        // lines added at the end on one side
        assert_eq!(merge3(base, "a\nb\nc\nd\ne", base, true).as_deref(), Some("a\nb\nc\nd\ne"));
    }
}

#[cfg(test)]
mod compare {
    /// RM_XC_MERGE=<json [[base, ours, theirs], ...]>: prints merge3 and merge of each, for a comparison with
    /// rmObsidian's Python.
    #[test]
    #[ignore]
    fn merges_for_comparison() {
        let Ok(path) = std::env::var("RM_XC_MERGE") else { return };
        let cases: Vec<(String, String, String)> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        for (b, o, t) in cases {
            let m3 = super::merge3(&b, &o, &t, true);
            let shown = super::remarkable_text(&b);
            let m = super::merge(&b, &shown, &t, true).ok().flatten();
            println!("XC {}", serde_json::json!([m3, m]));
        }
    }
}
