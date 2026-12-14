//! Folds a vault of the layout before the handwriting section into one note per note.
//!
//! Before, what was written on a sent note's document came back as notes beside it: "Trip (ink).md" for its PDF,
//! "Trip (ink notebook).md" for its notebook, and one with a date for each document a switch or a change put away.
//! The note itself was moved into a folder of its name to hold them, and their drawings were kept under
//! reMarkable/Ink. The fold shows all of that handwriting in the note's own section, moves the note back to where
//! it was, and takes the ink notes and the files they showed out of the vault.
//!
//! Nothing is deleted without a copy: everything the fold takes out of the vault is saved first, as one zip at the
//! paths it had, in the account's Obsidian folder on the server. `plan` decides what happens and changes nothing;
//! the web ui lists it before the fold is run.

use super::engine::{base_of, join, parent_of, stem_of, Engine};
use super::inknote;
use super::notes::{ink_dir, INK_DIR, INK_NOTE};
use super::state::FormInk;
use anyhow::Result;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

/// "Trip (ink)", "Trip (ink notebook)", "Trip (ink 2026-12-13 1417)", "Trip (ink notebook 2026-12-13 1417)"
static STEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.*) \(ink( notebook)?( [^)]*)?\)$").unwrap());
static PAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^### Page (\d+)\s*$").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[\[([^\]|#]+)(?:#page=(\d+))?[^\]]*\]\]").unwrap());
/// A Markdown link or embed: `[text](target)`, `![](<a target> "title")`.
static MD_LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\]\(\s*(?:<([^>\n]+)>|([^)\s]+))[^)\n]*\)"#).unwrap());

/// The files a text links to or embeds, as the links name them: wikilinks, and Markdown links with their escapes
/// taken out. A link's heading or page (`#...`) and a query are not part of the file.
pub fn links(text: &str) -> Vec<String> {
    let wiki = LINK.captures_iter(text).map(|c| c[1].to_string());
    let md = MD_LINK.captures_iter(text).filter_map(|c| {
        let raw = c.get(1).or_else(|| c.get(2))?.as_str();
        let raw = raw.split(['#', '?']).next().unwrap_or(raw);
        Some(urlencoding::decode(raw).map(|d| d.into_owned()).unwrap_or_else(|_| raw.to_string()))
    });
    wiki.chain(md).map(|l| l.trim().to_string()).filter(|l| !l.is_empty() && !l.contains("://")).collect()
}

/// The files a canvas shows: its file cards, and what the text of its text cards links to.
pub fn canvas_links(raw: &[u8]) -> Vec<String> {
    let Ok(v) = serde_json::from_slice::<Value>(raw) else {
        // not read as a canvas: every path-like string in it counts, so nothing it may show is taken away
        return links(&String::from_utf8_lossy(raw));
    };
    let mut out = Vec::new();
    for node in v.get("nodes").and_then(|n| n.as_array()).into_iter().flatten() {
        if let Some(f) = node.get("file").and_then(|f| f.as_str()) {
            out.push(f.trim().to_string());
        }
        if let Some(t) = node.get("text").and_then(|t| t.as_str()) {
            out.extend(links(t));
        }
    }
    out
}

/// True when a link names the file: by its whole path, by its name alone, or by the end of its path (the shortest
/// path Obsidian writes when two files share a name), from the vault's root or from a note's folder (`./`, `../`).
/// Letters compare without case, as Obsidian resolves links.
fn names(link: &str, file: &str) -> bool {
    let link = link.replace('\\', "/");
    let link: Vec<String> = link.split('/').filter(|p| !p.is_empty() && *p != "." && *p != "..").map(str::to_lowercase).collect();
    let file: Vec<String> = file.split('/').map(str::to_lowercase).collect();
    !link.is_empty() && file.ends_with(&link)
}

/// The labels of a note's earlier ink notes, in their order: two with the same label (two undated ones of one
/// form, one of them in the note's Ink folder) get a number, so each has files and a place in the section of its
/// own.
pub fn labels(inks: &[InkNote]) -> Vec<String> {
    let mut used: BTreeSet<String> = BTreeSet::new();
    inks.iter()
        .map(|ink| {
            let (own, mut label, mut n) = (ink.label(), ink.label(), 2);
            while !used.insert(label.to_lowercase()) {
                label = format!("{own} {n}");
                n += 1;
            }
            label
        })
        .collect()
}

/// Where the folds' saved files are, in the account's Obsidian folder on the server.
pub const SAVED_DIR: &str = "folded";

/// An ink note of the layout before, as its text reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InkNote {
    pub path: String,
    /// the name of the note it belongs to
    pub of: String,
    /// drawn from the note's notebook, not from its PDF
    pub notebook: bool,
    /// the date in its name: the document it was drawn from was put away then ("" for the one in use)
    pub when: String,
    /// the pages it shows: page number, the vault file embedded for it, true when that is a page of a PDF
    pub pages: Vec<(usize, String, bool)>,
    /// every vault file its text names
    pub files: BTreeSet<String>,
}

impl InkNote {
    /// The folder it belongs to: an "Ink" folder inside a note's folder counts as the note's folder.
    fn home(&self) -> &str {
        let d = parent_of(&self.path);
        if base_of(d) == "Ink" {
            parent_of(d)
        } else {
            d
        }
    }

    /// What the note's section calls its pages.
    pub fn label(&self) -> String {
        let form = if self.notebook { "notebook" } else { "PDF" };
        match self.when.as_str() {
            "" => format!("Older {form}"),
            when => format!("Earlier {form} {when}"),
        }
    }
}

/// Reads an ink note. None for a note whose name is not an ink note's.
pub fn parse(path: &str, text: &str) -> Option<InkNote> {
    let c = STEM.captures(stem_of(path))?;
    let mut ink = InkNote { path: path.to_string(), of: c[1].to_string(), notebook: c.get(2).is_some(), when: c.get(3).map(|w| w.as_str().trim().to_string()).unwrap_or_default(), ..Default::default() };
    // "(ink notebook)" reads as a notebook with no date, not as a PDF put away on the day "notebook"
    let mut page = 0;
    for line in text.lines() {
        if let Some(c) = PAGE.captures(line) {
            page = c[1].parse().unwrap_or(0);
            continue;
        }
        for c in LINK.captures_iter(line) {
            let file = c[1].trim().to_string();
            // the one embedded under a page heading is the page; a link beside it ("As PDF") only names a file
            if line.trim_start().starts_with("![[") && page > 0 && !ink.pages.iter().any(|p| p.0 == page) {
                ink.pages.push((page, file.clone(), c.get(2).is_some()));
            }
            ink.files.insert(file);
        }
    }
    Some(ink)
}

/// What the fold needs to know of a note's record.
#[derive(Clone, Debug, Default)]
pub struct Known {
    /// the form of the note's document on the reMarkable right now (true: a notebook); None with no document there
    pub live: Option<bool>,
    /// that document's id
    pub id: String,
}

/// What the fold does with one note.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoteFold {
    /// the note, where it is now
    pub note: String,
    /// where it is moved to
    pub to: Option<String>,
    /// why it stays in its folder
    pub stays: Option<String>,
    /// ink notes taken out because the note's section draws the same document itself
    pub redrawn: Vec<String>,
    /// ink notes whose pages the note's section shows from now on
    pub earlier: Vec<InkNote>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub notes: Vec<NoteFold>,
    /// drawings under reMarkable/Ink that leave the vault
    pub files: BTreeSet<String>,
    /// ink notes left as they are, and why
    pub left: Vec<(String, String)>,
    /// drawings a note's section shows that move with the note: from, to
    pub renamed: Vec<(String, String)>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.files.is_empty()
    }

    /// Every file the fold takes out of the vault.
    pub fn removed(&self) -> BTreeSet<String> {
        let notes = self.notes.iter().flat_map(|n| n.redrawn.iter().cloned().chain(n.earlier.iter().map(|i| i.path.clone())));
        notes.chain(self.files.iter().cloned()).collect()
    }

    /// Names this plan: the same vault and records give the same token, and any change to what the fold would do
    /// gives another. The fold runs only with the token of the plan it finds (finding 10 of the data-loss review).
    pub fn token(&self) -> String {
        use sha2::{Digest, Sha256};
        hex::encode(&Sha256::digest(format!("{self:?}").as_bytes())[..12])
    }

    /// The notes whose section the fold writes again, where they are after it.
    pub fn rewritten(&self) -> Vec<String> {
        self.notes.iter().map(|n| n.to.clone().unwrap_or_else(|| n.note.clone())).collect()
    }

    /// For the web ui: what would change, note by note, with every file, and the plan's token.
    pub fn listing(&self) -> Value {
        let notes: Vec<Value> = self
            .notes
            .iter()
            .map(|n| {
                json!({"note": n.note, "to": n.to, "stays": n.stays,
                    "inkNotes": n.redrawn.iter().cloned().chain(n.earlier.iter().map(|i| i.path.clone())).collect::<Vec<_>>(),
                    "shown": n.earlier.iter().map(|i| i.label()).collect::<Vec<_>>()})
            })
            .collect();
        json!({"notes": notes, "files": self.files.len(), "filePaths": self.files, "rewritten": self.rewritten(),
            "renamed": self.renamed.iter().map(|(from, to)| json!({"from": from, "to": to})).collect::<Vec<_>>(),
            "left": self.left.iter().map(|(p, why)| json!({"path": p, "why": why})).collect::<Vec<_>>(), "token": self.token()})
    }
}

/// Decides what the fold does. `paths`: every file in the vault. `folders`: the folders the server made for a note.
/// `drawn`: the files the layout before drew, each with the document it was drawn from (from the state; "" when
/// the state does not say). Changes nothing.
pub fn plan(paths: &BTreeSet<String>, inks: &[InkNote], records: &BTreeMap<String, Known>, folders: &BTreeSet<String>, drawn: &BTreeMap<String, String>) -> Plan {
    let mut out = Plan::default();
    let mut by_note: BTreeMap<String, NoteFold> = BTreeMap::new();
    let mut spared: BTreeSet<String> = BTreeSet::new();
    for ink in inks {
        let home = ink.home();
        // the note is in the folder made for it, or still beside that folder
        let inside = format!("{home}/{}.md", ink.of);
        let beside = join(parent_of(home), &format!("{}.md", ink.of));
        let note = match base_of(home) == ink.of {
            true if paths.contains(&inside) => Some(inside),
            true if paths.contains(&beside) => Some(beside),
            _ => None,
        };
        let known = note.as_ref().and_then(|n| records.get(n));
        let (Some(note), Some(known)) = (note.clone(), known) else {
            let why = if note.is_none() { "its note is not in the vault" } else { "its note is not sent to the reMarkable" };
            out.left.push((ink.path.clone(), why.to_string()));
            spared.extend(ink.files.iter().cloned());
            continue;
        };
        // an ink note whose pages cannot be read is not understood: it stays, with the drawings it names
        if ink.pages.is_empty() {
            out.left.push((ink.path.clone(), "its pages cannot be read".to_string()));
            spared.extend(ink.files.iter().cloned());
            continue;
        }
        let fold = by_note.entry(note.clone()).or_insert_with(|| NoteFold { note, ..Default::default() });
        // The note's section draws the document on the reMarkable itself: an ink note is only taken for a drawing
        // of that document when the state says its files were drawn from it. One drawn from another document of
        // the same form, or from one the state does not name, is shown as earlier handwriting.
        let from: BTreeSet<&str> = ink.files.iter().filter_map(|f| drawn.get(f)).map(String::as_str).collect();
        let same_doc = !known.id.is_empty() && from.len() == 1 && from.contains(known.id.as_str());
        if ink.when.is_empty() && known.live == Some(ink.notebook) && same_doc {
            fold.redrawn.push(ink.path.clone());
        } else {
            fold.earlier.push(ink.clone());
        }
        out.files.extend(ink.files.iter().filter(|f| f.starts_with(&format!("{INK_DIR}/")) && paths.contains(*f)).cloned());
    }
    // a note in a folder of its name goes back beside the folder, when nothing else of the user's is in it
    let homes: BTreeSet<String> = by_note.keys().map(|n| parent_of(n).to_string()).chain(folders.iter().cloned()).collect();
    for home in homes {
        let note = format!("{home}/{}.md", base_of(&home));
        if home.is_empty() || !paths.contains(&note) {
            continue;
        }
        let fold = by_note.entry(note.clone()).or_insert_with(|| NoteFold { note: note.clone(), ..Default::default() });
        let leaving: BTreeSet<&String> = fold.redrawn.iter().chain(fold.earlier.iter().map(|i| &i.path)).collect();
        let prefix = format!("{home}/");
        let others = paths.iter().filter(|p| p.starts_with(&prefix) && **p != note && !leaving.contains(p)).count();
        let to = join(parent_of(&home), base_of(&note));
        if others > 0 {
            fold.stays = Some(format!("{others} other file(s) are in its folder"));
        } else if paths.contains(&to) {
            fold.stays = Some(format!("{to} is another note"));
        } else {
            fold.to = Some(to);
        }
    }
    out.files.extend(drawn.keys().filter(|f| f.starts_with(&format!("{INK_DIR}/")) && paths.contains(*f) && !INK_NOTE.is_match(stem_of(f))).cloned());
    out.files.retain(|f| !spared.contains(f));
    // a note with nothing to do is not listed
    out.notes = by_note.into_values().filter(|n| n.to.is_some() || !n.redrawn.is_empty() || !n.earlier.is_empty()).collect();
    out
}

impl Plan {
    /// Leaves every drawing in the vault that a note staying there still names (`text`: such a note's text), as
    /// a wikilink or a Markdown link. Returns how many were spared.
    pub fn spare_linked(&mut self, text: &str) -> usize {
        self.spare(&links(text))
    }

    /// Leaves every drawing in the vault that one of these links names (see `names`). Returns how many.
    pub fn spare(&mut self, links: &[String]) -> usize {
        let before = self.files.len();
        self.files.retain(|f| !links.iter().any(|l| names(l, f)));
        before - self.files.len()
    }
}

/// The moves of a fold that is under way, written before the first of them: a fold that was cut short is finished
/// from it at the next start, so a note is never left at its new place with its record at the old one.
pub const JOURNAL: &str = "fold-journal.json";

impl Engine {
    fn journal(&self) -> std::path::PathBuf {
        self.data_dir().join(JOURNAL)
    }

    /// Finishes the moves of a fold that was cut short (the server stopped, or the vault could not be reached).
    /// A note found at its new place gets its record there; one still at both gets the old copy taken away when
    /// the two are the same. Nothing is done for a note still only at its old place: it is folded at the next fold.
    pub async fn fold_resume(&mut self) -> Result<()> {
        let path = self.journal();
        let Ok(raw) = std::fs::read(&path) else { return Ok(()) };
        let moves: Vec<(String, String)> = serde_json::from_slice::<Value>(&raw)
            .ok()
            .and_then(|v| v.get("moves").and_then(|m| m.as_array()).cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|m| Some((m.get("from")?.as_str()?.to_string(), m.get("to")?.as_str()?.to_string())))
            .collect();
        for (from, to) in moves {
            if !self.exists(&to) {
                continue;
            }
            if self.exists(&from) {
                if self.read(&from).await? != self.read(&to).await? {
                    self.say(format!("Fold: {from} and {to} are both in the vault and differ: both stay, look at them"));
                    continue;
                }
                self.delete(&from).await?;
            }
            if let Some(k) = self.notes.remove(&from) {
                self.notes.insert(to.clone(), k);
                if let Some(b) = self.notes.text.remove(&from) {
                    self.notes.text.insert(to.clone(), b);
                }
                self.audit(format!("fold: note {from}: its move to {to} was cut short and is finished now"));
                self.say(format!("Fold: {from}: its move to {to} is finished"));
            }
            self.state.note_folders.remove(parent_of(&from));
            self.save_state();
        }
        std::fs::remove_file(&path)?;
        Ok(())
    }

    /// How much of the layout before is in the vault: ink notes and folders made for a note. 0: nothing to fold.
    pub fn fold_count(&self) -> usize {
        let inks = self.index.keys().filter(|p| p.ends_with(".md") && !p.starts_with("reMarkable/") && INK_NOTE.is_match(stem_of(p))).count();
        inks + self.state.note_folders.iter().filter(|d| self.exists(&format!("{d}/{}.md", base_of(d)))).count()
    }

    /// The folds' saved files, newest first.
    pub fn fold_saved(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.data_dir().join(SAVED_DIR)).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str().filter(|n| n.ends_with(".zip")).map(String::from)).collect();
        names.sort();
        names.reverse();
        names
    }

    /// Reads the vault and decides what a fold does.
    pub async fn fold_plan(&self) -> Result<Plan> {
        let mut inks = Vec::new();
        for p in self.index.keys().filter(|p| p.ends_with(".md") && !p.starts_with("reMarkable/") && INK_NOTE.is_match(stem_of(p))) {
            if let Some(ink) = parse(p, &self.read_text(p).await?) {
                inks.push(ink);
            }
        }
        let records: BTreeMap<String, Known> = self
            .notes
            .iter()
            .filter(|(_, k)| !k.dropped && !k.path.is_empty())
            .map(|(rel, k)| {
                let node = k.id.as_ref().and_then(|id| self.listing.by_id.get(id)).filter(|n| n.parent != super::account::TRASH).or_else(|| self.listing.docs.get(&k.path));
                (rel.clone(), Known { live: node.map(|n| n.file_type == "notebook"), id: node.map(|n| n.id.clone()).unwrap_or_default() })
            })
            .collect();
        let paths: BTreeSet<String> = self.index.keys().cloned().collect();
        let drawn: BTreeMap<String, String> = self.state.ink.values().flat_map(|i| i.files.iter().map(|f| (f.clone(), i.id.clone()))).collect();
        let mut plan = plan(&paths, &inks, &records, &self.state.note_folders, &drawn);
        // the drawings a moved note's section shows move with it
        for n in &plan.notes {
            let (Some(to), Some(k)) = (&n.to, self.notes.get(&n.note)) else { continue };
            let (was, dir) = (ink_dir(&n.note), ink_dir(to));
            for f in self.state.shown.get(&k.key).into_iter().flat_map(|s| s.forms.values()).flat_map(|f| f.files.iter()) {
                if let Some(rest) = f.strip_prefix(&format!("{was}/")) {
                    plan.renamed.push((f.clone(), format!("{dir}/{rest}")));
                }
            }
        }
        // a drawing another note or a canvas still shows stays: every note and canvas that stays in the vault is
        // read for its links
        if !plan.files.is_empty() {
            let leaving = plan.removed();
            for p in self.index.keys().filter(|p| (p.ends_with(".md") || p.ends_with(".canvas")) && !leaving.contains(*p)) {
                if p.ends_with(".canvas") {
                    plan.spare(&canvas_links(&self.read(p).await?));
                } else {
                    // the server's own section is written again by the fold: only the user's text counts
                    plan.spare_linked(&inknote::body(&self.read_text(p).await?));
                }
                if plan.files.is_empty() {
                    break;
                }
            }
        }
        Ok(plan)
    }

    /// Folds the vault: saves what leaves it, then shows each note's earlier handwriting in the note, takes the ink
    /// notes and their drawings out, and moves each note back beside the folder made for it. `token` is the token of
    /// the plan that was shown ([`Plan::token`]): when the vault or the records changed since, so that the fold
    /// would do something else, nothing is done. Returns what was done.
    pub async fn fold(&mut self, token: &str) -> Result<Value> {
        self.fold_resume().await?;
        let plan = self.fold_plan().await?;
        if plan.token() != token {
            anyhow::bail!("the vault changed since what the fold would change was shown; nothing is done: show what would change again, then fold");
        }
        if plan.is_empty() {
            return Ok(json!({"notes": [], "files": 0, "left": plan.listing()["left"], "saved": Value::Null}));
        }
        // first the copy: nothing leaves the vault before it is on the server's disk
        let saved = self.fold_save(&plan).await?;
        self.audit(format!("fold: {} note(s), {} file(s) leaving the vault, saved as {SAVED_DIR}/{saved}", plan.notes.len(), plan.removed().len()));
        // then the moves, on disk before the first of them is made
        let moves: Vec<Value> = plan.notes.iter().filter_map(|n| n.to.as_ref().map(|to| json!({"from": n.note, "to": to}))).collect();
        crate::storage::write_atomic(&self.journal(), &serde_json::to_vec_pretty(&json!({"moves": moves}))?)?;
        for n in &plan.notes {
            let to = n.to.clone().unwrap_or_else(|| n.note.clone());
            let key = self.notes.get(&n.note).map(|k| k.key.clone());
            let dir = ink_dir(&to);
            if let Some(key) = &key {
                let mut shown = self.state.shown.get(key).cloned().unwrap_or_default();
                // what the section shows already moves with the note
                if to != n.note {
                    let was = ink_dir(&n.note);
                    for f in shown.forms.values_mut().flat_map(|f| f.files.iter_mut()) {
                        if let Some(rest) = f.strip_prefix(&format!("{was}/")).map(String::from) {
                            let new = format!("{dir}/{rest}");
                            if self.exists(f) {
                                self.rename(f, &new).await?;
                            }
                            *f = new;
                        }
                    }
                }
                for (ink, label) in n.earlier.iter().zip(labels(&n.earlier)) {
                    let mut entry = FormInk { label: label.clone(), ..Default::default() };
                    let pdf = ink.pages.iter().all(|p| p.2);
                    for (page, file, _) in &ink.pages {
                        if !self.exists(file) {
                            continue;
                        }
                        let new = if pdf { format!("{dir}/{label}.pdf") } else { format!("{dir}/{label} page {page:02}.svg") };
                        if !entry.files.contains(&new) {
                            let data = self.read(file).await?;
                            self.write(&new, &data).await?;
                            entry.files.push(new);
                        }
                        entry.pages.push(*page);
                    }
                    if !entry.pages.is_empty() {
                        shown.forms.insert(format!("earlier {}", label.to_lowercase()), entry);
                    }
                }
                self.state.shown.insert(key.clone(), shown);
                // what the section shows from now on is on disk before the ink notes it came from leave the vault
                self.save_state();
            }
            for p in n.redrawn.iter().chain(n.earlier.iter().map(|i| &i.path)) {
                if self.exists(p) {
                    self.delete(p).await?;
                }
            }
            if to != n.note {
                // the note at its new place, its record there and on disk, and only then the old copy away
                let data = self.read(&n.note).await?;
                self.write(&to, &data).await?;
                if let Some(k) = self.notes.remove(&n.note) {
                    self.notes.insert(to.clone(), k);
                }
                if let Some(b) = self.notes.text.remove(&n.note) {
                    self.notes.text.insert(to.clone(), b);
                }
                self.state.note_folders.remove(parent_of(&n.note));
                self.save_state();
                self.delete(&n.note).await?;
            }
            let moved = if to != n.note { format!("moved to {to}; ") } else { n.stays.as_ref().map(|why| format!("stays in its folder ({why}); ")).unwrap_or_default() };
            let line = format!("{moved}{} ink note(s) taken out, {} of them shown in the note as earlier handwriting", n.redrawn.len() + n.earlier.len(), n.earlier.len());
            self.audit(format!("fold: note {}: {line}", n.note));
            self.say(format!("Fold: {}: {line}", n.note));
            self.save_state();
        }
        for f in &plan.files {
            if self.exists(f) {
                self.delete(f).await?;
            }
        }
        // the state of the layout before has nothing left to describe
        let index = &self.index;
        self.state.ink.retain(|_, i| i.files.iter().any(|f| index.contains_key(f)));
        self.save_state();
        for (path, why) in &plan.left {
            self.say(format!("Fold: {path}: left as it is ({why})"));
        }
        // each note's section, with what is on the reMarkable now and what was folded in
        for n in &plan.notes {
            let to = n.to.clone().unwrap_or_else(|| n.note.clone());
            if let Err(e) = self.show_ink_with(&to, true).await {
                self.say(format!("Ink: {to}: ERROR {e}"));
            }
        }
        self.save_state();
        let _ = std::fs::remove_file(self.journal());
        self.say(format!("Fold: done. What left the vault is saved on the server as {saved}"));
        let mut out = plan.listing();
        out["saved"] = saved.into();
        Ok(out)
    }

    /// Writes everything a fold takes out of the vault into one zip, at the paths it had, with a list of what the
    /// fold does. Returns the file's name.
    async fn fold_save(&self, plan: &Plan) -> Result<String> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut list = vec!["What the fold did. The files in this zip are at the paths they had in the vault.".to_string(), String::new()];
        for n in &plan.notes {
            match (&n.to, &n.stays) {
                (Some(to), _) => list.push(format!("{} moved to {to}", n.note)),
                (_, Some(why)) => list.push(format!("{} stays where it is: {why}", n.note)),
                _ => list.push(n.note.clone()),
            }
            for i in &n.earlier {
                list.push(format!("  {}: shown in the note as \"{}\"", i.path, i.label()));
            }
            for p in &n.redrawn {
                list.push(format!("  {p}: taken out, the note shows this document's handwriting itself"));
            }
        }
        for (path, why) in &plan.left {
            list.push(format!("{path} left as it is: {why}"));
        }
        zip.start_file("FOLDED.txt", opts)?;
        zip.write_all(list.join("\n").as_bytes())?;
        for path in plan.removed() {
            if !self.exists(&path) {
                continue;
            }
            let data = self.read(&path).await?;
            zip.start_file(path.as_str(), opts)?;
            zip.write_all(&data)?;
        }
        let data = zip.finish()?.into_inner();
        let dir = self.data_dir().join(SAVED_DIR);
        std::fs::create_dir_all(&dir)?;
        let stamp = chrono::Local::now().format("%Y-%m-%d %H%M%S").to_string();
        let mut name = format!("{stamp}.zip");
        let mut n = 1;
        while dir.join(&name).exists() {
            n += 1;
            name = format!("{stamp} {n}.zip");
        }
        crate::storage::write_atomic(&dir.join(&name), &data)?;
        Ok(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    const PDF_INK: &str = "Your writing on the reMarkable copy of [[Notes/Trip/Trip|Trip]]. Redrawn when that copy changes, so edit the original note instead.\n\n### Page 1\n![[reMarkable/Ink/Notes/Trip.pdf#page=1]]\n\n### Page 3\n![[reMarkable/Ink/Notes/Trip.pdf#page=3]]\n";
    const NOTEBOOK_INK: &str = "Your writing on the reMarkable copy of [[Notes/Trip/Trip|Trip]]. Redrawn when that copy changes, so edit the original note instead.\n\n### Page 2\n![[reMarkable/Ink/Notes/Trip (notebook 2026-12-13 1417) Pages/Page 02.svg]]\n[[reMarkable/Ink/Notes/Trip (notebook 2026-12-13 1417).pdf#page=2|As PDF]]\n";

    #[test]
    fn ink_notes_are_read() {
        let ink = parse("Notes/Trip/Trip (ink).md", PDF_INK).unwrap();
        assert!(ink.of == "Trip" && !ink.notebook && ink.when.is_empty() && ink.label() == "Older PDF", "{ink:?}");
        assert_eq!(ink.pages, [(1, "reMarkable/Ink/Notes/Trip.pdf".to_string(), true), (3, "reMarkable/Ink/Notes/Trip.pdf".to_string(), true)]);
        // the link in the first line names the note, not a drawing
        assert_eq!(ink.files, set(&["Notes/Trip/Trip", "reMarkable/Ink/Notes/Trip.pdf"]));
        let ink = parse("Notes/Trip/Ink/Trip (ink notebook 2026-12-13 1417).md", NOTEBOOK_INK).unwrap();
        assert!(ink.notebook && ink.when == "2026-12-13 1417" && ink.home() == "Notes/Trip" && ink.label() == "Earlier notebook 2026-12-13 1417", "{ink:?}");
        assert_eq!(ink.pages, [(2, "reMarkable/Ink/Notes/Trip (notebook 2026-12-13 1417) Pages/Page 02.svg".to_string(), false)]);
        assert!(ink.files.contains("reMarkable/Ink/Notes/Trip (notebook 2026-12-13 1417).pdf"));
        let ink = parse("Trip (ink notebook).md", "").unwrap();
        assert!(ink.notebook && ink.when.is_empty() && ink.home().is_empty());
        let ink = parse("Trip (ink 2026-12-13 1417).md", "").unwrap();
        assert!(!ink.notebook && ink.when == "2026-12-13 1417");
        assert!(parse("Notes/Trip.md", PDF_INK).is_none() && parse("Notes/Drink (pink).md", "").is_none());
    }

    #[test]
    fn a_vault_of_the_layout_before_is_planned() {
        let paths = set(&[
            // a note moved into its folder, with its PDF's ink note and a dated notebook's
            "Notes/Trip/Trip.md",
            "Notes/Trip/Trip (ink).md",
            "Notes/Trip/Ink/Trip (ink notebook 2026-12-13 1417).md",
            "reMarkable/Ink/Notes/Trip.pdf",
            "reMarkable/Ink/Notes/Trip (notebook 2026-12-13 1417).pdf",
            "reMarkable/Ink/Notes/Trip (notebook 2026-12-13 1417) Pages/Page 02.svg",
            // a note whose folder holds a file of the user's
            "Notes/Plan/Plan.md",
            "Notes/Plan/Plan (ink).md",
            "Notes/Plan/sketch.png",
            "reMarkable/Ink/Notes/Plan.pdf",
            // a folder made for a note whose ink note is gone, and one whose place beside it is taken
            "Notes/Bare/Bare.md",
            "Notes/Twin/Twin.md",
            "Notes/Twin.md",
            // an ink note whose note is no longer sent, and one whose note is gone
            "Notes/Old/Old.md",
            "Notes/Old/Old (ink).md",
            "reMarkable/Ink/Notes/Old.pdf",
            "Notes/Gone/Gone (ink).md",
            // the user's own: a folder with a note of its name, never the server's
            "Journal/Journal.md",
            "Journal/2026.md",
            "reMarkable/Ink/Notes/Trip/PDF.pdf",
        ]);
        let ink = |path: &str, text: &str| parse(path, text).unwrap();
        let inks = vec![
            ink("Notes/Trip/Trip (ink).md", PDF_INK),
            ink("Notes/Trip/Ink/Trip (ink notebook 2026-12-13 1417).md", NOTEBOOK_INK),
            ink("Notes/Plan/Plan (ink).md", &PDF_INK.replace("Trip", "Plan")),
            ink("Notes/Old/Old (ink).md", &PDF_INK.replace("Trip", "Old")),
            ink("Notes/Gone/Gone (ink).md", &PDF_INK.replace("Trip", "Gone")),
        ];
        let known = |live: Option<bool>| Known { live, id: String::new() };
        let records: BTreeMap<String, Known> = [
            ("Notes/Trip/Trip.md", Known { live: Some(false), id: "doc-trip".into() }),
            // its document is a notebook now: the PDF's ink note shows a document that is gone
            ("Notes/Plan/Plan.md", known(Some(true))),
            ("Notes/Bare/Bare.md", known(Some(false))),
            ("Notes/Twin/Twin.md", known(None)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        let folders = set(&["Notes/Trip", "Notes/Bare", "Notes/Twin", "Notes/Lost"]);
        let drawn: BTreeMap<String, String> =
            [("reMarkable/Ink/Notes/Trip.pdf", "doc-trip"), ("Notes/Trip/Trip (ink).md", "doc-trip"), ("reMarkable/Ink/Notes/Old.pdf", ""), ("reMarkable/Ink/Notes/Missing.pdf", "")].into_iter().map(|(f, id)| (f.to_string(), id.to_string())).collect();
        let plan = plan(&paths, &inks, &records, &folders, &drawn);
        let by: BTreeMap<&str, &NoteFold> = plan.notes.iter().map(|n| (n.note.as_str(), n)).collect();
        assert_eq!(by.keys().cloned().collect::<Vec<_>>(), ["Notes/Bare/Bare.md", "Notes/Plan/Plan.md", "Notes/Trip/Trip.md"]);
        let trip = by["Notes/Trip/Trip.md"];
        assert!(trip.to.as_deref() == Some("Notes/Trip.md") && trip.redrawn == ["Notes/Trip/Trip (ink).md"] && trip.earlier.len() == 1 && trip.earlier[0].when == "2026-12-13 1417", "{trip:?}");
        let plan_note = by["Notes/Plan/Plan.md"];
        assert!(plan_note.to.is_none() && plan_note.stays.as_deref() == Some("1 other file(s) are in its folder") && plan_note.earlier.len() == 1 && plan_note.earlier[0].label() == "Older PDF", "{plan_note:?}");
        assert!(by["Notes/Bare/Bare.md"].to.as_deref() == Some("Notes/Bare.md"));
        // Twin has nothing to do (its place is taken), the user's Journal is not touched, the two ink notes stay
        assert_eq!(plan.left, [("Notes/Old/Old (ink).md".to_string(), "its note is not sent to the reMarkable".to_string()), ("Notes/Gone/Gone (ink).md".to_string(), "its note is not in the vault".to_string())]);
        assert_eq!(
            plan.files,
            set(&["reMarkable/Ink/Notes/Trip.pdf", "reMarkable/Ink/Notes/Trip (notebook 2026-12-13 1417).pdf", "reMarkable/Ink/Notes/Trip (notebook 2026-12-13 1417) Pages/Page 02.svg", "reMarkable/Ink/Notes/Plan.pdf"]),
            "a drawing an ink note left alone shows stays, and so does what the section draws now"
        );
        assert!(plan.removed().len() == 7 && !plan.is_empty());
        let listing = plan.listing();
        assert!(listing["notes"][2]["to"] == "Notes/Trip.md" && listing["notes"][2]["shown"][0] == "Earlier notebook 2026-12-13 1417" && listing["files"] == 4 && listing["left"][0]["why"] == "its note is not sent to the reMarkable", "{listing}");
        // folded once, there is nothing more to do
        let after = set(&["Notes/Trip.md", "Notes/Bare.md", "Notes/Twin/Twin.md", "Notes/Twin.md", "Journal/Journal.md"]);
        assert!(super::plan(&after, &[], &BTreeMap::new(), &set(&["Notes/Twin"]), &BTreeMap::new()).is_empty());
    }

    /// Findings 7 and 8 of the data-loss review.
    #[test]
    fn handwriting_no_section_shows_is_not_taken_out() {
        let paths = set(&[
            // its PDF was sent anew since the ink note was drawn: the ink note shows another document
            "Notes/Swap/Swap.md",
            "Notes/Swap/Swap (ink).md",
            "reMarkable/Ink/Notes/Swap.pdf",
            // the state does not say which document its ink note was drawn from
            "Notes/Blind/Blind.md",
            "Notes/Blind/Blind (ink).md",
            "reMarkable/Ink/Notes/Blind.pdf",
            // an ink note in a form this server does not read, with a link in it
            "Notes/Odd/Odd.md",
            "Notes/Odd/Odd (ink).md",
            "reMarkable/Ink/Notes/Odd.pdf",
            // the one the section does draw again
            "Notes/Same/Same.md",
            "Notes/Same/Same (ink).md",
            "reMarkable/Ink/Notes/Same.pdf",
        ]);
        let ink = |name: &str| parse(&format!("Notes/{name}/{name} (ink).md"), &PDF_INK.replace("Trip", name)).unwrap();
        let odd = parse("Notes/Odd/Odd (ink).md", "My handwriting, 3 pages\n\n![[reMarkable/Ink/Notes/Odd.pdf]]\n").unwrap();
        assert!(odd.pages.is_empty() && odd.files.len() == 1);
        let inks = vec![ink("Swap"), ink("Blind"), odd, ink("Same")];
        let records: BTreeMap<String, Known> = ["Swap", "Blind", "Odd", "Same"].iter().map(|n| (format!("Notes/{n}/{n}.md"), Known { live: Some(false), id: format!("doc-{n}") })).collect();
        let drawn: BTreeMap<String, String> = [("reMarkable/Ink/Notes/Swap.pdf", "doc-before"), ("reMarkable/Ink/Notes/Same.pdf", "doc-Same")].into_iter().map(|(f, id)| (f.to_string(), id.to_string())).collect();
        let mut plan = plan(&paths, &inks, &records, &BTreeSet::new(), &drawn);
        let by: BTreeMap<&str, &NoteFold> = plan.notes.iter().map(|n| (n.note.as_str(), n)).collect();
        // shown as earlier handwriting, not dropped as a drawing the section makes again
        for name in ["Swap", "Blind"] {
            let n = by[format!("Notes/{name}/{name}.md").as_str()];
            assert!(n.redrawn.is_empty() && n.earlier.len() == 1 && n.earlier[0].label() == "Older PDF", "{n:?}");
        }
        let same = by["Notes/Same/Same.md"];
        assert!(same.redrawn.len() == 1 && same.earlier.is_empty(), "{same:?}");
        // not understood: it stays, with its drawing, and so its note stays in its folder
        assert_eq!(plan.left, [("Notes/Odd/Odd (ink).md".to_string(), "its pages cannot be read".to_string())]);
        assert!(!plan.files.contains("reMarkable/Ink/Notes/Odd.pdf") && !plan.removed().contains("Notes/Odd/Odd (ink).md") && !by.contains_key("Notes/Odd/Odd.md"), "{plan:?}");
        // a drawing another note still shows stays in the vault: named by its path, or by its name alone
        assert_eq!(plan.files, set(&["reMarkable/Ink/Notes/Swap.pdf", "reMarkable/Ink/Notes/Blind.pdf", "reMarkable/Ink/Notes/Same.pdf"]));
        assert_eq!(plan.spare_linked("Nothing here, and [[Notes/Swap/Swap]] is a note\n"), 0);
        assert_eq!(plan.spare_linked("See ![[reMarkable/Ink/Notes/Swap.pdf#page=2]] and [[Blind.pdf]]\n"), 2);
        assert_eq!(plan.files, set(&["reMarkable/Ink/Notes/Same.pdf"]));
    }

    #[test]
    fn a_drawing_is_spared_in_every_form_a_link_has() {
        let all = ["reMarkable/Ink/Notes/Trip.pdf", "reMarkable/Ink/Work/Trip.pdf", "reMarkable/Ink/Notes/My Plan.pdf", "reMarkable/Ink/Notes/Card.pdf", "reMarkable/Ink/Notes/Gone.pdf"];
        let fresh = || Plan { files: set(&all), ..Default::default() };
        let spared = |text: &str| {
            let mut plan = fresh();
            plan.spare_linked(text);
            set(&all).difference(&plan.files).cloned().collect::<Vec<_>>()
        };
        // Obsidian's shortest path when two files share a name, with an alias and a page
        assert_eq!(spared("![[Notes/Trip.pdf#page=2|the trip]]"), ["reMarkable/Ink/Notes/Trip.pdf"]);
        // the name alone names both
        assert_eq!(spared("[[trip.pdf]]").len(), 2);
        // Markdown links: plain, escaped, in angle brackets, with a title, with a page, from a note's folder
        assert_eq!(spared("![](reMarkable/Ink/Notes/Trip.pdf)"), ["reMarkable/Ink/Notes/Trip.pdf"]);
        assert_eq!(spared("[plan](reMarkable/Ink/Notes/My%20Plan.pdf#page=3)"), ["reMarkable/Ink/Notes/My Plan.pdf"]);
        assert_eq!(spared("![plan](<reMarkable/Ink/Notes/My Plan.pdf> \"The plan\")"), ["reMarkable/Ink/Notes/My Plan.pdf"]);
        assert_eq!(spared("see [it](../reMarkable/Ink/Work/Trip.pdf \"t\") and [web](https://example.com/Gone.pdf)"), ["reMarkable/Ink/Work/Trip.pdf"]);
        // what names something else spares nothing
        assert!(spared("[[Trip]] [[Notes/Trip]] [x](Trip.png) ![[Ink/Notes/Other.pdf]] [[es/Trip.pdf]]").is_empty());
        // a canvas: a file card, and a link in a text card
        let canvas = serde_json::json!({"nodes": [
            {"id": "1", "type": "file", "file": "reMarkable/Ink/Notes/Card.pdf", "x": 0, "y": 0, "width": 400, "height": 400},
            {"id": "2", "type": "text", "text": "look at ![[Notes/Trip.pdf]]", "x": 0, "y": 0, "width": 400, "height": 400},
        ], "edges": []});
        let mut plan = fresh();
        assert_eq!(plan.spare(&canvas_links(canvas.to_string().as_bytes())), 2);
        assert!(!plan.files.contains("reMarkable/Ink/Notes/Card.pdf") && !plan.files.contains("reMarkable/Ink/Notes/Trip.pdf") && plan.files.len() == 3);
        // a canvas that does not parse is read as text
        let mut plan = fresh();
        assert_eq!(plan.spare(&canvas_links(b"{\"nodes\": [ broken ![[Gone.pdf]]")), 1);
    }

    #[test]
    fn two_ink_notes_of_one_label_get_names_of_their_own() {
        let a = parse("Notes/Trip/Trip (ink).md", PDF_INK).unwrap();
        let b = parse("Notes/Trip/Ink/Trip (ink).md", PDF_INK).unwrap();
        let c = parse("Notes/Trip/Trip (ink 2026-12-13 1417).md", PDF_INK).unwrap();
        assert_eq!(labels(&[a.clone(), b.clone(), c, a, b]), ["Older PDF", "Older PDF 2", "Earlier PDF 2026-12-13 1417", "Older PDF 3", "Older PDF 4"]);
    }
}
