//! Any PDF or notebook on the reMarkable, switched between the two from the reMarkable's menu, as sent notes are.
//!
//! Edit as notebook makes a notebook of a PDF: one page for each PDF page, holding that page's text as typed text
//! (a page without text, as a scan has, is blank) and the PDF page's handwriting in a layer named after it. The
//! PDF goes off the reMarkable and is kept whole on the server. Back to PDF brings that PDF back with the
//! handwriting of each notebook page on its PDF page, and keeps the notebook (its typed text, its pages of its own
//! and what its hidden layers hold) for the next Edit as notebook, without the strokes that went onto the PDF.
//!
//! A notebook that never was a PDF becomes one the same way: its pages drawn as a PDF without their strokes, the
//! strokes on the PDF's pages, where they stay strokes. Ebooks and folders are not switched.

use super::account::pdf_pages;
use super::carry;
use super::engine::*;
use super::state::Switched;
use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const DONE: &str = "close the document; the reMarkable brings the new one at its next sync";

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
            let m = super::mdline::parse_line(&out);
            if m.heading.is_some() || m.check.is_some() || m.bullet || m.number {
                let start = m.indent.len();
                if let Some(at) = out[start..].find(' ').map(|i| start + i) {
                    out.replace_range(at..at + 1, "\u{a0}");
                }
            }
            if super::mdline::styled_chars(&out).len() != out.chars().count() || super::mdline::strip_inline(&out) != out {
                out = out.replace('*', "\u{2217}").replace('_', "\u{ff3f}");
            }
            out
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn kept_path(dir: &Path, form: &str) -> PathBuf {
    dir.join(format!("{form}.rmdoc"))
}

fn keep_at(dir: &Path, form: &str, data: &[u8]) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    crate::storage::write_atomic(&kept_path(dir, form), data)
}

/// Whether a document's files hold anything of its own: a .pdf, an .epub or a page file. A reMarkable that holds a
/// document only as its name (offloaded to the cloud) sends its .metadata and .content alone.
pub fn holds_something(files: &HashMap<String, Vec<u8>>) -> bool {
    files.keys().any(|n| n.ends_with(".pdf") || n.ends_with(".epub") || n.ends_with(".rm"))
}

impl Engine {
    /// A document a switch took off the reMarkable that is there again: a reMarkable that had not synced since the
    /// switch sent back the copy it still held. It goes off the reMarkable again, so a note or a document has one
    /// form there. What it holds is kept as an earlier version (with the note's record, or with the switched
    /// document's other form), so nothing written on it after the switch is lost; one that holds only its name and
    /// settings is just removed.
    pub fn old_forms_back(&mut self) {
        let live = |e: &Self, id: &str| e.listing.by_id.get(id).filter(|n| n.parent != super::account::TRASH).map(|n| n.file_type.clone());
        let mut back: Vec<(Option<String>, String, String, String)> = Vec::new();
        for (rel, k) in self.notes.iter().filter(|(_, k)| !k.dropped) {
            for id in k.taken.iter().filter(|t| Some(t.as_str()) != k.id.as_deref()) {
                if let Some(form) = live(self, id) {
                    back.push((Some(rel.clone()), k.key.clone(), id.clone(), form));
                }
            }
        }
        for (key, s) in &self.state.switched {
            for id in s.taken.iter().filter(|t| **t != s.id) {
                if let Some(form) = live(self, id) {
                    back.push((None, key.clone(), id.clone(), form));
                }
            }
        }
        for (rel, key, id, form) in back {
            let form = if form == "notebook" { "notebook" } else { "pdf" };
            let what = rel.clone().unwrap_or_else(|| self.listing.docs.iter().find(|(_, n)| n.id == id).map(|(p, _)| p.clone()).unwrap_or_else(|| id.clone()));
            let full = self.acc.files(&id).map(|f| holds_something(&f)).unwrap_or(true);
            let mut kept = String::new();
            let res = {
                let (notes, dir) = (&self.notes, self.switched_dir(&key));
                self.acc.take_out(&mut self.listing, &id, |data| {
                    if !full {
                        return Ok(());
                    }
                    kept = match &rel {
                        Some(_) => notes.keep_earlier(&key, form, data)?,
                        None => {
                            let dir = dir.as_ref().map_err(|e| anyhow!("{e}"))?;
                            std::fs::create_dir_all(dir)?;
                            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                            let name = format!("{form}-{at}");
                            crate::storage::write_atomic(&dir.join(format!("{name}.rmdoc")), data)?;
                            name
                        }
                    };
                    Ok(())
                })
            };
            match res {
                Ok(()) if full => self.say(format!("Switch: \"{what}\": the reMarkable sent back the {form} it was switched from; it is off the reMarkable again and kept as \"{kept}\"")),
                Ok(()) => self.say(format!("Switch: \"{what}\": the reMarkable sent back the {form} it was switched from, as its name only; it is off the reMarkable again")),
                Err(e) => self.say(format!("Switch: \"{what}\": the reMarkable sent back the {form} it was switched from, and it could not be taken off again ({e})")),
            }
            self.acc.notify();
            // the copy sent back and the document that replaced it share a path, which the listing holds once
            match self.acc.list() {
                Ok(l) => self.listing = l,
                Err(e) => self.say(format!("Switch: the reMarkable's documents could not be listed again ({e})")),
            }
        }
    }

    /// The folder of what is kept for a switched document.
    fn switched_dir(&self, key: &str) -> Result<PathBuf> {
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
            bail!("a switched document has no usable key");
        }
        Ok(self.acc.st.user_path(&self.uid)?.join("switched").join(key))
    }

    /// The form of a switched document that is kept, "pdf" or "notebook".
    pub fn switched_kept(&self, key: &str, form: &str) -> Option<Vec<u8>> {
        std::fs::read(kept_path(&self.switched_dir(key).ok()?, form)).ok()
    }

    fn drop_switched_kept(&self, key: &str, form: &str) {
        if let Ok(dir) = self.switched_dir(key) {
            let _ = std::fs::remove_file(kept_path(&dir, form));
        }
    }

    /// The switch of a document that is not a sent note, asked for from the reMarkable's menu. None: the
    /// reMarkable has no such document.
    /// What a switch of a document that is not a sent note would do, refused as `switch_plain` refuses it: None when
    /// the reMarkable has no such document, else (the form it becomes, whether that changes anything, what to say
    /// when it does not).
    pub fn plain_switch_want(&self, id: &str, to: &str) -> Result<Option<(String, bool, String)>> {
        let Some(node) = self.listing.by_id.get(id).filter(|_| self.listing.has_id(id)) else {
            // a reMarkable that has not synced since the switch still shows the document it replaced
            return Ok(self.state.switched.values().find(|s| s.replaced == id).map(|s| (s.mode.clone(), false, "switched already; the reMarkable brings the new document at its next sync".to_string())));
        };
        if let Some(s) = self.state.switched.values().find(|s| s.id != id && s.taken.iter().any(|t| t == id)) {
            return Ok(Some((s.mode.clone(), false, "switched already; the reMarkable brings the new document at its next sync".to_string())));
        }
        let is = match node.file_type.as_str() {
            _ if node.folder => bail!("a folder is not switched"),
            "pdf" => "pdf",
            "notebook" => "notebook",
            "epub" => bail!("an ebook is not switched; PDFs and notebooks are"),
            other => bail!("a document of the kind \"{other}\" is not switched"),
        };
        let want = match to {
            "toggle" if is == "pdf" => "notebook",
            "toggle" => "pdf",
            "notebook" | "pdf" => to,
            other => bail!("a document is switched to \"notebook\" or \"pdf\", not to \"{other}\""),
        };
        if want == "pdf" && is == "notebook" {
            // the pages' handwriting is taken off them on the way: a page where it cannot be is refused now, while
            // the reMarkable still waits for the answer
            let author = uuid::Uuid::new_v4();
            for (name, raw) in self.acc.files(id)?.iter().filter(|(n, _)| n.ends_with(".rm")) {
                if rmapi::ink::read_strokes(raw).is_ok() {
                    carry::without_ink(raw, author).map_err(|e| anyhow!("page {name}: {e}; nothing is changed"))?;
                }
            }
        }
        Ok(Some((want.to_string(), want != is, format!("already a {}", if is == "pdf" { "PDF" } else { "notebook" }))))
    }

    pub fn switch_plain(&mut self, id: &str, to: &str) -> Result<Option<(String, String, bool)>> {
        let Some(node) = self.listing.by_id.get(id).cloned().filter(|_| self.listing.has_id(id)) else {
            // a reMarkable that has not synced since the switch still shows the document it replaced
            return Ok(self.state.switched.values().find(|s| s.replaced == id).map(|s| (s.mode.clone(), "switched already; the reMarkable brings the new document at its next sync".to_string(), false)));
        };
        // a form an earlier switch took off, sent back by a reMarkable that had not synced: answered, not switched
        if let Some(s) = self.state.switched.values().find(|s| s.id != id && s.taken.iter().any(|t| t == id)) {
            return Ok(Some((s.mode.clone(), "switched already; the reMarkable brings the new document at its next sync".to_string(), false)));
        }
        let is = match node.file_type.as_str() {
            _ if node.folder => bail!("a folder is not switched"),
            "pdf" => "pdf",
            "notebook" => "notebook",
            "epub" => bail!("an ebook is not switched; PDFs and notebooks are"),
            other => bail!("a document of the kind \"{other}\" is not switched"),
        };
        let want = match to {
            "toggle" if is == "pdf" => "notebook",
            "toggle" => "pdf",
            "notebook" | "pdf" => to,
            other => bail!("a document is switched to \"notebook\" or \"pdf\", not to \"{other}\""),
        };
        if want == is {
            return Ok(Some((want.into(), format!("already a {}", if is == "pdf" { "PDF" } else { "notebook" }), false)));
        }
        let path = self.listing.docs.iter().find(|(_, n)| n.id == id).map(|(p, _)| p.clone()).ok_or_else(|| anyhow!("the document has no place on the reMarkable"))?;
        let known = self.state.switched.iter().find(|(_, s)| s.id == id).map(|(k, s)| (k.clone(), s.clone()));
        let (key, mut rec) = known.unwrap_or_else(|| (uuid::Uuid::new_v4().simple().to_string(), Switched { author: uuid::Uuid::new_v4().to_string(), ..Default::default() }));
        let said = if want == "notebook" { self.plain_to_notebook(&key, &mut rec, id, &path)? } else { self.plain_to_pdf(&key, &mut rec, id, &path)? };
        rec.replaced = id.to_string();
        rec.taken.retain(|t| t != id);
        rec.taken.push(id.to_string());
        let over = rec.taken.len().saturating_sub(crate::notes::TAKEN_KEPT);
        rec.taken.drain(..over);
        rec.mode = want.to_string();
        self.state.switched.insert(key, rec);
        self.listing = self.acc.list()?;
        self.acc.notify();
        self.save_state();
        self.say(format!("Edit: \"{path}\": {said}"));
        Ok(Some((want.into(), DONE.into(), true)))
    }

    /// Edit as notebook for the PDF `id` at `path`. Returns what to say of it.
    fn plain_to_notebook(&mut self, key: &str, rec: &mut Switched, id: &str, path: &str) -> Result<String> {
        // where the form taken off is kept: known before anything changes
        let dir = self.switched_dir(key)?;
        let files = self.acc.files(id)?;
        let pdf = files.get(&format!("{id}.pdf")).ok_or_else(|| anyhow!("this PDF has no PDF file on the server; nothing is changed"))?;
        let kept = self.switched_kept(key, "notebook").filter(|_| !rec.pages.is_empty());
        let read = read_pdf(pdf, kept.is_none())?;
        let author = uuid::Uuid::parse_str(&rec.author)?;
        // the handwriting of each PDF page, by the page's number from 0; pages added between the PDF's own stay
        let listed = pdf_pages(&self.acc.content(id)?);
        let ink: HashMap<usize, Vec<u8>> = listed.iter().filter_map(|(pid, b)| Some(((*b)?, files.get(&format!("{id}/{pid}.rm"))?.clone()))).collect();
        let between = listed.iter().filter(|(pid, b)| b.is_none() && files.contains_key(&format!("{id}/{pid}.rm"))).count();
        let (nb, fresh) = match kept {
            Some(data) => (self.acc.bring_in(&mut self.listing, &data, path)?, false),
            None => {
                let mut pages = Vec::new();
                for t in &read.texts {
                    pages.push(super::rmtext::page_with_text(&literal_text(t), &author)?);
                }
                let nb = self.acc.put_notebook(&mut self.listing, parent_of(path), base_of(path), &pages[0], &rec.author, false)?;
                let first = self.acc.content(&nb).ok().and_then(|c| pdf_pages(&c).into_iter().next()).map(|p| p.0);
                let rest: Vec<(String, Vec<u8>)> = pages[1..].iter().map(|p| (uuid::Uuid::new_v4().to_string(), p.clone())).collect();
                let made = match first {
                    Some(first) => self.acc.add_pages(&nb, &rest).map(|_| first),
                    None => Err(anyhow!("the new notebook has no page")),
                };
                match made {
                    Ok(first) => {
                        rec.pages = std::iter::once(first).chain(rest.into_iter().map(|p| p.0)).enumerate().map(|(i, p)| (p, i)).collect();
                    }
                    Err(e) => {
                        self.acc.unmake(&mut self.listing, &nb)?;
                        return Err(e.context("the notebook could not be made; nothing is changed"));
                    }
                }
                (nb, true)
            }
        };
        let carried = match self.ink_to_notebook(&nb, rec, &ink, &read.sizes, author) {
            Ok(n) => n,
            Err(e) => {
                self.acc.unmake(&mut self.listing, &nb)?;
                return Err(e.context("the PDF's handwriting could not go into the notebook; nothing is changed"));
            }
        };
        if let Err(e) = self.acc.take_out(&mut self.listing, id, |data| keep_at(&dir, "pdf", data)) {
            self.acc.unmake(&mut self.listing, &nb)?;
            return Err(e.context("the PDF could not be kept on the server; nothing is changed"));
        }
        self.drop_switched_kept(key, "notebook");
        rec.id = nb;
        let mut said = if fresh {
            let blank = read.texts.iter().filter(|t| t.trim().is_empty()).count();
            let mut s = format!("now a notebook of {} page(s), each with its PDF page's text typed", read.texts.len());
            if blank > 0 {
                s.push_str(&format!(" ({blank} page(s) have no text to read, as a scan, and are blank)"));
            }
            s
        } else {
            "the notebook is back, with what you typed and wrote in it".to_string()
        };
        if carried > 0 {
            said.push_str(&format!("; the handwriting of {carried} PDF page(s) is in a layer named after its page"));
        }
        if between > 0 {
            said.push_str(&format!("; {between} page(s) added between the PDF's own stay with the PDF"));
        }
        said.push_str("; the PDF is kept on the server and comes back with Back to PDF");
        Ok(said)
    }

    /// Writes each PDF page's strokes into the notebook page that stands for it. Returns the pages written on.
    fn ink_to_notebook(&mut self, nb: &str, rec: &Switched, ink: &HashMap<usize, Vec<u8>>, sizes: &[(f64, f64)], author: uuid::Uuid) -> Result<usize> {
        let files = self.acc.files(nb)?;
        let mut put = Vec::new();
        for (np, b) in &rec.pages {
            let (Some(raw), Some(page), Some(size)) = (ink.get(b), files.get(&format!("{nb}/{np}.rm")), sizes.get(*b)) else { continue };
            // a page file whose strokes cannot be read stays on the PDF, where it is kept as it is
            let Ok(new) = carry::onto(page, raw, *size, b + 1, author) else { continue };
            if &new != page {
                put.push((format!("{nb}/{np}.rm"), new));
            }
        }
        if !put.is_empty() {
            self.acc.put_files(nb, &put)?;
        }
        Ok(put.len())
    }

    /// Back to PDF for the notebook `id` at `path`. Returns what to say of it.
    fn plain_to_pdf(&mut self, key: &str, rec: &mut Switched, id: &str, path: &str) -> Result<String> {
        // where the form taken off is kept: known before anything changes
        let dir = self.switched_dir(key)?;
        let nfiles = self.acc.files(id)?;
        let order: Vec<String> = pdf_pages(&self.acc.content(id)?).into_iter().map(|p| p.0).collect();
        let author = uuid::Uuid::parse_str(&rec.author)?;
        let kept = self.switched_kept(key, "pdf").filter(|_| !rec.pages.is_empty());
        let fresh = kept.is_none();
        // every page whose strokes can be read, without them, before anything changes: a page whose handwriting
        // cannot be taken off refuses the switch here, not after the PDF is back on the reMarkable
        let mut bare: HashMap<String, Vec<u8>> = HashMap::new();
        for (name, raw) in nfiles.iter().filter(|(n, _)| n.ends_with(".rm")) {
            if fresh || rmapi::ink::read_strokes(raw).is_ok() {
                bare.insert(name.clone(), carry::without_ink(raw, author).map_err(|e| anyhow!("page {name}: {e}; nothing is changed"))?);
            }
        }
        let pdf_id = match kept {
            Some(data) => self.acc.bring_in(&mut self.listing, &data, path)?,
            None => {
                if order.is_empty() {
                    bail!("this notebook has no pages; nothing is changed");
                }
                // the pages drawn without their strokes: those go onto the PDF's pages as strokes
                let mut clean = nfiles.clone();
                for (name, raw) in clean.iter_mut() {
                    if let Some(b) = bare.get(name) {
                        *raw = b.clone();
                    }
                }
                let pdf = crate::pages::render_pdf(&rmapi::export::Archive::from_files(&clean))?;
                rec.pages = order.iter().enumerate().map(|(i, p)| (p.clone(), i)).collect();
                self.acc.put_pdf(&mut self.listing, parent_of(path), base_of(path), &pdf)?
            }
        };
        let done = match self.ink_to_pdf(&pdf_id, rec, &nfiles, id, author) {
            Ok(done) => done,
            Err(e) => {
                self.acc.unmake(&mut self.listing, &pdf_id)?;
                return Err(e.context("the notebook's handwriting could not go onto the PDF; nothing is changed"));
            }
        };
        // what went onto the PDF leaves the notebook kept for later, so it is never there twice
        let mut put = Vec::new();
        for np in &done.carried {
            let name = format!("{id}/{np}.rm");
            if let (Some(page), Some(clean)) = (nfiles.get(&name), bare.get(&name)) {
                if clean != page {
                    put.push((name, clean.clone()));
                }
            }
        }
        let res = if put.is_empty() { Ok(()) } else { self.acc.put_files(id, &put) }.and_then(|_| self.acc.take_out(&mut self.listing, id, |data| keep_at(&dir, "notebook", data)));
        if let Err(e) = res {
            self.acc.unmake(&mut self.listing, &pdf_id)?;
            if !put.is_empty() {
                // the notebook as it was, with its strokes
                let back: Vec<(String, Vec<u8>)> = put.iter().map(|(n, _)| (n.clone(), nfiles[n].clone())).collect();
                self.acc.put_files(id, &back)?;
            }
            return Err(e.context("the notebook could not be kept on the server; nothing is changed"));
        }
        self.drop_switched_kept(key, "pdf");
        // a notebook brought into the vault is away on purpose, as an archived one is: its notes stay, and it is
        // brought in again when it comes back under its id
        if let Some(k) = self.notes.notebooks.get_mut(id) {
            k.archived = true;
        }
        rec.id = pdf_id;
        let own = order.iter().filter(|p| !rec.pages.contains_key(*p)).count();
        let mut said = if fresh { format!("now a PDF of its {} page(s), with the handwriting as strokes on them", order.len()) } else { "the PDF is back".to_string() };
        if !fresh && !done.carried.is_empty() {
            said.push_str(&format!(", with the handwriting of {} page(s) of the notebook on its pages", done.carried.len()));
        }
        if done.stay > 0 {
            said.push_str(&format!("; {} stroke(s) erased in the notebook stay on the PDF, in a layer with highlights of its text", done.stay));
        }
        if done.unread > 0 {
            said.push_str(&format!("; the handwriting of {} page(s) could not be read and stays in the notebook", done.unread));
        }
        if own > 0 {
            said.push_str(&format!("; {own} page(s) added in the notebook have no PDF page and stay with the notebook"));
        }
        said.push_str("; the notebook is kept on the server and comes back with Edit as notebook");
        Ok(said)
    }

    /// Writes the handwriting of each notebook page onto the PDF page it stands for.
    fn ink_to_pdf(&mut self, pdf_id: &str, rec: &Switched, nfiles: &HashMap<String, Vec<u8>>, nb: &str, author: uuid::Uuid) -> Result<InkBack> {
        let files = self.acc.files(pdf_id)?;
        let pdf = files.get(&format!("{pdf_id}.pdf")).ok_or_else(|| anyhow!("the PDF has no PDF file"))?;
        let read = read_pdf(pdf, false)?;
        let ids = self.acc.pdf_page_ids(pdf_id, read.sizes.len(), &rec.author)?;
        let mut out = InkBack::default();
        let (mut put, mut gone) = (Vec::new(), Vec::new());
        for (np, b) in &rec.pages {
            // a page deleted in the notebook says nothing about its PDF page: that keeps what it had
            let (Some(page), Some(pid), Some(size)) = (nfiles.get(&format!("{nb}/{np}.rm")), ids.get(*b), read.sizes.get(*b)) else { continue };
            let name = format!("{pdf_id}/{pid}.rm");
            let back = match files.get(&name) {
                Some(raw) => carry::back_keeping(page, raw, *size, author),
                None => match rmapi::ink::read_strokes(page) {
                    Ok(s) if s.is_empty() => Ok((carry::Back::Same, 0)),
                    Ok(_) => {
                        let paper = rmapi::ink::Frame::of_page(page);
                        let blank = rmapi::ink::blank_page(paper.w.round() as u32, paper.h.round() as u32, author);
                        carry::back(page, &blank, *size, author).map(|b| (b, 0))
                    }
                    Err(e) => Err(e.into()),
                },
            };
            match back {
                Ok((b, stay)) => {
                    out.stay += stay;
                    match b {
                        carry::Back::Same => {}
                        carry::Back::Changed(p) => put.push((name, p)),
                        carry::Back::Erased => gone.push(name),
                    }
                    out.carried.push(np.clone());
                }
                Err(_) => out.unread += 1,
            }
        }
        if !put.is_empty() || !gone.is_empty() {
            self.acc.change_files(pdf_id, &put, &gone)?;
        }
        Ok(out)
    }
}

/// What Back to PDF did with the notebook's handwriting.
#[derive(Default)]
struct InkBack {
    /// the notebook pages whose handwriting is on the PDF now
    carried: Vec<String>,
    /// strokes erased in the notebook that stay on the PDF
    stay: usize,
    /// pages whose strokes could not be read
    unread: usize,
}

#[cfg(test)]
mod text_tests {
    /// The PDF drawn from a notebook writes each typed line with its own `Tm`; its text reads back line for line,
    /// with the empty line kept, so Edit as notebook on it types the lines as they were.
    #[test]
    fn a_page_s_text_reads_back_line_for_line() {
        let a = uuid::Uuid::parse_str("aaaaaaaa-0000-4000-8000-00000000000a").unwrap();
        let typed = "First line with **bold** in it\nSecond line\n\nThird after a gap";
        let page = super::super::rmtext::page_with_text(typed, &a).unwrap();
        let (id, pid) = ("d0000000-0000-4000-8000-000000000000", "e0000000-0000-4000-8000-000000000000");
        let content = serde_json::json!({"fileType": "notebook", "formatVersion": 2, "cPages": {"pages": [{"id": pid, "idx": {"timestamp": "1:2", "value": "ba"}}], "uuids": [{"first": a.to_string(), "second": 1}]}});
        let files: std::collections::HashMap<String, Vec<u8>> = [(format!("{id}.content"), content.to_string().into_bytes()), (format!("{id}/{pid}.rm"), page)].into_iter().collect();
        let pdf = crate::pages::render_pdf(&rmapi::export::Archive::from_files(&files)).unwrap();
        assert_eq!(super::read_pdf(&pdf, true).unwrap().texts, ["First line with bold in it\nSecond line\n\nThird after a gap"]);
        // a PDF of the test kind, one text object a line, as before
        let plain = super::test_pdf(&[("One\nTwo", 0)]);
        assert_eq!(super::read_pdf(&plain, true).unwrap().texts, ["One\nTwo"]);
    }
}

/// A PDF of A4 pages for tests: each page's text (none when empty) and its /Rotate.
#[cfg(test)]
pub fn test_pdf(pages: &[(&str, i64)]) -> Vec<u8> {
    let boxed: Vec<(&str, i64, Option<[f64; 4]>)> = pages.iter().map(|(t, r)| (*t, *r, None)).collect();
    test_pdf_cropped(&boxed)
}

/// [`test_pdf`] with a crop box on the pages that have one.
#[cfg(test)]
pub fn test_pdf_cropped(pages: &[(&str, i64, Option<[f64; 4]>)]) -> Vec<u8> {
    use lopdf::{dictionary, Object, Stream};
    let mut doc = lopdf::Document::with_version("1.5");
    let tree = doc.new_object_id();
    let font = doc.add_object(dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"});
    let mut kids = Vec::new();
    for (text, rotate, crop) in pages {
        let mut page = dictionary! {"Type" => "Page", "Parent" => tree, "Rotate" => *rotate, "Resources" => dictionary! {"Font" => dictionary! {"F1" => font}}};
        if let Some(c) = crop {
            page.set("CropBox", c.iter().map(|v| Object::Real(*v)).collect::<Vec<_>>());
        }
        if !text.is_empty() {
            let ops: String = text.lines().enumerate().map(|(i, l)| format!("BT /F1 12 Tf 72 {} Td ({l}) Tj ET\n", 760 - 16 * i)).collect();
            page.set("Contents", doc.add_object(Stream::new(dictionary! {}, ops.into_bytes())));
        }
        kids.push(Object::Reference(doc.add_object(page)));
    }
    let count = kids.len() as i64;
    doc.objects.insert(tree, Object::Dictionary(dictionary! {"Type" => "Pages", "Kids" => kids, "Count" => count, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()]}));
    let catalog = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => tree});
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_is_read_with_its_text_and_the_size_its_pages_are_shown_at() {
        let pdf = test_pdf(&[("Hello world\nSecond line", 0), ("", 90), ("Turned", 270)]);
        let read = read_pdf(&pdf, true).unwrap();
        // the media box is the page tree's, which every page takes; a page turned a quarter is shown landscape
        assert_eq!(read.sizes, vec![(595.0, 842.0), (842.0, 595.0), (842.0, 595.0)]);
        assert!(read.texts[0].contains("Hello world") && read.texts[0].contains("Second line"), "{:?}", read.texts);
        // a page without text, as a scan has, has none
        assert!(read.texts[1].trim().is_empty() && read.texts[2].contains("Turned"), "{:?}", read.texts);
    }

    #[test]
    fn ink_on_turned_and_cropped_pages_goes_to_the_notebook_and_back_in_place() {
        use rmapi::ink::{blank_page, read_strokes, write_strokes, Frame};
        let a = uuid::Uuid::parse_str("aaaaaaaa-0000-4000-8000-00000000000a").unwrap();
        let crop = Some([40.0, 60.0, 540.0, 760.0]);
        let pages = [("", 0, None), ("", 90, None), ("", 180, None), ("", 270, None), ("", 0, crop), ("", 90, crop), ("", 180, crop), ("", 270, crop)];
        let sizes = read_pdf(&test_pdf_cropped(&pages), false).unwrap().sizes;
        // what the tablet shows: A4 (595 x 842) or the crop box (500 x 700), turned a quarter on its side
        assert_eq!(sizes, vec![(595.0, 842.0), (842.0, 595.0), (595.0, 842.0), (842.0, 595.0), (500.0, 700.0), (700.0, 500.0), (500.0, 700.0), (700.0, 500.0)]);
        let ink = std::fs::read(format!("{}/tests/fixtures/rm6/writing_tools.rm", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let mut stroke = read_strokes(&ink).unwrap().remove(0);
        stroke.layer = "Layer 1".into();
        for (n, size) in sizes.iter().enumerate() {
            // a stroke at 80% across and 30% down the page as the tablet shows it
            let shown = Frame::pdf_page(size.0, size.1);
            let mut s = stroke.clone();
            for p in s.points.iter_mut() {
                p.x = (shown.x + shown.w * 0.8) as f32;
                p.y = (shown.y + shown.h * 0.3) as f32;
            }
            let pdf_page = write_strokes(&blank_page(1404, 1872, a), "Layer 1", std::slice::from_ref(&s), a).unwrap();
            let notebook = super::super::carry::onto(&blank_page(1404, 1872, a), &pdf_page, *size, n + 1, a).unwrap();
            // on the notebook page: 80% across its paper, inside it
            let paper = Frame::of_page(&notebook);
            let on = read_strokes(&notebook).unwrap();
            let (x, y) = (on[0].points[0].x as f64, on[0].points[0].y as f64);
            assert!(((x - paper.x) / paper.w - 0.8).abs() < 0.002 && y > paper.y && y < paper.y + paper.h, "page {n}: {x} {y} on {paper:?}");
            // a stroke drawn next to it on the notebook goes back to the same place on the PDF page
            let mut next = on[0].clone();
            next.layer = "Layer 1".into();
            for p in next.points.iter_mut() {
                p.x += 10.0;
            }
            let both = write_strokes(&notebook, "Layer 1", std::slice::from_ref(&next), a).unwrap();
            let super::super::carry::Back::Changed(back) = super::super::carry::back(&both, &pdf_page, *size, a).unwrap() else { panic!("page {n}: a stroke was added") };
            let back = read_strokes(&back).unwrap();
            let original = back.iter().find(|b| (b.points[0].x - s.points[0].x).abs() < 0.5 && (b.points[0].y - s.points[0].y).abs() < 0.5);
            assert!(original.is_some() && back.len() == 2, "page {n}: {:?}", back.iter().map(|b| (b.points[0].x, b.points[0].y)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn a_pdf_that_cannot_be_read_or_is_locked_is_refused() {
        let e = read_pdf(b"%PDF-1.4 this is not a PDF", true).err().unwrap().to_string();
        assert!(e.contains("cannot be read") && e.contains("nothing is changed"), "{e}");
        let mut doc = lopdf::Document::load_mem(&test_pdf(&[("Secret", 0)])).unwrap();
        doc.trailer.set("ID", vec![lopdf::Object::string_literal("0123456789abcdef"), lopdf::Object::string_literal("0123456789abcdef")]);
        let state = lopdf::EncryptionState::try_from(lopdf::EncryptionVersion::V2 { document: &doc, owner_password: "owner", user_password: "user", key_length: 128, permissions: lopdf::Permissions::all() }).unwrap();
        doc.encrypt(&state).unwrap();
        let mut locked = Vec::new();
        doc.save_to(&mut locked).unwrap();
        let e = read_pdf(&locked, true).err().unwrap().to_string();
        assert!(e.contains("password") && e.contains("nothing is changed"), "{e}");
    }

    #[test]
    fn a_pdf_s_text_is_typed_as_it_is_never_as_markdown() {
        let t = literal_text("# Not a heading\n- not a list\n1. not numbered\n- [ ] no box\n  *stars* and _under_ stay\nplain line   ");
        for line in t.lines() {
            let m = crate::obsidian::mdline::parse_line(line);
            assert!(m.heading.is_none() && m.check.is_none() && !m.bullet && !m.number, "{line:?}");
            assert_eq!(crate::obsidian::mdline::styled_chars(line).len(), line.chars().count(), "{line:?}");
        }
        assert!(t.starts_with("#\u{a0}Not a heading\n-\u{a0}not a list\n1.\u{a0}not numbered\n-\u{a0}[ ] no box\n"), "{t:?}");
        assert!(t.ends_with("\nplain line") && t.contains("\u{2217}stars\u{2217}"), "{t:?}");
        // text that reads the same either way is left as it is
        assert_eq!(literal_text("file_name and 3 * 4"), "file_name and 3 * 4");
    }
}

