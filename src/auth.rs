//! JWT claims and signing. Token layouts are wire compatible with the Go server,
//! so devices paired with it keep working (same JWT_SECRET_KEY).

use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

pub const TOKEN_VERSION: i64 = 10;
pub const API_USAGE: &str = "api";
pub const WEB_USAGE: &str = "web";
pub const STORAGE_USAGE: &str = "storage";
pub const ADMIN_ROLE: &str = "Admin";

pub const SYNC_DEFAULT: &str = "sync:default";
pub const SYNC_NEW: &str = "sync:tortoise";
pub const SYNC_NEW_LIMITED: &str = "sync:fox";

fn is_zero(v: &i64) -> bool {
    *v == 0
}

/// `aud` is a plain string in the device tokens and an array in the web/storage tokens.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Audience {
    #[default]
    None,
    One(String),
    Many(Vec<String>),
}

impl Audience {
    pub fn contains(&self, s: &str) -> bool {
        match self {
            Audience::None => false,
            Audience::One(a) => a == s,
            Audience::Many(v) => v.iter().any(|a| a == s),
        }
    }
    fn is_none(&self) -> bool {
        matches!(self, Audience::None)
    }
}

/// Long lived token the device gets when pairing.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DeviceClaims {
    #[serde(rename = "auth0-userid", default)]
    pub user_id: String,
    #[serde(rename = "device-desc", default)]
    pub device_desc: String,
    #[serde(rename = "device-id", default)]
    pub device_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scopes: String,
    #[serde(default, skip_serializing_if = "Audience::is_none")]
    pub aud: Audience,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub exp: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub jti: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub iat: i64,
}

fn zero_time() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("0001-01-01T00:00:00Z").unwrap().to_utc()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Auth0Profile {
    #[serde(rename = "UserID", default)]
    pub user_id: String,
    #[serde(rename = "IsSocial", default)]
    pub is_social: bool,
    #[serde(rename = "ClientID", default, skip_serializing_if = "String::is_empty")]
    pub client_id: String,
    #[serde(rename = "Connection", default)]
    pub connection: String,
    #[serde(rename = "Name", default)]
    pub name: String,
    #[serde(rename = "NickName", default)]
    pub nickname: String,
    #[serde(rename = "GivenName", default)]
    pub given_name: String,
    #[serde(rename = "FamilyName", default)]
    pub family_name: String,
    #[serde(rename = "Email", default)]
    pub email: String,
    #[serde(rename = "EmailVerified", default)]
    pub email_verified: bool,
    #[serde(rename = "Picture", default, skip_serializing_if = "String::is_empty")]
    pub picture: String,
    #[serde(rename = "CreatedAt", default = "zero_time")]
    pub created_at: DateTime<Utc>,
    #[serde(rename = "UpdatedAt", default = "zero_time")]
    pub updated_at: DateTime<Utc>,
}

impl Default for Auth0Profile {
    fn default() -> Self {
        Auth0Profile {
            user_id: String::new(),
            is_social: false,
            client_id: String::new(),
            connection: String::new(),
            name: String::new(),
            nickname: String::new(),
            given_name: String::new(),
            family_name: String::new(),
            email: String::new(),
            email_verified: false,
            picture: String::new(),
            created_at: zero_time(),
            updated_at: zero_time(),
        }
    }
}

/// Short lived (3h) token the device uses for every api call.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UserClaims {
    #[serde(rename = "auth0-profile", default)]
    pub profile: Auth0Profile,
    #[serde(rename = "device-desc", default)]
    pub device_desc: String,
    #[serde(rename = "device-id", default)]
    pub device_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scopes: String,
    #[serde(default)]
    pub version: i64,
    #[serde(default)]
    pub level: String,
    #[serde(default)]
    pub tectonic: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub exp: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub jti: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub iat: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub iss: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub nbf: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sub: String,
}

/// Cookie token of the web ui.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WebUserClaims {
    #[serde(rename = "UserID", default)]
    pub user_id: String,
    #[serde(rename = "BrowserID", default)]
    pub browser_id: String,
    #[serde(rename = "Email", default)]
    pub email: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scopes: String,
    #[serde(rename = "Roles", default, deserialize_with = "crate::util::null_default")]
    pub roles: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub iss: String,
    #[serde(default, skip_serializing_if = "Audience::is_none")]
    pub aud: Audience,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub exp: i64,
    /// When it was issued; a token without it counts as issued before any of the account's session cut-offs.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub iat: i64,
}

/// Token inside the sync 1.0 storage urls.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StorageClaims {
    #[serde(rename = "documentId", default)]
    pub document_id: String,
    #[serde(rename = "userId", default)]
    pub user_id: String,
    #[serde(default, skip_serializing_if = "Audience::is_none")]
    pub aud: Audience,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub exp: i64,
}

pub fn sign<T: Serialize>(claims: &T, key: &[u8]) -> Result<String> {
    let mut header = Header::new(Algorithm::HS256);
    header.kid = Some("1".into());
    Ok(jsonwebtoken::encode(&header, claims, &EncodingKey::from_secret(key)?)?)
}

/// Verifies the HS256 signature, and `exp`/`nbf` when present.
pub fn parse<T: DeserializeOwned>(token: &str, key: &[u8]) -> Result<T> {
    let mut v = Validation::new(Algorithm::HS256);
    v.required_spec_claims.clear();
    v.validate_aud = false;
    v.validate_exp = true;
    v.validate_nbf = true;
    v.leeway = 0;
    let data = jsonwebtoken::decode::<T>(token, &DecodingKey::from_secret(key)?, &v)?;
    Ok(data.claims)
}

/// `Authorization: Bearer <token>`.
pub fn bearer(headers: &axum::http::HeaderMap) -> Result<String> {
    let auth = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| anyhow!("missing auth header"))?;
    let mut parts = auth.split(' ');
    let _ = parts.next();
    parts.next().map(String::from).ok_or_else(|| anyhow!("wrong token format"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_token_roundtrip_without_exp() {
        let key = crate::config::derive_key(b"secret");
        let c = DeviceClaims { user_id: "u".into(), device_id: "d".into(), aud: Audience::One(API_USAGE.into()), ..Default::default() };
        let t = sign(&c, &key).unwrap();
        let back: DeviceClaims = parse(&t, &key).unwrap();
        assert_eq!(back.user_id, "u");
        assert!(back.aud.contains("api"));
        assert!(parse::<DeviceClaims>(&t, b"other").is_err());
    }

    #[test]
    fn expired_is_rejected() {
        let key = b"k";
        let c = WebUserClaims { user_id: "u".into(), exp: 1000, aud: Audience::Many(vec!["web".into()]), ..Default::default() };
        let t = sign(&c, key).unwrap();
        assert!(parse::<WebUserClaims>(&t, key).is_err());
    }

    /// A token minted by the Go server (JWT_SECRET_KEY=secret) must verify here.
    #[test]
    fn go_device_token_verifies() {
        let key = crate::config::derive_key(b"secret");
        let c: Result<DeviceClaims> = parse(include_str!("../tests/fixtures/go_device_token.txt").trim(), &key);
        let c = c.unwrap();
        assert_eq!(c.user_id, "test");
        assert_eq!(c.device_id, "dev1");
    }
}
