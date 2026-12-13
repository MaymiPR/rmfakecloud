//! The vault as Self-hosted LiveSync keeps it in CouchDB: how its documents are named and encrypted.
//!
//! Follows livesync-commonlib (vrtmrz/livesync-commonlib) and the octagonal-wheels library it uses:
//! - content and metadata are encrypted with AES-256-GCM under a key derived from the passphrase: PBKDF2-SHA256
//!   (310,000 rounds, the vault's salt from `_local/obsidian_livesync_sync_parameters`) gives a master key, and
//!   HKDF-SHA256 with a fresh 32-byte salt per message gives the key of that message. A message is `%=` and the
//!   base64 of iv (12) | HKDF salt (32) | ciphertext and tag.
//! - a setup URI carries its own PBKDF2 salt: `%$` and the base64 of PBKDF2 salt (32) | iv | HKDF salt | ciphertext.
//! - with path obfuscation, a note's document id is `f:` and a hash of its path, and its path, times, size and
//!   chunk list travel encrypted in `path`, after `/\:`.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::{anyhow, bail, Result};
use base64::Engine;
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

const PBKDF2_ROUNDS: u32 = 310_000;
const IV_LEN: usize = 12;
const SALT_LEN: usize = 32;
/// Encrypted with the vault's salt.
pub const PREFIX_HKDF: &str = "%=";
/// Encrypted with a salt of its own, carried in front (setup URIs).
pub const PREFIX_SALTED: &str = "%$";
/// An encrypted path and metadata in a note's `path`.
pub const PREFIX_META: &str = "/\\:";
/// The document id of a note whose path is hidden.
pub const PREFIX_OBFUSCATED: &str = "f:";
/// How a setup URI starts.
pub const SETUP_URI_BASE: &str = "obsidian://setuplivesync?settings=";

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

/// The master key of a passphrase and salt: slow on purpose, so it is made once per vault.
pub fn master_key(passphrase: &str, pbkdf2_salt: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(passphrase.as_bytes(), pbkdf2_salt, PBKDF2_ROUNDS, &mut out);
    out
}

fn message_key(master: &[u8; 32], hkdf_salt: &[u8]) -> [u8; 32] {
    let hk = hkdf::Hkdf::<Sha256>::new(Some(hkdf_salt), master);
    let mut key = [0u8; 32];
    hk.expand(&[], &mut key).expect("32 bytes is a valid HKDF length");
    key
}

fn seal(master: &[u8; 32], plain: &[u8]) -> Vec<u8> {
    let (mut iv, mut salt) = ([0u8; IV_LEN], [0u8; SALT_LEN]);
    rand::thread_rng().fill_bytes(&mut iv);
    rand::thread_rng().fill_bytes(&mut salt);
    let cipher = Aes256Gcm::new_from_slice(&message_key(master, &salt)).expect("a 32-byte key");
    let sealed = cipher.encrypt(Nonce::from_slice(&iv), plain).expect("AES-GCM encrypts any length");
    [&iv[..], &salt[..], &sealed[..]].concat()
}

fn open(master: &[u8; 32], data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < IV_LEN + SALT_LEN {
        bail!("encrypted data is too short");
    }
    let (iv, rest) = data.split_at(IV_LEN);
    let (salt, sealed) = rest.split_at(SALT_LEN);
    let cipher = Aes256Gcm::new_from_slice(&message_key(master, salt)).expect("a 32-byte key");
    cipher.decrypt(Nonce::from_slice(iv), sealed).map_err(|_| anyhow!("cannot decrypt: wrong passphrase, or damaged data"))
}

/// Encrypts text as LiveSync does for chunks and metadata (`%=`...).
pub fn encrypt(master: &[u8; 32], text: &str) -> String {
    format!("{PREFIX_HKDF}{}", b64().encode(seal(master, text.as_bytes())))
}

/// Decrypts what [`encrypt`] made, or LiveSync.
pub fn decrypt(master: &[u8; 32], text: &str) -> Result<String> {
    let body = text.strip_prefix(PREFIX_HKDF).ok_or_else(|| anyhow!("not encrypted with the vault's key"))?;
    let data = b64().decode(body.trim())?;
    Ok(String::from_utf8(open(master, &data)?)?)
}

/// Decrypts text that carries its own salt (`%$`...), as in a setup URI.
pub fn decrypt_salted(passphrase: &str, text: &str) -> Result<String> {
    let body = text.strip_prefix(PREFIX_SALTED).ok_or_else(|| anyhow!("not salted encrypted text"))?;
    let data = b64().decode(body.trim())?;
    if data.len() < SALT_LEN {
        bail!("encrypted data is too short");
    }
    let (salt, rest) = data.split_at(SALT_LEN);
    Ok(String::from_utf8(open(&master_key(passphrase, salt), rest)?)?)
}

fn sha256_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

/// What the server needs of a vault's LiveSync settings, as in its setup URI (other settings are ignored).
#[derive(Clone, Debug, Default, Deserialize, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    #[serde(rename = "couchDB_URI")]
    pub couchdb_uri: String,
    #[serde(rename = "couchDB_USER")]
    pub couchdb_user: String,
    #[serde(rename = "couchDB_PASSWORD")]
    pub couchdb_password: String,
    #[serde(rename = "couchDB_DBNAME")]
    pub couchdb_dbname: String,
    /// end-to-end encryption on
    pub encrypt: bool,
    pub passphrase: String,
    pub use_path_obfuscation: bool,
    /// "v1", "v2" (HKDF, the default), "forceV1"
    #[serde(rename = "E2EEAlgorithm")]
    pub e2ee_algorithm: String,
    pub handle_filename_case_sensitive: bool,
    pub id_derivation_version: u32,
    pub id_derivation_key: String,
    pub path_normalization_version: Option<u32>,
    pub custom_chunk_size: Option<f64>,
}

impl Settings {
    /// The settings in a setup URI (`obsidian://setuplivesync?settings=...`), opened with its passphrase.
    pub fn from_setup_uri(uri: &str, passphrase: &str) -> Result<Settings> {
        let raw = uri.trim().strip_prefix(SETUP_URI_BASE).ok_or_else(|| anyhow!("this is not a LiveSync setup URI: it starts with {SETUP_URI_BASE}"))?;
        let encrypted = urlencoding::decode(raw)?.into_owned();
        if !encrypted.starts_with(PREFIX_SALTED) {
            bail!("this setup URI is of an older LiveSync; make a new one in LiveSync's settings");
        }
        let json = decrypt_salted(passphrase, &encrypted).map_err(|_| anyhow!("the setup URI's passphrase does not open it"))?;
        let s: Settings = serde_json::from_str(&json).map_err(|_| anyhow!("the setup URI holds no settings this server can read"))?;
        if s.couchdb_uri.is_empty() || s.couchdb_dbname.is_empty() {
            bail!("the setup URI names no CouchDB database: LiveSync must be set up with CouchDB");
        }
        if s.encrypt && !s.e2ee_algorithm.is_empty() && s.e2ee_algorithm != "v2" {
            bail!("the vault uses LiveSync's old encryption ({}); switch it to the current one (V2) in LiveSync", s.e2ee_algorithm);
        }
        Ok(s)
    }

    /// The passphrase that hides paths, when they are hidden.
    fn obfuscation(&self) -> Option<&str> {
        (self.encrypt && self.use_path_obfuscation && !self.passphrase.is_empty()).then_some(self.passphrase.as_str())
    }

    /// The document id LiveSync gives a note at `path` (a vault path such as `reMarkable/Trip.md`).
    pub fn document_id(&self, path: &str) -> Result<String> {
        let mut path: String = if self.path_normalization_version.unwrap_or(0) == 1 { path.nfc().collect() } else { path.to_string() };
        if !self.handle_filename_case_sensitive {
            path = path.to_lowercase();
        }
        let Some(secret) = self.obfuscation() else {
            return Ok(if path.starts_with('_') { format!("/{path}") } else { path });
        };
        let hash = if self.id_derivation_version == 1 {
            let key = hex::decode(&self.id_derivation_key).map_err(|_| anyhow!("the vault's id key is not valid"))?;
            let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&key).expect("HMAC takes any key length");
            mac.update(format!("self-hosted-livesync:id-v1:document\0{path}").as_bytes());
            hex::encode(mac.finalize().into_bytes())
        } else if self.id_derivation_version == 0 {
            sha256_hex(&format!("{}:{path}", sha256_hex(secret)))
        } else {
            bail!("the vault uses a kind of document id this server does not know ({})", self.id_derivation_version)
        };
        Ok(format!("{PREFIX_OBFUSCATED}{hash}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // made with octagonal-wheels 0.1.57 (the library LiveSync uses): hkdf.encrypt and encryptWithEphemeralSalt
    const PASS: &str = "test-passphrase ✔ 𠮷";
    const SALT: &str = "AQgPFh0kKzI5QEdOVVxjanF4f4aNlJuiqbC3vsXM09o=";
    const CHUNK: &str = "%=rplskgsdls0DS8nmQOgX38OsSD5LjqH9JiCIukoynW5hMQOp0tAEHVL/CJb8iDNM2RFgd1a3v/uKhyy3iHAOyiZ11C4PmbVCMU5STxeOlM55o1VTGeXwuGKgOw==";
    const SALTED: &str = "%$VnVRz/OdzE/QtkjSAliLB0FHTh8k0buCP0l53LKQXl8CCb+aORuQw9hWwQ4zGc/7JuMA47OeBXHwKwG3D82mmynENmTAAEt6NWZi7AXq/RB0BWwPxZM953N6jPI29v1MXQiFPkEe9Eez+b8CEuPh0hvhku/oiW/pLrlf/qntNY10jWsVbfAWIwgxxxJW92gKat1uxHXCcZc=";

    fn key() -> [u8; 32] {
        master_key(PASS, &b64().decode(SALT).unwrap())
    }

    #[test]
    fn opens_what_livesync_encrypted() {
        assert_eq!(decrypt(&key(), CHUNK).unwrap(), "# Meeting\nBuy milk ✔️ 𠮷\n");
        assert!(decrypt(&master_key("wrong", &b64().decode(SALT).unwrap()), CHUNK).is_err());
        assert_eq!(decrypt_salted("setup-pass", SALTED).unwrap(), r#"{"couchDB_URI":"https://couch.example.com","passphrase":"x"}"#);
    }

    #[test]
    fn encrypts_as_livesync_does() {
        let k = key();
        let e = encrypt(&k, "a note ✔");
        assert!(e.starts_with("%="));
        // iv, salt and a 16-byte tag around the text
        assert_eq!(b64().decode(&e[2..]).unwrap().len(), 12 + 32 + "a note ✔".len() + 16);
        assert_eq!(decrypt(&k, &e).unwrap(), "a note ✔");
        assert_ne!(encrypt(&k, "a note ✔"), e, "every message gets a salt of its own");
    }

    #[test]
    fn document_ids() {
        let plain = Settings::default();
        assert_eq!(plain.document_id("Notes/Trip.md").unwrap(), "notes/trip.md");
        assert_eq!(plain.document_id("_hidden.md").unwrap(), "/_hidden.md");
        let s = Settings { handle_filename_case_sensitive: true, ..Default::default() };
        assert_eq!(s.document_id("Notes/Trip.md").unwrap(), "Notes/Trip.md");
        // hidden paths: f: and sha256(sha256(passphrase) + ":" + path), as livesync-commonlib's path2id_base
        let hidden = Settings { encrypt: true, use_path_obfuscation: true, passphrase: "pass".into(), handle_filename_case_sensitive: true, ..Default::default() };
        assert_eq!(hidden.document_id("A.md").unwrap(), "f:8a9e98693564c8394f89c3768f01f78bc4d45929920d750f20f9a02d9dffcc62");
        // as LiveSync's default (pathNormalizationVersion 0) the path is taken as written; with version 1 the same
        // note written in another Unicode form is the same note
        assert_ne!(hidden.document_id("Cafe\u{301}.md").unwrap(), hidden.document_id("Café.md").unwrap());
        let nfc = Settings { path_normalization_version: Some(1), ..hidden.clone() };
        assert_eq!(nfc.document_id("Cafe\u{301}.md").unwrap(), nfc.document_id("Café.md").unwrap());
        // the keyed ids of newer vaults: HMAC-SHA256 with the vault's id key; case folded unless told otherwise
        let keyed = Settings { id_derivation_version: 1, id_derivation_key: "ab".repeat(32), handle_filename_case_sensitive: false, ..hidden };
        assert_eq!(keyed.document_id("A.md").unwrap(), "f:6b677d88642855cbe72187b99e5978951d8ebedd36aa3780bf79e1e9ec95b326");
    }

    /// A setup URI made with LiveSync's library, and its settings.
    const URI: &str = "obsidian://setuplivesync?settings=%25%24sufxGDdq%2FQXFATm5Og%2B2P13eLEZ01lVSNy6masEr0GVlbWhu8xLRFdxLRbDd4ttJb3%2BgA1uDRYOG9qXlNTsP5%2FUxg3%2BC5a5ALa1XjRZui3mKhRVZIRi4Dtb%2BvraE1xFBYlOWK9%2BYtb2zrzYM%2BClufCaz88sFc1JLB%2BVBMZGvpMID2lGR1vQLFYF3o5PaFyyuIFAG6iz5gd%2B%2FPREoTSVn0fDWIRBJ47fJGquwMaHwaQ%2B2ZzpY%2BqkFkA4rot8BVcWXcwYUZkTG3Un7t5JNCIeXFN0hfVx7ooXqKCVYlktKXfocx0fbQ7fjXc1U3QdK6hUhj%2B3j7Y7oovUUEZhBgLpxT73tmOuBAv5MWO4PqzVYO3xlYDA%2BDir%2FAqd6ZCKDiJztLq3%2BibnwXPnclCjkbFtiN5bSlVeyQ02HbfRRsQ5Up7Zc8EIAbTsbmRCvU1keE%2FJuon2FO35fn5VKkR3y3BmRD2sA%2FjM6Kl3zTculE02eh771WF6kBp19CHdw";

    #[test]
    fn setup_uris() {
        let s = Settings::from_setup_uri(URI, "uri-pass").unwrap();
        assert_eq!((s.couchdb_uri.as_str(), s.couchdb_user.as_str(), s.couchdb_password.as_str(), s.couchdb_dbname.as_str()), ("https://couch.example.com", "obsidian", "CHANGE_ME", "vault"));
        assert!(s.encrypt && s.use_path_obfuscation && !s.handle_filename_case_sensitive);
        assert_eq!((s.passphrase.as_str(), s.e2ee_algorithm.as_str(), s.custom_chunk_size), ("vault-pass", "v2", Some(60.0)));
        assert!(Settings::from_setup_uri("https://example.com", "x").unwrap_err().to_string().contains("not a LiveSync setup URI"));
        let uri = format!("{SETUP_URI_BASE}{}", urlencoding::encode(SALTED));
        // the vector holds no database name: refused with the reason
        assert!(Settings::from_setup_uri(&uri, "setup-pass").unwrap_err().to_string().contains("CouchDB"));
        assert!(Settings::from_setup_uri(&uri, "wrong").unwrap_err().to_string().contains("passphrase"));
    }
}
