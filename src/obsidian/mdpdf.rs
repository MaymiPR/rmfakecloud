//! An Obsidian note as a PDF sized for a reMarkable Paper Pro Move: the page is the size of its screen
//! (91.8 x 163.2 mm), so the PDF opens at 100% with nothing to zoom. A port of rMObsidian's md_pdf.py: the same
//! Obsidian syntax is understood and the same layout is drawn, here directly as PDF.
//!
//! - front matter and `%% comments %%` are dropped; a single line break is a line break, as Obsidian shows it
//! - `![[image.png|300]]` and `![alt](image.png)`: the image, found anywhere in the vault
//! - `![[Other note]]`, `![[Other note#Heading]]`, `![[Other note#^id]]`: that text in a marked block (two levels deep)
//! - `[[Note|label]]`: the label; `==highlight==`; `#tag` as a small label; callouts in their type's colour
//! - check boxes, tables, footnotes, strikethrough, code with colours, maths written with Unicode symbols
//! - Mermaid, Dataview and other plugin blocks stay as written, under a small label
//!
//! Letters are drawn as outlines, each one once per document and reused, with an invisible copy of the text on top
//! so the reMarkable can search it: in the faces typed text on the reMarkable is set in (`crate::pages::fonts`), the
//! owner's own reMarkable Sans and Serif Small from the fonts folder when it has them, else the free IBM Plex Sans and
//! Noto Serif, so a note's PDF and its notebook look alike. Code is set in the PDF standard font Courier.

use rmapi::fonts::{Face, Fonts};
use anyhow::Result;
use lopdf::{dictionary, Dictionary, Document, Object, Stream};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag as MdTag, TagEnd};
use regex::Regex;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::LazyLock;

const MM: f32 = 72.0 / 25.4;
const PAGE_W: f32 = 91.8 * MM;
const PAGE_H: f32 = 163.2 * MM;
const MARGIN_TOP: f32 = 6.0 * MM;
const MARGIN_RIGHT: f32 = 5.0 * MM;
const MARGIN_BOTTOM: f32 = 7.0 * MM;
const MARGIN_LEFT: f32 = 5.0 * MM;
const LINE: f32 = 1.38;
const EMBED_DEPTH: usize = 2;

type Rgb = (f32, f32, f32);
const BLACK: Rgb = (0.0, 0.0, 0.0);

fn hex(c: &str) -> Rgb {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0);
    (((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0)
}

/// Callout types in Obsidian's own groups: border and title colour, background.
fn callout_colours(kind: &str) -> (Rgb, Rgb) {
    let (c, t) = match kind {
        "abstract" | "summary" | "tldr" => ("#0f8f8f", "#e3f4f4"),
        "tip" | "hint" | "important" | "success" | "check" | "done" => ("#2e8b3d", "#e6f4e8"),
        "question" | "help" | "faq" => ("#b07a00", "#fbf1d8"),
        "warning" | "caution" | "attention" => ("#c8600a", "#fdebd9"),
        "failure" | "fail" | "missing" | "danger" | "error" | "bug" => ("#c0322b", "#fbe6e4"),
        "example" => ("#7a4fc0", "#efe8fa"),
        "quote" | "cite" => ("#666666", "#eeeeee"),
        _ => ("#2f6fbd", "#e8f0fa"),
    };
    (hex(c), hex(t))
}

const PLUGIN_BLOCKS: [&str; 6] = ["mermaid", "dataview", "dataviewjs", "tasks", "query", "excalidraw"];
pub const IMAGE_EXT: [&str; 7] = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".bmp"];

/// Body text in points for the "text size" setting.
pub fn body_size(text_size: &str) -> f32 {
    match text_size {
        "small" => 8.0,
        "large" => 10.5,
        _ => 9.0,
    }
}

// ================================================================== Obsidian syntax

/// The vault as the converter sees it: every file's path, and the contents of the files fetched so far.
pub struct Files<'a> {
    pub paths: &'a [String],
    pub data: &'a HashMap<String, Vec<u8>>,
}

impl Files<'_> {
    /// A vault file by name, as Obsidian finds it: the exact path first, then a file of that name anywhere (the
    /// shortest path wins).
    pub fn find(&self, name: &str) -> Option<String> {
        let name = name.trim().trim_start_matches('/');
        if self.paths.iter().any(|p| p == name) {
            return Some(name.to_string());
        }
        let base = name.rsplit('/').next().unwrap_or(name);
        let mut hits: Vec<&String> = self
            .paths
            .iter()
            .filter(|p| p.rsplit('/').next() == Some(base) && !p.split('/').any(|c| c.starts_with('.')))
            .collect();
        hits.sort_by_key(|p| (p.matches('/').count(), p.len()));
        hits.first().map(|p| p.to_string())
    }
}

/// What the converter made of a note: Markdown with markers for what Markdown has no words for, and what they
/// stand for.
#[derive(Default)]
pub struct Prepared {
    pub markdown: String,
    /// image files (vault path) and their width in mm when given
    images: Vec<(String, Option<f32>)>,
    /// embedded notes: title, prepared text
    embeds: Vec<(String, String)>,
    maths: Vec<String>,
    /// the vault files the note shows (to notice when one changes)
    pub used: Vec<String>,
    /// files that are needed but were not fetched yet
    pub wanted: Vec<String>,
}

const IMG_OPEN: char = '\u{E100}';
const IMG_CLOSE: char = '\u{E101}';
const EMBED_OPEN: char = '\u{E102}';
const EMBED_CLOSE: char = '\u{E103}';
const MARK_OPEN: char = '\u{E104}';
const MARK_CLOSE: char = '\u{E105}';
const TAG_OPEN: char = '\u{E106}';
const TAG_CLOSE: char = '\u{E107}';
const CALLOUT_OPEN: char = '\u{E108}';
const CALLOUT_CLOSE: char = '\u{E109}';
const MATH_OPEN: char = '\u{E10A}';
const MATH_CLOSE: char = '\u{E10B}';
const MATHBLOCK_OPEN: char = '\u{E10C}';
const MATHBLOCK_CLOSE: char = '\u{E10D}';
const PARK: char = '\u{E10F}';

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
    };
}
re!(FRONT_MATTER, r"(?s)\A---\n.*?\n---\n");
re!(COMMENT, r"(?s)%%.*?%%");
re!(INLINE_CODE, r"`[^`\n]+`");
re!(MATH_BLOCK, r"(?s)\$\$(.+?)\$\$");
re!(EMBED, r"!\[\[([^\]|#]+)(?:#([^\]|]*))?(?:\|([^\]]*))?\]\]");
re!(MD_IMAGE, r#"!\[([^\]]*)\]\(\s*<?([^)>\s]+)>?(?:\s+"[^"]*")?\s*\)"#);
re!(WIKILINK, r"\[\[([^\]|#]+)(?:#[^\]|]*)?(?:\|([^\]]*))?\]\]");
re!(BLOCK_ID, r"(?m)[ \t]+\^[\w-]+[ \t]*$");
re!(HEADING, r"^(#{1,6})[ \t]+(.*?)[ \t]*#*[ \t]*$");
re!(CALLOUT, r"(?m)^((?:>[ \t]*)+)\[!([\w-]+)\][+-]?[ \t]*(.*)$");
re!(PARKED, "\u{E10F}(\\d+)\u{E10F}");
re!(SCHEME, r"(?i)^[a-z][a-z0-9+.-]*:");

/// Fenced code blocks (a fence at the start of a line, closed by the same fence alone on its line).
fn fences(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut pos = 0;
    let lines: Vec<(usize, &str)> = text.split_inclusive('\n').map(|l| {
        let at = pos;
        pos += l.len();
        (at, l)
    }).collect();
    let mut i = 0;
    while i < lines.len() {
        let (at, l) = lines[i];
        let fence: String = l.chars().take_while(|c| *c == '`').collect::<String>();
        let fence = if fence.len() >= 3 { fence } else { l.chars().take_while(|c| *c == '~').collect() };
        if fence.len() >= 3 && l.ends_with('\n') {
            if let Some(j) = (i + 1..lines.len()).find(|j| {
                let t = lines[*j].1.trim_end_matches('\n');
                t.starts_with(&fence) && t[fence.len()..].trim_matches([' ', '\t']).is_empty()
            }) {
                let end = lines[j].0 + lines[j].1.trim_end_matches('\n').len();
                out.push((at, end));
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// `$x$` maths: not after a backslash, `$` or a letter, no space just inside, not before a letter or `$`.
fn inline_maths(text: &str) -> Vec<(usize, usize)> {
    let c: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if c[i].1 == '$' {
            let before_ok = i == 0 || !(c[i - 1].1 == '\\' || c[i - 1].1 == '$' || c[i - 1].1.is_alphanumeric() || c[i - 1].1 == '_');
            let after_ok = i + 1 < c.len() && !c[i + 1].1.is_whitespace() && c[i + 1].1 != '$';
            if before_ok && after_ok {
                let mut j = i + 2;
                while j < c.len() && c[j].1 != '\n' {
                    if c[j].1 == '$' && !c[j - 1].1.is_whitespace() && c[j - 1].1 != '\\' {
                        let next_ok = j + 1 >= c.len() || !(c[j + 1].1.is_alphanumeric() || c[j + 1].1 == '_' || c[j + 1].1 == '$');
                        if next_ok {
                            out.push((c[i].0, c[j].0 + 1));
                            i = j;
                        }
                        break;
                    }
                    j += 1;
                }
            }
        }
        i += 1;
    }
    out
}

/// `==text==`, no space just inside.
fn highlights(line: &str) -> String {
    let c: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    'scan: while i < c.len() {
        if i + 2 < c.len() && c[i] == '=' && c[i + 1] == '=' && !c[i + 2].is_whitespace() {
            let mut j = i + 3;
            while j + 1 < c.len() {
                if c[j] == '=' && c[j + 1] == '=' && !c[j - 1].is_whitespace() {
                    out.push(MARK_OPEN);
                    out.extend(&c[i + 2..j]);
                    out.push(MARK_CLOSE);
                    i = j + 2;
                    continue 'scan;
                }
                j += 1;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// `#tag`: not after a letter, `/`, `&` or `#`; starts with a letter or `_`.
fn tags(line: &str) -> String {
    let c: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let prev_ok = i == 0 || !(c[i - 1].is_alphanumeric() || matches!(c[i - 1], '_' | '/' | '&' | '#'));
        if c[i] == '#' && prev_ok && i + 1 < c.len() && (c[i + 1].is_alphabetic() || c[i + 1] == '_') {
            let mut j = i + 1;
            while j < c.len() && (c[j].is_alphanumeric() || matches!(c[j], '_' | '/' | '-')) {
                j += 1;
            }
            out.push(TAG_OPEN);
            out.extend(&c[i..j]);
            out.push(TAG_CLOSE);
            i = j;
            continue;
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// The part of a note `![[Note#anchor]]` shows: a heading with everything under it, or the block marked `^id`.
pub fn section_of(text: &str, anchor: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    if anchor.starts_with('^') {
        let re = Regex::new(&format!(r"(^|\s){}\s*$", regex::escape(anchor))).unwrap();
        if let Some(k) = lines.iter().position(|l| re.is_match(l)) {
            let mut a = k;
            while a > 0 && !lines[a - 1].trim().is_empty() {
                a -= 1;
            }
            return lines[a..=k].join("\n");
        }
        return text.to_string();
    }
    let want = anchor.trim().to_lowercase();
    for (k, line) in lines.iter().enumerate() {
        if let Some(m) = HEADING.captures(line) {
            if m[2].trim().to_lowercase() == want {
                let level = m[1].len();
                let end = (k + 1..lines.len()).find(|j| HEADING.captures(lines[*j]).is_some_and(|h| h[1].len() <= level)).unwrap_or(lines.len());
                return lines[k..end].join("\n");
            }
        }
    }
    text.to_string()
}

fn ext_of(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or(name);
    base.rfind('.').map(|i| base[i..].to_lowercase()).unwrap_or_default()
}

fn stem(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or(name);
    match base.rfind('.') {
        Some(i) if i > 0 => base[..i].to_string(),
        _ => base.to_string(),
    }
}

/// Obsidian syntax as Markdown with markers. `note_dir` is the note's folder in the vault ("" at the top).
pub fn prepare(text: &str, files: &Files, note_dir: &str) -> Prepared {
    let mut p = Prepared::default();
    p.markdown = prepare_into(text, files, note_dir, 0, &mut p);
    p
}

fn prepare_into(text: &str, files: &Files, note_dir: &str, depth: usize, p: &mut Prepared) -> String {
    let text = FRONT_MATTER.replace(text, "").to_string();
    let text = COMMENT.replace_all(&text, "").to_string();
    // code is parked first, so nothing below changes what is inside it
    let mut kept: Vec<String> = Vec::new();
    let park = |s: &str, kept: &mut Vec<String>| {
        kept.push(s.to_string());
        format!("{PARK}{}{PARK}", kept.len() - 1)
    };
    let mut parked = String::new();
    let mut last = 0;
    for (a, b) in fences(&text) {
        parked.push_str(&text[last..a]);
        parked.push_str(&park(&text[a..b], &mut kept));
        last = b;
    }
    parked.push_str(&text[last..]);
    let text = INLINE_CODE.replace_all(&parked, |m: &regex::Captures| park(&m[0], &mut kept)).to_string();
    let text = MATH_BLOCK
        .replace_all(&text, |m: &regex::Captures| {
            p.maths.push(m[1].to_string());
            park(&format!("\n\n{MATHBLOCK_OPEN}{}{MATHBLOCK_CLOSE}\n\n", p.maths.len() - 1), &mut kept)
        })
        .to_string();
    let mut out = String::new();
    let mut last = 0;
    for (a, b) in inline_maths(&text) {
        out.push_str(&text[last..a]);
        p.maths.push(text[a + 1..b - 1].to_string());
        out.push_str(&park(&format!("{MATH_OPEN}{}{MATH_CLOSE}", p.maths.len() - 1), &mut kept));
        last = b;
    }
    out.push_str(&text[last..]);
    let text = out;

    let image = |p: &mut Prepared, path: String, size: Option<&str>| -> String {
        p.used.push(path.clone());
        if !files.data.contains_key(&path) {
            p.wanted.push(path.clone());
        }
        let width = size.and_then(|s| s.split('x').next()).and_then(|px| px.trim().parse::<f32>().ok()).map(|px| px / 4.0);
        p.images.push((path, width));
        format!("{IMG_OPEN}{}{IMG_CLOSE}", p.images.len() - 1)
    };
    let text = EMBED
        .replace_all(&text, |m: &regex::Captures| {
            let target = m[1].trim().to_string();
            let anchor = m.get(2).map(|a| a.as_str().to_string());
            let size = m.get(3).map(|s| s.as_str().to_string());
            if IMAGE_EXT.contains(&ext_of(&target).as_str()) {
                return match files.find(&target) {
                    Some(f) => image(p, f, size.as_deref()),
                    None => format!("*(missing image: {target})*"),
                };
            }
            let name = if ext_of(&target).is_empty() { format!("{target}.md") } else { target.clone() };
            let found = files.find(&name);
            match found {
                Some(f) if f.ends_with(".md") && depth < EMBED_DEPTH => {
                    p.used.push(f.clone());
                    let Some(data) = files.data.get(&f) else {
                        p.wanted.push(f.clone());
                        return format!("*{}*", stem(&target));
                    };
                    let mut inner = FRONT_MATTER.replace(&String::from_utf8_lossy(data), "").to_string();
                    if let Some(a) = &anchor {
                        inner = section_of(&inner, a);
                    }
                    let dir = f.rsplit_once('/').map(|x| x.0).unwrap_or("").to_string();
                    let inner = prepare_into(&inner, files, &dir, depth + 1, p);
                    let label = match &anchor {
                        Some(a) if !a.starts_with('^') => format!("{} > {a}", stem(&f)),
                        _ => stem(&f),
                    };
                    p.embeds.push((label, inner));
                    format!("\n\n{EMBED_OPEN}{}{EMBED_CLOSE}\n\n", p.embeds.len() - 1)
                }
                _ => format!("*{}*", stem(&target)),
            }
        })
        .to_string();
    let text = MD_IMAGE
        .replace_all(&text, |m: &regex::Captures| {
            let target = urlencoding::decode(&m[2]).map(|s| s.into_owned()).unwrap_or_else(|_| m[2].to_string());
            if SCHEME.is_match(&target) {
                return m[0].to_string();
            }
            let alt = m[1].to_string();
            let size = alt.split_once('|').map(|x| x.1.to_string());
            let local = if note_dir.is_empty() { target.clone() } else { format!("{note_dir}/{target}") };
            let found = if files.paths.contains(&local) { Some(local) } else { files.find(&target) };
            match found {
                Some(f) => image(p, f, size.as_deref()),
                None => format!("*(missing image: {target})*"),
            }
        })
        .to_string();
    let text = WIKILINK.replace_all(&text, |m: &regex::Captures| m.get(2).map(|l| l.as_str().to_string()).unwrap_or_else(|| stem(&m[1]))).to_string();
    let text = BLOCK_ID.replace_all(&text, "").to_string();
    let text: String = text
        .split('\n')
        .map(|line| {
            let line = highlights(line);
            if HEADING.is_match(&line) || line.contains(IMG_OPEN) || line.contains(EMBED_OPEN) {
                line
            } else {
                tags(&line)
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let text = CALLOUT
        .replace_all(&text, |m: &regex::Captures| {
            let kind = m[2].to_lowercase();
            let title = if m[3].trim().is_empty() {
                let k = m[2].replace('-', " ");
                let mut c = k.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()).unwrap_or_default()
            } else {
                m[3].to_string()
            };
            format!("{}{CALLOUT_OPEN}{kind}|{title}{CALLOUT_CLOSE}", &m[1])
        })
        .to_string();
    let mut text = text;
    for _ in 0..3 {
        text = PARKED.replace_all(&text, |m: &regex::Captures| kept[m[1].parse::<usize>().unwrap()].clone()).to_string();
    }
    text
}

// ================================================================== the document as blocks

#[derive(Clone, Debug, Default, PartialEq)]
struct Look {
    bold: bool,
    italic: bool,
    code: bool,
    strike: bool,
    mark: bool,
    tag: bool,
    sup: bool,
}

#[derive(Clone, Debug)]
enum Inline {
    Text(String, Look),
    Break,
    Image(usize),
    Math(String),
    Box(bool),
}

#[derive(Clone, Debug)]
enum Block {
    Para(Vec<Inline>),
    Heading(u8, Vec<Inline>),
    List { start: Option<u64>, items: Vec<(Option<bool>, Vec<Block>)> },
    Quote { callout: Option<(String, String)>, blocks: Vec<Block> },
    Code { lang: String, text: String },
    Table { aligns: Vec<Alignment>, rows: Vec<Vec<Vec<Inline>>> },
    Rule,
    Embed(usize),
    Maths(String),
    Footnotes(Vec<(String, Vec<Block>)>),
}

fn parse(md: &str) -> Vec<Block> {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES;
    let events: Vec<Event> = Parser::new_ext(md, opts).collect();
    let mut i = 0;
    let mut footnotes = Vec::new();
    let mut notes_order: Vec<String> = Vec::new();
    let mut blocks = blocks_until(&events, &mut i, None, &mut footnotes, &mut notes_order);
    if !footnotes.is_empty() {
        // in the order they are first referred to
        footnotes.sort_by_key(|(label, _)| notes_order.iter().position(|l| l == label).unwrap_or(usize::MAX));
        blocks.push(Block::Rule);
        blocks.push(Block::Footnotes(footnotes));
    }
    blocks
}

fn blocks_until(ev: &[Event], i: &mut usize, end: Option<TagEnd>, notes: &mut Vec<(String, Vec<Block>)>, order: &mut Vec<String>) -> Vec<Block> {
    let mut out = Vec::new();
    let mut loose: Vec<Inline> = Vec::new();
    let flush = |loose: &mut Vec<Inline>, out: &mut Vec<Block>| {
        if loose.iter().any(|x| !matches!(x, Inline::Text(t, _) if t.trim().is_empty())) {
            out.push(Block::Para(std::mem::take(loose)));
        } else {
            loose.clear();
        }
    };
    while *i < ev.len() {
        let e = ev[*i].clone();
        *i += 1;
        match e {
            Event::End(t) if Some(t) == end => break,
            Event::Start(MdTag::Paragraph) => {
                flush(&mut loose, &mut out);
                let inl = inlines_until(ev, i, TagEnd::Paragraph, order);
                out.push(special_block(inl));
            }
            Event::Start(MdTag::Heading { level, .. }) => {
                flush(&mut loose, &mut out);
                let n = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                let inl = inlines_until(ev, i, TagEnd::Heading(level), order);
                out.push(Block::Heading(n, inl));
            }
            Event::Start(MdTag::List(start)) => {
                flush(&mut loose, &mut out);
                let mut items = Vec::new();
                while *i < ev.len() {
                    match ev[*i].clone() {
                        Event::Start(MdTag::Item) => {
                            *i += 1;
                            let mut task = None;
                            if let Some(Event::TaskListMarker(t)) = ev.get(*i) {
                                task = Some(*t);
                                *i += 1;
                            }
                            items.push((task, blocks_until(ev, i, Some(TagEnd::Item), notes, order)));
                        }
                        Event::End(TagEnd::List(_)) => {
                            *i += 1;
                            break;
                        }
                        _ => *i += 1,
                    }
                }
                out.push(Block::List { start, items });
            }
            Event::Start(MdTag::BlockQuote(_)) => {
                flush(&mut loose, &mut out);
                let mut inner = blocks_until(ev, i, Some(TagEnd::BlockQuote(None)), notes, order);
                let mut callout = None;
                if let Some(Block::Para(first)) = inner.first_mut() {
                    if let Some(Inline::Text(t, _)) = first.first() {
                        if let Some(rest) = t.strip_prefix(CALLOUT_OPEN) {
                            if let Some(close) = rest.find(CALLOUT_CLOSE) {
                                let (kind, title) = rest[..close].split_once('|').unwrap_or(("note", ""));
                                callout = Some((kind.to_string(), title.to_string()));
                                let after = rest[close + CALLOUT_CLOSE.len_utf8()..].to_string();
                                first.remove(0);
                                if !after.is_empty() {
                                    first.insert(0, Inline::Text(after, Look::default()));
                                }
                                // the title is its own line already
                                if matches!(first.first(), Some(Inline::Break)) {
                                    first.remove(0);
                                }
                            }
                        }
                    }
                    if first.is_empty() {
                        inner.remove(0);
                    }
                }
                out.push(Block::Quote { callout, blocks: inner });
            }
            Event::Start(MdTag::CodeBlock(kind)) => {
                flush(&mut loose, &mut out);
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => l.split_whitespace().next().unwrap_or("").to_lowercase(),
                    CodeBlockKind::Indented => String::new(),
                };
                let mut text = String::new();
                while *i < ev.len() {
                    match &ev[*i] {
                        Event::Text(t) => text.push_str(t),
                        Event::End(TagEnd::CodeBlock) => {
                            *i += 1;
                            break;
                        }
                        _ => {}
                    }
                    *i += 1;
                }
                out.push(Block::Code { lang, text: text.trim_end_matches('\n').to_string() });
            }
            Event::Start(MdTag::Table(aligns)) => {
                flush(&mut loose, &mut out);
                let mut rows = Vec::new();
                let mut row: Vec<Vec<Inline>> = Vec::new();
                while *i < ev.len() {
                    match ev[*i].clone() {
                        Event::Start(MdTag::TableCell) => {
                            *i += 1;
                            row.push(inlines_until(ev, i, TagEnd::TableCell, order));
                            continue;
                        }
                        Event::End(TagEnd::TableHead) | Event::End(TagEnd::TableRow) => rows.push(std::mem::take(&mut row)),
                        Event::End(TagEnd::Table) => {
                            *i += 1;
                            break;
                        }
                        _ => {}
                    }
                    *i += 1;
                }
                out.push(Block::Table { aligns, rows });
            }
            Event::Start(MdTag::FootnoteDefinition(label)) => {
                flush(&mut loose, &mut out);
                let inner = blocks_until(ev, i, Some(TagEnd::FootnoteDefinition), notes, order);
                notes.push((label.to_string(), inner));
            }
            Event::Start(MdTag::HtmlBlock) => {
                flush(&mut loose, &mut out);
                let mut text = String::new();
                while *i < ev.len() {
                    match &ev[*i] {
                        Event::Html(h) | Event::Text(h) => text.push_str(h),
                        Event::End(TagEnd::HtmlBlock) => {
                            *i += 1;
                            break;
                        }
                        _ => {}
                    }
                    *i += 1;
                }
                let plain = strip_html(&text);
                if !plain.trim().is_empty() {
                    out.push(Block::Para(vec![Inline::Text(plain.trim().to_string(), Look::default())]));
                }
            }
            Event::Rule => {
                flush(&mut loose, &mut out);
                out.push(Block::Rule);
            }
            // tight list items hold their text without a paragraph
            Event::Text(_) | Event::Code(_) | Event::SoftBreak | Event::HardBreak | Event::Start(MdTag::Emphasis) | Event::Start(MdTag::Strong) | Event::Start(MdTag::Strikethrough) | Event::Start(MdTag::Link { .. }) | Event::Start(MdTag::Image { .. }) | Event::Html(_) | Event::InlineHtml(_) | Event::FootnoteReference(_) => {
                *i -= 1;
                let mut inl = Vec::new();
                inline_events(ev, i, &mut inl, &mut Look::default(), order, &|e| matches!(e, Event::Start(MdTag::Paragraph) | Event::Start(MdTag::List(_)) | Event::Start(MdTag::BlockQuote(_)) | Event::Start(MdTag::CodeBlock(_)) | Event::Start(MdTag::Heading { .. }) | Event::Start(MdTag::Table(_)) | Event::Rule | Event::End(_)) && !matches!(e, Event::End(TagEnd::Emphasis) | Event::End(TagEnd::Strong) | Event::End(TagEnd::Strikethrough) | Event::End(TagEnd::Link) | Event::End(TagEnd::Image)));
                loose.extend(inl);
            }
            _ => {}
        }
    }
    flush(&mut loose, &mut out);
    out
}

/// A paragraph that is only a marker for a block (an embed, block maths).
fn special_block(inl: Vec<Inline>) -> Block {
    if let [Inline::Text(t, _)] = inl.as_slice() {
        let t = t.trim();
        if let Some(n) = t.strip_prefix(EMBED_OPEN).and_then(|r| r.strip_suffix(EMBED_CLOSE)).and_then(|n| n.parse().ok()) {
            return Block::Embed(n);
        }
        if let Some(n) = t.strip_prefix(MATHBLOCK_OPEN).and_then(|r| r.strip_suffix(MATHBLOCK_CLOSE)) {
            return Block::Maths(n.to_string());
        }
    }
    Block::Para(inl)
}

fn strip_html(s: &str) -> String {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<br\s*/?>|<[^>]+>").unwrap());
    TAG.replace_all(s, |m: &regex::Captures| if m[0].to_lowercase().starts_with("<br") { "\n".to_string() } else { String::new() })
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
}

fn inlines_until(ev: &[Event], i: &mut usize, end: TagEnd, order: &mut Vec<String>) -> Vec<Inline> {
    let mut out = Vec::new();
    inline_events(ev, i, &mut out, &mut Look::default(), order, &|e| matches!(e, Event::End(t) if *t == end));
    if *i < ev.len() {
        *i += 1;
    }
    out
}

/// Inline events up to (not including) the first one `stop` accepts.
fn inline_events(ev: &[Event], i: &mut usize, out: &mut Vec<Inline>, look: &mut Look, order: &mut Vec<String>, stop: &dyn Fn(&Event) -> bool) {
    while *i < ev.len() {
        if stop(&ev[*i]) {
            return;
        }
        let e = ev[*i].clone();
        *i += 1;
        match e {
            Event::Text(t) => text_with_markers(&t, look, out),
            Event::Code(t) => out.push(Inline::Text(t.to_string(), Look { code: true, ..look.clone() })),
            Event::SoftBreak | Event::HardBreak => out.push(Inline::Break),
            Event::Start(MdTag::Emphasis) => look.italic = true,
            Event::End(TagEnd::Emphasis) => look.italic = false,
            Event::Start(MdTag::Strong) => look.bold = true,
            Event::End(TagEnd::Strong) => look.bold = false,
            Event::Start(MdTag::Strikethrough) => look.strike = true,
            Event::End(TagEnd::Strikethrough) => look.strike = false,
            Event::Start(MdTag::Image { dest_url, .. }) => {
                // an image from the web: its description, the page cannot fetch it
                let mut alt = Vec::new();
                inline_events(ev, i, &mut alt, &mut look.clone(), order, &|e| matches!(e, Event::End(TagEnd::Image)));
                *i += 1;
                let words: String = alt.iter().filter_map(|a| if let Inline::Text(t, _) = a { Some(t.as_str()) } else { None }).collect();
                let label = if words.trim().is_empty() { dest_url.to_string() } else { words };
                out.push(Inline::Text(format!("({label})"), Look { italic: true, ..look.clone() }));
            }
            Event::Html(h) | Event::InlineHtml(h) => {
                if h.to_lowercase().starts_with("<br") {
                    out.push(Inline::Break);
                } else {
                    let s = strip_html(&h);
                    if !s.is_empty() {
                        out.push(Inline::Text(s, look.clone()));
                    }
                }
            }
            Event::FootnoteReference(label) => {
                if !order.iter().any(|l| l == label.as_ref()) {
                    order.push(label.to_string());
                }
                let n = order.iter().position(|l| l == label.as_ref()).unwrap() + 1;
                out.push(Inline::Text(n.to_string(), Look { sup: true, ..look.clone() }));
            }
            Event::TaskListMarker(t) => out.push(Inline::Box(t)),
            _ => {}
        }
    }
}

/// Text with the converter's markers turned into images, maths, highlights and tags.
fn text_with_markers(t: &str, look: &mut Look, out: &mut Vec<Inline>) {
    let mut buf = String::new();
    let mut chars = t.chars().peekable();
    let flush = |buf: &mut String, out: &mut Vec<Inline>, look: &Look| {
        if !buf.is_empty() {
            out.push(Inline::Text(std::mem::take(buf), look.clone()));
        }
    };
    while let Some(c) = chars.next() {
        match c {
            IMG_OPEN | MATH_OPEN => {
                flush(&mut buf, out, look);
                let close = if c == IMG_OPEN { IMG_CLOSE } else { MATH_CLOSE };
                let n: String = chars.by_ref().take_while(|x| *x != close).collect();
                if c == IMG_OPEN {
                    out.push(Inline::Image(n.parse().unwrap_or(usize::MAX)));
                } else {
                    out.push(Inline::Math(n));
                }
            }
            MARK_OPEN | MARK_CLOSE => {
                flush(&mut buf, out, look);
                look.mark = c == MARK_OPEN;
            }
            TAG_OPEN | TAG_CLOSE => {
                flush(&mut buf, out, look);
                look.tag = c == TAG_OPEN;
            }
            _ => buf.push(c),
        }
    }
    flush(&mut buf, out, look);
}

// ================================================================== maths in Unicode

/// LaTeX as Unicode text: Greek letters, operators, sub- and superscripts where Unicode has them, `\frac{a}{b}` as
/// a/b and `\sqrt{x}` as √(x). What it does not know stays as written.
pub fn maths_text(tex: &str) -> String {
    const NAMES: &[(&str, &str)] = &[
        ("alpha", "α"), ("beta", "β"), ("gamma", "γ"), ("delta", "δ"), ("epsilon", "ε"), ("varepsilon", "ε"), ("zeta", "ζ"), ("eta", "η"),
        ("theta", "θ"), ("iota", "ι"), ("kappa", "κ"), ("lambda", "λ"), ("mu", "μ"), ("nu", "ν"), ("xi", "ξ"), ("pi", "π"), ("rho", "ρ"),
        ("sigma", "σ"), ("tau", "τ"), ("upsilon", "υ"), ("phi", "φ"), ("varphi", "φ"), ("chi", "χ"), ("psi", "ψ"), ("omega", "ω"),
        ("Gamma", "Γ"), ("Delta", "Δ"), ("Theta", "Θ"), ("Lambda", "Λ"), ("Xi", "Ξ"), ("Pi", "Π"), ("Sigma", "Σ"), ("Phi", "Φ"), ("Psi", "Ψ"),
        ("Omega", "Ω"), ("times", "×"), ("cdot", "·"), ("div", "÷"), ("pm", "±"), ("mp", "∓"), ("leq", "≤"), ("le", "≤"), ("geq", "≥"),
        ("ge", "≥"), ("neq", "≠"), ("ne", "≠"), ("approx", "≈"), ("equiv", "≡"), ("sim", "∼"), ("propto", "∝"), ("infty", "∞"),
        ("sum", "∑"), ("prod", "∏"), ("int", "∫"), ("oint", "∮"), ("partial", "∂"), ("nabla", "∇"), ("forall", "∀"), ("exists", "∃"),
        ("in", "∈"), ("notin", "∉"), ("subset", "⊂"), ("subseteq", "⊆"), ("supset", "⊃"), ("cup", "∪"), ("cap", "∩"), ("emptyset", "∅"),
        ("to", "→"), ("rightarrow", "→"), ("leftarrow", "←"), ("Rightarrow", "⇒"), ("Leftarrow", "⇐"), ("leftrightarrow", "↔"),
        ("Leftrightarrow", "⇔"), ("mapsto", "↦"), ("land", "∧"), ("lor", "∨"), ("neg", "¬"), ("angle", "∠"), ("degree", "°"),
        ("circ", "∘"), ("ldots", "…"), ("cdots", "⋯"), ("dots", "…"), ("quad", "  "), ("qquad", "    "), (",", " "), (";", " "),
        ("left", ""), ("right", ""), ("mathrm", ""), ("mathbf", ""), ("mathit", ""), ("text", ""), ("operatorname", ""),
        ("sin", "sin"), ("cos", "cos"), ("tan", "tan"), ("log", "log"), ("ln", "ln"), ("exp", "exp"), ("lim", "lim"), ("max", "max"),
        ("min", "min"), ("{", "{"), ("}", "}"), ("%", "%"), ("$", "$"), ("_", "_"), ("&", "&"), ("#", "#"),
    ];
    const SUP: &[(char, char)] = &[('0', '⁰'), ('1', '¹'), ('2', '²'), ('3', '³'), ('4', '⁴'), ('5', '⁵'), ('6', '⁶'), ('7', '⁷'), ('8', '⁸'), ('9', '⁹'), ('+', '⁺'), ('-', '⁻'), ('=', '⁼'), ('(', '⁽'), (')', '⁾'), ('n', 'ⁿ'), ('i', 'ⁱ')];
    const SUB: &[(char, char)] = &[('0', '₀'), ('1', '₁'), ('2', '₂'), ('3', '₃'), ('4', '₄'), ('5', '₅'), ('6', '₆'), ('7', '₇'), ('8', '₈'), ('9', '₉'), ('+', '₊'), ('-', '₋'), ('=', '₌'), ('(', '₍'), (')', '₎'), ('a', 'ₐ'), ('e', 'ₑ'), ('o', 'ₒ'), ('x', 'ₓ'), ('i', 'ᵢ'), ('j', 'ⱼ'), ('n', 'ₙ')];
    let c: Vec<char> = tex.chars().collect();
    fn group(c: &[char], i: &mut usize) -> String {
        // a {group} or one character (a command counts as one)
        while *i < c.len() && c[*i] == ' ' {
            *i += 1;
        }
        if *i >= c.len() {
            return String::new();
        }
        if c[*i] == '{' {
            let mut depth = 0;
            let start = *i + 1;
            while *i < c.len() {
                match c[*i] {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            *i += 1;
                            return c[start..*i - 1].iter().collect();
                        }
                    }
                    _ => {}
                }
                *i += 1;
            }
            return c[start..].iter().collect();
        }
        if c[*i] == '\\' {
            let s = *i;
            *i += 1;
            while *i < c.len() && c[*i].is_ascii_alphabetic() {
                *i += 1;
            }
            if *i == s + 1 && *i < c.len() {
                *i += 1;
            }
            return c[s..*i].iter().collect();
        }
        *i += 1;
        c[*i - 1].to_string()
    }
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '\\' => {
                let mut j = i + 1;
                while j < c.len() && c[j].is_ascii_alphabetic() {
                    j += 1;
                }
                if j == i + 1 && j < c.len() {
                    j += 1;
                }
                let name: String = c[i + 1..j].iter().collect();
                i = j;
                match name.as_str() {
                    "frac" | "dfrac" | "tfrac" => {
                        let a = maths_text(&group(&c, &mut i));
                        let b = maths_text(&group(&c, &mut i));
                        let wrap = |s: String| if s.chars().count() > 1 { format!("({s})") } else { s };
                        out.push_str(&format!("{}/{}", wrap(a), wrap(b)));
                    }
                    "sqrt" => {
                        let a = maths_text(&group(&c, &mut i));
                        out.push_str(&if a.chars().count() > 1 { format!("√({a})") } else { format!("√{a}") });
                    }
                    _ => match NAMES.iter().find(|(n, _)| *n == name) {
                        Some((_, s)) => out.push_str(s),
                        None => {
                            out.push('\\');
                            out.push_str(&name);
                        }
                    },
                }
            }
            '^' | '_' => {
                let table = if c[i] == '^' { SUP } else { SUB };
                i += 1;
                let g = maths_text(&group(&c, &mut i));
                let mapped: Option<String> = g.chars().map(|ch| table.iter().find(|(a, _)| *a == ch).map(|(_, b)| *b)).collect();
                match mapped {
                    Some(m) => out.push_str(&m),
                    None => {
                        out.push(if table == SUP { '^' } else { '_' });
                        out.push_str(&if g.chars().count() > 1 { format!("({g})") } else { g });
                    }
                }
            }
            '{' | '}' => i += 1,
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

// ================================================================== code colours

fn keywords(lang: &str) -> &'static [&'static str] {
    match lang {
        "python" | "py" => &["def", "class", "return", "if", "elif", "else", "for", "while", "in", "import", "from", "as", "with", "try", "except", "finally", "raise", "lambda", "yield", "pass", "break", "continue", "and", "or", "not", "is", "None", "True", "False", "async", "await", "global", "nonlocal"],
        "rust" | "rs" => &["fn", "let", "mut", "pub", "struct", "enum", "impl", "trait", "use", "mod", "match", "if", "else", "for", "while", "loop", "return", "in", "as", "ref", "self", "Self", "crate", "super", "const", "static", "async", "await", "move", "where", "type", "true", "false", "unsafe", "dyn"],
        "js" | "javascript" | "ts" | "typescript" | "jsx" | "tsx" => &["function", "const", "let", "var", "return", "if", "else", "for", "while", "of", "in", "class", "extends", "new", "import", "from", "export", "default", "async", "await", "try", "catch", "finally", "throw", "typeof", "instanceof", "null", "undefined", "true", "false", "this", "interface", "type"],
        "sh" | "bash" | "shell" | "zsh" | "console" => &["if", "then", "else", "elif", "fi", "for", "in", "do", "done", "while", "case", "esac", "function", "return", "export", "local", "echo", "cd"],
        "go" => &["func", "package", "import", "var", "const", "type", "struct", "interface", "return", "if", "else", "for", "range", "switch", "case", "default", "go", "defer", "nil", "true", "false", "map", "chan"],
        "sql" => &["select", "from", "where", "and", "or", "insert", "into", "values", "update", "set", "delete", "create", "table", "join", "left", "right", "on", "group", "by", "order", "limit", "as", "null", "not"],
        "c" | "cpp" | "c++" | "java" | "cs" | "csharp" | "kotlin" | "swift" => &["int", "char", "void", "float", "double", "long", "if", "else", "for", "while", "return", "class", "struct", "public", "private", "static", "new", "include", "namespace", "using", "true", "false", "null", "const", "var", "let", "func", "fun", "import", "package"],
        "yaml" | "yml" | "json" | "toml" => &["true", "false", "null"],
        _ => &[],
    }
}

/// (text, colour, bold, italic) runs of one line of code, coloured as Pygments' default style roughly does.
fn colour_code(line: &str, lang: &str, in_comment: &mut bool) -> Vec<(String, Rgb, bool, bool)> {
    let kws = keywords(lang);
    if kws.is_empty() && lang.is_empty() {
        return vec![(line.to_string(), BLACK, false, false)];
    }
    let hash_comments = matches!(lang, "python" | "py" | "sh" | "bash" | "shell" | "zsh" | "yaml" | "yml" | "toml" | "ruby" | "rb" | "r");
    let (comment, string, number, keyword) = (hex("#3d7b7b"), hex("#ba2121"), hex("#666666"), hex("#008000"));
    let c: Vec<char> = line.chars().collect();
    let mut out: Vec<(String, Rgb, bool, bool)> = Vec::new();
    let push = |out: &mut Vec<(String, Rgb, bool, bool)>, s: String, col: Rgb, b: bool, it: bool| {
        match out.last_mut() {
            Some(l) if l.1 == col && l.2 == b && l.3 == it => l.0.push_str(&s),
            _ => out.push((s, col, b, it)),
        }
    };
    let mut i = 0;
    while i < c.len() {
        if *in_comment {
            let end = (i..c.len().saturating_sub(1)).find(|k| c[*k] == '*' && c[*k + 1] == '/').map(|k| k + 2);
            let stop = end.unwrap_or(c.len());
            push(&mut out, c[i..stop].iter().collect(), comment, false, true);
            *in_comment = end.is_none();
            i = stop;
            continue;
        }
        let rest: String = c[i..].iter().collect();
        if (hash_comments && c[i] == '#') || rest.starts_with("//") || (lang == "sql" && rest.starts_with("--")) {
            push(&mut out, rest, comment, false, true);
            break;
        }
        if rest.starts_with("/*") {
            *in_comment = true;
            continue;
        }
        if c[i] == '"' || c[i] == '\'' || c[i] == '`' {
            let q = c[i];
            let mut j = i + 1;
            while j < c.len() && c[j] != q {
                if c[j] == '\\' {
                    j += 1;
                }
                j += 1;
            }
            let end = (j + 1).min(c.len());
            push(&mut out, c[i..end].iter().collect(), string, false, false);
            i = end;
            continue;
        }
        if c[i].is_ascii_digit() && (i == 0 || !c[i - 1].is_alphanumeric()) {
            let mut j = i;
            while j < c.len() && (c[j].is_ascii_alphanumeric() || c[j] == '.' || c[j] == '_') {
                j += 1;
            }
            push(&mut out, c[i..j].iter().collect(), number, false, false);
            i = j;
            continue;
        }
        if c[i].is_alphabetic() || c[i] == '_' {
            let mut j = i;
            while j < c.len() && (c[j].is_alphanumeric() || c[j] == '_') {
                j += 1;
            }
            let word: String = c[i..j].iter().collect();
            let kw = kws.iter().any(|k| if lang == "sql" { k.eq_ignore_ascii_case(&word) } else { *k == word });
            push(&mut out, word, if kw { keyword } else { BLACK }, kw, false);
            i = j;
            continue;
        }
        push(&mut out, c[i].to_string(), BLACK, false, false);
        i += 1;
    }
    out
}

// ================================================================== drawing

/// A piece of a line: text in one look, or an image, at a width.
#[derive(Clone, Debug)]
enum Atom {
    Glyphs { text: String, face: Face, size: f32, colour: Rgb, mono: Option<u8>, look: Look, width: f32 },
    Space { width: f32, look: Look },
    Image { index: usize, w: f32, h: f32 },
    Check { ticked: bool, size: f32 },
    Break,
}

impl Atom {
    fn width(&self) -> f32 {
        match self {
            Atom::Glyphs { width, .. } | Atom::Space { width, .. } => *width,
            Atom::Image { w, .. } => *w,
            Atom::Check { size, .. } => size * 1.3,
            Atom::Break => 0.0,
        }
    }
    fn height(&self) -> f32 {
        match self {
            Atom::Glyphs { size, .. } => size * LINE,
            Atom::Space { .. } | Atom::Break => 0.0,
            Atom::Image { h, .. } => *h,
            Atom::Check { size, .. } => size * LINE,
        }
    }
}

struct Pdf {
    pages: Vec<(String, String)>,
    glyphs: HashMap<(Face, char), String>,
    glyph_list: Vec<(String, Face, char)>,
    images: HashMap<usize, Option<(String, f32, f32)>>,
    image_objs: Vec<(String, Stream, Option<Stream>)>,
    /// the text put on each page, in the order it was placed
    texts: Vec<String>,
}

/// The PDF standard font Symbol's code for letters Noto Sans lacks (maths: ≤ √ ∞ ∑ ∫ and the like).
fn symbol_code(c: char) -> Option<u8> {
    const MAP: &[(char, u8)] = &[
        ('≤', 0xA3), ('≥', 0xB3), ('≠', 0xB9), ('≈', 0xBB), ('≡', 0xBA), ('∞', 0xA5), ('√', 0xD6), ('∑', 0xE5), ('∏', 0xD5),
        ('∫', 0xF2), ('∂', 0xB6), ('∇', 0xD1), ('∀', 0x22), ('∃', 0x24), ('∈', 0xCE), ('∉', 0xCF), ('⊂', 0xCC), ('⊆', 0xCD),
        ('⊃', 0xC9), ('∪', 0xC8), ('∩', 0xC7), ('∅', 0xC6), ('→', 0xAE), ('←', 0xAC), ('↔', 0xAB), ('⇒', 0xDE), ('⇐', 0xDC),
        ('⇔', 0xDB), ('∧', 0xD9), ('∨', 0xDA), ('¬', 0xD8), ('∠', 0xD0), ('∝', 0xB5), ('∼', 0x7E), ('∘', 0xB0), ('⋯', 0xBC),
        ('∮', 0xF2), ('↦', 0xAE), ('∓', 0xB1),
    ];
    MAP.iter().find(|(k, _)| *k == c).map(|(_, v)| *v)
}

/// The size `face` is drawn at for text laid out at `size`. The layout's sizes are those of the free fonts; an owner's
/// face is drawn as the tablet draws it next to them ([`Fonts::scale`]), so a line is as long in either set.
fn drawn(fonts: &Fonts, face: Face, size: f32) -> f32 {
    size * fonts.scale(face) / Fonts::free().scale(face)
}

/// How far `c` moves the pen in text laid out at `size`.
fn advance(fonts: &Fonts, face: Face, c: char, size: f32) -> f32 {
    fonts.advance(face, c, drawn(fonts, face, size))
}

/// How far `text` moves the pen at `size`.
fn label_width(fonts: &Fonts, face: Face, text: &str, size: f32) -> f32 {
    text.chars().map(|c| advance(fonts, face, c, size)).sum()
}

/// A text's width, letters the faces lack drawn from Symbol.
fn text_width(fonts: &Fonts, face: Face, text: &str, size: f32) -> f32 {
    text.chars().map(|c| if !fonts.has(face, c) && symbol_code(c).is_some() { size * 0.6 } else { advance(fonts, face, c, size) }).sum()
}

/// Courier widths: 0.6 of the size for every character.
fn mono_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * 0.6
}

fn win_ansi(text: &str) -> String {
    let mut out = String::from("<");
    for c in text.chars() {
        let b = match c {
            ' '..='~' | '\u{a0}'..='\u{ff}' => c as u32 as u8,
            '€' => 0x80,
            '…' => 0x85,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            '–' => 0x96,
            '—' => 0x97,
            _ => b'?',
        };
        let _ = write!(out, "{b:02x}");
    }
    out.push('>');
    out
}

/// A numbered item's number as the reMarkable shows it at each depth: 1., then a., then i., and round again.
fn list_number(n: u64, depth: usize) -> String {
    match depth % 3 {
        0 => n.to_string(),
        1 => {
            let (mut n, mut out) = (n.max(1), Vec::new());
            while n > 0 {
                n -= 1;
                out.push((b'a' + (n % 26) as u8) as char);
                n /= 26;
            }
            out.iter().rev().collect()
        }
        _ => {
            let mut n = n.clamp(1, 3999);
            let mut out = String::new();
            for (v, r) in [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
                while n >= v {
                    out.push_str(r);
                    n -= v;
                }
            }
            out
        }
    }
}

struct Layout<'a> {
    pdf: Pdf,
    fonts: &'a Fonts,
    prepared: &'a Prepared,
    files: &'a Files<'a>,
    k: f32,
    y: f32,
    /// space owed below the last block (margins collapse)
    gap: f32,
    page_top: bool,
    depth: usize,
}

impl Layout<'_> {
    fn page(&mut self) -> usize {
        self.pdf.pages.len() - 1
    }
    fn new_page(&mut self) {
        self.pdf.pages.push((String::new(), String::new()));
        self.pdf.texts.push(String::new());
        self.y = PAGE_H - MARGIN_TOP;
        self.gap = 0.0;
        self.page_top = true;
    }
    fn room(&self) -> f32 {
        self.y - MARGIN_BOTTOM
    }
    /// Space above a block: the larger of the gap below the last one and its own margin, none at a page's top.
    fn space(&mut self, above: f32) {
        let s = self.gap.max(above);
        if !self.page_top {
            self.y -= s;
        }
        self.gap = 0.0;
    }
    fn under(&mut self, s: &str) {
        let p = self.page();
        self.pdf.pages[p].0.push_str(s);
    }
    fn over(&mut self, s: &str) {
        let p = self.page();
        self.pdf.pages[p].1.push_str(s);
    }

    fn glyph(&mut self, face: Face, c: char) -> String {
        if let Some(n) = self.pdf.glyphs.get(&(face, c)) {
            return n.clone();
        }
        let name = format!("G{}", self.pdf.glyph_list.len());
        self.pdf.glyphs.insert((face, c), name.clone());
        self.pdf.glyph_list.push((name.clone(), face, c));
        name
    }

    /// Draws text at a baseline: letters as outlines, then an invisible copy for searching.
    fn text(&mut self, x: f32, base: f32, text: &str, face: Face, size: f32, colour: Rgb) {
        if let Some(page) = self.pdf.texts.last_mut() {
            page.push_str(text);
            page.push(' ');
        }
        let mut s = format!("{:.3} {:.3} {:.3} rg\n", colour.0, colour.1, colour.2);
        let mut cx = x;
        for c in text.chars() {
            if !self.fonts.has(face, c) {
                if let Some(code) = symbol_code(c) {
                    let _ = writeln!(s, "BT /F4 {size:.2} Tf 1 0 0 1 {cx:.2} {base:.2} Tm <{code:02x}> Tj ET");
                    cx += size * 0.6;
                    continue;
                }
            }
            if !c.is_whitespace() {
                let (_, upm) = self.fonts.outline(face, c);
                let g = self.glyph(face, c);
                let k = drawn(self.fonts, face, size) / upm;
                let _ = writeln!(s, "q {k:.5} 0 0 {k:.5} {cx:.2} {base:.2} cm /{g} Do Q");
            }
            cx += advance(self.fonts, face, c, size);
        }
        let drawn = text_width(self.fonts, face, text, size);
        let standard: f32 = text.chars().map(|c| if (' '..='~').contains(&c) { HELV[c as usize - 32] as f32 } else { 556.0 }).sum::<f32>() / 1000.0 * size;
        let stretch = if standard > 0.0 { (drawn / standard * 100.0).clamp(10.0, 1000.0) } else { 100.0 };
        let _ = writeln!(s, "q BT 3 Tr /F0 {size:.2} Tf {stretch:.1} Tz 1 0 0 1 {x:.2} {base:.2} Tm {} Tj ET Q", win_ansi(text));
        self.over(&s);
    }

    fn mono(&mut self, x: f32, base: f32, text: &str, size: f32, colour: Rgb, variant: u8) {
        let s = format!("{:.3} {:.3} {:.3} rg BT /F{} {size:.2} Tf 1 0 0 1 {x:.2} {base:.2} Tm {} Tj ET\n", colour.0, colour.1, colour.2, 1 + variant, win_ansi(text));
        self.over(&s);
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, fill: Rgb, under: bool) {
        let s = format!("{:.3} {:.3} {:.3} rg {x:.2} {y:.2} {w:.2} {h:.2} re f\n", fill.0, fill.1, fill.2);
        if under {
            self.under(&s);
        } else {
            self.over(&s);
        }
    }

    fn rounded(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, fill: Rgb) {
        let r = r.min(h / 2.0).min(w / 2.0);
        let k = r * 0.5523;
        let s = format!(
            "{:.3} {:.3} {:.3} rg {:.2} {y:.2} m {:.2} {y:.2} l {:.2} {y:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} l {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} l {:.2} {:.2} {x:.2} {:.2} {x:.2} {:.2} c {x:.2} {:.2} l {x:.2} {:.2} {:.2} {y:.2} {:.2} {y:.2} c f\n",
            fill.0, fill.1, fill.2,
            x + r, x + w - r, x + w - r + k, x + w, y + r - k, x + w, y + r,
            x + w, y + h - r, x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h,
            x + r, y + h, x + r - k, y + h, y + h - r + k, y + h - r,
            y + r, y + r - k, x + r - k, x + r,
        );
        self.under(&s);
    }

    fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, colour: Rgb) {
        let s = format!("{:.3} {:.3} {:.3} RG {width:.2} w {x1:.2} {y1:.2} m {x2:.2} {y2:.2} l S\n", colour.0, colour.1, colour.2);
        self.over(&s);
    }

    /// An image's PDF name and natural size in points, loaded once.
    fn image(&mut self, index: usize) -> Option<(String, f32, f32)> {
        if let Some(v) = self.pdf.images.get(&index) {
            return v.clone();
        }
        let loaded = (|| {
            let (path, _) = self.prepared.images.get(index)?;
            let data = self.files.data.get(path)?;
            let img = decode_image(data).ok()?;
            let (w0, h0) = (img.width() as f32, img.height() as f32);
            // the reMarkable's screen is 954 pixels wide: more would only make the file larger
            let img = if img.width() > 1400 { img.resize(1400, u32::MAX, image::imageops::FilterType::Triangle) } else { img };
            let rgba = img.to_rgba8();
            let (w, h) = (rgba.width(), rgba.height());
            let mut rgb = Vec::with_capacity((w * h * 3) as usize);
            let mut alpha = Vec::with_capacity((w * h) as usize);
            for p in rgba.pixels() {
                rgb.extend(&p.0[..3]);
                alpha.push(p.0[3]);
            }
            let dict = |cs: &str| dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "ColorSpace" => cs, "BitsPerComponent" => 8 };
            let mut main = Stream::new(dict("DeviceRGB"), rgb);
            let _ = main.compress();
            let mask = if alpha.iter().any(|a| *a < 255) {
                let mut m = Stream::new(dict("DeviceGray"), alpha);
                let _ = m.compress();
                Some(m)
            } else {
                None
            };
            let name = format!("Im{index}");
            self.pdf.image_objs.push((name.clone(), main, mask));
            // CSS pixels: 0.75 pt each
            Some((name, w0 * 0.75, h0 * 0.75))
        })();
        self.pdf.images.insert(index, loaded.clone());
        loaded
    }

    // ---------------------------------------------------------------- inline text

    fn face_of(&self, look: &Look, heading: bool) -> Face {
        match (look.bold || heading, look.italic) {
            (true, true) => Face::SansBoldItalic,
            (true, false) => Face::SansBold,
            (false, true) => Face::SansItalic,
            _ => Face::Sans,
        }
    }

    /// Inline content as atoms: words and spaces, each word in its look.
    fn atoms(&mut self, inl: &[Inline], size: f32, heading: bool, width: f32) -> Vec<Atom> {
        let mut out = Vec::new();
        for x in inl {
            match x {
                Inline::Break => out.push(Atom::Break),
                Inline::Box(t) => out.push(Atom::Check { ticked: *t, size }),
                Inline::Image(n) => {
                    let Some((_, nw, nh)) = self.image(*n) else {
                        let name = self.prepared.images.get(*n).map(|i| i.0.clone()).unwrap_or_default();
                        let look = Look { italic: true, ..Default::default() };
                        self.words(&format!("(image could not be read: {})", stem(&name)), &look, size, heading, &mut out);
                        continue;
                    };
                    let wanted = self.prepared.images[*n].1.map(|mm| mm * MM);
                    let mut w = wanted.unwrap_or(nw).min(width);
                    let mut h = w * nh / nw.max(0.01);
                    let max_h = PAGE_H - MARGIN_TOP - MARGIN_BOTTOM - 4.0;
                    if h > max_h {
                        w *= max_h / h;
                        h = max_h;
                    }
                    out.push(Atom::Image { index: *n, w, h });
                }
                Inline::Math(n) => {
                    let tex = n.parse::<usize>().ok().and_then(|i| self.prepared.maths.get(i)).cloned().unwrap_or_default();
                    let look = Look { italic: true, ..Default::default() };
                    self.words(&maths_text(&tex), &look, size, heading, &mut out);
                }
                Inline::Text(t, look) => self.words(t, look, size, heading, &mut out),
            }
        }
        out
    }

    fn words(&mut self, t: &str, look: &Look, size: f32, heading: bool, out: &mut Vec<Atom>) {
        let (face, sz) = if look.code {
            (Face::Sans, 8.0 * self.k * size / (9.0 * self.k))
        } else if look.tag {
            (Face::Sans, 7.5 * self.k * size / (9.0 * self.k))
        } else if look.sup {
            (self.face_of(look, heading), size * 0.7)
        } else {
            (self.face_of(look, heading), size)
        };
        let colour = if look.tag { hex("#2f6fbd") } else { BLACK };
        let mut first = true;
        for (k, part) in t.split(' ').enumerate() {
            if k > 0 || (!first && part.is_empty()) {
                let w = if look.code { mono_width(" ", sz) } else { advance(self.fonts, face, ' ', sz) };
                out.push(Atom::Space { width: w, look: look.clone() });
            }
            first = false;
            if part.is_empty() {
                continue;
            }
            let width = if look.code { mono_width(part, sz) } else { text_width(self.fonts, face, part, sz) };
            out.push(Atom::Glyphs { text: part.to_string(), face, size: sz, colour, mono: look.code.then_some(0), look: look.clone(), width });
        }
    }

    /// Breaks atoms into lines of at most `width`; a word wider than a line is cut.
    fn lines(&self, atoms: Vec<Atom>, width: f32) -> Vec<Vec<Atom>> {
        let mut lines: Vec<Vec<Atom>> = vec![Vec::new()];
        let mut w = 0.0;
        for a in atoms {
            if let Atom::Break = a {
                lines.push(Vec::new());
                w = 0.0;
                continue;
            }
            let aw = a.width();
            if let Atom::Space { .. } = a {
                if lines.last().unwrap().is_empty() {
                    continue;
                }
                lines.last_mut().unwrap().push(a);
                w += aw;
                continue;
            }
            if w + aw > width + 0.01 && !lines.last().unwrap().is_empty() {
                // the spaces at the end of a line take no room
                while matches!(lines.last().unwrap().last(), Some(Atom::Space { .. })) {
                    lines.last_mut().unwrap().pop();
                }
                lines.push(Vec::new());
                w = 0.0;
            }
            if aw > width {
                if let Atom::Glyphs { text, face, size, colour, mono, look, .. } = &a {
                    // too long for any line: cut where it fills a line
                    let mut piece = String::new();
                    let mut pw = 0.0;
                    for c in text.chars() {
                        let cw = if mono.is_some() { size * 0.6 } else { advance(self.fonts, *face, c, *size) };
                        if pw + cw > width - w && !piece.is_empty() {
                            lines.last_mut().unwrap().push(Atom::Glyphs { text: std::mem::take(&mut piece), face: *face, size: *size, colour: *colour, mono: *mono, look: look.clone(), width: pw });
                            lines.push(Vec::new());
                            w = 0.0;
                            pw = 0.0;
                        }
                        piece.push(c);
                        pw += cw;
                    }
                    if !piece.is_empty() {
                        lines.last_mut().unwrap().push(Atom::Glyphs { text: piece, face: *face, size: *size, colour: *colour, mono: *mono, look: look.clone(), width: pw });
                        w += pw;
                    }
                    continue;
                }
            }
            lines.last_mut().unwrap().push(a);
            w += aw;
        }
        while matches!(lines.last().and_then(|l| l.last()), Some(Atom::Space { .. })) {
            lines.last_mut().unwrap().pop();
        }
        lines
    }

    /// Lays out inline content from the current position, breaking pages between lines.
    fn paragraph(&mut self, inl: &[Inline], x: f32, width: f32, size: f32, heading: bool, align: Alignment) {
        let atoms = self.atoms(inl, size, heading, width);
        let lines = self.lines(atoms, width);
        for line in lines {
            let lh = line.iter().map(|a| a.height()).fold(size * LINE, f32::max);
            if lh > self.room() && !self.page_top {
                self.new_page();
            }
            self.page_top = false;
            let top = self.y;
            let text_size = line.iter().filter_map(|a| if let Atom::Glyphs { size, .. } = a { Some(*size) } else { None }).fold(size, f32::max);
            let images_h = line.iter().filter_map(|a| if let Atom::Image { h, .. } = a { Some(*h) } else { None }).fold(0.0, f32::max);
            // text sits on a baseline in the lower part of the line box; images stand on the baseline
            let base = top - lh + (text_size * LINE - text_size) / 2.0 + text_size * 0.22;
            let base = if images_h > 0.0 { top - images_h.max(text_size * LINE) + text_size * 0.3 } else { base };
            let line_w: f32 = line.iter().map(|a| a.width()).sum();
            let mut cx = match align {
                Alignment::Right => x + width - line_w,
                Alignment::Center => x + (width - line_w) / 2.0,
                _ => x,
            };
            for a in &line {
                match a {
                    Atom::Glyphs { text, face, size, colour, mono, look, width } => {
                        let b = if look.sup { base + size * 0.5 } else { base };
                        if look.mark {
                            self.rect(cx, b - size * 0.28, *width, size * 1.2, hex("#ffed75"), true);
                        }
                        if look.code {
                            self.rect(cx - 0.6 * MM * 0.3, b - size * 0.3, width + 0.6 * MM * 0.6, size * 1.25, hex("#eeeeee"), true);
                        }
                        if look.tag {
                            self.rounded(cx - 1.0 * MM * 0.6, b - size * 0.32, width + 1.2 * MM, size * 1.3, 1.5 * MM, hex("#e8f0fa"));
                        }
                        match mono {
                            Some(v) => self.mono(cx, b, text, *size, *colour, *v),
                            None => self.text(cx, b, text, *face, *size, *colour),
                        }
                        if look.strike {
                            self.line(cx, b + size * 0.3, cx + width, b + size * 0.3, size * 0.07, *colour);
                        }
                    }
                    Atom::Space { width, look } => {
                        if look.mark {
                            self.rect(cx, base - size * 0.28, *width, size * 1.2, hex("#ffed75"), true);
                        }
                        if look.strike {
                            self.line(cx, base + size * 0.3, cx + width, base + size * 0.3, size * 0.07, BLACK);
                        }
                    }
                    Atom::Image { index, w, h } => {
                        if let Some((name, _, _)) = self.image(*index) {
                            let s = format!("q {w:.2} 0 0 {h:.2} {cx:.2} {:.2} cm /{name} Do Q\n", base - text_size * 0.3);
                            self.over(&s);
                        }
                    }
                    Atom::Check { ticked, size } => self.check(cx, base, *size, *ticked),
                    Atom::Break => {}
                }
                cx += a.width();
            }
            self.y = top - lh;
        }
    }

    fn check(&mut self, x: f32, base: f32, size: f32, ticked: bool) {
        let s = size * 0.95;
        let y = base - size * 0.12;
        let mut ops = format!("0 0 0 RG {:.2} w {:.2} {:.2} {:.2} {:.2} re S\n", size * 0.08, x + size * 0.05, y, s * 0.85, s * 0.85);
        if ticked {
            let _ = writeln!(ops, "{:.2} w {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l S", size * 0.12, x + s * 0.2, y + s * 0.42, x + s * 0.38, y + s * 0.2, x + s * 0.72, y + s * 0.7);
        }
        self.over(&format!("q 1 J 1 j {ops}Q\n"));
    }

    // ---------------------------------------------------------------- blocks

    fn blocks(&mut self, blocks: &[Block], x: f32, width: f32) {
        let body = 9.0 * self.k;
        for (n, b) in blocks.iter().enumerate() {
            match b {
                Block::Para(inl) => {
                    self.space(0.0);
                    // a paragraph that is only an image: the image stands on its own
                    self.paragraph(inl, x, width, body, false, Alignment::None);
                    self.gap = 2.0 * MM;
                }
                Block::Heading(level, inl) => {
                    let (size, above, below) = match level {
                        1 => (15.0, 0.0, 3.0),
                        2 => (12.5, 4.0, 2.0),
                        3 => (10.5, 3.0, 1.5),
                        _ => (9.5, 2.5, 1.0),
                    };
                    let size = size * self.k;
                    self.space(above * MM);
                    // a heading is not left alone at the bottom of a page
                    let next_line = body * LINE * 2.0;
                    if self.room() < size * LINE + next_line && n + 1 < blocks.len() && !self.page_top {
                        self.new_page();
                    }
                    self.paragraph(inl, x, width, size, true, Alignment::None);
                    self.gap = below * MM;
                }
                Block::Rule => {
                    self.space(3.0 * MM);
                    if self.room() < 2.0 {
                        self.new_page();
                    }
                    let y = self.y;
                    self.line(x, y, x + width, y, 0.3 * MM, hex("#999999"));
                    self.page_top = false;
                    self.gap = 3.0 * MM;
                }
                Block::List { start, items } => {
                    self.space(0.0);
                    self.list(*start, items, x, width);
                    self.gap = 2.0 * MM;
                }
                Block::Quote { callout, blocks } => {
                    self.space(0.0);
                    match callout {
                        Some((kind, title)) => {
                            let (border, tint) = callout_colours(kind);
                            let pad = 1.5 * MM;
                            self.boxed(x, width, 1.0 * MM, border, Some(tint), pad, 2.5 * MM, |l, cx, cw| {
                                l.page_top = false;
                                let title = vec![Inline::Text(title.clone(), Look { bold: true, ..Default::default() })];
                                l.paragraph_coloured(&title, cx, cw, body, border);
                                l.gap = 1.0 * MM;
                                l.blocks(blocks, cx, cw);
                            });
                        }
                        None => {
                            self.boxed(x, width, 0.6 * MM, hex("#999999"), None, 0.5 * MM, 3.0 * MM, |l, cx, cw| l.blocks(blocks, cx, cw));
                        }
                    }
                    self.gap = 2.0 * MM;
                }
                Block::Embed(i) => {
                    self.space(0.0);
                    let (title, md) = self.prepared.embeds.get(*i).cloned().unwrap_or_default();
                    let inner = parse(&md);
                    self.boxed(x, width, 0.6 * MM, hex("#bbbbbb"), None, 0.0, 2.5 * MM, |l, cx, cw| {
                        let t = vec![Inline::Text(title.clone(), Look::default())];
                        l.paragraph_coloured(&t, cx, cw, 7.0 * l.k, hex("#666666"));
                        l.gap = 1.0 * MM;
                        l.depth += 1;
                        l.blocks(&inner, cx, cw);
                        l.depth -= 1;
                    });
                    self.gap = 2.0 * MM;
                }
                Block::Maths(n) => {
                    self.space(0.0);
                    let tex = n.parse::<usize>().ok().and_then(|i| self.prepared.maths.get(i)).cloned().unwrap_or_default();
                    let inl = vec![Inline::Text(maths_text(&tex), Look { italic: true, ..Default::default() })];
                    self.paragraph(&inl, x, width, body * 1.1, false, Alignment::Center);
                    self.gap = 2.0 * MM;
                }
                Block::Code { lang, text } => {
                    self.space(0.0);
                    if PLUGIN_BLOCKS.contains(&lang.as_str()) {
                        let note = vec![Inline::Text(format!("{lang}: drawn by Obsidian, shown here as written"), Look::default())];
                        self.paragraph_coloured(&note, x, width, 7.0 * self.k, hex("#666666"));
                        self.y -= 0.5 * MM;
                    }
                    self.code(lang, text, x, width);
                    self.gap = 2.0 * MM;
                }
                Block::Table { aligns, rows } => {
                    self.space(0.0);
                    self.table(aligns, rows, x, width);
                    self.gap = 2.0 * MM;
                }
                Block::Footnotes(notes) => {
                    self.space(0.0);
                    let small = 8.0 * self.k;
                    for (k, (_, blocks)) in notes.iter().enumerate() {
                        let label = format!("{}.", k + 1);
                        let top_page = self.page();
                        let top = self.y;
                        let lw = label_width(self.fonts, Face::Sans, &label, small) + 1.5 * MM;
                        self.k_scaled(small / (9.0 * self.k), |l| l.blocks(blocks, x + lw, width - lw));
                        if self.page() == top_page {
                            self.text(x, top - small * LINE + small * 0.42, &label, Face::Sans, small, BLACK);
                        }
                    }
                    self.gap = 2.0 * MM;
                }
            }
        }
    }

    fn k_scaled(&mut self, f: f32, run: impl FnOnce(&mut Self)) {
        let k = self.k;
        self.k = k * f;
        run(self);
        self.k = k;
    }

    fn paragraph_coloured(&mut self, inl: &[Inline], x: f32, width: f32, size: f32, colour: Rgb) {
        let mut atoms = self.atoms(inl, size, false, width);
        for a in atoms.iter_mut() {
            if let Atom::Glyphs { colour: c, .. } = a {
                *c = colour;
            }
        }
        let lines = self.lines(atoms, width);
        for line in lines {
            let lh = size * LINE;
            if lh > self.room() && !self.page_top {
                self.new_page();
            }
            self.page_top = false;
            let base = self.y - lh + (lh - size) / 2.0 + size * 0.22;
            let mut cx = x;
            for a in &line {
                if let Atom::Glyphs { text, face, size, colour, .. } = a {
                    self.text(cx, base, text, *face, *size, *colour);
                }
                cx += a.width();
            }
            self.y -= lh;
        }
    }

    /// A block inside a frame: a bar on the left (and a background), drawn for each page the block runs over.
    #[allow(clippy::too_many_arguments)]
    fn boxed(&mut self, x: f32, width: f32, bar: f32, bar_colour: Rgb, fill: Option<Rgb>, pad_v: f32, pad_l: f32, inner: impl FnOnce(&mut Self, f32, f32)) {
        if self.room() < 9.0 * self.k * LINE * 2.0 && !self.page_top {
            self.new_page();
        }
        let start_page = self.page();
        let start_y = self.y;
        self.y -= pad_v;
        let pad_r = if fill.is_some() { 2.5 * MM } else { 0.0 };
        self.gap = 0.0;
        self.page_top = true;
        inner(self, x + bar + pad_l, width - bar - pad_l - pad_r);
        self.y -= pad_v;
        self.page_top = false;
        let end_page = self.page();
        for p in start_page..=end_page {
            let top = if p == start_page { start_y } else { PAGE_H - MARGIN_TOP };
            let bottom = if p == end_page { self.y } else { MARGIN_BOTTOM };
            let mut s = String::new();
            if let Some(f) = fill {
                let _ = writeln!(s, "{:.3} {:.3} {:.3} rg {x:.2} {bottom:.2} {width:.2} {:.2} re f", f.0, f.1, f.2, top - bottom);
            }
            let _ = writeln!(s, "{:.3} {:.3} {:.3} rg {x:.2} {bottom:.2} {bar:.2} {:.2} re f", bar_colour.0, bar_colour.1, bar_colour.2, top - bottom);
            self.pdf.pages[p].0.push_str(&s);
        }
    }

    fn list(&mut self, start: Option<u64>, items: &[(Option<bool>, Vec<Block>)], x: f32, width: f32) {
        let body = 9.0 * self.k;
        let indent = 5.0 * MM;
        for (k, (task, blocks)) in items.iter().enumerate() {
            self.space(0.4 * MM);
            if self.room() < body * LINE && !self.page_top {
                self.new_page();
            }
            let (cx, cw) = if task.is_some() { (x + 1.0 * MM + body * 1.3, width - 1.0 * MM - body * 1.3) } else { (x + indent, width - indent) };
            // the marker on the line the item's first block starts on
            let base = self.y - body * LINE + (body * LINE - body) / 2.0 + body * 0.22;
            match task {
                Some(t) => self.check(x + 1.0 * MM, base, body, *t),
                None => match start {
                    Some(first) => {
                        let label = format!("{}.", list_number(first + k as u64, self.depth));
                        let w = label_width(self.fonts, Face::Sans, &label, body);
                        self.text(cx - w - 1.5 * MM, base, &label, Face::Sans, body, BLACK);
                    }
                    None => {
                        // a dot, a ring, a square, by level
                        let (bx, by, r) = (cx - 2.8 * MM, base + body * 0.3, body * 0.14);
                        let k = r * 0.5523;
                        let circle = format!(
                            "{:.2} {by:.2} m {:.2} {:.2} {:.2} {:.2} {bx:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {by:.2} c {:.2} {:.2} {:.2} {:.2} {bx:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {by:.2} c",
                            bx + r, bx + r, by + k, bx + k, by + r, by + r, bx - k, by + r, bx - r, by + k, bx - r,
                            bx - r, by - k, bx - k, by - r, by - r, bx + k, by - r, bx + r, by - k, bx + r
                        );
                        let ops = match self.depth % 3 {
                            0 => format!("0 g {circle} f\n"),
                            1 => format!("0 G {:.2} w {circle} S\n", r * 0.45),
                            _ => format!("0 g {:.2} {:.2} {:.2} {:.2} re f\n", bx - r, by - r, 2.0 * r, 2.0 * r),
                        };
                        self.over(&ops);
                    }
                },
            }
            self.gap = 0.0;
            self.page_top = true;
            self.depth += 1;
            self.blocks(blocks, cx, cw);
            self.depth -= 1;
            self.page_top = false;
            self.gap = 0.0;
        }
    }

    fn code(&mut self, lang: &str, text: &str, x: f32, width: f32) {
        let size = 7.5 * self.k;
        let pad = 2.0 * MM;
        let lh = size * LINE;
        let per_line = (((width - 2.0 * pad) / (size * 0.6)).floor() as usize).max(8);
        let mut rows: Vec<Vec<(String, Rgb, bool, bool)>> = Vec::new();
        let mut in_comment = false;
        for line in text.split('\n') {
            let runs = colour_code(line, lang, &mut in_comment);
            // wrapped anywhere at the width of the block
            let mut row: Vec<(String, Rgb, bool, bool)> = Vec::new();
            let mut n = 0;
            for (t, c, b, i) in runs {
                for ch in t.chars() {
                    if n == per_line {
                        rows.push(std::mem::take(&mut row));
                        n = 0;
                    }
                    match row.last_mut() {
                        Some(last) if last.1 == c && last.2 == b && last.3 == i => last.0.push(ch),
                        _ => row.push((ch.to_string(), c, b, i)),
                    }
                    n += 1;
                }
            }
            rows.push(row);
        }
        let mut k = 0;
        while k < rows.len() {
            if self.room() < lh + 2.0 * pad && !self.page_top {
                self.new_page();
            }
            self.page_top = false;
            let top = self.y;
            let fit = (((self.room() - 2.0 * pad) / lh).floor() as usize).max(1);
            let take = fit.min(rows.len() - k);
            let h = take as f32 * lh + 2.0 * pad;
            self.rect(x, top - h, width, h, hex("#f3f3f3"), true);
            for (r, row) in rows[k..k + take].iter().enumerate() {
                let base = top - pad - (r as f32 + 1.0) * lh + (lh - size) / 2.0 + size * 0.22;
                let mut cx = x + pad;
                for (t, c, b, i) in row {
                    let variant = match (*b, *i) {
                        (true, _) => 1,
                        (false, true) => 2,
                        _ => 0,
                    };
                    self.mono(cx, base, t, size, *c, variant);
                    cx += mono_width(t, size);
                }
            }
            self.y = top - h;
            k += take;
        }
    }

    fn table(&mut self, aligns: &[Alignment], rows: &[Vec<Vec<Inline>>], x: f32, width: f32) {
        if rows.is_empty() {
            return;
        }
        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0).max(1);
        // many columns, or a word too long for its column: smaller, and words may break
        let words = |c: &Vec<Inline>| c.iter().filter_map(|i| if let Inline::Text(t, _) = i { Some(t.clone()) } else { None }).collect::<String>();
        let longest = rows.iter().flatten().flat_map(|c| words(c).split_whitespace().map(|w| w.chars().count()).collect::<Vec<_>>()).max().unwrap_or(0);
        let tight = cols >= 6 || longest > 8.max(60 / cols);
        let size = if tight { 7.0 } else { 8.0 } * self.k;
        let pad_x = if tight { 0.9 } else { 1.5 } * MM;
        let pad_y = if tight { 0.6 } else { 0.8 } * MM;
        // column widths: what each column's text needs on one line, shared out when they do not fit
        let mut natural = vec![0.0f32; cols];
        let mut least = vec![0.0f32; cols];
        for (r, row) in rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let atoms = self.atoms(cell, size, r == 0, f32::MAX);
                let w: f32 = atoms.iter().map(|a| a.width()).sum();
                natural[c] = natural[c].max(w + 2.0 * pad_x);
                let widest = atoms.iter().filter(|a| matches!(a, Atom::Glyphs { .. })).map(|a| a.width()).fold(0.0, f32::max);
                least[c] = least[c].max((widest + 2.0 * pad_x).min(width / cols as f32 * 2.0));
            }
        }
        let total: f32 = natural.iter().sum();
        let widths: Vec<f32> = if total <= width {
            natural.clone()
        } else {
            let base: f32 = least.iter().sum();
            if base >= width {
                least.iter().map(|w| w * width / base).collect()
            } else {
                let extra: f32 = natural.iter().zip(&least).map(|(n, l)| n - l).sum::<f32>().max(0.01);
                natural.iter().zip(&least).map(|(n, l)| l + (n - l) * (width - base) / extra).collect()
            }
        };
        let grey = hex("#888888");
        for (r, row) in rows.iter().enumerate() {
            // lay each cell out to know the row's height
            let mut cells: Vec<Vec<Vec<Atom>>> = Vec::new();
            for (c, w) in widths.iter().enumerate() {
                let cell = row.get(c).cloned().unwrap_or_default();
                let atoms = self.atoms(&cell, size, r == 0, w - 2.0 * pad_x);
                cells.push(self.lines(atoms, w - 2.0 * pad_x));
            }
            let lh = size * LINE;
            let h = cells.iter().map(|l| l.len() as f32 * lh).fold(lh, f32::max) + 2.0 * pad_y;
            if h > self.room() && !self.page_top {
                self.new_page();
            }
            self.page_top = false;
            let top = self.y;
            let mut cx = x;
            for (c, lines) in cells.into_iter().enumerate() {
                if r == 0 {
                    self.rect(cx, top - h, widths[c], h, hex("#eeeeee"), true);
                }
                let s = format!("{:.3} {:.3} {:.3} RG {:.2} w {cx:.2} {:.2} {:.2} {h:.2} re S\n", grey.0, grey.1, grey.2, 0.25 * MM, top - h, widths[c]);
                self.over(&s);
                for (k, line) in lines.iter().enumerate() {
                    let base = top - pad_y - (k as f32 + 1.0) * lh + (lh - size) / 2.0 + size * 0.22;
                    let lw: f32 = line.iter().map(|a| a.width()).sum();
                    let mut ax = match aligns.get(c) {
                        Some(Alignment::Right) => cx + widths[c] - pad_x - lw,
                        Some(Alignment::Center) => cx + (widths[c] - lw) / 2.0,
                        _ => cx + pad_x,
                    };
                    for a in line {
                        match a {
                            Atom::Glyphs { text, size, colour, mono: Some(v), .. } => {
                                self.mono(ax, base, text, *size, *colour, *v);
                            }
                            Atom::Glyphs { text, face, size, colour, look, width, .. } => {
                                if look.mark {
                                    self.rect(ax, base - size * 0.28, *width, size * 1.2, hex("#ffed75"), true);
                                }
                                self.text(ax, base, text, *face, *size, *colour);
                            }
                            Atom::Check { ticked, size } => self.check(ax, base, *size, *ticked),
                            Atom::Image { index, w, h } => {
                                if let Some((name, _, _)) = self.image(*index) {
                                    let s = format!("q {w:.2} 0 0 {h:.2} {ax:.2} {base:.2} cm /{name} Do Q\n");
                                    self.over(&s);
                                }
                            }
                            _ => {}
                        }
                        ax += a.width();
                    }
                }
                cx += widths[c];
            }
            self.y = top - h;
        }
    }
}

/// Helvetica advance widths for the printable ascii characters, in 1/1000 of the font size.
const HELV: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556,
    556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778,
    722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222,
    500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// The note as a PDF. `title` is the document title (the note's name), `text_size` small, medium or large.
pub fn render(prepared: &Prepared, files: &Files, title: &str, text_size: &str) -> Result<Vec<u8>> {
    Ok(render_pages(prepared, files, title, text_size)?.0)
}

/// The PDF, and the text that is on each of its pages.
pub fn render_pages(prepared: &Prepared, files: &Files, title: &str, text_size: &str) -> Result<(Vec<u8>, Vec<String>)> {
    render_pages_in(prepared, files, title, text_size, &crate::pages::fonts())
}

/// [`render_pages`] in a set of fonts.
pub fn render_pages_in(prepared: &Prepared, files: &Files, title: &str, text_size: &str, fonts: &Fonts) -> Result<(Vec<u8>, Vec<String>)> {
    let blocks = parse(&prepared.markdown);
    let mut l = Layout {
        pdf: Pdf { pages: Vec::new(), glyphs: HashMap::new(), glyph_list: Vec::new(), images: HashMap::new(), image_objs: Vec::new(), texts: Vec::new() },
        fonts,
        prepared,
        files,
        k: body_size(text_size) / 9.0,
        y: 0.0,
        gap: 0.0,
        page_top: true,
        depth: 0,
    };
    l.new_page();
    l.blocks(&blocks, MARGIN_LEFT, PAGE_W - MARGIN_LEFT - MARGIN_RIGHT);
    // the pages' own text is complete here: the page numbers are not part of it
    let texts = std::mem::take(&mut l.pdf.texts);
    // page numbers: "2 / 5" at the bottom right
    let count = l.pdf.pages.len();
    for p in 0..count {
        let label = format!("{} / {count}", p + 1);
        let size = 6.5;
        let w = label_width(l.fonts, Face::Sans, &label, size);
        let mut tmp_page = std::mem::take(&mut l.pdf.pages);
        l.pdf.pages = vec![(String::new(), String::new())];
        l.text(PAGE_W - MARGIN_RIGHT - w, MARGIN_BOTTOM - 4.0 * MM, &label, Face::Sans, size, hex("#777777"));
        let ops = l.pdf.pages.pop().unwrap().1;
        tmp_page[p].1.push_str(&ops);
        l.pdf.pages = tmp_page;
    }
    let pdf = l.pdf;

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut xobjects = Dictionary::new();
    for (name, face, c) in &pdf.glyph_list {
        let (path, upm) = l.fonts.outline(*face, *c);
        let mut s = Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![(-upm).into(), (-upm).into(), (upm * 3.0).into(), (upm * 3.0).into()] },
            format!("{path}f\n").into_bytes(),
        );
        let _ = s.compress();
        xobjects.set(name.as_str(), Object::Reference(doc.add_object(s)));
    }
    for (name, main, mask) in pdf.image_objs {
        let mut main = main;
        if let Some(m) = mask {
            let mid = doc.add_object(m);
            main.dict.set("SMask", Object::Reference(mid));
        }
        xobjects.set(name.as_str(), Object::Reference(doc.add_object(main)));
    }
    let font = |base: &str| dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base, "Encoding" => "WinAnsiEncoding" };
    let resources = dictionary! {
        "XObject" => xobjects,
        "Font" => dictionary! { "F0" => font("Helvetica"), "F1" => font("Courier"), "F2" => font("Courier-Bold"), "F3" => font("Courier-Oblique"), "F4" => dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Symbol" } },
    };
    let res_id = doc.add_object(resources);
    let mut kids = Vec::new();
    for (under, over) in pdf.pages {
        let mut content = Stream::new(Dictionary::new(), format!("{under}{over}").into_bytes());
        let _ = content.compress();
        let cid = doc.add_object(content);
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), Object::Real(f64::from(PAGE_W)), Object::Real(f64::from(PAGE_H))],
            "Resources" => res_id, "Contents" => cid,
        });
        kids.push(Object::Reference(page));
    }
    let n = kids.len() as i64;
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => n }));
    let info = doc.add_object(dictionary! { "Title" => Object::string_literal(title), "Producer" => "rmfakecloud-rs" });
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    doc.trailer.set("Info", info);
    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    Ok((out, texts))
}

/// The largest side of an image a note shows; a page is drawn at most 1400 pixels wide.
const IMAGE_SIDE: u32 = 8192;

/// An image of the vault, decoded within limits: a file that says it is larger, or needs more memory, is refused
/// before anything is allocated for it, and the note is drawn without it.
fn decode_image(data: &[u8]) -> image::ImageResult<image::DynamicImage> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(IMAGE_SIDE);
    limits.max_image_height = Some(IMAGE_SIDE);
    limits.max_alloc = Some(IMAGE_SIDE as u64 * IMAGE_SIDE as u64 * 4);
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format()?;
    reader.limits(limits);
    reader.decode()
}

#[cfg(test)]
mod tests {

    #[test]
    fn numbers_by_depth() {
        assert_eq!((list_number(3, 0), list_number(1, 1), list_number(27, 1), list_number(4, 2), list_number(9, 2), list_number(2, 3)), ("3".into(), "a".into(), "aa".into(), "iv".into(), "ix".into(), "2".into()));
    }

    use super::*;

    pub const RICH: &str = "---\ntags: x\n---\n# Trip to the coast\n\nPack **bags**, *maps* and ==snacks== #travel #plans/2026\nA second line, not a new paragraph.\n\n> [!warning] Mind the tide\n> It comes in fast.\n\n- [ ] book the train\n- [x] buy a map\n  - nested *item*\n1. first\n2. second\n\n| Day | Plan | Cost |\n|:---|:---:|---:|\n| Mon | Walk | 0 |\n| Tue | Boat trip around the bay | 40 |\n\n```python\ndef hello(name):\n    # say hello\n    return \"hi \" + name  # a very long comment that goes on past the edge of the page for sure\n```\n\nEnergy $E = mc^2$ and $$\\frac{a}{b} \\leq \\sqrt{x}$$\n\n![[pic.png|200]]\n\n![[Other note#Part]]\n\nSee [[Other note|the other note]] and a footnote[^1]. ~~struck~~ `code` %%hidden%% end ^block1\n\n---\n\n```mermaid\ngraph TD; A-->B\n```\n\n[^1]: The footnote text.\n";

    pub fn png() -> Vec<u8> {
        let img = image::RgbaImage::from_fn(40, 20, |x, _| image::Rgba([(x * 6) as u8, 100, 200, if x < 5 { 0 } else { 255 }]));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    fn vault() -> (Vec<String>, HashMap<String, Vec<u8>>) {
        let paths = vec!["Notes/Trip.md".to_string(), "Media/pic.png".to_string(), "Other note.md".to_string()];
        let mut data = HashMap::new();
        data.insert("Media/pic.png".to_string(), png());
        data.insert("Other note.md".to_string(), b"Intro\n\n## Part\nInside the part with **bold**.\n\n## Later\nNot shown".to_vec());
        (paths, data)
    }

    /// The glyph outlines a PDF of `md` draws, in the set `fonts`.
    fn outlines(md: &str, fonts: &Fonts) -> Vec<String> {
        let (paths, data) = vault();
        let files = Files { paths: &paths, data: &data };
        let p = prepare(md, &files, "Notes");
        let (pdf, _) = render_pages_in(&p, &files, "Fonts", "medium", fonts).unwrap();
        let doc = Document::load_mem(&pdf).unwrap();
        doc.objects.values().filter_map(|o| o.as_stream().ok()).filter(|s| s.dict.get(b"Subtype").is_ok_and(|t| t.as_name().is_ok_and(|n| n == b"Form"))).map(|s| String::from_utf8_lossy(&s.decompressed_content().unwrap_or_else(|_| s.content.clone())).into_owned()).collect()
    }

    /// An owner's fonts folder, played by a renamed copy of a free font (no reMarkable font is used): the note's PDF
    /// is set in the owner's face, as the notebook form is, and without the folder in the free one.
    #[test]
    fn a_note_is_set_in_the_owner_s_fonts_when_the_folder_has_them() {
        let dir = tempfile::tempdir().unwrap();
        let stand_in = std::fs::read(format!("{}/tests/fixtures/fonts/IBMPlexSans-Medium.ttf", env!("CARGO_MANIFEST_DIR"))).unwrap();
        std::fs::write(dir.path().join("reMarkableSans-Regular.ttf"), &stand_in).unwrap();
        let own = Fonts::from_dir(dir.path());
        assert_eq!(own.found().len(), 1);
        let theirs = format!("{}f\n", own.outline(Face::Sans, 'x').0);
        let free = format!("{}f\n", Fonts::free().outline(Face::Sans, 'x').0);
        assert_ne!(theirs, free);
        let drawn = outlines("plain x text", &own);
        assert!(drawn.contains(&theirs) && !drawn.contains(&free), "the owner's x");
        let drawn = outlines("plain x text", Fonts::free());
        assert!(drawn.contains(&free) && !drawn.contains(&theirs), "the free x");
        // a line is laid out as long in either set: the owner's face is drawn at the tablet's size for it
        assert!((drawn_size_ratio(&own) - 32.0 / 32.4).abs() < 1e-6);
    }

    fn drawn_size_ratio(fonts: &Fonts) -> f32 {
        drawn(fonts, Face::Sans, 10.0) / 10.0
    }

    #[test]
    fn obsidian_syntax() {
        let (paths, data) = vault();
        let files = Files { paths: &paths, data: &data };
        let p = prepare(RICH, &files, "Notes");
        assert!(!p.markdown.contains("tags: x") && !p.markdown.contains("hidden") && !p.markdown.contains("^block1"));
        assert!(p.markdown.contains(&format!("{MARK_OPEN}snacks{MARK_CLOSE}")));
        assert!(p.markdown.contains(&format!("{TAG_OPEN}#travel{TAG_CLOSE}")) && p.markdown.contains("#plans/2026"));
        assert!(p.markdown.contains("the other note") && !p.markdown.contains("[["));
        assert!(p.markdown.contains(&format!("{CALLOUT_OPEN}warning|Mind the tide{CALLOUT_CLOSE}")));
        assert_eq!(p.images, vec![("Media/pic.png".to_string(), Some(50.0))]);
        assert_eq!(p.embeds.len(), 1);
        assert!(p.embeds[0].0 == "Other note > Part" && p.embeds[0].1.contains("Inside the part") && !p.embeds[0].1.contains("Not shown"));
        assert!(p.used.contains(&"Other note.md".to_string()) && p.wanted.is_empty());
        // code is left alone
        assert!(p.markdown.contains("# say hello") && p.markdown.contains("A-->B"));
        // a file not fetched yet is asked for
        let empty = HashMap::new();
        let p = prepare(RICH, &Files { paths: &paths, data: &empty }, "Notes");
        assert!(p.wanted.contains(&"Media/pic.png".to_string()) && p.wanted.contains(&"Other note.md".to_string()));
    }

    #[test]
    fn maths() {
        assert_eq!(maths_text("E = mc^2"), "E = mc²");
        assert_eq!(maths_text("\\frac{a+b}{2} \\leq \\sqrt{x}"), "(a+b)/2 ≤ √x");
        assert_eq!(maths_text("x_{10} + \\alpha^{n}"), "x₁₀ + αⁿ");
        assert_eq!(maths_text("\\unknown"), "\\unknown");
    }

    #[test]
    fn nested_numbers_as_the_remarkable_shows_them() {
        let (paths, data) = vault();
        let files = Files { paths: &paths, data: &data };
        let p = prepare("1. one\n2. two\n   1. inner\n   2. inner\n      1. deep\n      2. deep\n3. three\n", &files, "Notes");
        let pdf = render(&p, &files, "Nest", "medium").unwrap();
        if let Ok(out) = std::env::var("RM_TEST_PDF_OUT") {
            std::fs::write(out, &pdf).unwrap();
        }
        let doc = Document::load_mem(&pdf).unwrap();
        let text: String = doc.get_pages().values().map(|id| String::from_utf8_lossy(&doc.get_page_content(*id)).into_owned()).collect();
        for label in ["3.", "b.", "ii."] {
            assert!(text.contains(&win_ansi(label)), "{label}");
        }
    }

    #[test]
    fn a_note_becomes_a_pdf() {
        let (paths, data) = vault();
        let files = Files { paths: &paths, data: &data };
        let p = prepare(RICH, &files, "Notes");
        let pdf = render(&p, &files, "Trip", "medium").unwrap();
        let doc = Document::load_mem(&pdf).unwrap();
        let pages = doc.get_pages();
        assert!(!pages.is_empty());
        let (_, id) = pages.iter().next().unwrap();
        let mb = doc.get_dictionary(*id).unwrap().get(b"MediaBox").unwrap().as_array().unwrap().clone();
        assert!((mb[2].as_float().unwrap() - 260.2).abs() < 0.5 && (mb[3].as_float().unwrap() - 462.6).abs() < 0.5);
        let text: String = pages.values().map(|id| String::from_utf8_lossy(&doc.get_page_content(*id)).into_owned()).collect();
        // the searchable copy of the words is there
        assert!(text.contains(&win_ansi("coast")) && text.contains(&win_ansi("tide")));
        // the footnote, the plugin label and the page numbers
        assert!(text.contains(&win_ansi("footnote")) && text.contains(&win_ansi("drawn")) && text.contains(&win_ansi(&format!("1 / {}", pages.len()))));
        // sizes differ by setting
        let small = render(&p, &files, "Trip", "small").unwrap();
        let large = render(&p, &files, "Trip", "large").unwrap();
        assert!(Document::load_mem(&large).unwrap().get_pages().len() >= Document::load_mem(&small).unwrap().get_pages().len());
    }

    /// An image that says it is huge is refused before it is decoded, and the note becomes a PDF without it.
    #[test]
    fn an_oversized_image_is_left_out_of_the_note() {
        fn crc32(data: &[u8]) -> u32 {
            let mut c = !0u32;
            for &b in data {
                c ^= b as u32;
                for _ in 0..8 {
                    c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
                }
            }
            !c
        }
        let mut good = Vec::new();
        image::DynamicImage::new_luma8(40, 30).write_to(&mut std::io::Cursor::new(&mut good), image::ImageFormat::Png).unwrap();
        assert!(decode_image(&good).is_ok());
        // the same file with its header saying a larger size, its checksum made right again
        let mut huge = good.clone();
        huge[16..20].copy_from_slice(&100_000u32.to_be_bytes());
        huge[20..24].copy_from_slice(&100_000u32.to_be_bytes());
        let crc = crc32(&huge[12..29]);
        huge[29..33].copy_from_slice(&crc.to_be_bytes());
        assert!(matches!(decode_image(&huge), Err(image::ImageError::Limits(_))));

        let images = |pdf: &[u8]| Document::load_mem(pdf).unwrap().objects.values().filter(|o| o.as_stream().is_ok_and(|s| s.dict.get(b"Subtype").and_then(|t| t.as_name()).is_ok_and(|n| n == b"Image"))).count();
        let md = "Before the picture.\n\n![[pic.png]]\n\nAfter the picture.";
        let paths = vec!["Notes/Trip.md".to_string(), "Media/pic.png".to_string()];
        let render_with = |picture: &[u8]| {
            let mut data = HashMap::new();
            data.insert("Media/pic.png".to_string(), picture.to_vec());
            let files = Files { paths: &paths, data: &data };
            render(&prepare(md, &files, "Notes"), &files, "Trip", "medium").unwrap()
        };
        assert!(images(&render_with(&good)) >= 1, "a picture within the limits is drawn");
        let pdf = render_with(&huge);
        assert_eq!(images(&pdf), 0, "the oversized picture is left out");
        let doc = Document::load_mem(&pdf).unwrap();
        let text: String = doc.get_pages().values().map(|id| String::from_utf8_lossy(&doc.get_page_content(*id)).into_owned()).collect();
        assert!(text.contains(&win_ansi("Before")) && text.contains(&win_ansi("After")), "the note's text is all there");
    }

    /// RM_MDPDF_OUT=<file>: writes the rich test note as a PDF to look at.
    #[test]
    #[ignore]
    fn write_sample() {
        let Ok(out) = std::env::var("RM_MDPDF_OUT") else { return };
        let (paths, data) = vault();
        let files = Files { paths: &paths, data: &data };
        let p = prepare(RICH, &files, "Notes");
        std::fs::write(out, render(&p, &files, "Trip", "medium").unwrap()).unwrap();
    }
}
