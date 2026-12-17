//! Lines of Markdown as a reMarkable page's typed text holds them: headings, lists, check boxes, bold and italic.
//!
//! Bold and italic on the reMarkable are codes inside the text, each taking one id like a character: 1 bold on,
//! 2 bold off, 3 italic on, 4 italic off. Here each code is a private-use character (U+E001 to U+E004), so a diff
//! of the text treats it like a letter.

use regex::Regex;
use std::sync::LazyLock;

pub const BOLD_ON: u32 = 1;
pub const BOLD_OFF: u32 = 2;
pub const ITALIC_ON: u32 = 3;
pub const ITALIC_OFF: u32 = 4;
const CODE_BASE: u32 = 0xE000;

/// A character with its bold and italic.
pub type Styled = (char, bool, bool);

pub fn code_char(code: u32) -> char {
    char::from_u32(CODE_BASE + code).unwrap_or('\u{E000}')
}

pub fn char_code(c: char) -> Option<u32> {
    let n = (c as u32).wrapping_sub(CODE_BASE);
    (0 < n && n < 256).then_some(n)
}

/// One line: its indent, what kind of line it is, and its text.
pub struct Line<'a> {
    pub indent: &'a str,
    pub heading: Option<usize>,
    /// Some(ticked) for a check box
    pub check: Option<bool>,
    pub bullet: bool,
    pub number: bool,
    pub text: &'a str,
    /// where the text starts in the line (bytes)
    pub text_at: usize,
}

static LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?P<indent>[\t ]*)(?:(?P<h>#{1,3}) |(?P<check>- \[(?P<tick>[ xX])\] )|(?P<bullet>[-*+] )|(?P<number>\d+[.)] ))?(?P<text>.*)$").unwrap()
});

pub fn parse_line(line: &str) -> Line<'_> {
    let c = LINE.captures(line).expect("the line pattern matches every line");
    let text = c.name("text").unwrap();
    Line {
        indent: c.name("indent").map(|m| m.as_str()).unwrap_or(""),
        heading: c.name("h").map(|m| m.as_str().len()),
        check: c.name("tick").map(|m| m.as_str() != " "),
        bullet: c.name("bullet").is_some(),
        number: c.name("number").is_some(),
        text: text.as_str(),
        text_at: text.start(),
    }
}

/// Inline marks: `***x***`, `___x___`, `**x**`, `__x__`, `*x*`, `_x_`, with no space just inside the marks (the
/// pattern `(\*\*\*|___|\*\*|__|\*|_)(?=\S)(.+?)(?<=\S)\1`, matched left to right). Returns (start, end, mark length,
/// inner start, inner end) in chars.
fn inline_matches(s: &[char]) -> Vec<(usize, usize, usize)> {
    const MARKS: [&str; 6] = ["***", "___", "**", "__", "*", "_"];
    let mut out = Vec::new();
    let mut i = 0;
    'scan: while i < s.len() {
        for m in MARKS {
            let mk: Vec<char> = m.chars().collect();
            let n = mk.len();
            if s.len() < i + n || s[i..i + n] != mk[..] {
                continue;
            }
            let inner = i + n;
            if inner >= s.len() || s[inner].is_whitespace() {
                continue;
            }
            // lazy: the first end that closes the match
            let mut e = inner + 1;
            while e + n <= s.len() {
                if s[e..e + n] == mk[..] && !s[e - 1].is_whitespace() {
                    out.push((i, e + n, n));
                    i = e + n;
                    continue 'scan;
                }
                e += 1;
            }
        }
        i += 1;
    }
    out
}

/// Markdown bold and italic as [(char, bold, italic)]. `_` only counts at word edges.
pub fn styled_chars(md: &str) -> Vec<(char, bool, bool)> {
    let s: Vec<char> = md.chars().collect();
    styled(&s, false, false)
}

fn styled(s: &[char], bold: bool, italic: bool) -> Vec<(char, bool, bool)> {
    let mut out = Vec::new();
    let mut pos = 0;
    for (start, end, n) in inline_matches(s) {
        if s[start] == '_' && ((start > 0 && s[start - 1].is_alphanumeric()) || (end < s.len() && s[end].is_alphanumeric())) {
            continue;
        }
        if start < pos {
            continue;
        }
        out.extend(s[pos..start].iter().map(|c| (*c, bold, italic)));
        let b = bold || n >= 2;
        let it = italic || n == 1 || n == 3;
        out.extend(styled(&s[start + n..end - n], b, it));
        pos = end;
    }
    out.extend(s[pos..].iter().map(|c| (*c, bold, italic)));
    out
}

/// A line without its bold and italic marks.
pub fn strip_inline(text: &str) -> String {
    // `(\*\*\*|\*\*|\*)(.+?)\1` replaced by its inside: done by hand, the pattern needs a backreference
    let s: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    'scan: while i < s.len() {
        for n in [3usize, 2, 1] {
            if i + n <= s.len() && s[i..i + n].iter().all(|c| *c == '*') {
                let mut e = i + n + 1;
                while e + n <= s.len() {
                    if s[e..e + n].iter().all(|c| *c == '*') {
                        out.extend(&s[i + n..e]);
                        i = e + n;
                        continue 'scan;
                    }
                    e += 1;
                }
            }
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

/// [(char, bold, italic)] as Markdown, the marks around each run's words (spaces stay outside).
pub fn chars_to_md(chars: &[(char, bool, bool)]) -> String {
    let mut spans: Vec<(String, bool, bool)> = Vec::new();
    for &(c, b, i) in chars {
        match spans.last_mut() {
            Some(last) if last.1 == b && last.2 == i => last.0.push(c),
            _ => spans.push((c.to_string(), b, i)),
        }
    }
    let mut out = String::new();
    for (text, b, i) in spans {
        out.push_str(&span_md(&text, b, i));
    }
    out
}

pub fn span_md(text: &str, bold: bool, italic: bool) -> String {
    let core = text.trim();
    if core.is_empty() {
        return text.to_string();
    }
    let lead = &text[..text.len() - text.trim_start().len()];
    let trail = &text[text.trim_end().len()..];
    let mark = match (bold, italic) {
        (true, true) => "***",
        (true, false) => "**",
        (false, true) => "*",
        _ => "",
    };
    format!("{lead}{mark}{core}{mark}{trail}")
}

/// One line of Markdown as text with the reMarkable's formatting codes, starting and ending plain.
pub fn md_to_tokens(md: &str) -> String {
    let mut out = String::new();
    let (mut bold, mut italic) = (false, false);
    let mut chars = styled_chars(md);
    chars.push(('\0', false, false));
    let last = chars.len() - 1;
    for (k, (c, b, i)) in chars.into_iter().enumerate() {
        if italic && !i {
            out.push(code_char(ITALIC_OFF));
        }
        if bold && !b {
            out.push(code_char(BOLD_OFF));
        }
        if b && !bold {
            out.push(code_char(BOLD_ON));
        }
        if i && !italic {
            out.push(code_char(ITALIC_ON));
        }
        bold = b;
        italic = i;
        if k != last {
            out.push(c);
        }
    }
    out
}

/// The codes in `tokens` applied: [(char, bold, italic)] and the state at the end.
pub fn tokens_state(tokens: &str, mut bold: bool, mut italic: bool) -> (Vec<Styled>, (bool, bool)) {
    let mut chars = Vec::new();
    for c in tokens.chars() {
        match char_code(c) {
            Some(BOLD_ON) => bold = true,
            Some(BOLD_OFF) => bold = false,
            Some(ITALIC_ON) => italic = true,
            Some(ITALIC_OFF) => italic = false,
            Some(_) => {}
            None => chars.push((c, bold, italic)),
        }
    }
    (chars, (bold, italic))
}

/// The next step towards `md` from `base` (the reMarkable's text, as Markdown).
///
/// The reMarkable applies a formatting code that arrives in a sync only to the letters it already has between that
/// code and the next one (measured on software 3.29): bold sent together with new text, or bold and italic switched
/// on at the same spot, comes out plain. So changes go in steps, each sent once the reMarkable has the one before:
/// new text plain, then bold (italic left out where it would sit next to the bold), then everything as written.
/// Returns `md` itself when it can be sent as it is.
pub fn defer_formatting(md: &str, base: &str) -> String {
    let mut known: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for l in base.split('\n') {
        let t = parse_line(l).text;
        known.insert(strip_inline(t).trim().to_string(), t.to_string());
    }
    let mut out = Vec::new();
    let mut held = false;
    for line in md.split('\n') {
        let m = parse_line(line);
        let text = m.text;
        let plain = strip_inline(text);
        if plain == text {
            out.push(line.to_string());
            continue;
        }
        let Some(before_md) = known.get(plain.trim()) else {
            out.push(format!("{}{plain}", &line[..m.text_at]));
            held = true;
            continue;
        };
        let chars = styled_chars(text);
        let before = styled_chars(before_md);
        let had_both: std::collections::HashSet<usize> = before.iter().enumerate().filter(|(_, c)| c.1 && c.2).map(|(k, _)| k).collect();
        let needs: std::collections::HashSet<usize> = chars.iter().enumerate().filter(|(k, c)| c.1 && c.2 && !had_both.contains(k)).map(|(k, _)| k).collect();
        if !needs.is_empty() && chars.len() == before.len() {
            let bold_only: Vec<(char, bool, bool)> = chars.iter().enumerate().map(|(k, &(c, b, i))| (c, b, i && !(b && needs.contains(&k)))).collect();
            let step = chars_to_md(&bold_only);
            if &step != before_md {
                out.push(format!("{}{step}", &line[..m.text_at]));
                held = true;
                continue;
            }
        }
        out.push(line.to_string());
    }
    if held {
        out.join("\n")
    } else {
        md.to_string()
    }
}

/// The list level of an indent: tabs, or two or four spaces a level; at most 2.
pub fn indent_level(ws: &str) -> usize {
    let tabs = ws.matches('\t').count();
    let spaces = ws.chars().filter(|c| *c != '\t').count();
    (tabs + if spaces >= 4 { spaces / 4 } else { spaces / 2 }).min(2)
}

/// A line without its bold and italic marks, the way lines are compared between the note and the reMarkable.
pub fn key(line: &str) -> String {
    line.replace('*', "").trim_end().to_string()
}

/// Did the reMarkable's user change this line? `before` and `now` hold the same words. With `fresh` (the server
/// wrote the page since the last look) marks that only went missing are the reMarkable dropping them, not an edit.
pub fn edited_line(before: &str, now: &str, fresh: bool) -> bool {
    if before.trim_end() == now.trim_end() {
        return false;
    }
    !(fresh && now.matches('*').count() < before.matches('*').count())
}

/// Equal apart from bold and italic marks.
pub fn same_words(a: &str, b: &str) -> bool {
    a.split('\n').map(key).eq(b.split('\n').map(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks() {
        let s = styled_chars("a **b** *c* ***d*** snake_case _e_");
        let bold: String = s.iter().filter(|c| c.1 && !c.2).map(|c| c.0).collect();
        let italic: String = s.iter().filter(|c| c.2 && !c.1).map(|c| c.0).collect();
        let both: String = s.iter().filter(|c| c.1 && c.2).map(|c| c.0).collect();
        // as in Python: the `_` of snake_case opens a match up to the last `_`, which is dropped (not at a word edge)
        assert_eq!((bold.as_str(), italic.as_str(), both.as_str()), ("b", "c", "d"));
        assert_eq!(chars_to_md(&s), "a **b** *c* ***d*** snake_case _e_");
        assert_eq!(styled_chars("x _e_ y")[2], ('e', false, true));
        assert_eq!(strip_inline("a **b** *c* ***d***"), "a b c d");
        assert_eq!(styled_chars("** not bold**").iter().filter(|c| c.1).count(), 0);
        let t = md_to_tokens("x **y**");
        assert_eq!(t, format!("x {}y{}", code_char(1), code_char(2)));
        let (chars, end) = tokens_state(&t, false, false);
        assert_eq!(chars_to_md(&chars), "x **y**");
        assert_eq!(end, (false, false));
    }

    #[test]
    fn formatting_goes_in_steps() {
        // new words go first without their marks
        assert_eq!(defer_formatting("Hello **big** world", ""), "Hello big world");
        // then the bold
        assert_eq!(defer_formatting("Hello **big** world", "Hello big world"), "Hello **big** world");
        // bold and italic together: the bold first
        assert_eq!(defer_formatting("- ***x***", "- x"), "- **x**");
        assert_eq!(defer_formatting("- ***x***", "- **x**"), "- ***x***");
        assert_eq!(defer_formatting("plain", "other"), "plain");
    }

    #[test]
    fn lines() {
        let l = parse_line("\t- [x] Done **now**");
        assert_eq!((l.indent, l.check, l.text), ("\t", Some(true), "Done **now**"));
        assert_eq!(parse_line("## Head").heading, Some(2));
        assert!(parse_line("12. item").number && parse_line("* item").bullet);
        assert_eq!(indent_level("    "), 1);
        assert_eq!(indent_level("\t\t\t"), 2);
        assert!(same_words("a **b**", "a b") && !edited_line("**a**", "a", true) && edited_line("a", "**a**", true));
    }
}
