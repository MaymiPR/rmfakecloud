//! Server side edits of a sync 1.5 account (uploads, folders, rename/move, delete) done from the web ui.

use super::blob::{BlobError, UserBlobs};
use super::tree::{self, sha256_hex, HashDoc, HashEntry, HashTree, MetadataFile};
use super::{create_content, ext_of, Document, Storage, EPUB_EXT, PDF_EXT, RMDOC_EXT};
use anyhow::{anyhow, bail, Result};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;

fn hash_file(path: &Path) -> Result<(String, i64)> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut size = 0i64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        size += n as i64;
    }
    Ok((hex::encode(h.finalize()), size))
}

fn new_metadata(name: &str, typ: &str, parent: &str) -> MetadataFile {
    let now = tree::now_millis();
    MetadataFile {
        document_name: name.into(),
        collection_type: typ.into(),
        parent: parent.into(),
        version: 1,
        created_time: now.clone(),
        last_modified: now,
        synced: true,
        metadata_modified: true,
        ..Default::default()
    }
}

/// Applies `mutation`, writes the new root index and swaps the root; retried when a device synced in between.
pub(crate) fn update_tree(tree: &mut HashTree, blobs: &UserBlobs, mut mutation: impl FnMut(&mut HashTree) -> Result<()>) -> Result<()> {
    for _ in 0..3 {
        mutation(tree)?;
        blobs.write(&tree.hash, &tree.root_index())?;
        match blobs.write_root_index(tree.generation, &tree.hash) {
            Ok(gen) => {
                tree.generation = gen;
                return blobs.st.save_cached_tree(blobs.uid, tree);
            }
            Err(e) if matches!(e.downcast_ref::<BlobError>(), Some(BlobError::WrongGeneration(_))) => {
                tree.mirror(blobs)?;
            }
            Err(e) => return Err(e),
        }
    }
    bail!("could not update")
}

impl Storage {
    /// Gives a new account an empty but valid root index. A root created concurrently is kept.
    pub fn create_empty_root(&self, uid: &str) -> Result<()> {
        let mut tree = HashTree { schema_version: self.cfg.hash_schema_version.clone(), ..Default::default() };
        tree.rehash()?;
        let blobs = self.blobs(uid);
        blobs.write(&tree.hash, &tree.root_index())?;
        match blobs.write_root_index(0, &tree.hash) {
            Ok(gen) => {
                tree.generation = gen;
                self.save_cached_tree(uid, &tree)
            }
            Err(e) if matches!(e.downcast_ref::<BlobError>(), Some(BlobError::WrongGeneration(_))) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Creates a document from an uploaded pdf, epub or rmdoc (at `payload`, which is consumed).
    pub fn create_blob_document(&self, uid: &str, filename: &str, parent: &str, payload: &Path) -> Result<Document> {
        let ext = ext_of(filename).to_string();
        if ext == RMDOC_EXT {
            let data = std::fs::read(payload)?;
            let _ = std::fs::remove_file(payload);
            return self.create_from_rmdoc(uid, parent, &data, None);
        }
        if ext != PDF_EXT && ext != EPUB_EXT {
            bail!("unsupported extension: {ext}");
        }
        let doc_id = uuid::Uuid::new_v4().to_string();
        let doc_name = filename.strip_suffix(&ext).unwrap_or(filename);
        let mut tree = self.cached_tree(uid)?;
        let blobs = self.blobs(uid);

        let metadata = new_metadata(doc_name, tree::DOCUMENT_TYPE, parent);
        let meta_json = serde_json::to_vec(&metadata)?;
        let meta_hash = sha256_hex(&meta_json);
        blobs.write(&meta_hash, &meta_json)?;

        let mut doc = HashDoc::with_meta(&doc_id, metadata);
        doc.payload_type = ext.trim_start_matches('.').to_string();
        doc.add_file(HashEntry::new(&meta_hash, &format!("{doc_id}{}", tree::METADATA_EXT), meta_json.len() as i64))?;

        let content = create_content(&ext);
        let content_hash = sha256_hex(content.as_bytes());
        blobs.write(&content_hash, content.as_bytes())?;
        doc.add_file(HashEntry::new(&content_hash, &format!("{doc_id}{}", tree::CONTENT_EXT), content.len() as i64))?;

        let (payload_hash, size) = hash_file(payload)?;
        self.store_blob_file(uid, &payload_hash, payload)?;
        doc.add_file(HashEntry::new(&payload_hash, &format!("{doc_id}{ext}"), size))?;

        blobs.write(&doc.entry.hash, &doc.index()?)?;
        update_tree(&mut tree, &blobs, |t| t.add(doc.clone()))?;
        Ok(Document { id: doc_id, typ: tree::DOCUMENT_TYPE.into(), parent: parent.into(), name: doc_name.into(), version: 1 })
    }

    /// Imports an `.rmdoc` archive (a zip of the document's files, as exported by the tablet or this server).
    /// With `new_id` the document is imported as a copy under that id (its files are renamed to match).
    pub fn create_from_rmdoc(&self, uid: &str, parent: &str, data: &[u8], new_id: Option<&str>) -> Result<Document> {
        // unpacked size allowed for an imported archive (guards against decompression bombs)
        const MAX_UNPACKED: u64 = 4 << 30;
        let mut zr = zip::ZipArchive::new(std::io::Cursor::new(data))?;
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        let mut total = 0u64;
        for i in 0..zr.len() {
            let mut f = zr.by_index(i)?;
            if f.is_dir() {
                continue;
            }
            // entry names end up in the index, refuse anything that is not a plain relative path
            let name = f.name()?.to_string();
            if name.starts_with('/') || name.contains('\\') || name.contains(':') || name.split('/').any(|c| c.is_empty() || c == "." || c == "..") {
                bail!("rmdoc: invalid entry name {name:?}");
            }
            let mut buf = Vec::new();
            (&mut f).take(MAX_UNPACKED - total + 1).read_to_end(&mut buf)?;
            total += buf.len() as u64;
            if total > MAX_UNPACKED {
                bail!("rmdoc: archive too large");
            }
            files.push((name, buf));
        }
        if let Some(new_id) = new_id {
            let old = files.iter().find(|(n, _)| n.ends_with(tree::METADATA_EXT)).map(|(n, _)| n.trim_end_matches(tree::METADATA_EXT).to_string()).ok_or_else(|| anyhow!("rmdoc: no .metadata file found in archive"))?;
            for (n, _) in files.iter_mut() {
                if let Some(rest) = n.strip_prefix(old.as_str()) {
                    *n = format!("{new_id}{rest}");
                }
            }
        }
        let (meta_name, meta_bytes) = files
            .iter()
            .find(|(n, _)| n.ends_with(tree::METADATA_EXT))
            .cloned()
            .ok_or_else(|| anyhow!("rmdoc: no .metadata file found in archive"))?;
        let doc_id = meta_name.trim_end_matches(tree::METADATA_EXT).to_string();
        let mut metadata: MetadataFile = serde_json::from_slice(&meta_bytes)?;
        if !parent.is_empty() {
            metadata.parent = parent.to_string();
        }
        metadata.synced = true;
        metadata.metadata_modified = true;

        let blobs = self.blobs(uid);
        let mut doc = HashDoc::with_meta(&doc_id, metadata.clone());
        doc.payload_type = metadata.document_name.clone();
        if let Some((_, content)) = files.iter().find(|(n, _)| n.ends_with(tree::CONTENT_EXT)) {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(content) {
                if let Some(ft) = v.get("fileType").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                    doc.payload_type = ft.to_string();
                }
            }
        }
        // the stored metadata carries the new parent, so the tablet files it where the user dropped it
        let meta_out = if parent.is_empty() {
            meta_bytes.clone()
        } else {
            let mut v: serde_json::Value = serde_json::from_slice(&meta_bytes)?;
            v["parent"] = serde_json::Value::String(parent.to_string());
            serde_json::to_vec(&v)?
        };
        for (name, bytes) in &files {
            let bytes = if *name == meta_name { &meta_out } else { bytes };
            let hash = sha256_hex(bytes);
            blobs.write(&hash, bytes)?;
            doc.add_file(HashEntry::new(&hash, name, bytes.len() as i64))?;
        }
        blobs.write(&doc.entry.hash, &doc.index()?)?;
        let mut tree = self.cached_tree(uid)?;
        update_tree(&mut tree, &blobs, |t| t.add(doc.clone()))?;
        Ok(Document { id: doc_id, typ: metadata.collection_type, parent: metadata.parent, name: metadata.document_name, version: 1 })
    }

    pub fn create_blob_folder(&self, uid: &str, name: &str, parent: &str) -> Result<Document> {
        let doc_id = uuid::Uuid::new_v4().to_string();
        let mut tree = self.cached_tree(uid)?;
        let blobs = self.blobs(uid);
        let metadata = new_metadata(name, tree::COLLECTION_TYPE, parent);
        let meta_json = serde_json::to_vec(&metadata)?;
        let meta_hash = sha256_hex(&meta_json);
        blobs.write(&meta_hash, &meta_json)?;
        let mut doc = HashDoc::with_meta(&doc_id, metadata);
        doc.add_file(HashEntry::new(&meta_hash, &format!("{doc_id}{}", tree::METADATA_EXT), meta_json.len() as i64))?;
        blobs.write(&doc.entry.hash, &doc.index()?)?;
        update_tree(&mut tree, &blobs, |t| t.add(doc.clone()))?;
        Ok(Document { id: doc_id, typ: tree::COLLECTION_TYPE.into(), parent: parent.into(), name: name.into(), version: 0 })
    }

    /// Rename and/or move. Unknown fields of the tablet's metadata are preserved.
    pub fn update_blob_document(&self, uid: &str, doc_id: &str, name: &str, parent: &str) -> Result<()> {
        let mut tree = self.cached_tree(uid)?;
        let blobs = self.blobs(uid);
        update_tree(&mut tree, &blobs, |t| {
            let doc = t.find_doc_mut(doc_id)?;
            doc.meta.document_name = name.to_string();
            doc.meta.parent = parent.to_string();
            doc.meta.version += 1;
            let idx = doc.files.iter().position(|f| f.is_metadata()).ok_or_else(|| anyhow!("metadata not found"))?;
            let mut v = blobs
                .read(&doc.files[idx].hash)
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .filter(|v| v.is_object())
                .unwrap_or_else(|| serde_json::to_value(&doc.meta).unwrap());
            v["visibleName"] = name.into();
            v["parent"] = parent.into();
            v["version"] = doc.meta.version.into();
            let json = serde_json::to_vec(&v)?;
            let hash = sha256_hex(&json);
            blobs.write(&hash, &json)?;
            doc.files[idx].hash = hash;
            doc.files[idx].size = json.len() as i64;
            doc.rehash()?;
            blobs.write(&doc.entry.hash, &doc.index()?)?;
            t.rehash()
        })
    }

    pub fn delete_blob_document(&self, uid: &str, doc_id: &str) -> Result<()> {
        let mut tree = self.cached_tree(uid)?;
        let blobs = self.blobs(uid);
        update_tree(&mut tree, &blobs, |t| t.remove(doc_id))
    }

    /// Moves a document out of the synced account into the archive (an `.rmdoc` file on the server).
    /// The tablets drop it at their next sync. Returns (name, type, size in bytes).
    pub fn archive_document(&self, uid: &str, doc_id: &str) -> Result<(String, String, i64)> {
        let tree = self.cached_tree(uid)?;
        let doc = tree.find_doc(doc_id)?;
        if doc.meta.collection_type == tree::COLLECTION_TYPE {
            bail!("folders can not be archived, archive the documents in it");
        }
        let info = (doc.meta.document_name.clone(), doc.payload_type.clone(), doc.display_size());
        let data = self.export_rmdoc(uid, doc_id)?;
        let dir = self.archive_dir(uid)?;
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{}{RMDOC_EXT}", crate::util::sanitize(doc_id)));
        super::write_atomic(&path, &data)?;
        self.mirrored(&path);
        self.delete_blob_document(uid, doc_id)?;
        Ok(info)
    }

    fn archived_path(&self, uid: &str, doc_id: &str) -> Result<std::path::PathBuf> {
        let id = crate::util::sanitize(doc_id);
        if id.is_empty() {
            bail!("empty document id");
        }
        Ok(self.archive_dir(uid)?.join(format!("{id}{RMDOC_EXT}")))
    }

    /// Puts an archived document back into the account, where it was (or at the top when its folder is gone).
    pub fn restore_document(&self, uid: &str, doc_id: &str) -> Result<Document> {
        let path = self.archived_path(uid, doc_id)?;
        let data = std::fs::read(&path).map_err(|_| anyhow!("not in the archive"))?;
        let doc = self.create_from_rmdoc(uid, "", &data, None)?;
        std::fs::remove_file(&path)?;
        Ok(doc)
    }

    pub fn delete_archived(&self, uid: &str, doc_id: &str) -> Result<()> {
        std::fs::remove_file(self.archived_path(uid, doc_id)?).map_err(|_| anyhow!("not in the archive"))
    }

    /// Gives another user their own copy of a document (new id, top level). Returns the copy.
    pub fn share_document(&self, owner: &str, doc_id: &str, target: &str) -> Result<Document> {
        let tree = self.cached_tree(owner)?;
        if tree.find_doc(doc_id)?.meta.collection_type == tree::COLLECTION_TYPE {
            bail!("folders can not be shared, share the documents in it");
        }
        let data = self.export_rmdoc(owner, doc_id)?;
        // the copy must not land in a folder that only exists in the owner's account
        let mut zr = zip::ZipArchive::new(std::io::Cursor::new(&data))?;
        let mut out = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut out);
            let opts = zip::write::SimpleFileOptions::default().large_file(true);
            for i in 0..zr.len() {
                let mut f = zr.by_index(i)?;
                let name = f.name()?.to_string();
                let mut buf = Vec::new();
                f.read_to_end(&mut buf)?;
                if name.ends_with(tree::METADATA_EXT) {
                    let mut v: serde_json::Value = serde_json::from_slice(&buf)?;
                    v["parent"] = "".into();
                    v["pinned"] = false.into();
                    buf = serde_json::to_vec(&v)?;
                }
                zw.start_file(name, opts)?;
                zw.write_all(&buf)?;
            }
            zw.finish()?;
        }
        self.create_from_rmdoc(target, "", out.get_ref(), Some(&uuid::Uuid::new_v4().to_string()))
    }

    /// Zips all files of a document, the `.rmdoc` format.
    pub fn export_rmdoc(&self, uid: &str, doc_id: &str) -> Result<Vec<u8>> {
        let tree = self.cached_tree(uid)?;
        let doc = tree.find_doc(doc_id)?;
        let blobs = self.blobs(uid);
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default().large_file(true);
            for f in &doc.files {
                zw.start_file(f.entry_name.as_str(), opts)?;
                zw.write_all(&blobs.read(&f.hash)?)?;
            }
            zw.finish()?;
        }
        Ok(buf.into_inner())
    }

    /// Renders a document to pdf (pdf payload with the annotations drawn on top).
    pub fn export_blob_pdf(&self, uid: &str, doc_id: &str) -> Result<Vec<u8>> {
        let tree = self.cached_tree(uid)?;
        let doc = tree.find_doc(doc_id)?;
        let archive = crate::export::Archive::from_hash_doc(doc, &self.blobs(uid))?;
        crate::export::render_pdf(&archive)
    }
}

#[cfg(test)]
mod tests {
    use super::super::testutil::storage;
    use super::*;
    use crate::storage::tree::parse_index;

    fn upload(s: &Storage, name: &str, data: &[u8]) -> Document {
        let tmp = s.temp_path("u").unwrap();
        std::fs::write(&tmp, data).unwrap();
        s.create_blob_document("u", name, "", &tmp).unwrap()
    }

    /// Walks the stored blobs the way a tablet does and checks every hash.
    fn verify_account(s: &Storage) -> Vec<(String, MetadataFile)> {
        let b = s.blobs("u");
        let (root, _) = b.root_index().unwrap();
        let docs = parse_index(&b.read(&root).unwrap()).unwrap();
        assert_eq!(tree::hash_entries(docs.iter()).unwrap(), root, "root hash");
        let mut out = Vec::new();
        for d in docs {
            let files = parse_index(&b.read(&d.hash).unwrap()).unwrap();
            assert_eq!(tree::hash_entries(files.iter()).unwrap(), d.hash, "doc hash");
            assert_eq!(files.len() as i64, d.subfiles);
            assert_eq!(files.iter().map(|f| f.size).sum::<i64>(), d.size, "size of {} is the sum of its files", d.entry_name);
            let mut meta = None;
            for f in files {
                let data = b.read(&f.hash).unwrap();
                assert_eq!(sha256_hex(&data), f.hash, "file hash of {}", f.entry_name);
                assert_eq!(data.len() as i64, f.size, "file size of {}", f.entry_name);
                if f.is_metadata() {
                    meta = Some(serde_json::from_slice(&data).unwrap());
                }
            }
            out.push((d.entry_name, meta.unwrap()));
        }
        out
    }

    #[test]
    fn upload_rename_delete() {
        let (_d, s) = storage();
        let doc = upload(&s, "Paper.pdf", b"%PDF-1.4 hello");
        let folder = s.create_blob_folder("u", "Stuff", "").unwrap();
        assert_eq!(s.root_generation("u").unwrap(), 2);
        let docs = verify_account(&s);
        assert_eq!(docs.len(), 2);

        s.update_blob_document("u", &doc.id, "Renamed", &folder.id).unwrap();
        let docs = verify_account(&s);
        let (_, m) = docs.iter().find(|(id, _)| *id == doc.id).unwrap();
        assert_eq!((m.document_name.as_str(), m.parent.as_str(), m.version), ("Renamed", folder.id.as_str(), 2));
        // the cache agrees with a tree rebuilt from scratch
        let cached = s.cached_tree("u").unwrap();
        std::fs::remove_file(s.user_path("u").unwrap().join(".tree")).unwrap();
        let fresh = s.cached_tree("u").unwrap();
        assert_eq!(cached.hash, fresh.hash);
        assert_eq!(fresh.find_doc(&doc.id).unwrap().meta.document_name, "Renamed");
        assert_eq!(fresh.find_doc(&doc.id).unwrap().payload_type, "pdf");

        s.delete_blob_document("u", &doc.id).unwrap();
        assert_eq!(verify_account(&s).len(), 1);
        assert!(s.delete_blob_document("u", &doc.id).is_err());
    }

    #[test]
    fn rename_keeps_unknown_metadata_fields() {
        let (_d, s) = storage();
        let doc = upload(&s, "a.pdf", b"x");
        // simulate a tablet that wrote extra fields
        let mut t = s.cached_tree("u").unwrap();
        let b = s.blobs("u");
        update_tree(&mut t, &b, |t| {
            let d = t.find_doc_mut(&doc.id)?;
            let i = d.files.iter().position(|f| f.is_metadata()).unwrap();
            let json = br#"{"visibleName":"a","type":"DocumentType","parent":"","version":1,"tags":["x"],"source":"com.remarkable.x"}"#;
            let h = sha256_hex(json);
            b.write(&h, json)?;
            d.files[i].hash = h;
            d.files[i].size = json.len() as i64;
            d.rehash()?;
            b.write(&d.entry.hash, &d.index()?)?;
            t.rehash()
        })
        .unwrap();
        s.update_blob_document("u", &doc.id, "b", "").unwrap();
        let t = s.cached_tree("u").unwrap();
        let d = t.find_doc(&doc.id).unwrap();
        let meta: serde_json::Value = serde_json::from_slice(&b.read(&d.files.iter().find(|f| f.is_metadata()).unwrap().hash).unwrap()).unwrap();
        assert_eq!(meta["visibleName"], "b");
        assert_eq!(meta["tags"][0], "x");
        assert_eq!(meta["source"], "com.remarkable.x");
        verify_account(&s);
    }

    #[test]
    fn archive_restore_and_share() {
        let (_d, s) = storage();
        let folder = s.create_blob_folder("u", "Stuff", "").unwrap();
        let doc = upload(&s, "Paper.pdf", b"%PDF data");
        s.update_blob_document("u", &doc.id, "Paper", &folder.id).unwrap();
        assert!(s.archive_document("u", &folder.id).is_err(), "folders are refused");

        let (name, typ, size) = s.archive_document("u", &doc.id).unwrap();
        assert_eq!((name.as_str(), typ.as_str()), ("Paper", "pdf"));
        assert!(size > 0);
        assert!(s.cached_tree("u").unwrap().find_doc(&doc.id).is_err(), "gone from the synced account");
        assert!(s.archive_document("u", &doc.id).is_err());
        verify_account(&s);

        let back = s.restore_document("u", &doc.id).unwrap();
        assert_eq!((back.id.as_str(), back.parent.as_str()), (doc.id.as_str(), folder.id.as_str()));
        assert!(s.restore_document("u", &doc.id).is_err(), "the archive copy is used up");
        assert!(s.delete_archived("u", "../../x").is_err());
        verify_account(&s);

        // sharing makes an independent copy at the top level of the other account
        let copy = s.share_document("u", &doc.id, "friend").unwrap();
        assert_ne!(copy.id, doc.id);
        let theirs = s.cached_tree("friend").unwrap();
        let d = theirs.find_doc(&copy.id).unwrap();
        assert_eq!((d.meta.document_name.as_str(), d.meta.parent.as_str()), ("Paper", ""));
        assert!(d.files.iter().all(|f| f.entry_name.starts_with(&copy.id)));
        let pdf = d.files.iter().find(|f| f.entry_name.ends_with(".pdf")).unwrap();
        assert_eq!(s.blobs("friend").read(&pdf.hash).unwrap(), b"%PDF data");
        // twice is fine, each share is its own copy
        s.share_document("u", &doc.id, "friend").unwrap();
        assert_eq!(s.cached_tree("friend").unwrap().docs.len(), 2);
        assert!(s.share_document("u", &folder.id, "friend").is_err());
    }

    #[test]
    fn empty_root_for_new_accounts() {
        let (_d, s) = storage();
        s.create_empty_root("u").unwrap();
        let (hash, gen) = s.blobs("u").root_index().unwrap();
        assert_eq!((hash.as_str(), gen), ("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", 1));
        assert_eq!(s.blobs("u").read(&hash).unwrap(), b"3\n");
        // an existing root is never replaced
        let doc = upload(&s, "a.pdf", b"a");
        s.create_empty_root("u").unwrap();
        assert!(s.cached_tree("u").unwrap().find_doc(&doc.id).is_ok());
        assert_eq!(s.root_generation("u").unwrap(), 2);
    }

    #[test]
    fn rmdoc_roundtrip_and_duplicate() {
        let (_d, s) = storage();
        let doc = upload(&s, "Book.epub", b"epub bytes");
        let archive = s.export_rmdoc("u", &doc.id).unwrap();
        s.delete_blob_document("u", &doc.id).unwrap();
        let tmp = s.temp_path("u").unwrap();
        std::fs::write(&tmp, &archive).unwrap();
        let again = s.create_blob_document("u", "x.rmdoc", "", &tmp).unwrap();
        assert_eq!((again.id.as_str(), again.name.as_str()), (doc.id.as_str(), "Book"));
        verify_account(&s);
        let tmp = s.temp_path("u").unwrap();
        std::fs::write(&tmp, &archive).unwrap();
        let err = s.create_blob_document("u", "x.rmdoc", "", &tmp).unwrap_err();
        assert_eq!(err.downcast_ref::<tree::DocumentExists>().unwrap().doc_id, doc.id);
    }

    /// Writes a document the way a tablet does: its files, its index and a root row whose size is the sum of the
    /// files' sizes, while the `.content` names a payload size that differs from it.
    fn device_upload(s: &Storage, id: &str, name: &str) {
        let b = s.blobs("u");
        let meta = serde_json::to_vec(&new_metadata(name, tree::DOCUMENT_TYPE, "")).unwrap();
        let content = br#"{"fileType":"pdf","sizeInBytes":"999999"}"#.to_vec();
        let pdf = b"%PDF-1.7 from the tablet".to_vec();
        let mut d = HashDoc::with_meta(id, MetadataFile::default());
        for (ext, data) in [(".metadata", &meta), (".content", &content), (".pdf", &pdf)] {
            let h = sha256_hex(data);
            b.write(&h, data).unwrap();
            d.files.push(HashEntry::new(&h, &format!("{id}{ext}"), data.len() as i64));
        }
        d.rehash().unwrap();
        b.write(&d.entry.hash, &d.index().unwrap()).unwrap();
        let (root, gen) = b.root_index().unwrap();
        let mut rows = if root.is_empty() { vec![] } else { parse_index(&b.read(&root).unwrap()).unwrap() };
        rows.retain(|r| r.entry_name != id);
        rows.push(HashEntry { hash: d.entry.hash.clone(), typ: "80000000".into(), entry_name: id.into(), subfiles: 3, size: d.entry.size });
        let text = std::iter::once("3".to_string()).chain(rows.iter().map(|r| format!("{}:{}:{}:{}:{}", r.hash, r.typ, r.entry_name, r.subfiles, r.size))).collect::<Vec<_>>().join("\n") + "\n";
        let hash = tree::hash_entries(rows.iter()).unwrap();
        b.write(&hash, text.as_bytes()).unwrap();
        b.write_root_index(gen, &hash).unwrap();
    }

    #[test]
    fn sizes_stay_the_sum_of_the_files() {
        let (_d, s) = storage();
        device_upload(&s, "dev-doc", "From the tablet");
        let t = s.cached_tree("u").unwrap();
        let d = t.find_doc("dev-doc").unwrap();
        assert_eq!(d.entry.size, d.files.iter().map(|f| f.size).sum::<i64>(), "mirror keeps the row's size, not sizeInBytes");
        assert_eq!(d.payload_type, "pdf");
        verify_account(&s);

        // every server-side edit writes a root whose sizes are still the sums
        let folder = s.create_blob_folder("u", "Folder", "").unwrap();
        s.update_blob_document("u", "dev-doc", "Renamed on the server", &folder.id).unwrap();
        verify_account(&s);
        s.update_blob_document("u", &folder.id, "A folder with a much longer name than before", "").unwrap();
        verify_account(&s);
        upload(&s, "b.pdf", b"%PDF b");
        verify_account(&s);

        // a cache written by an older version with a wrong size is set right by the next device root
        let mut t = s.cached_tree("u").unwrap();
        t.find_doc_mut(&folder.id).unwrap().entry.size = 999_999;
        s.save_cached_tree("u", &t).unwrap();
        device_upload(&s, "dev-doc-2", "Another");
        s.update_blob_document("u", "dev-doc-2", "Renamed", "").unwrap();
        verify_account(&s);
    }

    #[test]
    fn concurrent_device_sync_is_merged() {
        let (_d, s) = storage();
        let a = upload(&s, "a.pdf", b"a");
        let mut stale = s.cached_tree("u").unwrap();
        // a device syncs another document while we hold the stale tree
        let b = upload(&s, "b.pdf", b"b");
        let blobs = s.blobs("u");
        let folder_meta = serde_json::to_vec(&new_metadata("f", tree::COLLECTION_TYPE, "")).unwrap();
        let h = sha256_hex(&folder_meta);
        blobs.write(&h, &folder_meta).unwrap();
        let mut d = HashDoc::with_meta("folder-id", new_metadata("f", tree::COLLECTION_TYPE, ""));
        d.add_file(HashEntry::new(&h, "folder-id.metadata", folder_meta.len() as i64)).unwrap();
        blobs.write(&d.entry.hash, &d.index().unwrap()).unwrap();
        update_tree(&mut stale, &blobs, |t| t.add(d.clone())).unwrap();
        let ids: Vec<String> = verify_account(&s).into_iter().map(|x| x.0).collect();
        assert!(ids.contains(&a.id) && ids.contains(&b.id) && ids.contains(&"folder-id".to_string()));
    }
}
