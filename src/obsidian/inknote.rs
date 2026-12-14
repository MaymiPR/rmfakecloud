//! The handwriting section of a note: what was written on the note's reMarkable document, shown at the end of the
//! same note between two marker lines. The section is the server's: it is cut off before the note is hashed, merged,
//! drawn as a PDF or put into a notebook, and put back when the server writes the note, so it is never taken for
//! the user's text. Deleting it in Obsidian deletes no handwriting: the next pass writes it again.
//! A section that was written in, or whose last line is gone, is no longer the server's: it stays as the user's
//! text and a new section is written at the end of the note.
//!
//! ```text
//! (the note's own text)
//!
//! %% reMarkable handwriting: made by the server, edits here are replaced %%
//! ## Handwriting
//!
//! Page 2
//! ![[reMarkable/Ink/Notes/Trip/Notebook page 02.svg]]
//! %% end of reMarkable handwriting %%
//! ```
//!
//! `%% ... %%` is a comment in Obsidian, so the marker lines do not show when the note is read.

/// How every first marker line starts.
const START: &str = "%% reMarkable handwriting";
/// The first marker line of a note whose own text ends with a line break, and of one whose text does not: the
/// section starts on a line of its own either way, and cutting it off gives back the text exactly as it was.
const START_AFTER_BREAK: &str = "%% reMarkable handwriting: made by the server, edits here are replaced %%";
const START_NO_BREAK: &str = "%% reMarkable handwriting: made by the server, edits here are replaced; the note ends without a line break %%";
const END: &str = "%% end of reMarkable handwriting";
const END_LINE: &str = "%% end of reMarkable handwriting %%";

/// The pages written on in one form of a note's document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// "notebook" or "pdf"
    pub form: String,
    /// set for handwriting of a document that is no longer on the reMarkable: what its pages are called
    pub label: String,
    /// page number -> what the note embeds for it (a vault path, with `#page=N` for a page of a PDF)
    pub pages: Vec<(usize, String)>,
    /// pages whose text has changed a lot since they were written on: said beside the page's name
    pub moved: Vec<usize>,
}

/// What is said beside the name of a page whose text is mostly other words than when it was written on.
const MOVED: &str = " (the note's text on this page has changed a lot since you wrote on it)";

/// The words of a page's text, kept small: each word as four hex digits of a hash, sorted, each once.
pub fn words(text: &str) -> String {
    use sha1::{Digest, Sha1};
    let set: std::collections::BTreeSet<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| hex::encode(&Sha1::digest(w.to_lowercase().as_bytes())[..2]))
        .collect();
    set.into_iter().collect::<Vec<_>>().join("")
}

/// True when fewer than half of the words of either page are on both (`a`, `b` as `words` gives them).
pub fn mostly_other_words(a: &str, b: &str) -> bool {
    let set = |s: &str| -> std::collections::BTreeSet<String> { s.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).to_string()).collect() };
    let (a, b) = (set(a), set(b));
    let all = a.union(&b).count();
    all > 0 && a.intersection(&b).count() * 2 < all
}

/// A note's text as it is in the vault, in two parts: the user's own text, and the section as it stands ("" when the
/// note has none). Text typed below the section belongs to the user and stays in the first part.
///
/// Only a section the server wrote is taken for one: a first marker line exactly as the server writes it, outside a
/// code block, then nothing but the lines the server writes (the heading, page names, embeds, empty lines), then the
/// last marker line. Anything else that looks like a marker is the user's text and stays where it is: a section
/// whose last line was deleted or retyped, one that was written in, a line that quotes the marker.
pub fn split(text: &str) -> (String, String) {
    let mut at = 0;
    let mut fence: Option<&str> = None;
    let mut found = None;
    let mut lines = text.split_inclusive('\n');
    while let Some(line) = lines.next() {
        let here = at;
        at += line.len();
        let t = line.trim_end();
        let mark = ["```", "~~~"].into_iter().find(|m| t.trim_start().starts_with(m));
        match (fence, mark) {
            (None, Some(m)) => fence = Some(m),
            (Some(open), Some(m)) if open == m => fence = None,
            _ => {}
        }
        if fence.is_some() || !(t == START_AFTER_BREAK || t == START_NO_BREAK) {
            continue;
        }
        // the server's lines up to the last marker line
        let mut end = at;
        let mut closed = false;
        for next in lines.clone() {
            end += next.len();
            let n = next.trim_end();
            if n == END_LINE {
                closed = true;
                break;
            }
            if !own_line(n) {
                break;
            }
        }
        if closed {
            found = Some((here, end, t == START_NO_BREAK));
            break;
        }
    }
    let Some((from, to, no_break)) = found else { return (text.to_string(), String::new()) };
    // the line break the server put between the text and the section goes with the section
    let mut body = &text[..from];
    body = body.strip_suffix('\n').unwrap_or(body);
    if no_break {
        body = body.strip_suffix('\n').unwrap_or(body);
    }
    (format!("{body}{}", &text[to..]), text[from..to].trim_end().to_string())
}

/// How an embed the server writes in its section starts: every drawing is under the Ink folder.
const OWN_EMBED: &str = "![[reMarkable/Ink/";

/// True for a line the server writes inside its section.
fn own_line(line: &str) -> bool {
    let line = line.strip_suffix(MOVED).unwrap_or(line);
    let page = |s: &str| s.strip_prefix("age ").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    line.is_empty()
        || line == "## Handwriting"
        // an embed of a drawing the server keeps: one the user put between the lines is theirs, and with it the
        // section is not the server's any more
        || (line.starts_with(OWN_EMBED) && line.ends_with("]]") && !line[3..line.len() - 2].contains("]]"))
        || line.strip_prefix('P').is_some_and(page)
        || line.rsplit_once(", p").is_some_and(|(label, rest)| !label.is_empty() && page(rest))
}

/// True when the text has a line that starts like one of the section's marker lines but is not part of a section
/// the server wrote: such a note keeps that text as the user's, and gets its section at the end like any other.
pub fn stray_marker(text: &str) -> bool {
    body(text).lines().any(|l| l.starts_with(START) || l.starts_with(END))
}

/// The note's own text, without the section.
pub fn body(text: &str) -> String {
    split(text).0
}

/// The section for these pages, or "" when nothing is written on. `forms` in the order they are shown: the form
/// that is on the reMarkable first.
pub fn section(forms: &[Shown]) -> String {
    let forms: Vec<&Shown> = forms.iter().filter(|f| !f.pages.is_empty()).collect();
    if forms.is_empty() {
        return String::new();
    }
    let mut out = vec![START_AFTER_BREAK.to_string(), "## Handwriting".to_string()];
    for f in &forms {
        for (n, embed) in &f.pages {
            let page = match (forms.len(), f.form.as_str()) {
                _ if !f.label.is_empty() => format!("{}, page {n}", f.label),
                (1, _) => format!("Page {n}"),
                (_, "notebook") => format!("Notebook, page {n}"),
                _ => format!("PDF, page {n}"),
            };
            out.push(String::new());
            out.push(if f.moved.contains(n) { format!("{page}{MOVED}") } else { page });
            out.push(format!("![[{embed}]]"));
        }
    }
    out.push(END_LINE.to_string());
    out.join("\n")
}

/// The note as it is written to the vault: the user's text, then the section (as `section` gives it, or as `split`
/// found it).
pub fn join(body: &str, section: &str) -> String {
    if section.is_empty() {
        return body.to_string();
    }
    let (first, rest) = section.split_once('\n').unwrap_or((section, ""));
    if body.is_empty() || body.ends_with('\n') {
        format!("{body}\n{START_AFTER_BREAK}\n{rest}\n")
    } else if first.starts_with(START) {
        format!("{body}\n\n{START_NO_BREAK}\n{rest}\n")
    } else {
        format!("{body}\n\n{section}\n")
    }
}

/// True when two sections show the same thing (the first marker line differs with how the note's text ends).
pub fn same(a: &str, b: &str) -> bool {
    let rest = |s: &str| s.split_once('\n').map(|x| x.1.trim_end().to_string()).unwrap_or_default();
    a.is_empty() == b.is_empty() && rest(a) == rest(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages() -> Vec<Shown> {
        vec![Shown { form: "notebook".into(), pages: vec![(2, "reMarkable/Ink/Notes/Trip/Notebook page 02.svg".into())], ..Default::default() }]
    }

    #[test]
    fn a_note_without_a_section_is_all_the_users() {
        for text in ["", "one line", "# Trip\n\nPack bags\n", "ends in two\n\n"] {
            assert_eq!(split(text), (text.to_string(), String::new()));
            assert_eq!(join(text, ""), text);
        }
    }

    #[test]
    fn the_text_comes_back_exactly_as_it_was() {
        let sec = section(&pages());
        assert!(sec.starts_with(START_AFTER_BREAK) && sec.ends_with(END_LINE) && sec.contains("\n## Handwriting\n\nPage 2\n![[reMarkable/Ink/Notes/Trip/Notebook page 02.svg]]\n"), "{sec}");
        for text in ["", "one line", "# Trip\n\nPack bags\n", "ends in two\n\n", "ends in three\n\n\n", "\n"] {
            let whole = join(text, &sec);
            let (body, found) = split(&whole);
            assert_eq!(body, text, "{whole:?}");
            assert!(same(&found, &sec), "{found:?}");
            // written again with what was found, nothing moves
            assert_eq!(join(&body, &found), whole);
            // the section is on lines of its own
            assert!(whole.contains(&format!("\n{START}")) || whole.starts_with(START) || text.is_empty(), "{whole:?}");
        }
    }

    #[test]
    fn what_the_user_does_around_the_section() {
        let sec = section(&pages());
        let whole = join("Text\n", &sec);
        // typed above it
        let edited = whole.replacen("Text\n", "Text\nMore\n", 1);
        assert_eq!(body(&edited), "Text\nMore\n");
        // typed below it: the user's, and kept
        let below = format!("{whole}A line below\n");
        assert_eq!(split(&below).0, "Text\nA line below\n");
        // a section that is not the server's is not a section
        assert!(!stray_marker(&whole) && !stray_marker(&below) && !stray_marker("Text\n"));
        // the whole section deleted: nothing of it is left in the text
        assert_eq!(split("Text\n"), ("Text\n".to_string(), String::new()));
    }

    #[test]
    fn both_forms_are_named_when_both_have_handwriting() {
        let mut forms = pages();
        forms.push(Shown { form: "pdf".into(), pages: vec![(1, "reMarkable/Ink/Notes/Trip/PDF.pdf#page=1".into())], ..Default::default() });
        let sec = section(&forms);
        assert!(sec.contains("Notebook, page 2\n![[reMarkable/Ink/Notes/Trip/Notebook page 02.svg]]") && sec.contains("PDF, page 1\n![[reMarkable/Ink/Notes/Trip/PDF.pdf#page=1]]"), "{sec}");
        assert_eq!(section(&[Shown { form: "pdf".into(), ..Default::default() }]), "");
        // an embed of the user's own between the section's lines: the text is theirs, none of it is taken away
        let sec = section(&forms);
        let theirs = join("Text\n", &sec.replace("\nPDF, page 1\n", "\n![[Holiday.png]]\nPDF, page 1\n"));
        assert!(theirs.contains("![[Holiday.png]]") && split(&theirs).0 == theirs && stray_marker(&theirs), "{theirs}");
        // a page whose text is mostly other words now says so, and the section is still the server's
        forms[1].moved = vec![1];
        let sec = section(&forms);
        assert!(sec.contains("PDF, page 1 (the note's text on this page has changed a lot since you wrote on it)\n![["), "{sec}");
        assert_eq!(split(&join("Text\n", &sec)).0, "Text\n");
        let (was, now, other) = (words("Pack the bags, book the train."), words("Pack the bags and book the night train"), words("Something else entirely stands here now"));
        assert!(!mostly_other_words(&was, &now) && mostly_other_words(&was, &other) && !mostly_other_words(&was, &was) && !mostly_other_words("", ""));
    }

    /// Finding 3 of the data-loss review: text was cut off from a marker that no section followed.
    #[test]
    fn only_a_section_the_server_wrote_is_replaced() {
        let sec = section(&pages());
        let whole = join("Text\n", &sec);
        // the last marker line deleted, and the user wrote on below it
        let open = format!("{}My own lines\nand more\n", whole.replace(&format!("{END_LINE}\n"), ""));
        assert_eq!(split(&open), (open.clone(), String::new()));
        assert!(join(&split(&open).0, &sec).contains("My own lines\nand more\n"));
        // the last marker line retyped
        let retyped = format!("{}Below\n", whole.replace(END_LINE, "%% end %%"));
        assert_eq!(split(&retyped).0, retyped);
        // written inside the section
        let inside = whole.replace("Page 2\n", "Page 2\nThis is where I fell asleep\n");
        assert_eq!(split(&inside), (inside.clone(), String::new()));
        // a line of the user's that starts as the marker does, in a note with no handwriting
        let quoted = "Text\n%% reMarkable handwriting is the best %%\nMore text\n";
        assert_eq!(split(quoted), (quoted.to_string(), String::new()));
        assert!(stray_marker(quoted) && stray_marker(&open) && stray_marker(&inside));
        // the marker lines quoted in a code block, with the real section after it
        let fenced = format!("```\n{sec}\n```\nText\n");
        let both = join(&fenced, &sec);
        assert_eq!(split(&both).0, fenced);
        assert!(same(&split(&both).1, &sec));
        // in each case the note written again keeps every line of the user's
        for text in [open.as_str(), retyped.as_str(), inside.as_str(), quoted] {
            let written = join(&split(text).0, &sec);
            assert!(written.starts_with(text) && same(&split(&written).1, &sec), "{written}");
        }
        // every caption the server writes is its own
        for line in ["Page 12", "Notebook, page 2", "PDF, page 1", "Earlier notebook 2026-12-13 1417, page 3", "", "## Handwriting", "![[reMarkable/Ink/a b/PDF.pdf#page=1]]"] {
            assert!(own_line(line), "{line}");
        }
        for line in ["Page two", "page 2", "Pages", "![[a]] and text", "## Handwriting 2", ", page 2", "Page "] {
            assert!(!own_line(line), "{line}");
        }
    }
}
