//! The page in the library: the lists as a PDF document on the reMarkable, for use with the pen and without the app.
//!
//! While the setting is on, the document `Pantry and groceries` is kept in the folder chosen in the web ui. It is
//! drawn again, in place, whenever the lists change. Marks made on it with the pen are read once the reMarkable has
//! synced and the document has stayed the same for a moment: a tick in a box, a line through an item, and writing
//! in the write-in area of a grocery list. They are applied the way taps in the app are, and the page is drawn again
//! without them.

use super::model::{now, Line, Mark};
use super::page::{self, Stroke};
use super::Runner;
use crate::obsidian::account::{Account, Listing, Node};
use anyhow::Result;
use std::collections::BTreeSet;
use std::sync::Arc;

pub const DOC_NAME: &str = "Pantry and groceries";
pub const DEFAULT_FOLDER: &str = "Kitchen";
/// The library is looked at this often (seconds).
const EVERY: f64 = if cfg!(test) { 0.2 } else { 3.0 };
/// Marks are read once the document has not changed for this long: nothing is redrawn under the pen.
const SETTLE: f64 = if cfg!(test) { 0.4 } else { 6.0 };

/// A folder's path as the library has it: no slashes at the ends, no empty parts.
pub fn tidy_folder(path: &str) -> String {
    path.split('/').map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("/")
}

/// What the pen left on the document.
struct Found {
    stamp: String,
    ticks: BTreeSet<Mark>,
    strikes: BTreeSet<Mark>,
    /// (list, the strokes of one written line)
    writing: Vec<(String, Vec<Stroke>)>,
}

enum Look {
    /// the reMarkable may still be writing
    Unsettled,
    /// nothing new on the document, or no document yet
    Quiet,
    Marks(Found),
}

impl Runner {
    fn account(&self) -> Account {
        Account::new(self.st.clone(), &self.uid, self.hub.clone(), None)
    }

    /// The document: the one drawn before, wherever it was moved to, else one of that name in the folder.
    fn page_doc(&self, listing: &Listing, folder: &str) -> Option<Node> {
        let known = self.core.lock().unwrap().state.page.doc.clone();
        if let Some(n) = listing.by_id.get(&known).filter(|n| !n.folder && listing.has_id(&n.id)) {
            return Some(n.clone());
        }
        let path = if folder.is_empty() { DOC_NAME.to_string() } else { format!("{folder}/{DOC_NAME}") };
        listing.docs.get(&path).filter(|n| n.file_type == "pdf").cloned()
    }

    /// One look at the library: reads the pen's marks, applies them, and draws the page again when it is due.
    pub(super) async fn page_step(self: &Arc<Self>) {
        let (on, folder) = {
            let c = self.cfg.lock().unwrap();
            (c.page, tidy_folder(&c.folder))
        };
        if !on || !self.core.lock().unwrap().ready() {
            return;
        }
        {
            let mut at = self.page_at.lock().unwrap();
            if now() - *at < EVERY {
                return;
            }
            *at = now();
        }
        let (me, dir) = (self.clone(), folder.clone());
        let look = match tokio::task::spawn_blocking(move || me.page_look(&dir)).await {
            Ok(Ok(l)) => l,
            Ok(Err(e)) => return tracing::warn!("paprika ({}): the page in the library could not be read: {e}", self.uid),
            Err(e) => return tracing::warn!("paprika ({}): the page in the library could not be read: {e}", self.uid),
        };
        let expect = match look {
            Look::Unsettled => return,
            Look::Quiet => None,
            Look::Marks(found) => {
                let mut lines = Vec::new();
                for (list, strokes) in &found.writing {
                    match super::read_line(&self.server, &page::in_units(strokes)).await {
                        Ok((text, clear)) if !text.is_empty() => lines.push(Line { list: list.clone(), text, clear }),
                        Ok(_) => {}
                        Err(e) => tracing::warn!("paprika ({}): a line written on the page could not be read: {e}", self.uid),
                    }
                }
                let mut core = self.core.lock().unwrap();
                let summary = core.apply(&found.ticks, &found.strikes, &lines, &[]);
                core.state.page.read = found.stamp.clone();
                // the marks are in the lists now: the page is drawn again without them
                core.state.page.drawn.clear();
                self.publish(&mut core);
                core.save();
                tracing::info!("paprika ({}): from the page in the library: {}", self.uid, if summary.is_empty() { "nothing new for Paprika" } else { &summary });
                self.wake.notify_one();
                Some(found.stamp)
            }
        };
        let me = self.clone();
        match tokio::task::spawn_blocking(move || me.page_draw(&folder, expect.as_deref())).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!("paprika ({}): the page in the library could not be written: {e}", self.uid),
            Err(e) => tracing::warn!("paprika ({}): the page in the library could not be written: {e}", self.uid),
        }
    }

    fn page_look(&self, folder: &str) -> Result<Look> {
        let acc = self.account();
        let Some(node) = self.page_doc(&acc.list()?, folder) else { return Ok(Look::Quiet) };
        let layout = {
            let mut core = self.core.lock().unwrap();
            let p = &mut core.state.page;
            if p.doc != node.id || node.stamp == p.read {
                return Ok(Look::Quiet);
            }
            if node.stamp != p.seen {
                p.seen = node.stamp.clone();
                p.seen_at = now();
                return Ok(Look::Unsettled);
            }
            if now() - p.seen_at < SETTLE {
                return Ok(Look::Unsettled);
            }
            p.layout.clone()
        };
        let mut found = Found { stamp: node.stamp.clone(), ticks: BTreeSet::new(), strikes: BTreeSet::new(), writing: Vec::new() };
        let mut stray = Vec::new();
        for (index, strokes) in page::strokes(&acc.files(&node.id)?, &node.id) {
            let Some(drawn) = layout.get(index) else {
                stray.push(format!("{} on a page the server did not draw", strokes.len()));
                continue;
            };
            let mut marks = page::classify(&strokes, drawn);
            found.ticks.append(&mut marks.ticks);
            found.strikes.append(&mut marks.strikes);
            stray.append(&mut marks.stray);
            found.writing.extend(marks.lines.into_values().map(|line| (drawn.section.clone(), line)));
        }
        for d in stray.iter().take(5) {
            tracing::info!("paprika ({}): a mark on the page was not used: {d}", self.uid);
        }
        if found.ticks.is_empty() && found.strikes.is_empty() && found.writing.is_empty() {
            let mut core = self.core.lock().unwrap();
            core.state.page.read = found.stamp;
            core.save();
            return Ok(Look::Quiet);
        }
        Ok(Look::Marks(found))
    }

    /// Draws the document when it is missing, shows something else than the lists, or had marks that were applied
    /// (`expect`: the stamp it had when they were read; marks made since then are read first).
    fn page_draw(&self, folder: &str, expect: Option<&str>) -> Result<()> {
        let mut acc = self.account();
        let mut listing = acc.list()?;
        let node = self.page_doc(&listing, folder);
        let (sections, drawn, author) = {
            let mut core = self.core.lock().unwrap();
            if core.state.page.author.is_empty() {
                core.state.page.author = uuid::Uuid::new_v4().to_string();
            }
            let same = node.as_ref().is_some_and(|n| n.id == core.state.page.doc);
            (core.sections.clone(), if same { core.state.page.drawn.clone() } else { String::new() }, core.state.page.author.clone())
        };
        let print = page::fingerprint(&sections);
        if node.is_some() && print == drawn {
            return Ok(());
        }
        if let (Some(n), Some(stamp)) = (&node, expect) {
            if n.stamp != stamp {
                tracing::info!("paprika ({}): more was written while the page was being updated; reading it again first", self.uid);
                return Ok(());
            }
        }
        let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
        let (pdf, layout) = page::render(&sections, &stamp)?;
        let (id, what) = match node {
            Some(n) => {
                let files = acc.files(&n.id)?;
                let mut content = files.get(&format!("{}.content", n.id)).and_then(|c| serde_json::from_slice(c).ok()).unwrap_or(serde_json::Value::Null);
                page::fit_pages(&mut content, layout.len(), &author, pdf.len());
                // every page starts clean: the marks on it are in the lists now
                let marks: Vec<String> = files.keys().filter(|f| f.ends_with(".rm")).cloned().collect();
                acc.change_files(&n.id, &[(format!("{}.pdf", n.id), pdf), (format!("{}.content", n.id), serde_json::to_vec_pretty(&content)?)], &marks)?;
                (n.id, "updated")
            }
            None => (acc.put_pdf(&mut listing, folder, DOC_NAME, &pdf)?, "made"),
        };
        acc.notify();
        let read = acc.list()?.by_id.get(&id).map(|n| n.stamp.clone()).unwrap_or_default();
        let count = |n: usize| if n == 1 { String::from("1 page") } else { format!("{n} pages") };
        tracing::info!("paprika ({}): {what} the page in the library ({})", self.uid, count(layout.len()));
        let mut core = self.core.lock().unwrap();
        let p = &mut core.state.page;
        (p.doc, p.drawn, p.layout, p.read) = (id, print, layout, read);
        p.seen.clear();
        core.save();
        Ok(())
    }
}
