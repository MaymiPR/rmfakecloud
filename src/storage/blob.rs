//! Sync 1.5 blob storage: content addressed files plus the `root` pointer with its generation.
//!
//! The generation is derived from the size of `.root.history`: every root update appends one
//! 86 byte line (`<RFC3339 time> <64 hex hash>\n`).

use super::{file_stamp, tree, write_atomic, Storage};
use crate::config::STORAGE_EXPIRATION_MINUTES;
use crate::util::{crc_to_b64, sanitize};
use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::io::{Read, Write};

/// The largest blob read as an index to check its schema 3 name; a real index is far smaller.
const MAX_INDEX_CHECK: u64 = 64 << 20;

/// Whether the file at `path` holds what the blob name `id` says: its SHA-256, or for a schema 3 index the hash of
/// its rows' hashes. `None` when the name is not a hash (64 lowercase hex), so there is nothing to compare.
pub fn content_matches(id: &str, path: &Path) -> Result<Option<bool>> {
    use sha2::Digest;
    if id.len() != 64 || !id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Ok(None);
    }
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h)?;
    if hex::encode(h.finalize()) == id {
        return Ok(Some(true));
    }
    if std::fs::metadata(path)?.len() > MAX_INDEX_CHECK {
        return Ok(Some(false));
    }
    let data = std::fs::read(path)?;
    Ok(Some(match rmapi::sync::Index::parse(&data) {
        Ok(mut ix) if ix.schema == rmapi::sync::Schema::V3 => rmapi::sync::index::hash_of_hashes(&mut ix.entries).is_ok_and(|x| x == id),
        _ => false,
    }))
}
use std::path::{Path, PathBuf};

pub const ROOT_BLOB: &str = "root";
const HISTORY_FILE: &str = ".root.history";
const CACHED_TREE: &str = ".tree";
pub const READ_SCOPE: &str = "read";
pub const WRITE_SCOPE: &str = "write";
const HISTORY_LINE: i64 = 86;

#[derive(Debug, PartialEq)]
pub enum BlobError {
    NotFound,
    /// The root moved on; carries the current generation.
    WrongGeneration(i64),
}
impl std::fmt::Display for BlobError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BlobError::NotFound => write!(f, "not found"),
            BlobError::WrongGeneration(g) => write!(f, "wrong generation, current is {g}"),
        }
    }
}
impl std::error::Error for BlobError {}

#[derive(Debug)]
pub struct LoadedBlob {
    pub path: PathBuf,
    pub generation: i64,
    pub size: u64,
    /// `crc32c=<base64>`
    pub hash: String,
}

/// What a blob url's signature covers, so it is told from every other use of the key.
const URL_MAC_LABEL: &[u8] = b"rmfakecloud-rs signed blob url v2\0";

/// The HMAC over the label and the url parameters, each preceded by its length, so no two lists of parameters give
/// the same input.
fn url_mac(parts: &[&str], key: &[u8]) -> Result<Hmac<Sha256>> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).map_err(|e| anyhow!("{e}"))?;
    mac.update(URL_MAC_LABEL);
    mac.update(&(parts.len() as u64).to_be_bytes());
    for (i, s) in parts.iter().enumerate() {
        if s.is_empty() {
            bail!("index {i} is empty");
        }
        mac.update(&(s.len() as u64).to_be_bytes());
        mac.update(s.as_bytes());
    }
    Ok(mac)
}

/// HMAC over the url parameters, hex encoded.
pub fn sign_url_params(parts: &[&str], key: &[u8]) -> Result<String> {
    Ok(hex::encode(url_mac(parts, key)?.finalize().into_bytes()))
}

pub fn verify_url_params(parts: &[&str], exp: &str, signature: &str, key: &[u8]) -> Result<()> {
    let mac = url_mac(parts, key)?;
    let expiration: i64 = exp.parse()?;
    if expiration < Utc::now().timestamp() {
        bail!("expired");
    }
    let sig = hex::decode(signature).map_err(|_| anyhow!("wrong signature"))?;
    mac.verify_slice(&sig).map_err(|_| anyhow!("wrong signature"))
}

/// A user id that a signed url may carry: one path component that cleaning leaves as it is (dots stay, as in an
/// e-mail address).
pub fn is_url_uid(uid: &str) -> bool {
    crate::util::is_safe_component(uid) && crate::util::sanitize_uid(uid) == uid
}

/// A blob id that a signed url may carry: not empty, and with nothing that cleaning removes.
pub fn is_url_blob_id(id: &str) -> bool {
    !id.is_empty() && crate::util::sanitize(id) == id && !id.contains('\0')
}

pub fn file_crc32c(path: &Path) -> Result<u32> {
    let mut f = std::fs::File::open(path)?;
    let mut buf = vec![0u8; 1 << 16];
    let mut crc = 0u32;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        crc = crc32c::crc32c_append(crc, &buf[..n]);
    }
    Ok(crc)
}

impl Storage {
    pub(crate) fn blob_path(&self, uid: &str, id: &str) -> Result<PathBuf> {
        let id = sanitize(id);
        if id.is_empty() {
            bail!("empty blob id");
        }
        Ok(self.blob_dir(uid)?.join(id))
    }

    pub fn blob_url(&self, uid: &str, blob_id: &str, write: bool) -> Result<(String, DateTime<Utc>)> {
        let exp = Utc::now() + chrono::Duration::minutes(STORAGE_EXPIRATION_MINUTES);
        let str_exp = exp.timestamp().to_string();
        let scope = if write { WRITE_SCOPE } else { READ_SCOPE };
        if !is_url_uid(uid) || !is_url_blob_id(blob_id) {
            bail!("invalid id");
        }
        let signature = sign_url_params(&[uid, blob_id, &str_exp, scope], &self.cfg.jwt_secret_key)?;
        let e = urlencoding::encode;
        // parameter order is the Go url.Values order (sorted by key)
        let url = format!(
            "{}/blobstorage?blobid={}&exp={}&scope={}&signature={}&uid={}",
            self.cfg.storage_url,
            e(blob_id),
            str_exp,
            scope,
            signature,
            e(uid)
        );
        Ok((url, exp))
    }

    /// Where a blob lives on disk (whether or not it exists yet).
    pub fn blob_file(&self, uid: &str, id: &str) -> Result<PathBuf> {
        self.blob_path(uid, id)
    }

    pub fn blob_exists(&self, uid: &str, id: &str) -> bool {
        self.blob_path(uid, id).map(|p| p.is_file()).unwrap_or(false)
    }

    fn history_generation(&self, uid: &str) -> Result<i64> {
        let p = self.blob_dir(uid)?.join(HISTORY_FILE);
        Ok(std::fs::metadata(p).map(|m| m.len() as i64 / HISTORY_LINE).unwrap_or(0))
    }

    /// Current generation of the root, 0 when nothing was ever stored.
    pub fn root_generation(&self, uid: &str) -> Result<i64> {
        let lock = self.root_lock(uid);
        let _g = lock.lock().unwrap();
        self.history_generation(uid)
    }

    /// The root hash and its generation, read together; an empty hash when there is no root yet.
    pub fn read_root(&self, uid: &str) -> Result<(String, i64)> {
        let lock = self.root_lock(uid);
        let _g = lock.lock().unwrap();
        let generation = self.history_generation(uid)?;
        match self.read_blob(uid, ROOT_BLOB) {
            Ok(b) => Ok((String::from_utf8_lossy(&b).trim().to_string(), generation)),
            Err(e) if e.downcast_ref::<BlobError>() == Some(&BlobError::NotFound) => Ok((String::new(), generation)),
            Err(e) => Err(e),
        }
    }

    pub fn load_blob(&self, uid: &str, id: &str) -> Result<LoadedBlob> {
        let mut generation = 0;
        if id == ROOT_BLOB {
            generation = self.root_generation(uid)?;
        }
        let path = self.blob_path(uid, id)?;
        let meta = match std::fs::metadata(&path) {
            Ok(m) if m.is_file() => m,
            _ => return Err(BlobError::NotFound.into()),
        };
        // the root changes in place; every other blob is content addressed, and its crc is kept
        let crc = if id == ROOT_BLOB { file_crc32c(&path)? } else { self.blob_crc(uid, id, &path, &meta)? };
        Ok(LoadedBlob { path, generation, size: meta.len(), hash: format!("crc32c={}", crc_to_b64(crc)) })
    }

    pub fn read_blob(&self, uid: &str, id: &str) -> Result<Vec<u8>> {
        let path = self.blob_path(uid, id)?;
        match std::fs::read(&path) {
            Ok(b) => Ok(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(BlobError::NotFound.into()),
            Err(e) => Err(e.into()),
        }
    }

    /// Stores a (non root) blob from memory.
    pub fn store_blob(&self, uid: &str, id: &str, data: &[u8]) -> Result<()> {
        if id == ROOT_BLOB {
            bail!("the root needs a generation");
        }
        std::fs::create_dir_all(self.blob_dir(uid)?)?;
        let p = self.blob_path(uid, id)?;
        write_atomic(&p, data)?;
        self.remember_crc(uid, id, &p, crc32c::crc32c(data));
        self.mirrored(&p);
        Ok(())
    }

    /// Whether the blob named `id` is already stored with the content its name says; such a blob is kept, never
    /// replaced by an upload.
    pub fn blob_verifies(&self, uid: &str, id: &str) -> bool {
        self.blob_path(uid, id).is_ok_and(|p| p.is_file() && content_matches(id, &p).unwrap_or(None) == Some(true))
    }

    /// Stores a (non root) blob by moving an uploaded temp file in place.
    pub fn store_blob_file(&self, uid: &str, id: &str, tmp: &Path) -> Result<()> {
        self.store_blob_file_crc(uid, id, tmp, None)
    }

    /// The same, with the crc32c of the file when the caller computed it while writing it.
    pub fn store_blob_file_crc(&self, uid: &str, id: &str, tmp: &Path, crc: Option<u32>) -> Result<()> {
        if id == ROOT_BLOB {
            bail!("the root needs a generation");
        }
        let p = self.blob_path(uid, id)?;
        // on disk before it has its name: a root names it only after this, so a power cut cannot leave a root that
        // names a short blob (the server's own blobs are written the same way, by write_atomic)
        std::fs::OpenOptions::new().write(true).open(tmp)?.sync_data()?;
        move_file(tmp, &p)?;
        if let Some(crc) = crc {
            self.remember_crc(uid, id, &p, crc);
        }
        self.mirrored(&p);
        Ok(())
    }

    /// Compare-and-set of the root hash. `last_gen` is the generation the client based its change on.
    /// Returns the new generation, or `BlobError::WrongGeneration` when somebody else synced in between.
    pub fn store_root(&self, uid: &str, root_hash: &[u8], last_gen: i64) -> Result<i64> {
        let lock = self.root_lock(uid);
        let _g = lock.lock().unwrap();
        let dir = self.blob_dir(uid)?;
        std::fs::create_dir_all(&dir)?;
        let history_path = dir.join(HISTORY_FILE);
        // read access as well: on Windows, locking a handle opened only for appending is refused (os error 5)
        let mut hist = std::fs::OpenOptions::new().read(true).append(true).create(true).open(&history_path)?;
        // cross process lock, other tools (and the Go server) lock the history file too
        hist.lock()?;
        let current = hist.metadata()?.len() as i64 / HISTORY_LINE;
        let root_path = dir.join(ROOT_BLOB);
        if current != last_gen && current > 0 && root_path.exists() {
            tracing::warn!("wrong generation, currentGen {current}, lastGen {last_gen}");
            return Err(BlobError::WrongGeneration(current).into());
        }
        let mut line = Vec::with_capacity(HISTORY_LINE as usize);
        line.extend_from_slice(Utc::now().format("%Y-%m-%dT%H:%M:%SZ ").to_string().as_bytes());
        line.extend_from_slice(root_hash);
        line.push(b'\n');
        hist.write_all(&line)?;
        hist.sync_data().ok();
        let generation = hist.metadata()?.len() as i64 / HISTORY_LINE;
        write_atomic(&root_path, root_hash)?;
        self.mirrored(&root_path);
        self.mirrored(&history_path);
        Ok(generation)
    }

    pub fn blobs<'a>(&'a self, uid: &'a str) -> UserBlobs<'a> {
        UserBlobs { st: self, uid }
    }

    fn tree_cache_path(&self, uid: &str) -> Result<PathBuf> {
        Ok(self.user_path(uid)?.join(CACHED_TREE))
    }

    /// The user's tree, refreshed from the blobs when the root changed. It is kept in memory, and read from `.tree`
    /// again only when that file is not the one last read or written here.
    pub fn cached_tree(&self, uid: &str) -> Result<tree::HashTree> {
        let cache = self.tree_cache_path(uid)?;
        // one refresh at a time per user: after a commit every reader finds the cache behind and would save it
        let lock = self.tree_lock(uid);
        let mut kept = lock.lock().unwrap();
        let stamp = file_stamp(&cache);
        let mut t = match kept.take() {
            Some((s, t)) if Some(s) == stamp => t,
            _ => tree::HashTree::load(&cache),
        };
        t.schema_version = self.cfg.hash_schema_version.clone();
        let stamp = if t.mirror(&self.blobs(uid))? {
            t.save(&cache)?;
            file_stamp(&cache)
        } else {
            stamp
        };
        if let Some(s) = stamp {
            *kept = Some((s, t.clone()));
        }
        Ok(t)
    }

}

/// One user's view of the blob store.
pub struct UserBlobs<'a> {
    pub st: &'a Storage,
    pub uid: &'a str,
}

impl UserBlobs<'_> {
    /// (root hash, generation); an empty hash when there is no root yet.
    pub fn root_index(&self) -> Result<(String, i64)> {
        self.st.read_root(self.uid)
    }
    pub fn read(&self, hash: &str) -> Result<Vec<u8>> {
        self.st.read_blob(self.uid, hash)
    }
}

#[cfg(test)]
mod tests {
    use super::super::testutil::storage;
    use super::*;

    fn wrong_gen(r: Result<i64>) -> Option<i64> {
        match r.unwrap_err().downcast_ref::<BlobError>() {
            Some(BlobError::WrongGeneration(g)) => Some(*g),
            _ => None,
        }
    }

    #[test]
    fn root_generation_cas() {
        let (_d, s) = storage();
        let h1 = "a".repeat(64);
        let h2 = "b".repeat(64);
        assert_eq!(s.root_generation("u").unwrap(), 0);
        // first write: any generation is accepted, even a stale non-zero one
        assert_eq!(s.store_root("u", h1.as_bytes(), 0).unwrap(), 1);
        assert_eq!(wrong_gen(s.store_root("u", h2.as_bytes(), 0)), Some(1));
        assert_eq!(wrong_gen(s.store_root("u", h2.as_bytes(), 5)), Some(1));
        assert_eq!(s.store_root("u", h2.as_bytes(), 1).unwrap(), 2);
        let b = s.load_blob("u", ROOT_BLOB).unwrap();
        assert_eq!(b.generation, 2);
        assert_eq!(std::fs::read_to_string(b.path).unwrap(), h2);
        let hist = std::fs::read_to_string(s.blob_dir("u").unwrap().join(HISTORY_FILE)).unwrap();
        assert_eq!(hist.len(), 172);
        assert!(hist.lines().all(|l| l.len() == 85 && l.split(' ').count() == 2));
    }

    #[test]
    fn history_exists_but_root_missing_accepts_generation_zero() {
        // upstream #429: a root that vanished must not lock the account out
        let (_d, s) = storage();
        s.store_root("u", "a".repeat(64).as_bytes(), 0).unwrap();
        std::fs::remove_file(s.blob_dir("u").unwrap().join(ROOT_BLOB)).unwrap();
        assert_eq!(s.store_root("u", "c".repeat(64).as_bytes(), 0).unwrap(), 2);
    }

    #[test]
    fn blobs_and_crc() {
        let (_d, s) = storage();
        s.store_blob("u", "abc", b"123456789").unwrap();
        let b = s.load_blob("u", "abc").unwrap();
        assert_eq!((b.size, b.hash.as_str(), b.generation), (9, "crc32c=4waSgw==", 0));
        assert!(s.blob_exists("u", "abc"));
        assert!(!s.blob_exists("u", "nope"));
        assert_eq!(s.load_blob("u", "nope").unwrap_err().downcast_ref::<BlobError>(), Some(&BlobError::NotFound));
        // path separators are stripped from blob ids, nothing escapes the sync dir
        s.store_blob("u", "../../x", b"1").unwrap();
        assert!(s.blob_dir("u").unwrap().join("x").exists());
        assert!(s.store_blob("u", "..", b"1").is_err());
    }

    #[test]
    fn signed_urls() {
        let key = b"key";
        let exp = (Utc::now().timestamp() + 60).to_string();
        let sig = sign_url_params(&["u", "b", &exp, "read"], key).unwrap();
        assert!(verify_url_params(&["u", "b", &exp, "read"], &exp, &sig, key).is_ok());
        assert!(verify_url_params(&["u", "b", &exp, "write"], &exp, &sig, key).is_err());
        assert!(verify_url_params(&["u", "b", "1", "read"], "1", &sig, key).is_err());
        assert!(sign_url_params(&["u", "", &exp, "read"], key).is_err());
        assert_eq!(sign_url_params(&["u", "b", "100", "read"], key).unwrap().len(), 64);
        // the fields are told apart: moving a character from one field to the next changes the signature
        assert_ne!(sign_url_params(&["ab", "c", "100", "read"], key).unwrap(), sign_url_params(&["a", "bc", "100", "read"], key).unwrap());
        assert!(verify_url_params(&["a", "bc", &exp, "read"], &exp, &sign_url_params(&["ab", "c", &exp, "read"], key).unwrap(), key).is_err());
    }
}

/// Moves a file; when the two places are on different disks (a temp folder outside a Docker volume, say), where a
/// rename can not go, it is copied and the original removed.
pub fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            let tmp = to.with_extension("moving");
            std::fs::copy(from, &tmp)?;
            std::fs::rename(&tmp, to)?;
            std::fs::remove_file(from)
        }
        other => other,
    }
}

#[cfg(test)]
mod move_tests {
    #[test]
    fn a_move_leaves_one_file() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::write(&a, b"pdf").unwrap();
        super::move_file(&a, &b).unwrap();
        assert!(!a.exists() && std::fs::read(&b).unwrap() == b"pdf");
        // across disks (os error 18) it copies: the same file is left either way, which this shows where /dev/shm is
        // its own disk
        let shm = std::path::Path::new("/dev/shm");
        if shm.is_dir() {
            let far = shm.join(format!("rmfakecloud-move-{}", std::process::id()));
            std::fs::write(&far, b"far").unwrap();
            super::move_file(&far, &b).unwrap();
            assert!(!far.exists() && std::fs::read(&b).unwrap() == b"far");
        }
    }
}
