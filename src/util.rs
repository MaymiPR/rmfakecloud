//! Small shared helpers (sanitizing, checksums, lenient JSON).

use base64::Engine;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// Removes path separators and dots, like the Go `common.Sanitize`.
pub fn sanitize(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '.' | '/' | '\\')).collect()
}

/// Last path element, like Go's `filepath.Clean(filepath.Base(uid))`.
pub fn sanitize_uid(uid: &str) -> String {
    base_name(uid)
}

pub fn base_name(p: &str) -> String {
    let t = p.trim_end_matches('/');
    if p.is_empty() {
        return ".".into();
    }
    if t.is_empty() {
        return "/".into();
    }
    t.rsplit('/').next().unwrap_or(".").to_string()
}

/// A file name is safe to join under a user directory when it is a single normal component.
pub fn is_safe_component(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

/// base64 of the big endian crc32c, the format of the `x-goog-hash` header.
pub fn crc32c_b64(data: &[u8]) -> String {
    crc_to_b64(crc32c::crc32c(data))
}

pub fn crc_to_b64(crc: u32) -> String {
    base64::engine::general_purpose::STANDARD.encode(crc.to_be_bytes())
}

pub fn b64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

/// Go's `time.RFC3339Nano` in UTC (trailing zeros of the fraction trimmed).
pub fn rfc3339nano(t: chrono::DateTime<chrono::Utc>) -> String {
    let s = t.format("%Y-%m-%dT%H:%M:%S%.9f").to_string();
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    format!("{s}Z")
}

pub fn now_rfc3339nano() -> String {
    rfc3339nano(chrono::Utc::now())
}

/// Accepts a JSON null as the type's default.
pub fn null_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// Integer that may arrive as a number, a float or a numeric string (tablets are not consistent).
pub fn lenient_i64<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).unwrap_or(0),
        Value::String(s) => s.trim().parse::<i64>().or_else(|_| s.trim().parse::<f64>().map(|f| f as i64)).unwrap_or(0),
        Value::Bool(b) => b as i64,
        _ => 0,
    })
}

pub fn lenient_string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    })
}

pub fn lenient_bool<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Bool(b) => b,
        Value::String(s) => s == "true",
        Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
        _ => false,
    })
}

/// Lower-cases the keys of a JSON object (Go decodes JSON keys case-insensitively).
pub fn lowercase_keys(v: Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.into_iter().map(|(k, v)| (k.to_lowercase(), v)).collect()),
        other => other,
    }
}


/// The sha256 of `data` as 64 lowercase hex digits.
pub fn sha256_hex(data: &(impl AsRef<[u8]> + ?Sized)) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(data.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizing() {
        assert_eq!(sanitize("../a.b/c\\d"), "abcd");
        assert_eq!(sanitize_uid("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_uid("user@example.com"), "user@example.com");
        assert_eq!(sanitize_uid(""), ".");
        assert_eq!(sanitize_uid(".."), "..");
        assert!(!is_safe_component(".."));
        assert!(is_safe_component("user@example.com"));
    }

    #[test]
    fn crc_matches_gcp_format() {
        // crc32c("123456789") = 0xE3069283
        assert_eq!(crc32c_b64(b"123456789"), "4waSgw==");
    }

    #[test]
    fn time_format() {
        let t = chrono::DateTime::parse_from_rfc3339("2024-01-02T03:04:05.120Z").unwrap().to_utc();
        assert_eq!(rfc3339nano(t), "2024-01-02T03:04:05.12Z");
        let t = chrono::DateTime::parse_from_rfc3339("2024-01-02T03:04:05Z").unwrap().to_utc();
        assert_eq!(rfc3339nano(t), "2024-01-02T03:04:05Z");
    }
}
