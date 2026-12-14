//! Notes onto the reMarkable (rMObsidian's flow 2): the notes of the vault folders chosen for sending arrive as
//! PDFs in the reMarkable's folder "Obsidian/<same folders>". An edit replaces the PDF's pages in place, unless it was
//! written on: then the annotated copy is renamed "<name> (ink <date>)" and the new version goes next to it.
//!
//! A sent note can be switched to a notebook holding its text, which the reMarkable's keyboard can edit; what is
//! typed there goes into the note, and the switch back draws the PDF again (from the document's menu on the
//! reMarkable, the web ui, the plugin, or the reMarkable's tag "Edit"). Handwriting on a sent note comes back as an
//! ink note beside it.

use super::account::{page_order, pdf_pages};
use super::engine::*;
use super::mdline::{defer_formatting, key, same_words};
use super::mdpdf;
use super::merge;
use super::rmtext;
use super::state::*;
use anyhow::{anyhow, bail, Result};
use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

pub const INK_DIR: &str = "reMarkable/Ink";
const INK_SUB: &str = "Ink";
const INK_VERSION: u32 = 6;
static INK_SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r" \(ink [^)]*\)$").unwrap());
static INK_NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r" \(ink( [^)]*)?\)$").unwrap());

impl Engine {
    /// The note prepared for drawing, with every vault file it shows fetched.
    async fn prepared(&self, rel: &str, text: &str) -> Result<(mdpdf::Prepared, Vec<String>, HashMap<String, Vec<u8>>)> {
        let paths: Vec<String> = self.index.keys().cloned().collect();
        let mut data: HashMap<String, Vec<u8>> = HashMap::new();
        for _ in 0..4 {
            let p = mdpdf::prepare(text, &mdpdf::Files { paths: &paths, data: &data }, parent_of(rel));
            if p.wanted.is_empty() {
                return Ok((p, paths, data));
            }
            for w in p.wanted {
                if let Ok(d) = self.read(&w).await {
                    data.insert(w, d);
                }
            }
        }
        let p = mdpdf::prepare(text, &mdpdf::Files { paths: &paths, data: &data }, parent_of(rel));
        Ok((p, paths, data))
    }

    /// The note's text plus the files it shows, so a changed image counts as an edit; a changed text size too.
    pub async fn note_hash(&self, rel: &str) -> Result<String> {
        let text = self.read_text(rel).await?;
        let paths: Vec<String> = self.index.keys().cloned().collect();
        let none = HashMap::new();
        let p = mdpdf::prepare(&text, &mdpdf::Files { paths: &paths, data: &none }, parent_of(rel));
        let mut h = text.clone();
        let mut used = p.used.clone();
        used.sort();
        used.dedup();
        for f in used {
            let m = self.index.get(&f).map(|e| e.mtime).unwrap_or(0);
            h.push_str(&format!("{f}:{m}"));
        }
        if self.settings.text_size != "medium" {
            h.push_str(&format!("text size:{}", self.settings.text_size));
        }
        Ok(sha1_hex(h.as_bytes()))
    }

    async fn note_pdf(&self, rel: &str) -> Result<Vec<u8>> {
        let text = self.read_text(rel).await?;
        let (p, paths, data) = self.prepared(rel, &text).await?;
        mdpdf::render(&p, &mdpdf::Files { paths: &paths, data: &data }, stem_of(rel), &self.settings.text_size)
    }

    /// Draws the note and puts it on the reMarkable. Returns its path there and what was done.
    pub async fn send_note(&mut self, rel: &str, folder: &str) -> Result<(String, String)> {
        let pdf = self.note_pdf(rel).await?;
        self.send_pdf(rel, folder, pdf).await
    }

    /// Puts `pdf` on the reMarkable as the note's copy. A copy written on is not replaced in place: its handwriting
    /// goes into the vault and the copy into this server's archive, so the reMarkable holds the one document.
    async fn send_pdf(&mut self, rel: &str, folder: &str, pdf: Vec<u8>) -> Result<(String, String)> {
        let dest = join(SEND_ROOT, folder);
        let name = stem_of(rel).to_string();
        let doc_path = join(&dest, &name);
        let known = self.state.sent.get(rel).cloned();
        let old = known.as_ref().map(|k| k.path.clone()).filter(|p| self.listing.docs.contains_key(p));
        let what = match old {
            Some(old) if old != doc_path => {
                if self.listing.docs.contains_key(&doc_path) {
                    self.remarkable_move(&doc_path, &join(ARCHIVE, folder))?;
                }
                self.acc.put_pdf(&mut self.listing, &dest, &name, &pdf)?;
                "sent again (the reMarkable copy was moved)".to_string()
            }
            Some(old) => {
                let id = self.listing.docs[&old].id.clone();
                if self.acc.annotated(&id) {
                    let kept = self.put_away(&old, &id, false).await?;
                    self.acc.put_pdf(&mut self.listing, &dest, &name, &pdf)?;
                    format!("updated; {kept}")
                } else {
                    self.acc.replace_pdf(&id, &pdf)?;
                    "updated".to_string()
                }
            }
            None => {
                if self.listing.docs.contains_key(&doc_path) {
                    self.remarkable_move(&doc_path, &join(ARCHIVE, folder))?;
                }
                self.acc.put_pdf(&mut self.listing, &dest, &name, &pdf)?;
                "sent".to_string()
            }
        };
        Ok((doc_path, what))
    }

    /// Flow 2: sends, updates and archives the notes of the chosen vault folders.
    pub async fn send_notes(&mut self) -> Result<()> {
        let folders = self.vault_folders();
        let ticked = chosen(&self.settings.send, folders.iter().cloned());
        if self.listing.docs.is_empty() && self.state.sent.values().any(|k| !k.path.is_empty()) {
            self.say("Send: the reMarkable lists no documents at all, though some were sent before. Nothing is sent or removed until it lists them again");
            return Ok(());
        }
        let mut wanted: BTreeMap<String, String> = BTreeMap::new();
        for folder in &ticked {
            if !folder.is_empty() && !self.is_dir(folder) {
                continue;
            }
            let inside: Vec<String> = self.index.keys().filter(|p| parent_of(p) == folder.as_str() || parent_of(parent_of(p)) == folder.as_str()).cloned().collect();
            for p in inside {
                if !p.ends_with(".md") {
                    continue;
                }
                let direct = parent_of(&p) == folder.as_str();
                let note_folder = !direct && stem_of(&p) == base_of(parent_of(&p)) && self.is_note_folder(parent_of(&p));
                if !(direct || note_folder) || p.starts_with(&format!("{IMPORT_DIR}/")) || INK_NOTE.is_match(stem_of(&p)) {
                    continue;
                }
                wanted.insert(p, folder.clone());
            }
        }
        let docs_by_id: HashMap<String, String> = self.listing.docs.iter().map(|(p, n)| (n.id.clone(), p.clone())).collect();
        for (rel, folder) in wanted.clone() {
            let res: Result<()> = async {
                if self.age(&rel) < SEND_SETTLE {
                    return Ok(());
                }
                let mut known = self.state.sent.get(&rel).cloned();
                if known.as_ref().is_some_and(|k| k.dropped) {
                    return Ok(());
                }
                if let Some(k) = known.as_mut() {
                    // a copy moved on the reMarkable keeps its record
                    if !self.listing.docs.contains_key(&k.path) {
                        if let Some(p) = k.id.as_ref().and_then(|id| docs_by_id.get(id)) {
                            k.path = p.clone();
                        }
                    }
                    if k.notebook() && self.listing.docs.contains_key(&k.path) {
                        self.state.sent.insert(rel.clone(), k.clone());
                        return Ok(());
                    }
                    if let Some(n) = self.listing.docs.get(&k.path) {
                        k.id = Some(n.id.clone());
                    }
                    self.state.sent.insert(rel.clone(), k.clone());
                }
                let h = self.note_hash(&rel).await?;
                if known.as_ref().is_some_and(|k| k.hash == h && self.listing.docs.contains_key(&k.path)) {
                    return Ok(());
                }
                if let Some(k) = &known {
                    if let Some(id) = &k.id {
                        if !self.listing.docs.contains_key(&k.path) && !docs_by_id.contains_key(id) {
                            // the copy is gone, not merely moved: it was deleted on the reMarkable
                            match self.settings.copy_deleted.as_str() {
                                "keep" => {
                                    self.plan_removal(format!("drop:{rel}"), format!("{rel} (its copy was deleted on the reMarkable)"), Removal::DropNote(rel.clone()));
                                    return Ok(());
                                }
                                "delete" => {
                                    self.plan_removal(format!("note:{rel}"), format!("{rel} (its copy was deleted on the reMarkable)"), Removal::DeleteNote(rel.clone()));
                                    return Ok(());
                                }
                                _ => {}
                            }
                        }
                    }
                }
                let (path, what) = self.send_note(&rel, &folder).await?;
                self.state.edit_base.remove(&rel);
                let id = self.listing.docs.get(&path).map(|n| n.id.clone());
                self.state.sent.insert(rel.clone(), Sent { hash: h, path, id, ..Default::default() });
                self.say(format!("Send: {rel}: {what}"));
                Ok(())
            }
            .await;
            if let Err(e) = res {
                self.say(format!("Send: {rel}: ERROR {e}"));
            }
            self.save_state();
        }
        let gone: Vec<String> = self.state.sent.keys().filter(|r| !wanted.contains_key(*r)).cloned().collect();
        for rel in gone {
            let known = self.state.sent[&rel].clone();
            let path = known.path.clone();
            let res: Result<()> = async {
                if known.notebook() && self.listing.docs.contains_key(&path) {
                    // a notebook may hold edits that have not reached the note: never removed
                    let folder = path[SEND_ROOT.len().min(path.len())..].rsplit_once('/').map(|x| x.0).unwrap_or("").trim_matches('/').to_string();
                    let moved = self.remarkable_move(&path, &join(ARCHIVE, &folder))?;
                    self.say(format!("Send: {rel}: no longer sent; its notebook is now in {}", parent_of(&moved)));
                    self.state.sent.remove(&rel);
                } else if self.exists(&rel) {
                    // the note is still there: its folder was switched off
                    let what = if path.is_empty() { "nothing on the reMarkable".to_string() } else { self.remove_remarkable_doc(&path, true)? };
                    self.say(format!("Send: {rel}: no longer sent; the reMarkable copy: {what}"));
                    self.state.sent.remove(&rel);
                } else {
                    let label = format!("{} on the reMarkable (the note {rel} is gone)", if path.is_empty() { &rel } else { &path });
                    self.plan_removal(format!("copy:{rel}"), label, Removal::Copy { rel: rel.clone(), path: path.clone() });
                }
                Ok(())
            }
            .await;
            if let Err(e) = res {
                self.say(format!("Send: {rel}: ERROR {e}"));
            }
            self.save_state();
        }
        Ok(())
    }

    // ---------------------------------------------------------------- editing as a notebook

    fn edit_tagged(content: &serde_json::Value) -> bool {
        ["tags", "pageTags"].iter().any(|k| content.get(*k).and_then(|t| t.as_array()).is_some_and(|a| a.iter().any(|t| t.get("name").and_then(|n| n.as_str()) == Some(EDIT_TAG))))
    }

    /// Swaps the PDF on the reMarkable for a notebook holding the note's text. `by`: "tag" or "menu".
    async fn make_notebook(&mut self, rel: &str, by: &str) -> Result<()> {
        let md = self.read_text(rel).await?;
        let remarkable_md = merge::remarkable_text(&md);
        let mut known = self.state.sent.get(rel).cloned().ok_or_else(|| anyhow!("not sent"))?;
        let old = known.path.clone();
        let (dest, name) = (parent_of(&old).to_string(), base_of(&old).to_string());
        let author = known.author.clone().unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        known.author = Some(author.clone());
        // the reMarkable shows bold and italic only on words it already has: the words go first
        let first = defer_formatting(&remarkable_md, "");
        let page = rmtext::page_with_text(&first, &uuid::Uuid::parse_str(&author)?)?;
        let id = self.listing.docs.get(&old).map(|n| n.id.clone()).ok_or_else(|| anyhow!("the reMarkable does not have this note"))?;
        // the notebook Back to PDF put away comes back while the note is as it was then. The note is read for that
        // before the PDF leaves the reMarkable: a vault that fails to answer must not leave the note without a copy.
        let shelf = match known.shelf.take() {
            Some(s) if s.hash == self.note_hash(rel).await? => Some(s),
            _ => None,
        };
        let note_kept = if self.acc.annotated(&id) {
            format!("; {}", self.put_away(&old, &id, false).await?)
        } else {
            self.acc.delete(&mut self.listing, &old)?;
            String::new()
        };
        let rel = &self.rel_after(rel, &old);
        if let Some(shelf) = shelf {
            match self.acc.restore(&mut self.listing, &shelf.notebook, &old) {
                Ok(back) => {
                    let mut record = shelf.record.clone();
                    record.id = Some(back);
                    record.path = old.clone();
                    record.shelf = None;
                    record.replaced = Some(id.clone());
                    self.state.edit_base.insert(rel.to_string(), shelf.base.clone());
                    self.state.sent.insert(rel.to_string(), record);
                    // its ink comes back under the live name at the next look; the dated copy drawn from it goes
                    for f in shelf.ink.iter().filter(|f| self.exists(f)).cloned().collect::<Vec<_>>() {
                        if let Err(e) = self.delete(&f).await {
                            self.say(format!("Edit: {rel}: {f} could not be taken away ({e}); it can be deleted by hand"));
                        }
                    }
                    self.say(format!("Edit: {rel}: your notebook is back on the reMarkable, with its handwriting{note_kept}"));
                    return Ok(());
                }
                Err(e) => self.say(format!("Edit: {rel}: the notebook put away before can not come back ({e}); a new one is made")),
            }
        }
        let new_id = match self.acc.put_notebook(&mut self.listing, &dest, &name, &page, &author, by == "tag") {
            Ok(id) => id,
            Err(e) => {
                self.send_again(rel);
                return Err(e.context("the notebook could not be made; the PDF is sent again at the next sync"));
            }
        };
        self.state.edit_base.insert(rel.to_string(), md.clone());
        known.mode = Some("notebook".into());
        known.by = Some(by.into());
        known.tagged = by == "tag";
        known.text = None;
        known.fresh = Some(true);
        known.md = Some(sha1_hex(md.as_bytes()));
        known.seen = Some(String::new());
        known.tries = Some(0);
        known.id = Some(new_id);
        known.replaced = Some(id);
        known.pushed = Some(rmtext::shown_text(&first)?);
        if first != remarkable_md {
            known.format_after = Some(now() + FORMAT_DELAY);
        }
        self.state.sent.insert(rel.to_string(), known);
        let stand_ins = merge::split(&md).1.iter().filter(|p| p.kind != "text").count();
        self.say(format!("Edit: {rel}: now a notebook on the reMarkable ({stand_ins} table(s), image(s) or other blocks shown as stand-ins){note_kept}"));
        Ok(())
    }

    /// Swaps the notebook on the reMarkable for the PDF, drawn from the note as it is now.
    async fn make_pdf(&mut self, rel: &str, ink: bool) -> Result<()> {
        let known = self.state.sent.get(rel).cloned().ok_or_else(|| anyhow!("not sent"))?;
        let path = known.path.clone();
        let folder = parent_of(&path).get(SEND_ROOT.len()..).unwrap_or("").trim_matches('/').to_string();
        let node = known.id.as_ref().and_then(|id| self.listing.by_id.get(id)).filter(|n| n.parent != super::account::TRASH).cloned().or_else(|| self.listing.docs.get(&path).cloned());
        let hash = self.note_hash(rel).await?;
        let was = node.as_ref().map(|n| n.id.clone());
        let mut shelf = None;
        // the PDF is drawn before the notebook leaves the reMarkable: a note that cannot be read or drawn just now
        // must not leave the note without a copy
        let pdf = match node.as_ref().filter(|_| ink) {
            // the notebook as it looks, typed text and handwriting
            Some(node) => self.acc.pdf_with_ink(&node.id)?,
            None => self.note_pdf(rel).await?,
        };
        let note_kept = match node.filter(|_| ink) {
            Some(node) => {
                // the notebook goes to this server's archive (and comes back when switched again), its handwriting
                // into the vault
                let record = known.clone();
                let base = self.state.edit_base.get(rel).cloned().unwrap_or_default();
                let (said, files) = self.put_away_with(&path, &node.id, true).await?;
                shelf = Some(Box::new(Shelf { notebook: node.id.clone(), hash: hash.clone(), record: Sent { shelf: None, ..record }, base, ink: files }));
                format!(" with your handwriting on it; {said}")
            }
            None => {
                if self.listing.docs.contains_key(&path) {
                    self.acc.delete(&mut self.listing, &path)?;
                }
                String::new()
            }
        };
        let rel = &self.rel_after(rel, &path);
        // from here the notebook is gone: should the PDF not arrive, the note is sent again at the next pass
        self.send_again(rel);
        let (new_path, _) = self.send_pdf(rel, &folder, pdf).await?;
        let id = self.listing.docs.get(&new_path).map(|n| n.id.clone());
        let k = self.state.sent.get_mut(rel).ok_or_else(|| anyhow!("the note's record is gone"))?;
        k.hash = hash;
        k.path = new_path;
        k.id = id;
        k.shelf = shelf;
        k.replaced = was;
        self.state.edit_base.remove(rel);
        self.say(format!("Edit: {rel}: a PDF again{note_kept}"));
        Ok(())
    }

    /// Where a sent note's record is now. Putting a document away brings its handwriting into the vault, which moves
    /// the note into a folder of its own, and its record with it: what follows in a switch must write to that record.
    fn rel_after(&self, rel: &str, path: &str) -> String {
        if self.state.sent.contains_key(rel) {
            return rel.to_string();
        }
        self.state.sent.iter().find(|(r, k)| k.path == path && base_of(r) == base_of(rel)).map(|(r, _)| r.clone()).unwrap_or_else(|| rel.to_string())
    }

    /// The note's copy left the reMarkable for a switch that did not finish: its record says so, and the next pass
    /// sends the PDF again. With the gone document's id left in it, the pass would take the copy for deleted on the
    /// reMarkable and stop syncing the note.
    pub(super) fn send_again(&mut self, rel: &str) {
        if let Some(k) = self.state.sent.get_mut(rel) {
            k.clear_edit();
            k.id = None;
            k.hash = String::new();
        }
        self.state.edit_base.remove(rel);
        self.save_state();
    }

    /// Keeps a note and its notebook in step; switches back to the PDF when asked (`back`), or when a notebook asked
    /// for with a tag lost the tag.
    async fn edit_sync(&mut self, rel: &str, back: bool) -> Result<()> {
        let mut known = self.state.sent.get(rel).cloned().ok_or_else(|| anyhow!("not sent"))?;
        // by id first, for the same reason as in sent_for_doc
        let by_id = known.id.as_ref().and_then(|id| self.listing.by_id.get(id)).filter(|n| n.parent != "trash").cloned();
        let node = by_id.or_else(|| self.listing.docs.get(&known.path).cloned()).ok_or_else(|| anyhow!("the notebook is not on the reMarkable"))?;
        let stamp = node.stamp.clone();
        let mut md_now = self.read_text(rel).await?;
        let mode = self.settings.conflicts.clone();
        if let Some(hold) = known.hold.clone() {
            if self.exists(&hold) && !back {
                return Ok(());
            }
            known.hold = None;
            known.force = true;
            known.md = Some(String::new());
            known.tries = Some(0);
            self.say(format!("Edit: {rel}: the choice is made; the note goes to the reMarkable"));
        }
        if !back && known.seen.as_deref() == Some(stamp.as_str()) && known.md.as_deref() == Some(sha1_hex(md_now.as_bytes()).as_str()) && known.format_after.is_none() {
            self.state.sent.insert(rel.to_string(), known);
            return Ok(());
        }
        let files = self.acc.files(&node.id)?;
        let content: serde_json::Value = files.get(&format!("{}.content", node.id)).and_then(|c| serde_json::from_slice(c).ok()).unwrap_or_default();
        let pages: Vec<String> = page_order(&content).into_iter().map(|p| p.0).collect();
        let mut texts = Vec::new();
        let mut ink = false;
        for pid in &pages {
            match files.get(&format!("{}/{pid}.rm", node.id)) {
                Some(raw) => {
                    let (t, drawn) = rmtext::page_text(raw)?;
                    texts.push(t);
                    ink |= drawn;
                }
                None => texts.push(String::new()),
            }
        }
        while texts.len() > 1 && texts.last().is_some_and(|t| t.trim().is_empty()) {
            texts.pop();
        }
        let text = texts.join("\n");
        let mut md_base = self.state.edit_base.get(rel).cloned().unwrap_or_else(|| md_now.clone());
        let sent_text = rmtext::shown_text(&merge::remarkable_text(&md_base))?;
        let pieces = merge::split(&md_base).1.len();

        // "text" is the reMarkable's own text at the last look; empty right after the server wrote the page, when the
        // page is compared with exactly what the server wrote ("pushed")
        let mut last = known.text.clone().filter(|l| l.split('\n').count() == pieces);
        let stamp_moved = !matches!(known.seen.as_deref(), Some("") | None) && known.seen.as_deref() != Some(stamp.as_str());
        let mut wrote = match &last {
            Some(l) => l.clone(),
            None => known.pushed.clone().filter(|w| w.split('\n').count() == pieces).unwrap_or(sent_text.clone()),
        };
        let mut fresh = if last.is_none() { true } else { known.fresh.unwrap_or(true) };
        let forced = std::mem::take(&mut known.force);
        if forced {
            // after a conflict was settled: the page is taken as it stands and the note written over it
            known.bases.clear();
            self.state.edit_base.insert(rel.to_string(), md_now.clone());
            md_base = md_now.clone();
            last = Some(text.clone());
            wrote = text.clone();
            fresh = false;
            known.text = Some(text.clone());
            known.pushed = Some(text.clone());
        }

        // the reMarkable merges by itself; its id counters tell the merge from an ordinary edit
        if !back && !known.bases.is_empty() && text != wrote && texts.len() == 1 && !pages.is_empty() && mode == "ask" && known.clock_from.is_some() && known.clock_to.is_some() {
            let raw = files.get(&format!("{}/{}.rm", node.id, pages[0])).cloned();
            let author = known.author.clone().unwrap_or_default();
            let (from, to) = (known.clock_from.unwrap(), known.clock_to.unwrap());
            let newer = raw.as_ref().map(|r| rmtext::apart_ids(r, &author, from, None).unwrap_or_default()).unwrap_or_default();
            let made: Vec<u64> = newer.iter().copied().filter(|c| *c <= to).collect();
            self.say(format!(
                "Edit: {rel}: the reMarkable's page after Obsidian's edits: its new text has counters {}; the page stood at {from} before Obsidian's edits and at {to} after; {} of {} written apart",
                if newer.is_empty() { "none".to_string() } else { format!("{} to {}", newer[0], newer[newer.len() - 1]) },
                made.len(),
                newer.len()
            ));
            if !made.is_empty() {
                let raw = raw.unwrap();
                let own = rmtext::without_ours(&raw, &author, from, false).ok().zip(rmtext::without_ours(&raw, &author, from, true).ok()).map(|(t, r)| merge::merge3(&r, &known.bases[0], &t, true).unwrap_or(t));
                if let Some(own) = own.filter(|o| !same_words(o, &text)) {
                    if let Ok(Some(new_note)) = merge::merge(&md_base, &wrote, &own, true) {
                        let copy = self.save_obsidian_copy(rel).await?;
                        self.write(rel, new_note.as_bytes()).await?;
                        self.state.edit_base.insert(rel.to_string(), new_note.clone());
                        known.bases.clear();
                        known.clock_from = None;
                        known.clock_to = None;
                        known.format_after = None;
                        known.text = None;
                        known.pushed = Some(text.clone());
                        known.fresh = Some(false);
                        known.md = Some(sha1_hex(new_note.as_bytes()));
                        known.tries = Some(99);
                        known.seen = Some(stamp);
                        known.hold = Some(copy.clone());
                        self.state.sent.insert(rel.to_string(), known);
                        self.say(format!("Edit: {rel}: edited on the reMarkable and in Obsidian while the two were apart; the reMarkable's own edits are in the note, your Obsidian version is saved as {}", base_of(&copy)));
                        return Ok(());
                    }
                }
            }
        }

        // a page arriving after edits from Obsidian were written may not have had them: the page it is nearest to,
        // of those it may have started from, is taken as its starting point
        let mut stale = false;
        let mut start = wrote.clone();
        if !known.bases.is_empty() && text != wrote {
            let bases = std::mem::take(&mut known.bases);
            let words = |p: &str| p.split('\n').map(key).collect::<Vec<_>>().join("\n");
            let target: Vec<char> = words(&text).chars().collect();
            let near = |p: &str| super::difflib::ratio(&words(p).chars().collect::<Vec<_>>(), &target);
            let mut candidates = bases.clone();
            candidates.push(wrote.clone());
            // the newest of equals
            let mut best = candidates.last().unwrap().clone();
            let mut best_r = near(&best);
            for c in candidates.iter().rev().skip(1) {
                let r = near(c);
                if r > best_r {
                    best = c.clone();
                    best_r = r;
                }
            }
            start = best;
            stale = start != wrote;
        }
        let new_md: Option<String> = if forced {
            None
        } else if stale {
            let mut joined = merge::merge3(&start, &wrote, &text, true);
            if joined.is_some() && mode == "ask" && !same_words(&start, &text) {
                joined = None;
            }
            match joined {
                None => {
                    let copy = self.save_obsidian_copy(rel).await?;
                    self.say(format!("Edit: {rel}: edited here and on the reMarkable while the two were apart; the reMarkable's text is kept, your Obsidian version is saved as {}", base_of(&copy)));
                    merge::merge(&md_base, &wrote, &text, true).map_err(|e| anyhow!(e))?
                }
                Some(j) => {
                    let m = merge::merge(&md_base, &wrote, &j, true).map_err(|e| anyhow!(e))?;
                    if !same_words(&j, &text) {
                        self.say(format!("Edit: {rel}: the reMarkable's page did not have Obsidian's last edit; {}", if m.is_some() { "both edits are kept" } else { "it is sent again" }));
                        if m.is_none() {
                            known.text = Some(text.clone());
                            known.fresh = Some(false);
                            known.md = Some(String::new());
                        }
                    }
                    m
                }
            }
        } else if last.is_none() {
            let m = merge::merge(&md_base, &wrote, &text, true).map_err(|e| anyhow!(e))?;
            if m.is_none() {
                known.text = Some(text.clone());
                known.fresh = Some(true);
            }
            m
        } else {
            merge::merge(&md_base, last.as_deref().unwrap(), &text, fresh).map_err(|e| anyhow!(e))?
        };

        if let Some(mut nm) = new_md.clone() {
            // edited on the reMarkable: applied to the note the notebook was in step with
            if md_now != md_base && !stale {
                let now_shown = rmtext::shown_text(&merge::remarkable_text(&md_now))?;
                let both = if mode != "ask" { merge::merge3(&wrote, &now_shown, &text, fresh) } else { None };
                match both {
                    Some(b) => {
                        nm = merge::merge(&md_now, &now_shown, &b, true).ok().flatten().unwrap_or(md_now.clone());
                        self.say(format!("Edit: {rel}: edited in both places, in different spots; both are kept"));
                    }
                    None => {
                        let copy = self.save_obsidian_copy(rel).await?;
                        self.say(format!("Edit: {rel}: edited in both places; the reMarkable's text is kept, your Obsidian version is saved as {}", base_of(&copy)));
                    }
                }
            }
            self.write(rel, nm.as_bytes()).await?;
            md_now = nm;
            self.say(format!("Edit: {rel}: the reMarkable's edits are in the note"));
            self.state.edit_base.insert(rel.to_string(), md_now.clone());
            let settled = same_words(&text, &rmtext::shown_text(&merge::remarkable_text(&md_now))?);
            let waiting = known.format_after.is_some() && known.tries.unwrap_or(0) < 6;
            known.text = Some(text.clone());
            known.fresh = Some(false);
            known.md = Some(if settled { sha1_hex(md_now.as_bytes()) } else { String::new() });
            known.tries = Some(if waiting { known.tries.unwrap_or(0) } else { 99 });
        }
        let resend = stale && new_md.is_some() && known.md.as_deref() == Some("");
        if new_md.is_none() || resend {
            if new_md.is_none() {
                if let Some(l) = &last {
                    if &text != l {
                        known.text = Some(text.clone());
                        known.fresh = Some(false);
                    } else if stamp_moved {
                        known.fresh = Some(false);
                    }
                }
            }
            if texts.len() == 1 && !pages.is_empty() {
                // what changed in Obsidian, or formatting not there yet, goes in steps
                let remarkable_md = merge::remarkable_text(&md_now);
                let want = rmtext::shown_text(&remarkable_md)?;
                let md_changed = known.md.as_deref() != Some(sha1_hex(md_now.as_bytes()).as_str());
                if text == want || !(md_changed || known.tries.unwrap_or(0) < 6) {
                    known.format_after = None;
                } else if md_changed || now() >= known.format_after.unwrap_or(0.0) {
                    let step = defer_formatting(&remarkable_md, &text);
                    let author = known.author.clone().unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                    known.author = Some(author.clone());
                    let pushed = self.push_page(&node.id, &pages[0], &text, &step, &author, false).await;
                    let (summary, clock_was, clock_now) = match pushed {
                        Ok((s, a, b, _, _)) => (s, a, b),
                        Err(super::notebooks::PushError::Changed(e)) => bail!("waiting ({})", e.message),
                        Err(super::notebooks::PushError::Other(e)) => return Err(e),
                    };
                    known.tries = Some(if md_changed { 0 } else { known.tries.unwrap_or(0) + 1 });
                    known.format_after = Some(now() + FORMAT_DELAY);
                    if known.bases.is_empty() || Some(&text) != known.pushed.as_ref() {
                        known.bases = vec![text.clone()];
                        known.clock_from = Some(clock_was);
                    } else {
                        known.bases.push(text.clone());
                        let n = known.bases.len();
                        if n > 6 {
                            known.bases.drain(..n - 6);
                        }
                        if known.clock_from.is_none() {
                            known.clock_from = Some(clock_was);
                        }
                    }
                    known.clock_to = Some(clock_now);
                    known.clock_was = Some(clock_was);
                    known.clock_now = Some(clock_now);
                    known.pushed = Some(rmtext::shown_text(&step)?);
                    if let Some(s) = summary {
                        known.text = None;
                        known.fresh = Some(true);
                        self.say(format!("Edit: {rel}: sent to the reMarkable ({s}){}", if step != remarkable_md { "; bold and italic follow" } else { "" }));
                    }
                }
            }
            self.state.edit_base.insert(rel.to_string(), md_now.clone());
            known.md = Some(sha1_hex(md_now.as_bytes()));
        }
        known.seen = Some(stamp);
        let has_tag = Self::edit_tagged(&content);
        let tagged_before = known.tagged;
        if has_tag {
            known.tagged = true;
        }
        self.state.sent.insert(rel.to_string(), known);
        if back || (tagged_before && !has_tag) {
            self.make_pdf(rel, ink).await?;
        }
        Ok(())
    }

    /// Looks at every sent note's reMarkable copy: switches tagged PDFs to notebooks, keeps notebooks and notes in
    /// step, and switches back when the tag is removed.
    pub async fn edit_switch(&mut self) -> Result<()> {
        let rels: Vec<String> = self.state.sent.keys().cloned().collect();
        for rel in rels {
            let known = self.state.sent[&rel].clone();
            // archived or no longer synced: its copy is away on purpose, and nothing about it changes here
            if known.dropped || known.archived {
                continue;
            }
            let node = self.listing.docs.get(&known.path).cloned();
            if !self.exists(&rel) || node.is_none() {
                if known.notebook() && !self.listing.docs.contains_key(&known.path) {
                    let k = self.state.sent.get_mut(&rel).unwrap();
                    k.clear_edit();
                    k.hash = String::new();
                    self.state.edit_base.remove(&rel);
                    self.say(format!("Edit: {rel}: its notebook is gone from the reMarkable; the PDF will be sent again"));
                    self.save_state();
                }
                continue;
            }
            let node = node.unwrap();
            let res: Result<()> = async {
                if known.notebook() {
                    self.edit_sync(&rel, false).await
                } else if known.seen.as_deref() != Some(node.stamp.as_str()) {
                    let content = self.acc.content(&node.id).unwrap_or_default();
                    if let Some(k) = self.state.sent.get_mut(&rel) {
                        k.seen = Some(node.stamp.clone());
                    }
                    if Self::edit_tagged(&content) {
                        self.make_notebook(&rel, "tag").await?;
                    }
                    Ok(())
                } else {
                    Ok(())
                }
            }
            .await;
            if let Err(e) = res {
                let m = e.to_string();
                if m.starts_with("waiting") {
                    self.say(format!("Edit: {rel}: {m}"));
                } else {
                    self.say(format!("Edit: {rel}: ERROR {m}"));
                }
            }
            self.save_state();
        }
        Ok(())
    }

    /// Switches a sent note to a notebook or to its PDF. Returns (mode, message, changed): asking for what the note
    /// is already changes nothing, so a request sent twice does no harm. `to` is "notebook" or "pdf"; "toggle" (the
    /// other one, whichever it is now) is what tablet patches before the named form send.
    ///
    /// The new document has an id of its own. One id for both is not safe: the reMarkable joins a document's page
    /// list with its own copy when a sync brings a change, so a PDF's pages and a notebook's would end up in one
    /// document, and a copy that was written on waits in this server's archive under its id, from where the same
    /// notebook comes back.
    pub async fn switch_note(&mut self, rel: &str, to: &str) -> Result<(String, String, bool)> {
        let known = self.state.sent.get(rel).cloned().filter(|k| !k.dropped).ok_or_else(|| anyhow!("this note is not being sent to the reMarkable"))?;
        if !self.listing.docs.contains_key(&known.path) {
            bail!("the reMarkable does not have this note yet; try again after its next sync");
        }
        if !self.exists(rel) {
            bail!("the note is no longer in the vault");
        }
        if self.settings.paused {
            // a notebook made now would not be kept in step with its note
            bail!("syncing is paused; turn Pause everything off, then switch");
        }
        let is_notebook = known.notebook();
        // what the reMarkable holds decides: a notebook whose record says PDF (one restored from an archive made
        // before notebooks kept their record) turns into the PDF of the note as it is now
        let node = known.id.as_ref().and_then(|id| self.listing.by_id.get(id)).cloned().or_else(|| self.listing.docs.get(&known.path).cloned());
        let holds_notebook = node.as_ref().is_some_and(|n| n.file_type == "notebook");
        let want = match to {
            "toggle" if is_notebook || holds_notebook => "pdf",
            "toggle" => "notebook",
            "notebook" | "pdf" => to,
            other => bail!("a note is switched to \"notebook\" or \"pdf\", not to \"{other}\""),
        };
        const DONE: &str = "close the document; the reMarkable brings the new one at its next sync";
        if want == "pdf" && holds_notebook && !is_notebook {
            // drawn on, not merely holding pages: a notebook always has page files
            let ink = node.as_ref().is_some_and(|n| self.acc.files(&n.id).is_ok_and(|files| files.iter().any(|(name, raw)| name.ends_with(".rm") && rmtext::page_text(raw).is_ok_and(|x| x.1))));
            self.make_pdf(rel, ink).await?;
            self.acc.notify();
            self.save_state();
            return Ok((want.to_string(), DONE.into(), true));
        }
        let res = match (want, is_notebook) {
            ("notebook", false) => self.make_notebook(rel, "menu").await,
            ("pdf", true) => self.edit_sync(rel, true).await,
            _ => {
                return Ok((want.to_string(), format!("already a {}", if is_notebook { "notebook" } else { "PDF" }), false));
            }
        };
        self.acc.notify();
        self.save_state();
        res?;
        Ok((want.to_string(), DONE.into(), true))
    }

    /// The switch as the reMarkable's menu asks for it, by the held document's id. None: no sent note has this
    /// document. A document that a switch just replaced, still shown by a reMarkable that has not synced since, is
    /// answered by that switch: whatever the tap asked for, nothing more changes.
    pub async fn switch_document(&mut self, id: &str, to: &str) -> Result<Option<(String, String, bool)>> {
        if let Some(rel) = self.sent_for_doc(id) {
            return Ok(Some(self.switch_note(&rel, to).await?));
        }
        Ok(self.switched_from(id).map(|(_, mode)| (mode.to_string(), "switched already; the reMarkable brings the new document at its next sync".to_string(), false)))
    }

    /// The sent note whose last switch took `id` off the reMarkable, and what the note is now ("notebook" or "pdf").
    /// A reMarkable that has not synced since still shows that document, and a tap on it asks for the switch again.
    pub fn switched_from(&self, id: &str) -> Option<(String, &'static str)> {
        let (rel, k) = self.state.sent.iter().find(|(_, k)| !k.dropped && k.replaced.as_deref() == Some(id))?;
        Some((rel.clone(), if k.notebook() { "notebook" } else { "pdf" }))
    }

    /// The sent note behind a reMarkable document id.
    /// By the document's id first: two documents of one name in one folder (a PDF the reMarkable brought back beside
    /// the notebook that replaced it) share a path, and the path finds only one of them.
    pub fn sent_for_doc(&self, id: &str) -> Option<String> {
        if let Some((rel, _)) = self.state.sent.iter().find(|(_, k)| !k.dropped && k.id.as_deref() == Some(id)) {
            return Some(rel.clone());
        }
        let path = self.listing.docs.iter().find(|(_, n)| n.id == id).map(|(p, _)| p.clone())?;
        self.state.sent.iter().find(|(_, k)| k.path == path).map(|(r, _)| r.clone())
    }

    // ---------------------------------------------------------------- handwriting back

    /// Where an ink note lives: in the note folder's Ink/ subfolder when it is there already, else in the note folder.
    fn ink_home(&self, note_dir: &str, stem: &str) -> String {
        let nested = format!("{note_dir}/{INK_SUB}/{stem}.md");
        if self.exists(&nested) {
            nested
        } else {
            format!("{note_dir}/{stem}.md")
        }
    }

    /// Moves the original note into its note folder (once), keeping its send record. Returns its path after.
    async fn move_into_folder(&mut self, rel: Option<String>, note_dir: &str) -> Result<Option<String>> {
        let Some(rel) = rel else { return Ok(None) };
        let dest = format!("{note_dir}/{}", base_of(&rel));
        if parent_of(&rel) == note_dir || !self.exists(&rel) {
            if parent_of(&rel) == note_dir {
                self.state.note_folders.insert(note_dir.to_string());
            }
            return Ok(Some(rel));
        }
        if self.exists(&dest) {
            self.say(format!("Ink: {rel}: not moved, {dest} already exists"));
            return Ok(Some(rel));
        }
        self.rename(&rel, &dest).await?;
        self.state.note_folders.insert(note_dir.to_string());
        if let Some(k) = self.state.sent.remove(&rel) {
            self.state.sent.insert(dest.clone(), k);
        }
        if let Some(b) = self.state.edit_base.remove(&rel) {
            self.state.edit_base.insert(dest.clone(), b);
        }
        self.say(format!("Ink: moved {rel} into {note_dir}/ with its ink note"));
        Ok(Some(dest))
    }

    /// Takes a document written on off the reMarkable without losing anything: its handwriting goes into the vault
    /// under a dated name (when handwriting is brought back) and the document into this server's archive, where it
    /// can be restored. Says where things went.
    async fn put_away(&mut self, path: &str, id: &str, notebook: bool) -> Result<String> {
        Ok(self.put_away_with(path, id, notebook).await?.0)
    }

    async fn put_away_with(&mut self, path: &str, id: &str, notebook: bool) -> Result<(String, Vec<String>)> {
        let key = if notebook { format!("{path}#notebook") } else { path.to_string() };
        let mut files = Vec::new();
        if self.settings.bring_back {
            let when = chrono::Local::now().format("%Y-%m-%d %H%M").to_string();
            files = self.import_ink(path, id, notebook, Some(&when)).await?;
            // the live ink note of this document is replaced by the dated one
            if let Some(live) = self.state.ink.remove(&key).filter(|k| k.id == id || k.id.is_empty()) {
                for f in live.files.iter().filter(|f| !files.contains(f) && self.exists(f)).cloned().collect::<Vec<_>>() {
                    self.delete(&f).await?;
                }
            }
        }
        self.acc.archive(&mut self.listing, id)?;
        let what = if notebook { "the notebook" } else { "the copy you wrote on" };
        let said = match files.iter().find(|f| f.ends_with(".md")) {
            Some(f) => format!("{what} is in Archive, its handwriting in the vault as {}", stem_of(f)),
            None => format!("{what} is in Archive"),
        };
        Ok((said, files))
    }

    /// Redraws the ink note of one reMarkable PDF: the document with its handwriting, as a PDF in reMarkable/Ink, and
    /// a note beside the original showing the pages written on. Returns the vault files it wrote.
    /// `notebook`: the copy is a note switched to a notebook; its ink note and PDF get names of their own
    /// ("<note> (ink notebook)", "<note> (notebook).pdf"), so the PDF it turns back into keeps its own.
    /// `kept`: the notebook is leaving for the archive, and its ink is kept for good under a dated name
    /// ("<note> (ink notebook 2026-12-13 1417)"), which no later document at the same place touches.
    async fn import_ink(&mut self, path: &str, id: &str, notebook: bool, kept: Option<&str>) -> Result<Vec<String>> {
        let rest = &path[SEND_ROOT.len() + 1..];
        let (mut folder, name) = match rest.rsplit_once('/') {
            Some((f, n)) => (f.to_string(), n.to_string()),
            None => (String::new(), rest.to_string()),
        };
        let ink_dir = join(INK_DIR, &folder);
        // what rMObsidian drew there: images per page
        for f in self.under(&format!("{ink_dir}/{} Images", safe_name(&name))) {
            self.delete(&f).await?;
        }
        if folder == "Archive" || folder.starts_with("Archive/") {
            folder = folder["Archive".len()..].trim_matches('/').to_string();
        }
        let original = INK_SUFFIX.replace(&name, "").to_string();
        let tag = match kept {
            Some(when) => format!("notebook {when}"),
            None => "notebook".to_string(),
        };
        let note_name = match (INK_NOTE.is_match(&name), notebook, kept) {
            (true, _, _) => name.clone(),
            (_, true, _) => format!("{name} (ink {tag})"),
            (_, false, Some(when)) => format!("{name} (ink {when})"),
            (_, false, None) => format!("{name} (ink)"),
        };
        let note_dir = join(&folder, &safe_name(&original));
        let note = self.ink_home(&note_dir, &safe_name(&note_name));
        let pdf_path = match (notebook, kept) {
            (true, _) => format!("{ink_dir}/{} ({tag}).pdf", safe_name(&name)),
            (false, Some(when)) => format!("{ink_dir}/{} ({when}).pdf", safe_name(&name)),
            (false, None) => format!("{ink_dir}/{}.pdf", safe_name(&name)),
        };
        let content = self.acc.content(id)?;
        let files = self.acc.files(id)?;
        let mut pages = Vec::new();
        for (n, (pid, _)) in pdf_pages(&content).into_iter().enumerate() {
            if let Some(raw) = files.get(&format!("{id}/{pid}.rm")) {
                if rmtext::page_text(raw).map(|x| x.1).unwrap_or(false) {
                    pages.push(n + 1);
                }
            }
        }
        // nothing written on: the caller takes away what this same document wrote before, and nothing else
        if pages.is_empty() {
            return Ok(vec![]);
        }
        let pdf = self.acc.pdf_with_ink(id)?;
        self.write(&pdf_path, &pdf).await?;
        // a notebook's pages are shown as images the width of the note, as page notes show theirs; a PDF's need the
        // PDF under them, and are shown from it
        let mut images: HashMap<usize, String> = HashMap::new();
        if notebook {
            let dir = format!("{ink_dir}/{} ({tag}) Pages", safe_name(&name));
            for f in self.under(&dir) {
                self.delete(&f).await?;
            }
            let paper = {
                let side = |k: &str| content.get(k).and_then(|v| v.as_f64()).filter(|v| *v >= 200.0);
                side("customZoomPageWidth").zip(side("customZoomPageHeight")).map(|(w, h)| rmapi::export::Paper::of(w, h))
            };
            for (n, (pid, template)) in page_order(&content).into_iter().enumerate() {
                if !pages.contains(&(n + 1)) {
                    continue;
                }
                if let Some(raw) = files.get(&format!("{id}/{pid}.rm")) {
                    let (svg, _) = super::svg::page_svg(Some(raw), &template, paper)?;
                    let path = format!("{dir}/Page {:02}.svg", n + 1);
                    self.write(&path, svg.as_bytes()).await?;
                    images.insert(n + 1, path);
                }
            }
        }
        let source = self.state.sent.iter().find(|(_, v)| v.path == path || base_of(&v.path) == original).map(|(r, _)| r.clone());
        let body = |source: &Option<String>| {
            let link = match source {
                Some(s) => format!("[[{}|{original}]]", s.strip_suffix(".md").unwrap_or(s)),
                None => original.clone(),
            };
            let mut body = vec![format!("Your writing on the reMarkable copy of {link}. Redrawn when that copy changes, so edit the original note instead.\n")];
            for n in &pages {
                match images.get(n) {
                    Some(img) => body.push(format!("### Page {n}\n![[{img}]]\n[[{pdf_path}#page={n}|As PDF]]\n")),
                    None => body.push(format!("### Page {n}\n![[{pdf_path}#page={n}]]\n")),
                }
            }
            body.join("\n")
        };
        // the ink note goes in first: a folder holding a note of its name counts as that note's folder only with it
        let expected = source.as_ref().map(|r| if parent_of(r) == note_dir { r.clone() } else { format!("{note_dir}/{}", base_of(r)) });
        let first = body(&expected);
        self.write(&note, first.as_bytes()).await?;
        let source = self.move_into_folder(source, &note_dir).await?;
        let last = body(&source);
        if last != first {
            self.write(&note, last.as_bytes()).await?;
        }
        let mut out = vec![pdf_path, note];
        out.extend(images.into_values());
        Ok(out)
    }

    pub async fn ink_back(&mut self) -> Result<()> {
        let editing: Vec<String> = self.state.sent.values().filter(|k| k.notebook()).map(|k| k.path.clone()).collect();
        let docs: Vec<(String, String, String, String)> = self.listing.docs.iter().map(|(p, n)| (p.clone(), n.id.clone(), n.stamp.clone(), n.file_type.clone())).collect();
        for (path, id, stamp, ft) in docs {
            if !path.starts_with(&format!("{SEND_ROOT}/")) {
                continue;
            }
            // a note being edited as a notebook brings its handwriting back too, under a name of its own
            let notebook = ft == "notebook" && editing.contains(&path);
            if !notebook && (ft != "pdf" || editing.contains(&path)) {
                continue;
            }
            let key = if notebook { format!("{path}#notebook") } else { path.clone() };
            let known = self.state.ink.get(&key).cloned();
            if known.as_ref().is_some_and(|k| k.stamp == stamp && k.v == INK_VERSION && k.files.iter().all(|f| self.exists(f))) {
                continue;
            }
            match self.import_ink(&path, &id, notebook, None).await {
                Ok(files) => {
                    if !files.is_empty() {
                        self.say(format!("Ink: {path}: handwriting brought back"));
                    } else if let Some(k) = known.filter(|k| k.id == id || (k.id.is_empty() && !notebook)) {
                        // this document's handwriting was erased: its ink note goes. One drawn from an earlier
                        // document at the same place (a notebook now in the archive) stays.
                        let mut gone = 0;
                        for f in k.files.iter().filter(|f| self.exists(f)).cloned().collect::<Vec<_>>() {
                            self.delete(&f).await?;
                            gone += 1;
                        }
                        if gone > 0 {
                            self.say(format!("Ink: {path}: no handwriting left, its ink note is taken away"));
                        }
                    }
                    self.state.ink.insert(key, Ink { stamp, files, v: INK_VERSION, id });
                }
                Err(e) => self.say(format!("Ink: {path}: ERROR {e}")),
            }
            self.save_state();
        }
        Ok(())
    }

    /// One ink note sits next to its original; two or more go together into an Ink/ subfolder of the note folder,
    /// and back out when one is left.
    pub async fn tidy_ink(&mut self) -> Result<()> {
        let mut dirs: Vec<String> = Vec::new();
        for e in self.state.ink.values() {
            for f in e.files.iter().filter(|f| f.ends_with(".md")) {
                let d = parent_of(f);
                let d = if base_of(d) == INK_SUB { parent_of(d) } else { d };
                if !dirs.contains(&d.to_string()) {
                    dirs.push(d.to_string());
                }
            }
        }
        let mut moved: HashMap<String, String> = HashMap::new();
        for d in dirs {
            let sub = join(&d, INK_SUB);
            let flat: Vec<String> = self.index.keys().filter(|p| parent_of(p) == d && p.ends_with(".md") && INK_NOTE.is_match(stem_of(p))).cloned().collect();
            let nested: Vec<String> = self.index.keys().filter(|p| parent_of(p) == sub && p.ends_with(".md") && INK_NOTE.is_match(stem_of(p))).cloned().collect();
            if flat.len() + nested.len() > 1 && !flat.is_empty() {
                for f in &flat {
                    let to = format!("{sub}/{}", base_of(f));
                    if !self.exists(&to) {
                        self.rename(f, &to).await?;
                        moved.insert(f.clone(), to);
                    }
                }
                self.say(format!("Ink: {d}: {} ink notes, kept together in {INK_SUB}/", flat.len() + nested.len()));
            } else if nested.len() == 1 && flat.is_empty() {
                let to = format!("{d}/{}", base_of(&nested[0]));
                self.rename(&nested[0], &to).await?;
                moved.insert(nested[0].clone(), to);
                self.say(format!("Ink: {d}: one ink note left, moved out of {INK_SUB}/"));
            }
        }
        if !moved.is_empty() {
            for e in self.state.ink.values_mut() {
                for f in e.files.iter_mut() {
                    if let Some(to) = moved.get(f) {
                        *f = to.clone();
                    }
                }
            }
            self.save_state();
        }
        Ok(())
    }
}
