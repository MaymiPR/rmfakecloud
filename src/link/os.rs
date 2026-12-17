//! The OS tools (dispatcher 28), for a Paper Pro on 3.22 or later: the two system slots read, the other one checked
//! read only, an OS image installed into it by the stock updater, and the slot the next restart boots switched.
//! Writing runs only on the owner's own confirmed press, and nothing here restarts the tablet.

use super::backup::Job;
use super::{status, Conn, LinkError, Links, Output};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// The dispatcher that has the OS tools.
pub const OS_DISPATCHER: u32 = 28;
/// The largest image taken.
pub const LARGEST_IMAGE: u64 = 2 << 30;
const TRANSFER: Duration = Duration::from_secs(60 * 60);
/// A check reads the whole other slot.
const CHECK: Duration = Duration::from_secs(10 * 60);

/// The version in an image's name, `remarkable-production-image-<version>-<model>-public.swu`, when the model is the
/// tablet's (its board's last word: chiappa, ferrari) and the version is 3.22 or later.
pub fn image_version(name: &str, board: &str) -> Option<String> {
    let rest = name.strip_prefix("remarkable-production-image-")?.strip_suffix("-public.swu")?;
    let (version, model) = rest.rsplit_once('-')?;
    let tablet = board.rsplit(' ').next()?.to_ascii_lowercase();
    let parts: Vec<u32> = version.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let recent = parts.len() == 4 && (parts[0] > 3 || (parts[0] == 3 && parts[1] >= 22));
    (model == tablet && !tablet.is_empty() && recent).then(|| version.to_string())
}

fn fields(said: &str) -> std::collections::BTreeMap<String, String> {
    said.split_whitespace().filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn slot_of(dev: &str) -> Option<u32> {
    dev.strip_prefix("/dev/mmcblk0p")?.parse().ok().filter(|n| *n == 2 || *n == 3)
}

impl Links {
    /// A connection to a linked tablet whose dispatcher has the OS tools.
    async fn os_conn(&self, device: &str) -> Result<Conn, LinkError> {
        let info = self.info(device).filter(|i| i.linked).ok_or(LinkError::NotLinked)?;
        let key = self.key(device)?;
        let addr = super::resolve(&info.address).await?;
        let mut conn = Conn::open(addr, Some(&Self::pinned(&info)?)).await?;
        conn.key(&key).await?;
        let (_, dispatcher, _) = status(&mut conn).await?;
        if dispatcher < OS_DISPATCHER {
            conn.close().await;
            return Err(LinkError::Outdated);
        }
        Ok(conn)
    }

    fn os_failed(out: &Output, what: &str) -> LinkError {
        let said = out.stderr.trim().trim_start_matches("homecloud-link: ");
        match out.code {
            Some(2) => LinkError::Refused(said.to_string()),
            Some(6) => LinkError::Refused("this tablet has no slots the link knows".into()),
            _ => LinkError::Failed(format!("{what}: {said}")),
        }
    }

    async fn os_run(&self, device: &str, command: &str, limit: Duration, what: &str) -> Result<Output, LinkError> {
        let _held = self.hold(device)?;
        let mut conn = self.os_conn(device).await?;
        let out = conn.run_for(command, b"", limit).await;
        conn.close().await;
        let out = out?;
        if out.code != Some(0) {
            return Err(Self::os_failed(&out, what));
        }
        Ok(out)
    }

    /// The slots: the software running, the slot that runs and the one the next restart boots, whether an installed
    /// update waits, and an install's state. Read only.
    pub async fn os_state(&self, device: &str) -> Result<Value, LinkError> {
        let out = self.os_run(device, "os-state", Duration::from_secs(60), "the tablet did not say its slots").await?;
        let f = fields(out.stdout.trim().strip_prefix("homecloud-link os-state ").unwrap_or(""));
        let slot = |k: &str| f.get(k).and_then(|d| slot_of(d));
        Ok(json!({
            "os": f.get("os"),
            "running": slot("active"),
            "next": slot("next"),
            "other": f.get("other").and_then(|o| o.parse::<u32>().ok()),
            "pending": f.get("pending").map(String::as_str) == Some("1"),
            "install": f.get("install"),
            "job": self.jobs.lock().unwrap().get(device).filter(|j| j.kind == "os-install").cloned().map(|mut j| {
                j.done = j.bytes.load(Ordering::Relaxed);
                j
            }),
        }))
    }

    /// The other slot checked read only: its filesystem, and the version it holds.
    pub async fn os_check(&self, device: &str, slot: u32) -> Result<Value, LinkError> {
        if slot != 2 && slot != 3 {
            return Err(LinkError::Refused("a slot is 2 or 3".into()));
        }
        let out = self.os_run(device, &format!("os-check {slot}"), CHECK, "the tablet did not check the slot").await?;
        let f = fields(&out.stdout);
        Ok(json!({"slot": slot, "sound": f.get("fsck").map(String::as_str) == Some("ok"), "fsck": f.get("fsck"), "version": f.get("version").filter(|v| *v != "none")}))
    }

    /// An install that ended, read once: how it went and the updater's last lines; the tablet removes the image.
    pub async fn os_done(&self, device: &str) -> Result<Value, LinkError> {
        let out = self.os_run(device, "os-done", Duration::from_secs(60), "the tablet did not say how the install went").await?;
        let last = out.stdout.lines().last().unwrap_or("");
        let f = fields(last);
        let log: Vec<&str> = out.stdout.lines().filter_map(|l| l.strip_prefix("log ")).collect();
        tracing::info!(target: "audit", "tablet link: os-done of device {device}: {}", f.get("result").map(String::as_str).unwrap_or("unknown"));
        Ok(json!({"worked": f.get("result").map(String::as_str) == Some("done"), "pending": f.get("pending").map(String::as_str) == Some("1"), "log": log}))
    }

    /// The slot the next restart boots switched to `slot`; nothing restarts. Only on the owner's confirmed press.
    pub async fn os_switch(&self, device: &str, slot: u32) -> Result<Value, LinkError> {
        if slot != 2 && slot != 3 {
            return Err(LinkError::Refused("a slot is 2 or 3".into()));
        }
        let result = self.os_run(device, &format!("os-switch {slot}"), CHECK, "the tablet did not switch").await;
        tracing::info!(target: "audit", "tablet link: os-switch {slot} of device {device}: {}", if result.is_ok() { "ok" } else { "failed" });
        let f = fields(&result?.stdout);
        Ok(json!({"next": f.get("next").and_then(|d| slot_of(d))}))
    }

    /// An uploaded image checked by its name against the tablet, then sent and installed on its own, holding the
    /// tablet until the updater has started; `upload` is removed at the end. Only on the owner's confirmed press.
    pub fn os_install_start(self: &Arc<Self>, device: &str, name: &str, upload: PathBuf) -> Result<String, LinkError> {
        let refuse = |e: LinkError| {
            let _ = std::fs::remove_file(&upload);
            Err(e)
        };
        let Some(info) = self.info(device).filter(|i| i.linked) else { return refuse(LinkError::NotLinked) };
        let Some(version) = image_version(name, &info.board) else {
            return refuse(LinkError::Refused(format!("{name} is not a reMarkable image for this tablet, of 3.22 or later")));
        };
        if !self.busy.lock().unwrap().insert(device.to_string()) {
            return refuse(LinkError::Busy);
        }
        struct Owned(Arc<Links>, String, PathBuf);
        impl Drop for Owned {
            fn drop(&mut self) {
                self.0.busy.lock().unwrap().remove(&self.1);
                let _ = std::fs::remove_file(&self.2);
            }
        }
        let held = Owned(self.clone(), device.to_string(), upload.clone());
        let job = Job { kind: "os-install", bytes: Arc::default(), done: 0, total: 0, started: chrono::Utc::now().to_rfc3339(), ended: String::new(), error: String::new() };
        let bytes = job.bytes.clone();
        self.jobs.lock().unwrap().insert(device.to_string(), job);
        let (links, device) = (self.clone(), device.to_string());
        tokio::spawn(async move {
            let ended = links.os_send(&device, &upload, &bytes).await;
            drop(held);
            tracing::info!(target: "audit", "tablet link: os-install of device {device}: {}", if ended.is_ok() { "started" } else { "failed" });
            if let Some(j) = links.jobs.lock().unwrap().get_mut(&device) {
                match ended {
                    Ok(said) => j.ended = said,
                    Err(e) => {
                        j.ended = "failed".into();
                        j.error = e.to_string();
                    }
                }
            }
        });
        Ok(version)
    }

    async fn os_send(&self, device: &str, upload: &Path, bytes: &AtomicU64) -> Result<String, LinkError> {
        let path = upload.to_path_buf();
        let (size, sum) = tokio::task::spawn_blocking(move || -> std::io::Result<(u64, String)> {
            let mut file = std::fs::File::open(&path)?;
            let mut hash = Sha256::new();
            let mut buf = vec![0u8; 1 << 16];
            let mut size = 0u64;
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hash.update(&buf[..n]);
                size += n as u64;
            }
            Ok((size, hash.finalize().iter().map(|b| format!("{b:02x}")).collect()))
        })
        .await
        .map_err(|e| LinkError::Failed(e.to_string()))?
        .map_err(|e| LinkError::Failed(format!("the image could not be read: {e}")))?;
        if let Some(j) = self.jobs.lock().unwrap().get_mut(device) {
            j.total = size;
        }
        let mut conn = self.os_conn(device).await?;
        let out = async {
            let file = tokio::fs::File::open(upload).await.map_err(|e| LinkError::Failed(e.to_string()))?;
            conn.run_from(&format!("os-install {size} {sum}"), file, TRANSFER).await
        }
        .await;
        conn.close().await;
        let out = out?;
        bytes.store(size, Ordering::Relaxed);
        if out.code != Some(0) {
            return Err(Self::os_failed(&out, "the tablet did not start the install"));
        }
        Ok("started".into())
    }
}
