//! A document switched between its two forms from its files alone, as the tablet's own converter does it.
//!
//! The rules are the server's (`src/obsidian/anydoc.rs`): a PDF becomes a notebook of one page for each PDF page,
//! holding that page's text as typed text and the PDF page's handwriting in a layer named after it; a notebook
//! becomes a PDF of its pages drawn without their strokes, with the strokes on the PDF's pages, where they stay
//! strokes. The form that is replaced is kept whole, and comes back at the next switch with what was written on the
//! other form since.
//!
//! A document is its files by the names an .rmdoc gives them: `<id>.metadata`, `<id>.content`, `<id>.pdf`,
//! `<id>/<page>.rm`. Nothing here reads or writes a disk.

use crate::carry;
use crate::doc::{next_idx_n, notebook_content, pdf_pages};
use crate::pdf::{literal_text, read_pdf};
use anyhow::{anyhow, bail, Result};
use std::collections::{BTreeMap, HashMap};

/// A document's files, by their names in an .rmdoc.
pub type Files = HashMap<String, Vec<u8>>;

/// What is known of a document that was switched before.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rec {
    /// the writer the pages this converter makes are written as
    pub author: String,
    /// the notebook's page ids, each with the number (from 0) of the PDF page it stands for
    pub pages: BTreeMap<String, usize>,
}

/// A switch carried out in memory.
pub struct Made {
    /// the id the new form's files are named with
    pub id: String,
    /// the new form, ready to be handed to the tablet
    pub files: Files,
    /// the form that is replaced, as it is kept for the switch back
    pub keep: Files,
    /// "notebook" or "pdf": the form `files` is
    pub form: &'static str,
    /// what to say of it
    pub said: String,
}

/// What draws a notebook's pages as a PDF.
pub struct Drawing<'a> {
    pub templates: &'a rmapi::templates::Templates,
    pub fonts: &'a rmapi::fonts::Fonts,
}

/// Where the new form goes and when it is made.
pub struct Place<'a> {
    /// the document's name
    pub name: &'a str,
    /// the id of the folder it is in, "" for the top
    pub parent: &'a str,
    /// now, in milliseconds since 1970
    pub now: &'a str,
}

/// The id of the document `files` holds: its `.metadata` file's name, else its `.content` file's.
pub fn id_of(files: &Files) -> Result<String> {
    let by = |ext: &str| files.keys().find_map(|n| n.strip_suffix(ext).filter(|i| !i.contains('/')).map(str::to_string));
    by(".metadata").or_else(|| by(".content")).ok_or_else(|| anyhow!("the document has no description"))
}

/// "pdf", "notebook" or "epub": what the document's .content says it is.
pub fn form_of(files: &Files, id: &str) -> Result<String> {
    let c = content(files, id)?;
    Ok(c.get("fileType").and_then(|t| t.as_str()).filter(|t| !t.is_empty()).unwrap_or("notebook").to_string())
}

/// The page ids of the document in the order its pages are shown.
pub fn order_of(files: &Files, id: &str) -> Result<Vec<String>> {
    Ok(pdf_pages(&content(files, id)?).into_iter().map(|p| p.0).collect())
}

fn content(files: &Files, id: &str) -> Result<serde_json::Value> {
    let raw = files.get(&format!("{id}.content")).ok_or_else(|| anyhow!("the document has no .content file"))?;
    Ok(serde_json::from_slice(raw)?)
}

fn metadata(name: &str, parent: &str, now: &str) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec_pretty(&serde_json::json!({"createdTime": now, "lastModified": now, "lastOpened": "0", "lastOpenedPage": 0, "new": false,
        "parent": parent, "pinned": false, "source": "", "type": "DocumentType", "visibleName": name}))?)
}

fn author_of(rec: &mut Rec) -> Result<uuid::Uuid> {
    if rec.author.is_empty() {
        rec.author = uuid::Uuid::new_v4().to_string();
    }
    Ok(uuid::Uuid::parse_str(&rec.author)?)
}

/// The files of `kept` named with a new id, so the tablet never sees one id for two documents.
fn renamed(kept: &Files, from: &str, to: &str) -> Files {
    kept.iter().map(|(n, d)| (n.strip_prefix(from).map(|rest| format!("{to}{rest}")).unwrap_or_else(|| n.clone()), d.clone())).collect()
}

/// The PDF `id` as a notebook at `at`. `kept` is the notebook an earlier switch kept.
pub fn to_notebook(files: &Files, id: &str, at: &Place, rec: &mut Rec, kept: Option<&Files>) -> Result<Made> {
    let (name, parent, now) = (at.name, at.parent, at.now);
    let pdf = files.get(&format!("{id}.pdf")).ok_or_else(|| anyhow!("this PDF has no PDF file on the tablet; nothing is changed"))?;
    let kept = kept.filter(|_| !rec.pages.is_empty());
    let read = read_pdf(pdf, kept.is_none())?;
    let author = author_of(rec)?;
    // the handwriting of each PDF page, by the page's number from 0; pages added between the PDF's own stay
    let listed = pdf_pages(&content(files, id)?);
    let ink: HashMap<usize, &Vec<u8>> = listed.iter().filter_map(|(pid, b)| Some(((*b)?, files.get(&format!("{id}/{pid}.rm"))?))).collect();
    let between = listed.iter().filter(|(pid, b)| b.is_none() && files.contains_key(&format!("{id}/{pid}.rm"))).count();
    let nb = uuid::Uuid::new_v4().to_string();
    let (mut out, fresh) = match kept {
        Some(k) => {
            let was = id_of(k)?;
            let mut out = renamed(k, &was, &nb);
            out.insert(format!("{nb}.metadata"), metadata(name, parent, now)?);
            (out, false)
        }
        None => {
            let mut out = Files::new();
            let mut ids = Vec::new();
            let mut size = 0;
            for t in &read.texts {
                let page = crate::rmtext::page_with_text(&literal_text(t), &author)?;
                let pid = uuid::Uuid::new_v4().to_string();
                size += page.len();
                out.insert(format!("{nb}/{pid}.rm"), page);
                ids.push(pid);
            }
            let c = notebook_content(&ids, &rec.author, &serde_json::json!([]), size, now);
            out.insert(format!("{nb}.content"), serde_json::to_vec_pretty(&c)?);
            out.insert(format!("{nb}.metadata"), metadata(name, parent, now)?);
            rec.pages = ids.into_iter().enumerate().map(|(i, p)| (p, i)).collect();
            (out, true)
        }
    };
    // each PDF page's strokes into the notebook page that stands for it
    let mut carried = 0;
    for (np, b) in &rec.pages {
        let key = format!("{nb}/{np}.rm");
        let (Some(raw), Some(page), Some(size)) = (ink.get(b), out.get(&key), read.sizes.get(*b)) else { continue };
        // a page file whose strokes cannot be read stays on the PDF, where it is kept as it is
        let Ok(new) = carry::onto(page, raw, *size, b + 1, author) else { continue };
        if &new != page {
            out.insert(key, new);
            carried += 1;
        }
    }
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
    said.push_str("; the PDF is kept on the tablet and comes back with Convert to PDF");
    Ok(Made { id: nb, files: out, keep: files.clone(), form: "notebook", said })
}

/// A new PDF document's .content: one page for each of the PDF's, as the tablet lists them.
fn pdf_content(count: usize, author: &str, size: usize) -> (Vec<String>, serde_json::Value) {
    let ids: Vec<String> = (0..count).map(|_| uuid::Uuid::new_v4().to_string()).collect();
    let pages: Vec<serde_json::Value> =
        ids.iter().enumerate().map(|(i, pid)| serde_json::json!({"id": pid, "idx": {"timestamp": "1:2", "value": next_idx_n(i)}, "redir": {"timestamp": "1:2", "value": i}})).collect();
    let c = serde_json::json!({
        "cPages": {"lastOpened": {"timestamp": "0:0", "value": ""}, "original": {"timestamp": "1:1", "value": count}, "pages": pages, "uuids": [{"first": author, "second": 1}]},
        "coverPageNumber": 0, "customZoomCenterX": 0, "customZoomCenterY": 936, "customZoomOrientation": "portrait",
        "customZoomPageHeight": 1872, "customZoomPageWidth": 1404, "customZoomScale": 1, "documentMetadata": {},
        "extraMetadata": {}, "fileType": "pdf", "fontName": "", "formatVersion": 2, "lineHeight": -1, "margins": 125,
        "orientation": "portrait", "originalPageCount": count, "pageCount": count, "pageTags": [], "sizeInBytes": size.to_string(), "tags": [],
        "textAlignment": "justify", "textScale": 1, "zoomMode": "bestFit",
    });
    (ids, c)
}

/// The page id of each of the `count` pages of a PDF document, in the PDF's order; a PDF the tablet never opened
/// lists none, and they are listed here as the tablet lists them.
fn pdf_page_ids(files: &mut Files, id: &str, count: usize, author: &str) -> Result<Vec<String>> {
    let mut c = content(files, id)?;
    let mut ids: Vec<Option<String>> = vec![None; count];
    for (pid, behind) in pdf_pages(&c) {
        if let Some(slot) = behind.and_then(|b| ids.get_mut(b)).filter(|s| s.is_none()) {
            *slot = Some(pid);
        }
    }
    if ids.iter().all(Option::is_some) {
        return Ok(ids.into_iter().flatten().collect());
    }
    if c.pointer("/cPages/pages").and_then(|p| p.as_array()).is_some_and(|a| !a.is_empty()) {
        bail!("the PDF's description lists some of its pages only");
    }
    let size = files.get(&format!("{id}.pdf")).map(Vec::len).unwrap_or(0);
    let (ids, fresh) = pdf_content(count, author, size);
    c["cPages"] = fresh["cPages"].clone();
    c["formatVersion"] = 2.into();
    c["pageCount"] = count.into();
    c["originalPageCount"] = count.into();
    c.as_object_mut().map(|o| o.remove("pages"));
    files.insert(format!("{id}.content"), serde_json::to_vec_pretty(&c)?);
    Ok(ids)
}

/// The notebook `id` as a PDF at `at`. `kept` is the PDF an earlier switch kept.
pub fn to_pdf(files: &Files, id: &str, at: &Place, rec: &mut Rec, kept: Option<&Files>, draw: &Drawing) -> Result<Made> {
    let (name, parent, now) = (at.name, at.parent, at.now);
    let order = order_of(files, id)?;
    let author = author_of(rec)?;
    let kept = kept.filter(|_| !rec.pages.is_empty());
    let fresh = kept.is_none();
    // every page whose strokes can be read, without them, before anything else: a page whose handwriting cannot be
    // taken off refuses the switch
    let mut bare: HashMap<String, Vec<u8>> = HashMap::new();
    for (n, raw) in files.iter().filter(|(n, _)| n.ends_with(".rm")) {
        if fresh || rmapi::ink::read_strokes(raw).is_ok() {
            bare.insert(n.clone(), carry::without_ink(raw, author).map_err(|e| anyhow!("page {n}: {e}; nothing is changed"))?);
        }
    }
    let pid = uuid::Uuid::new_v4().to_string();
    let mut out = match kept {
        Some(k) => {
            let was = id_of(k)?;
            let mut out = renamed(k, &was, &pid);
            out.insert(format!("{pid}.metadata"), metadata(name, parent, now)?);
            out
        }
        None => {
            if order.is_empty() {
                bail!("this notebook has no pages; nothing is changed");
            }
            // the pages drawn without their strokes: those go onto the PDF's pages as strokes
            let mut clean = files.clone();
            for (n, raw) in clean.iter_mut() {
                if let Some(b) = bare.get(n) {
                    *raw = b.clone();
                }
            }
            let pdf = rmapi::export::render_with(
                &rmapi::export::Archive::from_files(&clean),
                draw.templates,
                draw.fonts,
                &rmapi::export::Options { all_pages: true, ..Default::default() },
            )?;
            rec.pages = order.iter().enumerate().map(|(i, p)| (p.clone(), i)).collect();
            let mut out = Files::new();
            let (_, c) = pdf_content(lopdf::Document::load_mem(&pdf)?.get_pages().len(), &rec.author, pdf.len());
            out.insert(format!("{pid}.content"), serde_json::to_vec_pretty(&c)?);
            out.insert(format!("{pid}.metadata"), metadata(name, parent, now)?);
            out.insert(format!("{pid}.pdf"), pdf);
            out
        }
    };
    // the handwriting of each notebook page onto the PDF page it stands for
    let read = read_pdf(out.get(&format!("{pid}.pdf")).ok_or_else(|| anyhow!("the kept PDF has no PDF file"))?, false)?;
    let ids = pdf_page_ids(&mut out, &pid, read.sizes.len(), &rec.author)?;
    let (mut carried, mut stay, mut unread) = (Vec::new(), 0, 0);
    for (np, b) in &rec.pages {
        // a page deleted in the notebook says nothing about its PDF page: that keeps what it had
        let (Some(page), Some(page_id), Some(size)) = (files.get(&format!("{id}/{np}.rm")), ids.get(*b), read.sizes.get(*b)) else { continue };
        let key = format!("{pid}/{page_id}.rm");
        let back = match out.get(&key) {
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
            Ok((b, kept_strokes)) => {
                stay += kept_strokes;
                match b {
                    carry::Back::Same => {}
                    carry::Back::Changed(p) => {
                        out.insert(key, p);
                    }
                    carry::Back::Erased => {
                        out.remove(&key);
                    }
                }
                carried.push(np.clone());
            }
            Err(_) => unread += 1,
        }
    }
    // what went onto the PDF leaves the notebook kept for later, so it is never there twice
    let mut keep = files.clone();
    for np in &carried {
        let n = format!("{id}/{np}.rm");
        if let Some(clean) = bare.get(&n) {
            keep.insert(n, clean.clone());
        }
    }
    let own = order.iter().filter(|p| !rec.pages.contains_key(*p)).count();
    let mut said = if fresh { format!("now a PDF of its {} page(s), with the handwriting as strokes on them", order.len()) } else { "the PDF is back".to_string() };
    if !fresh && !carried.is_empty() {
        said.push_str(&format!(", with the handwriting of {} page(s) of the notebook on its pages", carried.len()));
    }
    if stay > 0 {
        said.push_str(&format!("; {stay} stroke(s) erased in the notebook stay on the PDF, in a layer with highlights of its text"));
    }
    if unread > 0 {
        said.push_str(&format!("; the handwriting of {unread} page(s) could not be read and stays in the notebook"));
    }
    if own > 0 {
        said.push_str(&format!("; {own} page(s) added in the notebook have no PDF page and stay with the notebook"));
    }
    said.push_str("; the notebook is kept on the tablet and comes back with Convert to notebook");
    Ok(Made { id: pid, files: out, keep, form: "pdf", said })
}

/// After the tablet took a notebook in under ids of its own: the record's pages named as the tablet names them.
/// `made` and `taken` are the notebook's page ids in order, as it was handed over and as the tablet holds it.
pub fn renamed_pages(rec: &mut Rec, made: &[String], taken: &[String]) -> bool {
    if made.len() != taken.len() {
        return false;
    }
    let to: HashMap<&String, &String> = made.iter().zip(taken).collect();
    rec.pages = std::mem::take(&mut rec.pages).into_iter().filter_map(|(p, b)| Some(((*to.get(&p)?).clone(), b))).collect();
    true
}

/// The files of a document as an .rmdoc.
pub fn rmdoc(files: &Files) -> Result<Vec<u8>> {
    use std::io::Write;
    let mut out = std::io::Cursor::new(Vec::new());
    let mut zw = zip::ZipWriter::new(&mut out);
    let opts = zip::write::SimpleFileOptions::default();
    let mut names: Vec<&String> = files.keys().collect();
    // the description first, as the tablet writes it
    names.sort_by_key(|n| (!n.ends_with(".metadata"), !n.ends_with(".content"), n.to_string()));
    for n in names {
        zw.start_file(n.as_str(), opts)?;
        zw.write_all(&files[n])?;
    }
    zw.finish()?;
    Ok(out.into_inner())
}

/// The files an .rmdoc holds.
pub fn from_rmdoc(data: &[u8]) -> Result<Files> {
    use std::io::Read;
    let mut zr = zip::ZipArchive::new(std::io::Cursor::new(data))?;
    let mut out = Files::new();
    for i in 0..zr.len() {
        let mut f = zr.by_index(i)?;
        if f.is_dir() {
            continue;
        }
        let name = f.name()?.to_string();
        let mut d = Vec::new();
        f.read_to_end(&mut d)?;
        out.insert(name, d);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{dictionary, Object, Stream};

    fn pdf(pages: &[&str]) -> Vec<u8> {
        let mut doc = lopdf::Document::with_version("1.5");
        let tree = doc.new_object_id();
        let font = doc.add_object(dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"});
        let mut kids = Vec::new();
        for text in pages {
            let mut page = dictionary! {"Type" => "Page", "Parent" => tree, "Resources" => dictionary! {"Font" => dictionary! {"F1" => font}}};
            if !text.is_empty() {
                page.set("Contents", doc.add_object(Stream::new(dictionary! {}, format!("BT /F1 12 Tf 72 760 Td ({text}) Tj ET\n").into_bytes())));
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

    fn pdf_doc(id: &str, pages: &[&str]) -> Files {
        let data = pdf(pages);
        let (_, c) = pdf_content(pages.len(), "aaaaaaaa-0000-4000-8000-00000000000a", data.len());
        Files::from([(format!("{id}.pdf"), data), (format!("{id}.content"), serde_json::to_vec(&c).unwrap()), (format!("{id}.metadata"), metadata("Doc", "", "1").unwrap())])
    }

    fn stroke(page: &[u8], author: uuid::Uuid) -> Vec<u8> {
        let from = std::fs::read(format!("{}/../../tests/fixtures/rm6/writing_tools.rm", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let mut s = rmapi::ink::read_strokes(&from).unwrap().remove(0);
        s.layer = "Layer 1".into();
        rmapi::ink::write_strokes(page, "Layer 1", &[s], author).unwrap()
    }

    fn draw() -> (rmapi::templates::Templates, &'static rmapi::fonts::Fonts) {
        (rmapi::templates::Templates::none(), rmapi::fonts::Fonts::free())
    }

    #[test]
    fn a_pdf_becomes_a_notebook_and_comes_back_with_what_was_written() {
        let files = pdf_doc("p1", &["First page", "Second page"]);
        let mut rec = Rec::default();
        let nb = to_notebook(&files, "p1", &Place { name: "Doc", parent: "", now: "5" }, &mut rec, None).unwrap();
        assert_eq!(nb.form, "notebook");
        let order = order_of(&nb.files, &nb.id).unwrap();
        assert_eq!(order.len(), 2);
        assert!(crate::rmtext::page_text(&nb.files[&format!("{}/{}.rm", nb.id, order[0])]).unwrap().0.contains("First page"));
        assert_eq!(rec.pages[&order[1]], 1);
        assert!(nb.keep.contains_key("p1.pdf"), "the PDF is kept whole");

        // the tablet takes it in under its own ids; something is written on the second page; back to PDF
        let author = uuid::Uuid::parse_str(&rec.author).unwrap();
        let taken: Vec<String> = vec!["t1".into(), "t2".into()];
        let mut on_tablet = Files::new();
        for (n, d) in &nb.files {
            let mut n = n.replace(&nb.id, "nb");
            for (a, b) in order.iter().zip(&taken) {
                n = n.replace(a, b);
            }
            let d = if n.ends_with(".content") { String::from_utf8(d.clone()).unwrap().replace(&order[0], "t1").replace(&order[1], "t2").into_bytes() } else { d.clone() };
            on_tablet.insert(n, d);
        }
        assert!(renamed_pages(&mut rec, &order, &taken));
        let written = stroke(&on_tablet["nb/t2.rm"], author);
        on_tablet.insert("nb/t2.rm".into(), written);
        let (t, f) = draw();
        let back = to_pdf(&on_tablet, "nb", &Place { name: "Doc", parent: "", now: "6" }, &mut rec, Some(&nb.keep), &Drawing { templates: &t, fonts: f }).unwrap();
        assert_eq!(back.form, "pdf");
        assert_eq!(back.files[&format!("{}.pdf", back.id)], files["p1.pdf"], "the kept PDF itself is back");
        let ids = order_of(&back.files, &back.id).unwrap();
        let on_page = rmapi::ink::read_strokes(&back.files[&format!("{}/{}.rm", back.id, ids[1])]).unwrap();
        assert_eq!(on_page.len(), 1, "the stroke is on the second PDF page");
        assert!(!back.files.contains_key(&format!("{}/{}.rm", back.id, ids[0])));
        assert!(rmapi::ink::read_strokes(&back.keep["nb/t2.rm"]).unwrap().is_empty(), "and no longer in the kept notebook");
    }

    #[test]
    fn a_notebook_becomes_a_pdf_with_its_strokes_as_strokes() {
        let author = uuid::Uuid::new_v4();
        let page = stroke(&crate::rmtext::page_with_text("Typed words", &author).unwrap(), author);
        let c = notebook_content(&["pg".to_string()], &author.to_string(), &serde_json::json!([]), page.len(), "1");
        let files = Files::from([("n1/pg.rm".to_string(), page), ("n1.content".to_string(), serde_json::to_vec(&c).unwrap()), ("n1.metadata".to_string(), metadata("Notes", "", "1").unwrap())]);
        let mut rec = Rec::default();
        let (t, f) = draw();
        let made = to_pdf(&files, "n1", &Place { name: "Notes", parent: "folder", now: "2" }, &mut rec, None, &Drawing { templates: &t, fonts: f }).unwrap();
        assert_eq!(form_of(&made.files, &made.id).unwrap(), "pdf");
        let ids = order_of(&made.files, &made.id).unwrap();
        assert_eq!(ids.len(), 1);
        assert_eq!(rmapi::ink::read_strokes(&made.files[&format!("{}/{}.rm", made.id, ids[0])]).unwrap().len(), 1);
        assert_eq!(rec.pages["pg"], 0);
        let back = from_rmdoc(&rmdoc(&made.files).unwrap()).unwrap();
        assert_eq!(back.len(), made.files.len());
        assert_eq!(id_of(&back).unwrap(), made.id);
        let meta: serde_json::Value = serde_json::from_slice(&made.files[&format!("{}.metadata", made.id)]).unwrap();
        assert_eq!(meta["parent"], "folder");
    }

    #[test]
    fn a_locked_or_broken_pdf_is_refused() {
        let mut files = pdf_doc("p1", &["x"]);
        files.insert("p1.pdf".into(), b"not a pdf".to_vec());
        assert!(to_notebook(&files, "p1", &Place { name: "Doc", parent: "", now: "1" }, &mut Rec::default(), None).is_err());
    }
}
