//! Vellum's published package index, read by this server: `https://packages.vellum.delivery/<arch>/APKINDEX.tar.gz`.
//!
//! The file is two gzip streams: a tar holding `.SIGN.RSA.<key name>`, an RSA signature (PKCS#1 v1.5, SHA-1) of the
//! second stream's bytes, and the second stream, a tar holding `APKINDEX`. The signature is checked against Vellum's
//! signing key, pinned here (from github.com/vellum-dev/vellum, `keys/packages.rsa.pub` at commit
//! b8b9ba1c2b38a4d81f8d3cd59b182bdb57a82e43, sha256 below); an index it does not verify is never used. The request
//! carries nothing of this server or its tablets: no cookie, no user agent of ours, no device.

use std::collections::BTreeMap;
use super::version::{deps, Dep};
use flate2::bufread::GzDecoder;
use std::io::Read;
use std::time::Duration;

pub const BASE: &str = "https://packages.vellum.delivery";
pub const KEY_NAME: &str = "packages.rsa.pub";
pub const KEY: &str = "-----BEGIN PUBLIC KEY-----
MIICIjANBgkqhkiG9w0BAQEFAAOCAg8AMIICCgKCAgEA5a3KPj5+t1kSR24p4NI9
sEAZ4G77l9YzH5Uq4LN1vmSzsbQRdDhKLz9h7YcTgBRAUsnH7bmd2WYPiFzCNz3E
1q8qQ5n28FWnp41at9Dog0Pp4kaa8SWqITXe5hg94ZXmLeLjagYaiYWbevPIiGxH
7vKkp+uYuOFbrUdQMGn3+3qffmCyT7tt5PuZnPP4bUYFxIDl1haJlKrKECVnNth4
Xj9cr8kV2eFCmnbvW/HcwD5oRXS7G+aZn7Z2AobdRI9VktrYyCDCO3BGR2/Mrnhb
OaH5BiLo7il+DI67NFcDhjlhaoCfCSomr7HerE0xY5iyPhIKyYt/dI6/mLYqJOP/
T+dq0kspk8C64aZKWcCIzvMV7nWwKmUqoc4qBvjfHcqRcQGvKD8UTg/vFJxjedDq
cgcF58em3eAtVf2mtyx+ca4c24TaIXCwFH1GLHOEBbL9m+rAGWLKb7rKyd0jRchN
5J1hEyFR+ABZAY6zkoqhow+OSpSj8cfPJJsjaT3+j46TV9AHUZ1xaZ3KWyZx9NhZ
s6sKMa6vhfRFv9T8pjJTHc1sdOpOWRPMVmPiQHpZTXfyYarWAHd7uorrR/FtS97T
LtUQYeecH1hAFznWmqhzYuqyjbBuA4v4aEILDeOM9Y52zG2wd342Lzhnu1Z7/cf3
c8ZqyT+TlEw1lhCL+G0YMbMCAwEAAQ==
-----END PUBLIC KEY-----
";
/// The sha256 of the key file as published, with its last newline; the tests hold [`KEY`] to it.
#[cfg(test)]
pub const KEY_SHA256: &str = "2cf3d32486a5b231170586475221fc222887ccb8a3b9345b577a88d2908bc847";
/// The most the index may be; today it is under 50 kB packed and 250 kB unpacked.
const LARGEST: usize = 8 << 20;

/// One package version of the index.
#[derive(Debug, Clone, PartialEq)]
pub struct Package {
    pub name: String,
    pub version: String,
    pub arch: String,
    pub description: String,
    pub url: String,
    pub license: String,
    /// the recipe it was built from (`o:`): subpackages share it
    pub origin: String,
    /// the packed size, in bytes
    pub size: u64,
    pub depends: Vec<Dep>,
    /// other names it answers to (`p:`), as `launcher`
    pub provides: Vec<Dep>,
    /// installed by itself when all of these are (`i:`)
    pub install_if: Vec<Dep>,
    /// when it was built (`t:`, seconds since 1970)
    pub built: u64,
}

/// Whether `new` is an older index than `kept`: built before it, or with an older newest version of a package that
/// `kept` has. A signed index that is older is a replay of one Vellum published before, and is not taken.
pub fn older_than(new: &[Package], kept: &[Package]) -> Option<String> {
    let newest_build = |ps: &[Package]| ps.iter().map(|p| p.built).max().unwrap_or(0);
    if newest_build(new) < newest_build(kept) {
        return Some("the index Vellum served is older than the one read before".into());
    }
    let newest = |ps: &[Package], name: &str| ps.iter().filter(|p| p.name == name).map(|p| p.version.as_str()).max_by(|a, b| super::version::compare(a, b)).map(str::to_string);
    for p in kept {
        if let Some(n) = newest(new, &p.name) {
            if super::version::compare(&n, &p.version) == std::cmp::Ordering::Less {
                return Some(format!("the index Vellum served has {} {n}, older than the {} read before", p.name, p.version));
            }
        }
    }
    None
}

/// Reads the text of `APKINDEX`: records separated by an empty line, one `X:value` per line.
pub fn parse(text: &str) -> Vec<Package> {
    let mut out = Vec::new();
    for record in text.split("\n\n") {
        let mut p = Package {
            name: String::new(),
            version: String::new(),
            arch: String::new(),
            description: String::new(),
            url: String::new(),
            license: String::new(),
            origin: String::new(),
            size: 0,
            depends: Vec::new(),
            provides: Vec::new(),
            install_if: Vec::new(),
            built: 0,
        };
        for line in record.lines() {
            let Some((k, v)) = line.split_once(':') else { continue };
            match k {
                "P" => p.name = v.to_string(),
                "V" => p.version = v.to_string(),
                "A" => p.arch = v.to_string(),
                "T" => p.description = v.to_string(),
                "U" => p.url = v.to_string(),
                "L" => p.license = v.to_string(),
                "o" => p.origin = v.to_string(),
                "S" => p.size = v.parse().unwrap_or(0),
                "D" => p.depends = deps(v),
                "p" => p.provides = deps(v),
                "i" => p.install_if = deps(v),
                "t" => p.built = v.parse().unwrap_or(0),
                _ => {}
            }
        }
        if super::valid_name(&p.name) && !p.version.is_empty() {
            out.push(p);
        }
    }
    out
}

/// The files of a tar (ustar), by name; a tar without its end blocks (as apk writes the signature's) is read too.
fn tar_files(data: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 512 <= data.len() {
        let head = &data[at..at + 512];
        // an empty block: the end of one tar, which may be followed by another (apk joins them)
        if head.iter().all(|&b| b == 0) {
            at += 512;
            continue;
        }
        let name = String::from_utf8_lossy(&head[..100]).trim_end_matches('\0').to_string();
        let size = std::str::from_utf8(&head[124..136]).ok().and_then(|s| u64::from_str_radix(s.trim_matches(|c: char| c == '\0' || c == ' '), 8).ok()).unwrap_or(0) as usize;
        let start = at + 512;
        let Some(end) = start.checked_add(size).filter(|&e| e <= data.len()) else { break };
        if matches!(head[156], b'0' | 0) {
            out.push((name, data[start..end].to_vec()));
        }
        at = start + size.div_ceil(512) * 512;
    }
    out
}

fn gunzip(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    GzDecoder::new(data).take(LARGEST as u64 + 1).read_to_end(&mut out).map_err(|e| format!("the index is not a gzip file: {e}"))?;
    if out.len() > LARGEST {
        return Err("the index is too large".into());
    }
    Ok(out)
}

/// The RSA public key inside a PEM `PUBLIC KEY` (SubjectPublicKeyInfo), as the PKCS#1 `RSAPublicKey` ring reads.
fn rsa_key(pem: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    let b64: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    let der = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|e| e.to_string())?;
    // one DER element: its tag, and its contents
    fn element(d: &[u8]) -> Option<(u8, &[u8], &[u8])> {
        let (&tag, rest) = d.split_first()?;
        let (&first, rest) = rest.split_first()?;
        let (len, rest) = if first < 0x80 {
            (first as usize, rest)
        } else {
            let n = (first & 0x7f) as usize;
            if n == 0 || n > 4 || rest.len() < n {
                return None;
            }
            (rest[..n].iter().fold(0usize, |a, &b| a << 8 | b as usize), &rest[n..])
        };
        (rest.len() >= len).then(|| (tag, &rest[..len], &rest[len..]))
    }
    let bad = || "the pinned key is not an RSA public key".to_string();
    let (tag, spki, _) = element(&der).ok_or_else(bad)?;
    if tag != 0x30 {
        return Err(bad());
    }
    let (_, _algorithm, rest) = element(spki).ok_or_else(bad)?;
    let (tag, bits, _) = element(rest).ok_or_else(bad)?;
    match (tag, bits.split_first()) {
        (0x03, Some((0, key))) => Ok(key.to_vec()),
        _ => Err(bad()),
    }
}

/// Checks a downloaded `APKINDEX.tar.gz` against the key `key_pem` named `key_name`, and reads it. Nothing of an
/// index that does not verify is read.
pub fn verify(file: &[u8], key_name: &str, key_pem: &str) -> Result<Vec<Package>, String> {
    if file.len() > LARGEST {
        return Err("the index is too large".into());
    }
    // the first gzip stream alone: the decoder stops at its end, and what it leaves is the signed part
    let mut first = GzDecoder::new(file);
    let mut sig_tar = Vec::new();
    (&mut first).take(1 << 20).read_to_end(&mut sig_tar).map_err(|e| format!("the index is not a gzip file: {e}"))?;
    let signed = first.into_inner();
    if signed.is_empty() {
        return Err("the index is not signed".into());
    }
    let (alg, sig): (&'static dyn ring::signature::VerificationAlgorithm, Vec<u8>) = tar_files(&sig_tar)
        .into_iter()
        .find_map(|(name, body)| {
            if name == format!(".SIGN.RSA.{key_name}") {
                Some((&ring::signature::RSA_PKCS1_1024_8192_SHA1_FOR_LEGACY_USE_ONLY as _, body))
            } else if name == format!(".SIGN.RSA256.{key_name}") {
                Some((&ring::signature::RSA_PKCS1_1024_8192_SHA256_FOR_LEGACY_USE_ONLY as _, body))
            } else {
                None
            }
        })
        .ok_or_else(|| format!("the index is not signed with {key_name}"))?;
    let key = rsa_key(key_pem)?;
    ring::signature::UnparsedPublicKey::new(alg, &key).verify(signed, &sig).map_err(|_| "the index's signature does not verify: it is not used".to_string())?;
    let body = gunzip(signed)?;
    let text = tar_files(&body).into_iter().find(|(n, _)| n == "APKINDEX").map(|(_, b)| b).ok_or("the index holds no APKINDEX")?;
    let text = String::from_utf8(text).map_err(|_| "the index is not text".to_string())?;
    Ok(parse(&text))
}

/// A download read as it arrives, at most `cap` bytes and one minute in all: a larger answer is refused before it
/// is held whole.
pub(crate) async fn read_capped(url: &str, cap: usize) -> anyhow::Result<Vec<u8>> {
    let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(60)).build()?;
    let mut resp = http.get(url).send().await?.error_for_status()?;
    if resp.content_length().is_some_and(|n| n > cap as u64) {
        anyhow::bail!("the answer is larger than {cap} bytes");
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if body.len() + chunk.len() > cap {
            anyhow::bail!("the answer is larger than {cap} bytes");
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The largest metadata file read: Vellum's is about 1 MB.
const LARGEST_METADATA: usize = 8 << 20;

/// What Vellum's `packages-metadata.json` says of one package, for the list's filters and sorting: its categories
/// (the union over its versions), and of its newest version the developer it comes from, whether it is maintained, and
/// when it was released and first released, who keeps its recipe, and where to give to its developer. The file is not
/// signed, so it only sorts, filters and describes: what installs is decided by the verified index alone.
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Meta {
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub author: String,
    /// "maintained", "unmaintained", "deprecated", or empty when Vellum says nothing it knows
    #[serde(default)]
    pub status: String,
    /// an RFC 3339 time, or empty
    #[serde(default)]
    pub released: String,
    #[serde(default)]
    pub first_released: String,
    /// who keeps the package's recipe in Vellum, by name only (the e-mail address Vellum gives is left out)
    #[serde(default)]
    pub maintainer: String,
    /// an https address where the developer takes gifts, or empty
    #[serde(default)]
    pub donate: String,
    /// https addresses of the README and the changelog, or empty
    #[serde(default)]
    pub readme: String,
    #[serde(default)]
    pub changelog: String,
}

pub fn metadata(data: &[u8]) -> Result<BTreeMap<String, Meta>, String> {
    let v: serde_json::Value = serde_json::from_slice(data).map_err(|e| format!("Vellum's package metadata is not JSON: {e}"))?;
    let slug = |c: &str| c.len() <= 32 && !c.is_empty() && c.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    // a developer's name as a word of the page: printable, short, no markup
    let author = |a: &str| {
        let a = a.trim();
        if a.chars().count() <= 64 && a.chars().all(|c| !c.is_control() && !"<>\"".contains(c)) {
            a.to_string()
        } else {
            String::new()
        }
    };
    let time = |t: &str| {
        if t.len() <= 40 && t.bytes().all(|b| b.is_ascii_digit() || b"TZ:+-.".contains(&b)) {
            t.to_string()
        } else {
            String::new()
        }
    };
    // a link the page may show: https, printable, short; it is opened by the owner, never fetched here
    let link = |u: &str| {
        if u.len() <= 300 && u.starts_with("https://") && u.bytes().all(|b| b.is_ascii_graphic() && !b"<>\"'`\\".contains(&b)) {
            u.to_string()
        } else {
            String::new()
        }
    };
    let mut out = BTreeMap::new();
    for (name, versions) in v["packages"].as_object().ok_or("Vellum's package metadata has no packages")? {
        if !super::valid_name(name) {
            continue;
        }
        let Some(versions) = versions.as_object() else {
            continue;
        };
        let mut categories: Vec<String> = versions.values().filter_map(|i| i["categories"].as_array()).flatten().filter_map(|c| c.as_str()).filter(|c| slug(c)).map(str::to_string).collect();
        categories.sort();
        categories.dedup();
        let Some((_, newest)) = versions.iter().max_by(|a, b| super::version::compare(a.0, b.0)) else {
            continue;
        };
        let text = |k: &str| newest[k].as_str().unwrap_or_default();
        let status = match text("status") {
            s @ ("maintained" | "unmaintained" | "deprecated") => s.to_string(),
            _ => String::new(),
        };
        let maintainer = author(text("maintainer").split('<').next().unwrap_or_default());
        out.insert(
            name.clone(),
            Meta { categories, author: author(text("upstream_author")), status, released: time(text("released")), first_released: time(text("first_released")), maintainer,
                donate: link(text("donateurl")),
                readme: link(text("readmeurl")),
                changelog: link(text("changelogurl")),
            },
        );
    }
    Ok(out)
}

/// Vellum's package metadata, read as it arrives with a cap.
pub async fn fetch_metadata(base: &str) -> Result<BTreeMap<String, Meta>, String> {
    let url = format!("{}/packages-metadata.json", base.trim_end_matches('/'));
    let data = read_capped(&url, LARGEST_METADATA).await.map_err(|e| {
        tracing::warn!("package manager: Vellum's package metadata: {e:#}");
        "Vellum's package metadata could not be read".to_string()
    })?;
    metadata(&data)
}

/// Each package's downloads in the last 30 days, and the packages Vellum marks as frameworks or its own bootstrap
/// (the ones a person does not pick for themselves), from Vellum's `stats/stats-overview.json`, for the Overview.
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Stats {
    pub downloads: BTreeMap<String, u64>,
    /// all the downloads it ever had
    #[serde(default)]
    pub all: BTreeMap<String, u64>,
    pub frameworks: Vec<String>,
}

pub fn stats(data: &[u8]) -> Result<Stats, String> {
    let v: serde_json::Value = serde_json::from_slice(data).map_err(|e| format!("Vellum's package stats are not JSON: {e}"))?;
    let mut out = Stats::default();
    for p in v["packages"].as_array().ok_or("Vellum's package stats have no packages")? {
        let Some(name) = p["name"].as_str().filter(|n| super::valid_name(n)) else { continue };
        if let Some(n) = p["total_downloads"]["30d"].as_u64() {
            out.downloads.insert(name.to_string(), n);
        }
        if let Some(n) = p["total_downloads"]["all"].as_u64() {
            out.all.insert(name.to_string(), n);
        }
        if p["is_framework"].as_bool() == Some(true) || p["is_bootstrap"].as_bool() == Some(true) {
            out.frameworks.push(name.to_string());
        }
    }
    out.frameworks.sort();
    out.frameworks.dedup();
    Ok(out)
}

/// Vellum's package stats, read as they arrive with the metadata's cap.
pub async fn fetch_stats(base: &str) -> Result<Stats, String> {
    let url = format!("{}/stats/stats-overview.json", base.trim_end_matches('/'));
    let data = read_capped(&url, LARGEST_METADATA).await.map_err(|e| {
        tracing::warn!("package manager: Vellum's package stats: {e:#}");
        "Vellum's package stats could not be read".to_string()
    })?;
    stats(&data)
}

/// The architecture's index from Vellum, verified; the bytes are answered too, to be kept as they came.
pub async fn fetch(base: &str, arch: &str, key: (&str, &str)) -> Result<(Vec<u8>, Vec<Package>), String> {
    if !matches!(arch, "aarch64" | "armv7") {
        return Err(format!("Vellum has no packages for {arch}"));
    }
    let url = format!("{}/{arch}/APKINDEX.tar.gz", base.trim_end_matches('/'));
    let body = read_capped(&url, LARGEST).await.map_err(|e| {
        tracing::warn!("package manager: the index of {arch}: {e:#}");
        "this server could not download Vellum's package index: try again later".to_string()
    })?;
    let packages = verify(&body, key.0, key.1)?;
    if packages.is_empty() {
        return Err("Vellum's package index is empty".into());
    }
    Ok((body, packages))
}
