//! Handwriting recognition: requests from the tablet are signed and forwarded to MyScript.

use crate::config::Config;
use anyhow::{anyhow, bail, Result};
use hmac::{Hmac, Mac};
use sha2::Sha512;

const DEFAULT_HOST: &str = "https://cloud.myscript.com";
const API_PATH: &str = "/api/v4.0/iink/batch";
pub const JIIX: &str = "application/vnd.myscript.jiix";

/// Replaces `configuration.lang` in the request.
pub fn lang_override(data: &[u8], lang: &str) -> Result<Vec<u8>> {
    let mut v: serde_json::Value = serde_json::from_slice(data).map_err(|e| anyhow!("failed to parse json: {e}"))?;
    let cfg = v.get_mut("configuration").and_then(|c| c.as_object_mut()).ok_or_else(|| anyhow!("configuration schema missing in json"))?;
    cfg.insert("lang".into(), lang.into());
    Ok(serde_json::to_vec(&v)?)
}

pub fn sign(app_key: &str, hmac_key: &str, data: &[u8]) -> String {
    let mut mac = Hmac::<Sha512>::new_from_slice(format!("{app_key}{hmac_key}").as_bytes()).expect("hmac accepts any key length");
    mac.update(data);
    hex::encode(mac.finalize().into_bytes())
}

pub async fn send_request(cfg: &Config, data: &[u8]) -> Result<Vec<u8>> {
    if cfg.hwr_application_key.is_empty() || cfg.hwr_hmac.is_empty() {
        bail!("no hwr key set");
    }
    let data = if cfg.hwr_lang_override.is_empty() { data.to_vec() } else { lang_override(data, &cfg.hwr_lang_override)? };
    let host = if cfg.hwr_host.is_empty() { DEFAULT_HOST } else { cfg.hwr_host.trim_end_matches('/') };
    let resp = reqwest::Client::new()
        .post(format!("{host}{API_PATH}"))
        .header("Accept", JIIX)
        .header("Content-Type", "application/json")
        .header("applicationKey", &cfg.hwr_application_key)
        .header("hmac", sign(&cfg.hwr_application_key, &cfg.hwr_hmac, &data))
        .timeout(std::time::Duration::from_secs(60))
        .body(data)
        .send()
        .await?;
    let status = resp.status();
    let body = resp.bytes().await?;
    if status != reqwest::StatusCode::OK {
        bail!("not ok, Status: {}", status.as_u16());
    }
    Ok(body.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_is_overridden() {
        let out = lang_override(br#"{"configuration":{"lang":"en_US","x":1},"strokes":[]}"#, "de_DE").unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(v["configuration"]["lang"], "de_DE");
        assert_eq!(v["configuration"]["x"], 1);
        assert!(lang_override(b"{}", "de_DE").is_err());
    }

    #[test]
    fn signature_is_hmac_sha512_of_key_plus_hmac() {
        // RFC 4231 test case 2 with the key split in two
        assert_eq!(
            sign("Je", "fe", b"what do ya want for nothing?"),
            "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737"
        );
    }
}
