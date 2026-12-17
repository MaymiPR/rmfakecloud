//! The Files tool (dispatcher 27): a tablet's folders listed and its files downloaded, anywhere; files uploaded,
//! folders made, and what is under `/home/root` renamed or deleted. The dispatcher checks every path again, on the
//! real folder it is in, and keeps the link's own files out of reach.

use super::{status, Conn, LinkError, Links, Output};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

/// The dispatcher that has the Files tool.
pub const FILES_DISPATCHER: u32 = 27;
/// The largest file uploaded or downloaded through the link.
pub const LARGEST_FILE: u64 = 512 << 20;
const TRANSFER: Duration = Duration::from_secs(30 * 60);

/// A path the link takes: absolute, plain characters, no `.` or `..` parts, no empty part.
pub fn plain_path(p: &str) -> bool {
    p.starts_with('/')
        && p.len() <= 1024
        && p.bytes().all(|b| (b' '..=b'~').contains(&b))
        && !p[1..].split('/').enumerate().any(|(i, part)| (part.is_empty() && !(i == 0 && p == "/")) || part == "." || part == "..")
}

/// What `files-list` says: folders first, then the rest, each by name.
pub fn listing_of(stdout: &str) -> Option<Vec<Value>> {
    let mut lines = stdout.lines();
    if lines.next()?.trim() != "homecloud-link files" {
        return None;
    }
    let mut items: Vec<Value> = lines
        .filter_map(|l| {
            let mut parts = l.splitn(4, ' ');
            let kind = match parts.next()? {
                "d" => "folder",
                "f" => "file",
                "l" => "link",
                _ => "other",
            };
            let size: u64 = parts.next()?.parse().ok()?;
            let modified: i64 = parts.next()?.parse().ok()?;
            let name = parts.next()?;
            (!name.is_empty() && !name.contains('/')).then(|| json!({"name": name, "kind": kind, "size": size, "modified": modified}))
        })
        .collect();
    items.sort_by_key(|i| (i["kind"] != "folder", i["name"].as_str().unwrap_or("").to_lowercase()));
    Some(items)
}

impl Links {
    /// A connection to a linked tablet whose dispatcher has the Files tool, under the tablet's hold.
    async fn files_conn(&self, device: &str) -> Result<(super::Held<'_>, Conn), LinkError> {
        let held = self.hold(device)?;
        let info = self.info(device).filter(|i| i.linked).ok_or(LinkError::NotLinked)?;
        let key = self.key(device)?;
        let addr = super::resolve(&info.address).await?;
        let mut conn = Conn::open(addr, Some(&Self::pinned(&info)?)).await?;
        conn.key(&key).await?;
        let (_, dispatcher, _) = status(&mut conn).await?;
        if dispatcher < FILES_DISPATCHER {
            conn.close().await;
            return Err(LinkError::Outdated);
        }
        Ok((held, conn))
    }

    fn files_failed(out: &Output, what: &str) -> LinkError {
        let said = out.stderr.trim().trim_start_matches("homecloud-link: ");
        if out.code == Some(2) {
            LinkError::Refused(said.to_string())
        } else {
            LinkError::Failed(format!("{what}: {said}"))
        }
    }

    /// A folder's entries.
    pub async fn files_list(&self, device: &str, path: &str) -> Result<Vec<Value>, LinkError> {
        if !plain_path(path) {
            return Err(LinkError::Refused("not a path the link takes".into()));
        }
        let (_held, mut conn) = self.files_conn(device).await?;
        let out = conn.run("files-list", format!("{path}\n").as_bytes()).await;
        conn.close().await;
        let out = out?;
        if out.code != Some(0) {
            return Err(Self::files_failed(&out, "the tablet did not list the folder"));
        }
        listing_of(&out.stdout).ok_or_else(|| LinkError::Failed("the tablet did not say what the folder holds".into()))
    }

    /// One of the tablet's files, written into `sink`.
    pub async fn files_get(&self, device: &str, path: &str, sink: &Path) -> Result<u64, LinkError> {
        if !plain_path(path) {
            return Err(LinkError::Refused("not a path the link takes".into()));
        }
        let (_held, mut conn) = self.files_conn(device).await?;
        let progress = AtomicU64::new(0);
        let out = async {
            let mut file = tokio::fs::File::create(sink).await.map_err(|e| LinkError::Failed(e.to_string()))?;
            super::restrict(sink, 0o600);
            conn.run_into("files-get", format!("{path}\n").as_bytes(), &mut file, &progress, LARGEST_FILE, TRANSFER).await
        }
        .await;
        conn.close().await;
        let out = out?;
        if out.code != Some(0) {
            return Err(Self::files_failed(&out, "the tablet did not send the file"));
        }
        tracing::info!(target: "audit", "tablet link: files-get of device {device}");
        Ok(progress.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// A file uploaded: `upload` holds the path's line, then the file.
    pub async fn files_put(&self, device: &str, path: &str, upload: &Path) -> Result<u64, LinkError> {
        if !plain_path(path) {
            return Err(LinkError::Refused("not a path the link takes".into()));
        }
        let (_held, mut conn) = self.files_conn(device).await?;
        let source = tokio::fs::File::open(upload).await.map_err(|e| LinkError::Failed(e.to_string()));
        let out = match source {
            Ok(f) => conn.run_from("files-put", f, TRANSFER).await,
            Err(e) => Err(e),
        };
        conn.close().await;
        let out = out?;
        tracing::info!(target: "audit", "tablet link: files-put of device {device}: {}", if out.code == Some(0) { "ok" } else { "failed" });
        if out.code != Some(0) {
            return Err(Self::files_failed(&out, "the tablet did not keep the file"));
        }
        Ok(out.stdout.trim().strip_prefix("homecloud-link files-put ").and_then(|n| n.parse().ok()).unwrap_or(0))
    }

    /// A folder made, a file or folder renamed, or a file or empty folder deleted.
    pub async fn files_change(&self, device: &str, action: &str, paths: &[&str]) -> Result<(), LinkError> {
        if !matches!(action, "files-mkdir" | "files-rename" | "files-delete") || paths.iter().any(|p| !plain_path(p)) || paths.len() != if action == "files-rename" { 2 } else { 1 } {
            return Err(LinkError::Refused("not a path the link takes".into()));
        }
        let (_held, mut conn) = self.files_conn(device).await?;
        let input: String = paths.iter().map(|p| format!("{p}\n")).collect();
        let out = conn.run(action, input.as_bytes()).await;
        conn.close().await;
        let out = out?;
        tracing::info!(target: "audit", "tablet link: {action} of device {device}: {}", if out.code == Some(0) { "ok" } else { "failed" });
        if out.code != Some(0) {
            return Err(Self::files_failed(&out, "the tablet did not change it"));
        }
        Ok(())
    }
}
