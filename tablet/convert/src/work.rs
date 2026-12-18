//! One convert, from the tablet's files to the new document in the tablet's interface.
//!
//! Order, so that a failure leaves everything as it was: read the document; make the other form in memory; write
//! the form that is replaced into `kept/` under a name that does not count yet; hand the new form to the interface
//! and wait until the interface holds it; only then make the kept copy count and write the record. The menu moves
//! the replaced document to the trash after that.

use crate::{http, Places};
use anyhow::{anyhow, bail, Context, Result};
use rmconvert::switch::{self, Files, Rec};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How a new document reaches the tablet's interface.
pub enum Door {
    /// the USB web interface, at this address
    Web(String),
    /// for tests: the files are written into the documents folder as they are, as an interface would hold them
    Folder,
}

impl Door {
    /// Whether a new document can be handed over now.
    pub fn open(&self) -> bool {
        match self {
            Door::Web(addr) => http::web_open(addr),
            Door::Folder => true,
        }
    }
}

/// How long the interface is given to show a document handed to it.
const TAKEN_IN: Duration = Duration::from_secs(30);

/// Converts each document in turn. One answer for the menu: `results`, one for each id in the order asked.
pub fn convert_all(places: &Places, ids: &[String], to: &str) -> Value {
    let started = Instant::now();
    let results: Vec<Value> = ids
        .iter()
        .map(|id| match convert(places, id, to) {
            Ok(done) => {
                println!("rm-convert: document {id}: {}", done["said"].as_str().or(done["error"].as_str()).unwrap_or(""));
                done
            }
            Err(e) => {
                println!("rm-convert: document {id}: not converted: {e:#}");
                json!({"id": id, "ok": false, "error": format!("{e:#}")})
            }
        })
        .collect();
    let done = results.iter().filter(|r| r["ok"] == true && r["changed"] == true).count();
    println!("rm-convert: {done} of {} converted in {} ms", ids.len(), started.elapsed().as_millis());
    json!({"results": results, "converted": done, "ms": started.elapsed().as_millis() as u64})
}

/// The documents a server converts itself (notes sent from a vault, documents it keeps the other form of), as the
/// menu last heard it from the server. This program leaves them alone, so the menu sends them to the server; kept
/// in a file, so it is known with no Wi-Fi too.
pub fn set_server_held(places: &Places, ids: &[String]) -> Result<()> {
    let ids: Vec<&String> = ids.iter().filter(|i| valid_id(i)).collect();
    write_whole(&places.home.join("server-held.json"), &serde_json::to_vec(&json!({"ids": ids}))?)
}

fn server_held(places: &Places, id: &str) -> bool {
    let list: Option<Value> = std::fs::read(places.home.join("server-held.json")).ok().and_then(|d| serde_json::from_slice(&d).ok());
    list.is_some_and(|l| l["ids"].as_array().is_some_and(|a| a.iter().any(|i| i == id)))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The files of the document `id` in the tablet's documents folder, by their names in an .rmdoc.
pub fn read_doc(store: &Path, id: &str) -> Result<Files> {
    let mut files = Files::new();
    for ext in [".metadata", ".content", ".pdf", ".epub", ".pagedata"] {
        if let Ok(d) = std::fs::read(store.join(format!("{id}{ext}"))) {
            files.insert(format!("{id}{ext}"), d);
        }
    }
    // the pages, and what is marked on a PDF's text; the pictures of pages and the read handwriting are made again
    for dir in [id.to_string(), format!("{id}.highlights")] {
        let Ok(list) = std::fs::read_dir(store.join(&dir)) else { continue };
        for entry in list.flatten() {
            if entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                let name = entry.file_name().to_string_lossy().to_string();
                files.insert(format!("{dir}/{name}"), std::fs::read(entry.path())?);
            }
        }
    }
    Ok(files)
}

fn ids_in(store: &Path) -> HashSet<String> {
    std::fs::read_dir(store).map(|l| l.flatten().filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".metadata").map(str::to_string)).collect()).unwrap_or_default()
}

fn json_of(files: &Files, name: &str) -> Option<Value> {
    serde_json::from_slice(files.get(name)?).ok()
}

/// A name the interface takes as a file's: no path, no quote, nothing unprintable.
fn file_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_control() || matches!(c, '/' | '\\' | '"') { '-' } else { c }).collect();
    let n = n.trim().trim_matches('.').to_string();
    if n.is_empty() {
        "Document".into()
    } else {
        n
    }
}

struct State {
    path: PathBuf,
    doc: Value,
}

impl State {
    fn load(home: &Path) -> State {
        let path = home.join("state.json");
        let doc = std::fs::read(&path).ok().and_then(|d| serde_json::from_slice(&d).ok()).filter(|v: &Value| v.get("docs").is_some_and(Value::is_object)).unwrap_or_else(|| json!({"docs": {}}));
        State { path, doc }
    }

    /// The key and the record of the document that is `id` on the tablet now.
    fn find(&self, id: &str) -> Option<(String, Rec)> {
        let docs = self.doc["docs"].as_object()?;
        let (key, d) = docs.iter().find(|(_, d)| d["id"] == id)?;
        let pages = d["pages"].as_object().map(|p| p.iter().filter_map(|(k, v)| Some((k.clone(), v.as_u64()? as usize))).collect()).unwrap_or_default();
        Some((key.clone(), Rec { author: d["author"].as_str().unwrap_or("").to_string(), pages }))
    }

    fn put(&mut self, key: &str, id: &str, mode: &str, rec: &Rec) -> Result<()> {
        self.doc["docs"][key] = json!({"id": id, "mode": mode, "author": rec.author, "pages": rec.pages});
        write_whole(&self.path, &serde_json::to_vec_pretty(&self.doc)?)
    }
}

/// Writes a file whole or not at all.
fn write_whole(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("part");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path).with_context(|| format!("cannot write {}", path.display()))
}

fn now_millis() -> String {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0).to_string()
}

fn convert(places: &Places, id: &str, to: &str) -> Result<Value> {
    if !valid_id(id) {
        bail!("\"{id}\" is not a document's id");
    }
    if server_held(places, id) {
        return Ok(json!({"id": id, "ok": false, "server": true, "error": "this document is converted by the server"}));
    }
    let files = read_doc(&places.store, id)?;
    let meta = json_of(&files, &format!("{id}.metadata")).ok_or_else(|| anyhow!("the tablet has no such document"))?;
    if meta["type"] != "DocumentType" {
        bail!("a folder is not converted");
    }
    if meta["deleted"] == true || meta["parent"] == "trash" {
        bail!("the document is in the trash");
    }
    if !files.contains_key(&format!("{id}.content")) {
        bail!("the document is in the cloud only; bring it back to the tablet first");
    }
    let is = match switch::form_of(&files, id)?.as_str() {
        "pdf" => "pdf",
        "notebook" => "notebook",
        "epub" => bail!("an ebook is not converted; PDFs and notebooks are"),
        other => bail!("a document of the kind \"{other}\" is not converted"),
    };
    let want = match to {
        "toggle" if is == "pdf" => "notebook",
        "toggle" => "pdf",
        "notebook" | "pdf" => to,
        other => bail!("a document is converted to \"notebook\" or \"pdf\", not to \"{other}\""),
    };
    if want == is {
        return Ok(json!({"id": id, "ok": true, "changed": false, "to": want, "said": format!("already a {}", if is == "pdf" { "PDF" } else { "notebook" })}));
    }
    // the document keeps its name; the file it is handed over as has a name the interface takes
    let name = meta["visibleName"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or("Document").to_string();
    let parent = meta["parent"].as_str().unwrap_or("").to_string();
    // the folder is named in a request to the tablet's interface and in a file's path: only an id passes
    if !parent.is_empty() && !valid_id(&parent) {
        bail!("its folder is not named by an id");
    }

    let mut state = State::load(&places.home);
    let (key, mut rec) = state.find(id).unwrap_or_else(|| (uuid::Uuid::new_v4().simple().to_string(), Rec::default()));
    let kept_dir = places.home.join("kept").join(&key);
    let kept = std::fs::read(kept_dir.join(format!("{want}.rmdoc"))).ok().and_then(|d| switch::from_rmdoc(&d).ok());
    let now = now_millis();
    let at = switch::Place { name: &name, parent: &parent, now: &now };
    let made = if want == "notebook" {
        switch::to_notebook(&files, id, &at, &mut rec, kept.as_ref())?
    } else {
        let templates = rmapi::templates::Templates::from_dir(places.templates.clone());
        let own = places.home.join("fonts");
        let fonts = own.is_dir().then(|| rmapi::fonts::Fonts::from_dir(&own));
        let draw = switch::Drawing { templates: &templates, fonts: fonts.as_ref().unwrap_or_else(|| rmapi::fonts::Fonts::free()) };
        switch::to_pdf(&files, id, &at, &mut rec, kept.as_ref(), &draw)?
    };

    // the form that is replaced, kept before anything is handed over, under a name that does not count yet
    let waiting = kept_dir.join(format!("{is}.rmdoc.new"));
    std::fs::create_dir_all(&kept_dir)?;
    std::fs::write(&waiting, switch::rmdoc(&made.keep)?).context("the document could not be kept on the tablet; nothing is changed")?;

    let before = ids_in(&places.store);
    let handed = hand_over(places, &made, &name, &parent).and_then(|_| taken_in(&places.store, &before, &name, made.form));
    let new = match handed {
        Ok(new) => new,
        Err(e) => {
            let _ = std::fs::remove_file(&waiting);
            return Err(e.context("nothing is changed"));
        }
    };
    if made.form == "notebook" {
        let (ours, theirs) = (switch::order_of(&made.files, &made.id)?, read_doc(&places.store, &new).and_then(|f| switch::order_of(&f, &new)).unwrap_or_default());
        if !switch::renamed_pages(&mut rec, &ours, &theirs) {
            println!("rm-convert: document {new}: the tablet lists {} page(s) where {} were handed over; the next convert starts from the notebook alone", theirs.len(), ours.len());
            rec.pages.clear();
        }
    }
    std::fs::rename(&waiting, kept_dir.join(format!("{is}.rmdoc")))?;
    let _ = std::fs::remove_file(kept_dir.join(format!("{want}.rmdoc")));
    state.put(&key, &new, want, &rec)?;
    Ok(json!({"id": id, "ok": true, "changed": true, "to": want, "new": new, "said": made.said}))
}

fn hand_over(places: &Places, made: &switch::Made, name: &str, parent: &str) -> Result<()> {
    match &places.door {
        Door::Web(addr) => http::web_upload(addr, parent, &file_name(name), &switch::rmdoc(&made.files)?),
        Door::Folder => {
            for (n, d) in &made.files {
                let path = places.store.join(n);
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                std::fs::write(path, d)?;
            }
            Ok(())
        }
    }
}

/// The id of the document the interface made of what was handed over: one that was not there before, of the name
/// and the form handed over.
fn taken_in(store: &Path, before: &HashSet<String>, name: &str, form: &str) -> Result<String> {
    let until = Instant::now() + TAKEN_IN;
    loop {
        for id in ids_in(store).difference(before) {
            let read = |ext: &str| std::fs::read(store.join(format!("{id}{ext}"))).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok());
            let (Some(meta), Some(content)) = (read(".metadata"), read(".content")) else { continue };
            let kind = content["fileType"].as_str().filter(|t| !t.is_empty()).unwrap_or("notebook");
            if meta["visibleName"] == name && kind == form {
                return Ok(id.clone());
            }
        }
        if Instant::now() >= until {
            bail!("the tablet did not show the new document in {} seconds; look in My files before converting again", TAKEN_IN.as_secs());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{dictionary, Object, Stream};

    fn pdf(text: &str) -> Vec<u8> {
        let mut doc = lopdf::Document::with_version("1.5");
        let tree = doc.new_object_id();
        let font = doc.add_object(dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"});
        let content = doc.add_object(Stream::new(dictionary! {}, format!("BT /F1 12 Tf 72 760 Td ({text}) Tj ET\n").into_bytes()));
        let page = doc.add_object(dictionary! {"Type" => "Page", "Parent" => tree, "Contents" => content, "Resources" => dictionary! {"Font" => dictionary! {"F1" => font}}});
        doc.objects.insert(tree, Object::Dictionary(dictionary! {"Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()]}));
        let catalog = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => tree});
        doc.trailer.set("Root", catalog);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    fn places(dir: &Path) -> Places {
        let store = dir.join("store");
        std::fs::create_dir_all(&store).unwrap();
        Places { store, home: dir.join("home"), templates: dir.join("none"), door: Door::Folder }
    }

    fn put_pdf(p: &Places, id: &str, name: &str) {
        std::fs::write(p.store.join(format!("{id}.pdf")), pdf("Hello from the PDF")).unwrap();
        std::fs::write(p.store.join(format!("{id}.content")), br#"{"fileType":"pdf","pageCount":1}"#).unwrap();
        std::fs::write(p.store.join(format!("{id}.metadata")), json!({"type": "DocumentType", "visibleName": name, "parent": "f1"}).to_string()).unwrap();
    }

    #[test]
    fn a_pdf_goes_to_a_notebook_and_back_and_each_form_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let p = places(dir.path());
        put_pdf(&p, "aaaa-1", "Report");
        let out = convert_all(&p, &["aaaa-1".into()], "toggle");
        let r = &out["results"][0];
        assert_eq!(r["ok"], true, "{out}");
        assert_eq!(r["to"], "notebook");
        let nb = r["new"].as_str().unwrap().to_string();
        let files = read_doc(&p.store, &nb).unwrap();
        assert_eq!(switch::form_of(&files, &nb).unwrap(), "notebook");
        let meta = json_of(&files, &format!("{nb}.metadata")).unwrap();
        assert_eq!((meta["visibleName"].as_str(), meta["parent"].as_str()), (Some("Report"), Some("f1")));
        let state = State::load(&p.home);
        let (key, rec) = state.find(&nb).unwrap();
        assert_eq!(rec.pages.len(), 1);
        assert!(p.home.join("kept").join(&key).join("pdf.rmdoc").is_file());

        // the menu moves the PDF to the trash; here it is simply still there, which changes nothing
        let out = convert_all(&p, std::slice::from_ref(&nb), "pdf");
        let r = &out["results"][0];
        assert_eq!(r["ok"], true, "{out}");
        let back = r["new"].as_str().unwrap().to_string();
        assert_eq!(std::fs::read(p.store.join(format!("{back}.pdf"))).unwrap(), std::fs::read(p.store.join("aaaa-1.pdf")).unwrap(), "the kept PDF is back");
        assert!(p.home.join("kept").join(&key).join("notebook.rmdoc").is_file());
        assert!(!p.home.join("kept").join(&key).join("pdf.rmdoc").exists());
        assert_eq!(State::load(&p.home).find(&back).unwrap().0, key);
    }

    #[test]
    fn what_cannot_be_converted_is_refused_and_nothing_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let p = places(dir.path());
        put_pdf(&p, "bbbb-1", "Same");
        assert_eq!(convert_all(&p, &["bbbb-1".into()], "pdf")["results"][0]["changed"], false);
        std::fs::write(p.store.join("cccc-1.metadata"), json!({"type": "DocumentType", "visibleName": "Away", "parent": ""}).to_string()).unwrap();
        std::fs::write(p.store.join("dddd-1.metadata"), json!({"type": "CollectionType", "visibleName": "Folder", "parent": ""}).to_string()).unwrap();
        let out = convert_all(&p, &["cccc-1".into(), "dddd-1".into(), "../x".into(), "none".into()], "toggle");
        let errors: Vec<&str> = out["results"].as_array().unwrap().iter().map(|r| r["error"].as_str().unwrap()).collect();
        assert!(errors[0].contains("cloud only") && errors[1].contains("folder") && errors[2].contains("not a document's id") && errors[3].contains("no such document"), "{errors:?}");
        assert!(!p.home.join("kept").exists());
    }

    #[test]
    fn a_document_the_server_converts_is_left_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let p = places(dir.path());
        put_pdf(&p, "eeee-1", "Note");
        put_pdf(&p, "ffff-1", "Plain");
        set_server_held(&p, &["eeee-1".into(), "../no".into()]).unwrap();
        let out = convert_all(&p, &["eeee-1".into(), "ffff-1".into()], "notebook");
        assert_eq!((out["results"][0]["ok"].as_bool(), out["results"][0]["server"].as_bool()), (Some(false), Some(true)), "{out}");
        assert_eq!(out["results"][1]["changed"], true, "{out}");
        assert_eq!(out["converted"], 1);
        set_server_held(&p, &[]).unwrap();
        assert_eq!(convert_all(&p, &["eeee-1".into()], "notebook")["results"][0]["changed"], true);
    }

    #[test]
    fn a_folder_that_is_not_an_id_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let p = places(dir.path());
        for (id, parent) in [("aaaa-9", "f1 HTTP/1.1\r\nX: y"), ("bbbb-9", "../up"), ("cccc-9", "a/b")] {
            put_pdf(&p, id, "Odd");
            let mut meta: Value = serde_json::from_slice(&std::fs::read(p.store.join(format!("{id}.metadata"))).unwrap()).unwrap();
            meta["parent"] = parent.into();
            std::fs::write(p.store.join(format!("{id}.metadata")), meta.to_string()).unwrap();
            let out = convert_all(&p, &[id.to_string()], "notebook");
            assert_eq!(out["results"][0]["ok"], false, "{out}");
            assert!(out["results"][0]["error"].as_str().unwrap().contains("folder"), "{out}");
        }
        assert_eq!(std::fs::read_dir(&p.home).map(|d| d.flatten().filter(|f| f.file_name() == "kept").count()).unwrap_or(0), 0, "nothing was kept or made");
    }

    #[test]
    fn a_name_is_made_safe_for_the_hand_over() {
        assert_eq!(file_name("a/b \"c\"\n"), "a-b -c--");
        assert_eq!(file_name(" .. "), "Document");
    }
}
