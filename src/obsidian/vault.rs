//! An Obsidian vault in CouchDB, read and written the way Self-hosted LiveSync does (as its DirectFileManipulator,
//! livesync-commonlib src/API/DirectFileManipulatorV2.ts).
//!
//! A file is a document with the file's path, times, size and the ids of its chunks; each chunk is a `leaf`
//! document holding a piece of the content: text as it is, binary as base64. With end-to-end encryption on, chunks
//! are encrypted, and with path obfuscation the path, times, size and chunk list travel encrypted in `path`.
//! A deleted file keeps its document with `deleted: true`.

use super::livesync::{self, Settings, PREFIX_META};
use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;

/// Text up to this many characters per chunk; binary this many bytes.
const TEXT_CHUNK: usize = 1000;
const BINARY_CHUNK: usize = 100 * 1024;
const SYNC_PARAMETERS: &str = "_local/obsidian_livesync_sync_parameters";
const VERSION_DOC: &str = "obsydian_livesync_version";
/// The newest database generation LiveSync writes (livesync-commonlib src/pouchdb/remoteFeatureCompatibility.ts),
/// and the features of it this server reads and writes correctly.
const GENERATION: i64 = 13;
const FEATURES: [&str; 3] = ["encrypted-internal-metadata-v1", "independent-id-derivation-v1", "nfc-path-identity-v1"];

/// Refuses a database of a newer LiveSync than this server was written against.
fn check_version(doc: &Value) -> Result<()> {
    let version = doc["version"].as_i64().unwrap_or(0);
    if version > GENERATION {
        bail!("this vault was set up by a newer LiveSync (database generation {version}); this server knows up to {GENERATION}");
    }
    let unknown: Vec<&str> = doc["used_features"].as_array().map(|a| a.iter().filter_map(|f| f.as_str()).filter(|f| !FEATURES.contains(f)).collect()).unwrap_or_default();
    if !unknown.is_empty() {
        bail!("this vault uses LiveSync features this server does not know: {}", unknown.join(", "));
    }
    Ok(())
}

/// A file of the vault as the database lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub rev: String,
    pub path: String,
    pub ctime: i64,
    pub mtime: i64,
    pub size: i64,
    /// "plain" (text) or "newnote" (binary)
    pub kind: String,
    pub children: Vec<String>,
    pub deleted: bool,
}

/// Waits for changes to a vault's database without holding the vault (long polling).
#[derive(Clone)]
pub struct Poller {
    http: reqwest::Client,
    db: String,
    user: String,
    password: String,
}

impl Poller {
    /// True when the database changed after `since` within `secs` seconds.
    pub async fn wait(&self, since: &str, secs: u64) -> Result<bool> {
        let url = format!("{}/_changes?feed=longpoll&timeout={}&since={}&limit=1", self.db, secs * 1000, urlencoding::encode(since));
        let r = self.http.get(url).timeout(std::time::Duration::from_secs(secs + 30)).basic_auth(&self.user, Some(&self.password)).send().await?;
        let v: Value = r.error_for_status()?.json().await?;
        Ok(v["results"].as_array().is_some_and(|a| !a.is_empty()))
    }
}

/// Files LiveSync keeps as text (livesync-commonlib isPlainText); the rest is binary.
pub fn is_text(path: &str) -> bool {
    [
        ".md", ".txt", ".svg", ".html", ".csv", ".css", ".js", ".xml", ".canvas",
    ]
    .iter()
    .any(|e| path.ends_with(e))
}

pub struct Vault {
    http: reqwest::Client,
    db: String,
    user: String,
    password: String,
    pub settings: Settings,
    key: Option<[u8; 32]>,
    /// chunk id -> content (chunks never change)
    chunks: Mutex<HashMap<String, String>>,
}

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

impl Vault {
    /// Opens the vault's database. With encryption on, reads the vault's salt (made by LiveSync, or here when the
    /// database is new) and derives the key once.
    pub async fn open(settings: Settings) -> Result<Vault> {
        let db = format!(
            "{}/{}",
            settings.couchdb_uri.trim_end_matches('/'),
            urlencoding::encode(&settings.couchdb_dbname)
        );
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()?;
        let mut v = Vault {
            http,
            db,
            user: settings.couchdb_user.clone(),
            password: settings.couchdb_password.clone(),
            settings,
            key: None,
            chunks: Mutex::new(HashMap::new()),
        };
        let info = v
            .get_json("")
            .await
            .map_err(|e| anyhow!("cannot open the vault's database: {e}"))?;
        if info.get("db_name").is_none() {
            bail!("the address does not lead to a CouchDB database");
        }
        // LiveSync marks a database it set up; one without the mark is refused by LiveSync once it holds files, so
        // nothing is written into it before LiveSync has been there
        let version = v.get_json(VERSION_DOC).await.map_err(|_| {
            anyhow!("LiveSync has not set up this database yet: open Obsidian, let LiveSync sync once, then connect again")
        })?;
        check_version(&version)?;
        // a database that declares NFC paths has them, whatever an older setup URI says
        if version["used_features"].as_array().is_some_and(|f| f.iter().any(|x| x == "nfc-path-identity-v1")) {
            v.settings.path_normalization_version = Some(1);
        }
        if v.settings.encrypt {
            let salt = match v.get_json(SYNC_PARAMETERS).await {
                Ok(p) => p["pbkdf2salt"].as_str().unwrap_or("").to_string(),
                Err(_) => String::new(),
            };
            let salt = if salt.is_empty() {
                v.make_salt().await?
            } else {
                salt
            };
            let raw = b64()
                .decode(&salt)
                .context("the vault's salt is not valid")?;
            let passphrase = v.settings.passphrase.clone();
            v.key = Some(
                tokio::task::spawn_blocking(move || livesync::master_key(&passphrase, &raw))
                    .await?,
            );
        }
        Ok(v)
    }

    pub fn poller(&self) -> Poller {
        Poller { http: self.http.clone(), db: self.db.clone(), user: self.user.clone(), password: self.password.clone() }
    }

    async fn make_salt(&self) -> Result<String> {
        let mut raw = [0u8; 32];
        rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut raw);
        let salt = b64().encode(raw);
        let doc = json!({"_id": SYNC_PARAMETERS, "type": "sync-parameters", "protocolVersion": 2, "pbkdf2salt": salt});
        self.put_json(SYNC_PARAMETERS, &doc).await?;
        Ok(salt)
    }

    fn url(&self, path: &str) -> String {
        if path.is_empty() {
            self.db.clone()
        } else if let Some(rest) = path.strip_prefix("_local/") {
            format!("{}/_local/{}", self.db, urlencoding::encode(rest))
        } else if path.starts_with('_') && !path.starts_with("_design") {
            format!("{}/{path}", self.db)
        } else {
            format!("{}/{}", self.db, urlencoding::encode(path))
        }
    }

    async fn get_json(&self, path: &str) -> Result<Value> {
        let r = self
            .http
            .get(self.url(path))
            .basic_auth(&self.user, Some(&self.password))
            .send()
            .await?;
        let status = r.status();
        let v: Value = r.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            bail!(
                "{} {}",
                status.as_u16(),
                v["reason"].as_str().or(v["error"].as_str()).unwrap_or("")
            );
        }
        Ok(v)
    }

    /// PUT a document; Ok(None) on a conflict (someone else wrote it first).
    async fn put_json(&self, path: &str, doc: &Value) -> Result<Option<String>> {
        let r = self
            .http
            .put(self.url(path))
            .basic_auth(&self.user, Some(&self.password))
            .json(doc)
            .send()
            .await?;
        let status = r.status();
        let v: Value = r.json().await.unwrap_or(Value::Null);
        if status.as_u16() == 409 {
            return Ok(None);
        }
        if !status.is_success() {
            bail!(
                "{} {}",
                status.as_u16(),
                v["reason"].as_str().or(v["error"].as_str()).unwrap_or("")
            );
        }
        Ok(Some(v["rev"].as_str().unwrap_or("").to_string()))
    }

    async fn post_json(&self, path: &str, body: &Value) -> Result<Value> {
        let r = self
            .http
            .post(self.url(path))
            .basic_auth(&self.user, Some(&self.password))
            .json(body)
            .send()
            .await?;
        let status = r.status();
        let v: Value = r.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            bail!(
                "{} {}",
                status.as_u16(),
                v["reason"].as_str().or(v["error"].as_str()).unwrap_or("")
            );
        }
        Ok(v)
    }

    /// A file's entry from its document, decrypting what is encrypted. None for documents that are not files.
    fn entry_of(&self, doc: &Value) -> Result<Option<Entry>> {
        let id = doc["_id"].as_str().unwrap_or("");
        let kind = doc["type"].as_str().unwrap_or("");
        if !(kind == "plain" || kind == "newnote") || id.starts_with("h:") || id.starts_with('_') {
            return Ok(None);
        }
        let mut path = doc["path"].as_str().unwrap_or("").to_string();
        let (mut ctime, mut mtime, mut size) = (
            doc["ctime"].as_i64().unwrap_or(0),
            doc["mtime"].as_i64().unwrap_or(0),
            doc["size"].as_i64().unwrap_or(0),
        );
        let mut children: Vec<String> = doc["children"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|c| c.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(sealed) = path.strip_prefix(PREFIX_META) {
            let key = self
                .key
                .as_ref()
                .ok_or_else(|| anyhow!("the vault is encrypted, and no passphrase is set"))?;
            let meta: Value = serde_json::from_str(&livesync::decrypt(key, sealed)?)?;
            path = meta["path"].as_str().unwrap_or("").to_string();
            ctime = meta["ctime"].as_i64().unwrap_or(0);
            mtime = meta["mtime"].as_i64().unwrap_or(0);
            size = meta["size"].as_i64().unwrap_or(0);
            if let Some(c) = meta["children"].as_array() {
                children = c
                    .iter()
                    .filter_map(|c| c.as_str().map(String::from))
                    .collect();
            }
        } else if path.is_empty() {
            path = id.strip_prefix('/').unwrap_or(id).to_string();
        }
        if path.is_empty() || id.starts_with("i:") || id.starts_with("ix:") || id.starts_with("ps:")
        {
            return Ok(None);
        }
        Ok(Some(Entry {
            id: id.to_string(),
            rev: doc["_rev"].as_str().unwrap_or("").to_string(),
            path,
            ctime,
            mtime,
            size,
            kind: kind.to_string(),
            children,
            deleted: doc["deleted"].as_bool().unwrap_or(false)
                || doc["_deleted"].as_bool().unwrap_or(false),
        }))
    }

    /// Every file of the vault, deleted ones included (with `deleted`), and the database's sequence to follow
    /// changes from.
    pub async fn list(&self) -> Result<(Vec<Entry>, String)> {
        let seq = self.get_json("").await?["update_seq"].clone();
        let mut out = Vec::new();
        // chunks ("h:...") are left out: every key below "h:" and every key above its range
        for range in [json!({"endkey": "h:"}), json!({"startkey": "h:\u{fff0}"})] {
            let mut q = vec![("include_docs", "true".to_string())];
            for (k, v) in range.as_object().unwrap() {
                q.push((k.as_str(), v.to_string()));
            }
            let qs: Vec<String> = q
                .iter()
                .map(|(k, v)| format!("{k}={}", urlencoding::encode(v)))
                .collect();
            let v = self
                .get_json(&format!("_all_docs?{}", qs.join("&")))
                .await?;
            for row in v["rows"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                match self.entry_of(&row["doc"]) {
                    Ok(Some(e)) => out.push(e),
                    Ok(None) => {}
                    Err(e) => tracing::warn!("obsidian: a vault document cannot be read: {e}"),
                }
            }
        }
        Ok((out, seq_string(&seq)))
    }

    /// Files changed since `since`, and the sequence to ask from next time. With `wait`, waits up to that many
    /// seconds for a change first (long polling).
    pub async fn changes(&self, since: &str, wait: Option<u64>) -> Result<(Vec<Entry>, String)> {
        let mut url = format!(
            "_changes?include_docs=true&since={}",
            urlencoding::encode(since)
        );
        if let Some(s) = wait {
            url.push_str(&format!("&feed=longpoll&timeout={}", s * 1000));
        }
        let v = self.get_json(&url).await?;
        let mut out = Vec::new();
        for row in v["results"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            if row["deleted"].as_bool() == Some(true) {
                // removed from the database (not LiveSync's own way of deleting): known only by its id
                let id = row["id"].as_str().unwrap_or("").to_string();
                if !id.starts_with("h:") {
                    out.push(Entry { id, rev: String::new(), path: String::new(), ctime: 0, mtime: 0, size: 0, kind: String::new(), children: vec![], deleted: true });
                }
                continue;
            }
            if let Ok(Some(e)) = self.entry_of(&row["doc"]) {
                out.push(e);
            }
        }
        Ok((out, seq_string(&v["last_seq"])))
    }

    async fn chunks(&self, ids: &[String]) -> Result<Vec<String>> {
        let missing: Vec<String> = {
            let cache = self.chunks.lock().unwrap();
            ids.iter()
                .filter(|i| !cache.contains_key(*i))
                .cloned()
                .collect()
        };
        if !missing.is_empty() {
            let v = self
                .post_json("_all_docs?include_docs=true", &json!({"keys": missing}))
                .await?;
            let mut got = HashMap::new();
            for row in v["rows"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                let doc = &row["doc"];
                let Some(id) = doc["_id"].as_str() else {
                    continue;
                };
                let mut data = doc["data"].as_str().unwrap_or("").to_string();
                if doc["e_"].as_bool() == Some(true) || data.starts_with(livesync::PREFIX_HKDF) {
                    let key = self.key.as_ref().ok_or_else(|| {
                        anyhow!("the vault is encrypted, and no passphrase is set")
                    })?;
                    data = livesync::decrypt(key, &data)?;
                }
                got.insert(id.to_string(), data);
            }
            self.chunks.lock().unwrap().extend(got);
        }
        let cache = self.chunks.lock().unwrap();
        ids.iter()
            .map(|i| {
                cache
                    .get(i)
                    .cloned()
                    .ok_or_else(|| anyhow!("a piece of the file is missing in the vault ({i})"))
            })
            .collect()
    }

    /// The content of a file.
    pub async fn read(&self, e: &Entry) -> Result<Vec<u8>> {
        let pieces = self.chunks(&e.children).await?;
        if e.kind == "plain" {
            return Ok(pieces.concat().into_bytes());
        }
        let mut out = Vec::new();
        for p in pieces {
            if p.starts_with('%') {
                bail!("{}: stored in an encoding of older LiveSync versions; open and save it in Obsidian once", e.path);
            }
            out.extend(b64().decode(p.trim())?);
        }
        Ok(out)
    }

    /// The current document of a path, if any.
    pub async fn find(&self, path: &str) -> Result<Option<Entry>> {
        let id = self.settings.document_id(path)?;
        match self.get_json(&id).await {
            Ok(doc) => self.entry_of(&doc),
            Err(e) if e.to_string().starts_with("404") => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn chunk_id(&self, piece: &str) -> String {
        let mut h = Sha256::new();
        if self.settings.encrypt {
            h.update(self.settings.passphrase.as_bytes());
            h.update([0u8]);
        }
        h.update(piece.as_bytes());
        let digest = hex::encode(h.finalize());
        // "h:" for chunks, "h:+" for encrypted ones, as LiveSync names them (the rest is ours: a hash of the piece)
        format!(
            "h:{}rmf{}",
            if self.settings.encrypt { "+" } else { "" },
            &digest[..32]
        )
    }

    /// Writes a file (made or replaced), whatever the vault holds there. `mtime` in milliseconds.
    #[cfg(test)]
    pub async fn write(&self, path: &str, data: &[u8], mtime: i64) -> Result<()> {
        self.write_over(path, data, mtime, Over::Any).await
    }

    /// Writes a file over what the writer knows to be there, and nothing else: with a file in the vault that the
    /// writer has not seen (an edit that arrived a moment ago), nothing is written and the error says so.
    pub async fn write_over(&self, path: &str, data: &[u8], mtime: i64, over: Over<'_>) -> Result<()> {
        let text = is_text(path);
        let pieces: Vec<String> = if text {
            split_text(&String::from_utf8_lossy(data), TEXT_CHUNK)
        } else if data.is_empty() {
            Vec::new()
        } else {
            data.chunks(BINARY_CHUNK).map(|c| b64().encode(c)).collect()
        };
        let mut children = Vec::new();
        let mut docs = Vec::new();
        for p in &pieces {
            let id = self.chunk_id(p);
            if !children.contains(&id) {
                let mut doc = json!({"_id": id, "type": "leaf", "data": p});
                if let Some(key) = &self.key {
                    doc["data"] = Value::String(livesync::encrypt(key, p));
                    doc["e_"] = Value::Bool(true);
                }
                docs.push(doc);
            }
            children.push(id);
        }
        if !docs.is_empty() {
            // a chunk that exists already has the same content: its conflict is ignored
            self.post_json("_bulk_docs", &json!({"docs": docs})).await?;
            let mut cache = self.chunks.lock().unwrap();
            for (id, p) in children.iter().zip(&pieces) {
                cache.insert(id.clone(), p.clone());
            }
        }
        let id = self.settings.document_id(path)?;
        let kind = if text { "plain" } else { "newnote" };
        for _ in 0..3 {
            let old = self.find(path).await?;
            over.check(path, old.as_ref())?;
            let ctime = old
                .as_ref()
                .filter(|o| !o.deleted)
                .map(|o| o.ctime)
                .unwrap_or(mtime);
            let mut doc = json!({"_id": id, "path": path, "children": children, "ctime": ctime, "mtime": mtime, "size": data.len(), "type": kind, "eden": {}});
            if let Some(o) = &old {
                doc["_rev"] = Value::String(o.rev.clone());
            }
            self.seal_meta(&mut doc)?;
            if self.put_json(&id, &doc).await?.is_some() {
                return Ok(());
            }
            // it changed between the look and the write: the next look says whether that is one the writer knows
        }
        bail!("{path}: the vault kept changing while it was being written")
    }

    /// With hidden paths, path, times, size and chunk list go into `path`, encrypted, as LiveSync stores them.
    fn seal_meta(&self, doc: &mut Value) -> Result<()> {
        let id = doc["_id"].as_str().unwrap_or("");
        if !id.starts_with(livesync::PREFIX_OBFUSCATED) {
            return Ok(());
        }
        let key = self
            .key
            .as_ref()
            .ok_or_else(|| anyhow!("hidden paths need the vault's passphrase"))?;
        let meta = json!({"path": doc["path"], "mtime": doc["mtime"], "ctime": doc["ctime"], "size": doc["size"], "children": doc["children"]});
        doc["path"] = Value::String(format!(
            "{PREFIX_META}{}",
            livesync::encrypt(key, &meta.to_string())
        ));
        doc["mtime"] = json!(0);
        doc["ctime"] = json!(0);
        doc["size"] = json!(0);
        doc["children"] = json!([]);
        Ok(())
    }

    /// Deletes a file as LiveSync does: the document stays, marked deleted.
    #[cfg(test)]
    pub async fn delete(&self, path: &str) -> Result<bool> {
        self.delete_over(path, Over::Any).await
    }

    /// Deletes a file as LiveSync does (the document stays, marked deleted), when it is the one the caller knows
    /// to be there: one that changed since is left.
    pub async fn delete_over(&self, path: &str, over: Over<'_>) -> Result<bool> {
        for _ in 0..3 {
            let Some(old) = self.find(path).await? else {
                return Ok(false);
            };
            if old.deleted {
                return Ok(false);
            }
            over.check(path, Some(&old))?;
            let now = chrono::Utc::now().timestamp_millis();
            let mut doc = json!({"_id": old.id, "_rev": old.rev, "path": old.path, "children": old.children, "ctime": old.ctime, "mtime": now, "size": old.size, "type": old.kind, "eden": {}, "deleted": true});
            self.seal_meta(&mut doc)?;
            if self.put_json(&old.id, &doc).await?.is_some() {
                return Ok(true);
            }
        }
        bail!("{path}: the vault kept changing while it was being deleted")
    }
}

/// What a writer knows of the file it is about to write over or delete.
#[derive(Clone, Copy, Debug)]
pub enum Over<'a> {
    /// nothing: whatever is there is replaced
    Any,
    /// the revision it read
    Rev(&'a str),
    /// that the vault has no file there
    Absent,
}

/// How the error of a write that found a newer file starts.
pub const CHANGED: &str = "changed in the vault a moment ago";

impl Over<'_> {
    pub fn check(&self, path: &str, now: Option<&Entry>) -> Result<()> {
        let there = now.filter(|e| !e.deleted);
        let same = match self {
            Over::Any => true,
            Over::Rev(rev) => there.is_some_and(|e| e.rev == *rev),
            Over::Absent => there.is_none(),
        };
        if !same {
            bail!("{path} {CHANGED}: it is left as it is there, and read again at the next pass");
        }
        Ok(())
    }
}

fn seq_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "0".into(),
        other => other.to_string(),
    }
}

/// Text in pieces of at most `max` characters, cut after a line break where there is one.
fn split_text(text: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut count = 0;
    for line in text.split_inclusive('\n') {
        for c in line.chars() {
            if count == max {
                out.push(std::mem::take(&mut cur));
                count = 0;
            }
            cur.push(c);
            count += 1;
        }
        if count > max / 2 {
            out.push(std::mem::take(&mut cur));
            count = 0;
        }
    }
    if !cur.is_empty() || out.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_vaults_are_refused() {
        assert!(check_version(&json!({"version": 12, "type": "versioninfo"})).is_ok());
        assert!(check_version(&json!({"version": 13, "used_features": ["nfc-path-identity-v1"]})).is_ok());
        assert!(check_version(&json!({"version": 14})).is_err());
        assert!(check_version(&json!({"version": 13, "used_features": ["something-new-v1"]})).unwrap_err().to_string().contains("something-new-v1"));
    }

    #[test]
    fn text_is_cut_at_lines_and_put_back_whole() {
        let text = "line one\n".repeat(300) + "end ✔";
        let pieces = split_text(&text, 1000);
        assert!(pieces.len() > 1 && pieces.iter().all(|p| p.chars().count() <= 1000));
        assert_eq!(pieces.concat(), text);
        assert_eq!(split_text("", 1000), [""]);
        assert!(
            is_text("a/b.md")
                && is_text("x.svg")
                && !is_text("x.pdf")
                && !is_text("rMObsidian settings.json")
        );
    }

    /// Against a CouchDB named in RM_TEST_COUCHDB (http://admin:admin@127.0.0.1:5984), with LiveSync's own code
    /// reading and writing the same database (tests/livesync/xcheck.sh): skipped when it is not set.
    #[tokio::test]
    #[ignore]
    async fn vault_against_couchdb() {
        let Ok(url) = std::env::var("RM_TEST_COUCHDB") else {
            return;
        };
        let db = std::env::var("RM_TEST_COUCHDB_DB").unwrap_or_else(|_| "vault".into());
        let (user, pass) = (
            std::env::var("RM_TEST_COUCHDB_USER").unwrap_or_else(|_| "admin".into()),
            std::env::var("RM_TEST_COUCHDB_PASSWORD").unwrap_or_else(|_| "admin".into()),
        );
        let s = Settings {
            couchdb_uri: url,
            couchdb_user: user,
            couchdb_password: pass,
            couchdb_dbname: db,
            encrypt: true,
            passphrase: "vault-pass".into(),
            use_path_obfuscation: true,
            e2ee_algorithm: "v2".into(),
            ..Default::default()
        };
        let v = Vault::open(s).await.unwrap();
        v.write(
            "From rmfakecloud/Note.md",
            "# From the server ✔\n".as_bytes(),
            1_700_000_000_000,
        )
        .await
        .unwrap();
        v.write(
            "From rmfakecloud/pic.bin",
            &[9, 8, 7, 6, 5],
            1_700_000_000_000,
        )
        .await
        .unwrap();
        let (files, _) = v.list().await.unwrap();
        let note = files
            .iter()
            .find(|e| e.path == "From rmfakecloud/Note.md")
            .unwrap();
        assert_eq!(
            v.read(note).await.unwrap(),
            "# From the server ✔\n".as_bytes()
        );
        // what LiveSync wrote, if the cross-check put it there
        if let Some(e) = files.iter().find(|e| e.path == "Notes/Hello.md") {
            assert_eq!(
                String::from_utf8(v.read(e).await.unwrap()).unwrap(),
                "# Hi\nfrom LiveSync ✔"
            );
        }
        if let Some(e) = files.iter().find(|e| e.path == "img.bin") {
            assert_eq!(v.read(e).await.unwrap(), [0, 1, 2, 3, 4, 5]);
        }
        // a deletion LiveSync made shows as deleted; one made here too
        if let Some(e) = files.iter().find(|e| e.path == "Gone.md") {
            assert!(e.deleted, "{e:?}");
        }
        assert!(v.delete("From rmfakecloud/pic.bin").await.unwrap());
        assert!(
            v.find("From rmfakecloud/pic.bin")
                .await
                .unwrap()
                .unwrap()
                .deleted
        );
        assert!(
            !v.delete("From rmfakecloud/pic.bin").await.unwrap(),
            "deleting twice changes nothing"
        );
        // the changes feed brings what changed since a sequence
        let (_, seq) = v.list().await.unwrap();
        v.write("From rmfakecloud/Later.md", b"later", 1_700_000_000_001)
            .await
            .unwrap();
        let (changed, _) = v.changes(&seq, None).await.unwrap();
        assert_eq!(
            changed.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(),
            ["From rmfakecloud/Later.md"]
        );
    }
}
