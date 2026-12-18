//! User model. Profiles are YAML files (`users/<id>/.userprofile`) in the same layout the Go server writes.

use anyhow::{anyhow, bail, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use chrono::{DateTime, FixedOffset, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

// Argon2id with 19 MiB and two passes (OWASP's first choice); the Go server's 3 MiB and five passes are still read,
// and a password stored with them is stored again with these at its next sign-in.
const ARGON_TIME: u32 = 2;
const ARGON_MEMORY: u32 = 19 * 1024;
const ARGON_THREADS: u32 = 1;
const ARGON_KEYLEN: usize = 32;

fn zero_time() -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339("0001-01-01T00:00:00Z").unwrap()
}
fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct User {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub email: String,
    #[serde(rename = "emailverified", default)]
    pub email_verified: bool,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(rename = "givenname", default)]
    pub given_name: String,
    #[serde(rename = "familyname", default)]
    pub family_name: String,
    #[serde(rename = "createdat", default = "zero_time")]
    pub created_at: DateTime<FixedOffset>,
    #[serde(rename = "updatedat", default = "zero_time")]
    pub updated_at: DateTime<FixedOffset>,
    #[serde(rename = "isadmin", default)]
    pub is_admin: bool,
    #[serde(default)]
    pub sync15: bool,
    #[serde(rename = "additionalscopes", default, deserialize_with = "crate::util::null_default")]
    pub additional_scopes: Vec<String>,
    #[serde(default, deserialize_with = "crate::util::null_default")]
    pub integrations: Vec<IntegrationConfig>,
    /// Device id -> when it was unpaired. Device tokens issued up to then are rejected (upstream PR #517).
    #[serde(rename = "revokeddevices", default, deserialize_with = "crate::util::null_default", skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub revoked_devices: std::collections::BTreeMap<String, DateTime<FixedOffset>>,
    /// Web ui sessions issued up to then are refused: set when the password changes or the account stops being an
    /// administrator.
    #[serde(rename = "sessionsvalidafter", default, skip_serializing_if = "Option::is_none")]
    pub sessions_valid_after: Option<DateTime<FixedOffset>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct IntegrationConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub username: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub address: String,
    #[serde(rename = "activetransfers", default, skip_serializing_if = "is_false")]
    pub active_transfers: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub insecure: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub accesstoken: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub endpoint: String,
    /// Dropbox, Google Drive and OneDrive: the long-lived token the provider gave when the account was connected
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub refreshtoken: String,
    /// Slack: the channel pages are posted to
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub channel: String,
    /// NAS (SMB): the share's name; `address` is the NAS, `path` the folder in the share
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub share: String,
}

impl IntegrationConfig {
    /// JSON as the web ui expects it (the Go struct has no json tags, so the field names are capitalized).
    pub fn to_ui_json(&self) -> Value {
        // passwords and tokens stay on the server: the web ui only learns whether one is set
        let cloud = crate::integrations::cloud::Kind::of(&self.provider).is_some();
        let mut v = json!({
            "ID": self.id, "Provider": self.provider, "Name": self.name, "Username": self.username,
            "Password": "", "PasswordSet": !self.password.is_empty(), "Address": self.address,
            "ActiveTransfers": self.active_transfers, "Insecure": self.insecure, "Accesstoken": "", "Path": self.path,
            "Endpoint": self.endpoint,
        });
        if !cloud {
            v["AccesstokenSet"] = (!self.accesstoken.is_empty()).into();
        }
        // the fields of the kinds the Go server does not have, only for them (its answers stay the same for the others)
        if cloud {
            v["Connected"] = (!self.refreshtoken.is_empty() || !self.accesstoken.is_empty()).into();
        }
        if self.provider == crate::integrations::SLACK {
            v["Channel"] = self.channel.clone().into();
        }
        if self.provider == crate::smb::PROVIDER {
            v["Share"] = self.share.clone().into();
            v["Check"] = serde_json::to_value(crate::smb::last_check(&self.id)).unwrap_or_default();
        }
        v
    }

    /// What the web ui saves over this one: a password or token it leaves empty is the saved one, since the page
    /// never has it (only for the same kind of integration).
    /// An empty password or token keeps the saved one, but only for the same place: a NAS's host, share and user, or
    /// another kind's address, user and endpoint. With one of them changed an empty secret is refused, so a saved one
    /// never goes to a server it was not typed for.
    pub fn keep_secrets_of(&mut self, saved: &IntegrationConfig) -> std::result::Result<(), &'static str> {
        const AGAIN: &str = "the address, share or user changed: type the password or token again";
        let needs = (self.password.is_empty() && !saved.password.is_empty()) || (self.accesstoken.is_empty() && !saved.accesstoken.is_empty());
        if !needs {
            return Ok(());
        }
        let same = self.provider == saved.provider
            && if self.provider == crate::integrations::SMB {
                crate::smb::saved_password(&self.address, &self.share, &self.username, saved).is_ok()
            } else {
                self.address.trim() == saved.address.trim() && self.username.trim() == saved.username.trim() && self.endpoint.trim() == saved.endpoint.trim()
            };
        if !same {
            return Err(AGAIN);
        }
        if self.password.is_empty() {
            self.password = saved.password.clone();
        }
        if self.accesstoken.is_empty() {
            self.accesstoken = saved.accesstoken.clone();
        }
        Ok(())
    }

    /// The ui posts lower case keys, Go matched them case-insensitively.
    pub fn from_ui_json(v: Value) -> Result<Self> {
        Ok(serde_json::from_value(crate::util::lowercase_keys(v))?)
    }
}

pub fn gen_password() -> String {
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUV";
    (0..16).map(|_| ALPHABET[(rand::random::<u8>() & 31) as usize] as char).collect()
}

fn argon(raw: &str, salt: &[u8], memory: u32, time: u32, threads: u32, keylen: usize) -> Result<Vec<u8>> {
    let params = Params::new(memory, time, threads, Some(keylen)).map_err(|e| anyhow!("argon2 params: {e}"))?;
    let mut out = vec![0u8; keylen];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(raw.as_bytes(), salt, &mut out)
        .map_err(|e| anyhow!("argon2: {e}"))?;
    Ok(out)
}

/// A password stored as the Go server stores it (3 MiB, five passes, four lanes): for the tests of the rehash.
#[cfg(test)]
pub fn go_hash(raw: &str) -> String {
    let salt: [u8; 16] = rand::random();
    let hash = argon(raw, &salt, 3 * 1024, 5, 4, ARGON_KEYLEN).unwrap();
    let e = base64::engine::general_purpose::STANDARD_NO_PAD;
    format!("$argon2id$v=19$m=3072,t=5,p=4${}${}", e.encode(salt), e.encode(hash))
}

pub fn hash_password(raw: &str) -> Result<String> {
    let salt: [u8; 16] = rand::random();
    let hash = argon(raw, &salt, ARGON_MEMORY, ARGON_TIME, ARGON_THREADS, ARGON_KEYLEN)?;
    let e = base64::engine::general_purpose::STANDARD_NO_PAD;
    Ok(format!("$argon2id$v=19$m={ARGON_MEMORY},t={ARGON_TIME},p={ARGON_THREADS}${}${}", e.encode(salt), e.encode(hash)))
}

pub fn sanitize_email(email: &str) -> String {
    // Go: regexp "[^a-zA-Z0-9.@-_]+" (the range @-_ also lets through A-Z [ \ ] ^)
    email.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.' || ('@'..='_').contains(c)).collect()
}

impl User {
    pub fn new(user_id: &str, raw_password: &str) -> Result<User> {
        let id = sanitize_email(user_id);
        let now = Utc::now().fixed_offset();
        Ok(User {
            id: id.clone(),
            email: id,
            email_verified: true,
            password: hash_password(raw_password)?,
            name: String::new(),
            nickname: String::new(),
            given_name: String::new(),
            family_name: String::new(),
            created_at: now,
            updated_at: now,
            is_admin: false,
            sync15: true,
            additional_scopes: vec![],
            integrations: vec![],
            revoked_devices: Default::default(),
            sessions_valid_after: None,
        })
    }

    /// Ends every web ui session issued until now.
    pub fn end_sessions(&mut self) {
        self.sessions_valid_after = Some(Utc::now().fixed_offset());
    }

    /// Whether a web ui session issued at `issued_at` (seconds) is still good.
    pub fn session_valid(&self, issued_at: i64) -> bool {
        self.sessions_valid_after.is_none_or(|t| issued_at > t.timestamp())
    }

    /// The issue time for a new web ui session: now, and after the last cut-off even within its second.
    pub fn session_iat(&self) -> i64 {
        let now = Utc::now().timestamp();
        self.sessions_valid_after.map_or(now, |t| now.max(t.timestamp() + 1))
    }

    pub fn set_password(&mut self, raw: &str) -> Result<()> {
        self.password = hash_password(raw)?;
        Ok(())
    }

    /// Whether the password is stored with other parameters than new ones get (to store it again at sign-in).
    pub fn needs_rehash(&self) -> bool {
        self.password.split('$').nth(3) != Some(&format!("m={ARGON_MEMORY},t={ARGON_TIME},p={ARGON_THREADS}"))
    }

    /// Takes as long as checking a real account's password, for a name with no account: the answer's time does not
    /// tell which names exist.
    pub fn check_no_account(raw: &str) {
        static DUMMY: std::sync::LazyLock<Option<User>> = std::sync::LazyLock::new(|| User::new("no-account", &gen_password()).ok());
        if let Some(u) = DUMMY.as_ref() {
            let _ = u.check_password(raw);
        }
    }

    pub fn check_password(&self, raw: &str) -> Result<bool> {
        let parts: Vec<&str> = self.password.split('$').collect();
        if parts.len() < 6 {
            bail!("invalid password format");
        }
        let (mut memory, mut time, mut threads) = (0u32, 0u32, 0u32);
        for kv in parts[3].split(',') {
            match kv.split_once('=') {
                Some(("m", v)) => memory = v.parse()?,
                Some(("t", v)) => time = v.parse()?,
                Some(("p", v)) => threads = v.parse()?,
                _ => bail!("invalid password parameters"),
            }
        }
        // a stored hash is read from the profile: parameters past what a sign-in may cost are refused
        if memory > 256 * 1024 || time > 16 || threads == 0 || threads > 16 {
            bail!("password parameters out of range");
        }
        let e = base64::engine::general_purpose::STANDARD_NO_PAD;
        let salt = e.decode(parts[4])?;
        let expected = e.decode(parts[5])?;
        let got = argon(raw, &salt, memory, time, threads, expected.len())?;
        // constant time comparison
        Ok(got.len() == expected.len() && got.iter().zip(&expected).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0)
    }

    pub fn revoke_device(&mut self, device_id: &str) {
        self.revoked_devices.insert(device_id.to_string(), Utc::now().fixed_offset());
    }

    /// Tokens without an issue time (paired before revocation existed) count as issued at 0.
    pub fn is_device_token_revoked(&self, device_id: &str, issued_at: i64) -> bool {
        self.revoked_devices.get(device_id).map(|t| issued_at <= t.timestamp()).unwrap_or(false)
    }

    /// The issue time for a new device token: now, but always after an earlier revocation of that device.
    pub fn device_token_iat(&self, device_id: &str) -> i64 {
        let now = Utc::now().timestamp();
        self.revoked_devices.get(device_id).map(|t| now.max(t.timestamp() + 1)).unwrap_or(now)
    }

    pub fn serialize(&self) -> Result<String> {
        Ok(serde_yaml::to_string(self)?)
    }

    pub fn deserialize(b: &str) -> Result<User> {
        Ok(serde_yaml::from_str(b)?)
    }

    /// JSON of the user for the web ui. Unlike the Go server the password hash is left out.
    pub fn to_ui_json(&self) -> Value {
        json!({
            "ID": self.id, "Email": self.email, "EmailVerified": self.email_verified, "Name": self.name,
            "Nickname": self.nickname, "GivenName": self.given_name, "FamilyName": self.family_name,
            "CreatedAt": self.created_at.to_rfc3339(), "UpdatedAt": self.updated_at.to_rfc3339(),
            "IsAdmin": self.is_admin, "Sync15": self.sync15, "AdditionalScopes": self.additional_scopes,
            "Integrations": self.integrations.iter().map(|i| i.to_ui_json()).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_go_profile_and_checks_go_password() {
        let u = User::deserialize(include_str!("../tests/fixtures/go_userprofile.yaml")).unwrap();
        assert_eq!(u.id, "test");
        assert!(u.is_admin && u.sync15);
        assert_eq!(u.created_at.to_rfc3339_opts(chrono::SecondsFormat::Nanos, true), "2026-12-11T23:46:57.821487001Z");
        assert!(u.check_password("testpass").unwrap());
        assert!(!u.check_password("wrong").unwrap());
    }

    #[test]
    fn roundtrip() {
        let mut u = User::new("me@example.com", "pw").unwrap();
        u.integrations.push(IntegrationConfig { id: "1".into(), provider: "webdav".into(), name: "n".into(), address: "http://x".into(), ..Default::default() });
        let y = u.serialize().unwrap();
        assert!(y.contains("emailverified: true") && y.contains("additionalscopes: []"));
        assert!(!y.contains("endpoint"));
        let back = User::deserialize(&y).unwrap();
        assert_eq!(back.integrations[0].address, "http://x");
        assert!(back.check_password("pw").unwrap());
    }

    #[test]
    fn device_revocation() {
        let mut u = User::new("u", "p").unwrap();
        assert!(!u.serialize().unwrap().contains("revokeddevices"));
        let paired = u.device_token_iat("dev");
        assert!(!u.is_device_token_revoked("dev", paired));
        u.revoke_device("dev");
        assert!(u.is_device_token_revoked("dev", paired));
        assert!(u.is_device_token_revoked("dev", 0), "tokens from before iat existed are revoked too");
        assert!(!u.is_device_token_revoked("other", paired));
        assert!(!u.is_device_token_revoked("dev", u.device_token_iat("dev")), "pairing again works at once");
        let back = User::deserialize(&u.serialize().unwrap()).unwrap();
        assert!(back.is_device_token_revoked("dev", paired));
    }

    #[test]
    fn a_cut_off_ends_the_sessions_issued_before_it() {
        let mut u = User::new("owner", "pw").unwrap();
        assert!(u.session_valid(0) && !u.serialize().unwrap().contains("sessionsvalidafter"), "none until there is a cut-off");
        let before = u.session_iat();
        u.end_sessions();
        assert!(!u.session_valid(before) && !u.session_valid(0), "earlier sessions, and those with no issue time, end");
        let after = u.session_iat();
        assert!(u.session_valid(after), "a session issued after the cut-off holds, even within the same second");
        let read = User::deserialize(&u.serialize().unwrap()).unwrap();
        assert_eq!(read.sessions_valid_after, u.sessions_valid_after);
    }

    #[test]
    fn ids_are_sanitized() {
        assert_eq!(sanitize_email("a b/c@d.e"), "abc@d.e");
        assert_eq!(gen_password().len(), 16);
    }
}
