//! What a tablet's Vellum has, as the link's `vellum-state` says it, and the link's Vellum actions.

use crate::link::{LinkError, Output};
use base64::Engine;
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The link's Vellum actions; their names are the dispatcher's.
pub const STATE: &str = "vellum-state";
pub const ADD: &str = "vellum-add";
pub const DEL: &str = "vellum-del";
pub const UPGRADE: &str = "vellum-upgrade";

/// Runs one of the link's Vellum actions on a tablet: (device, action, argument).
pub type Runner = Arc<dyn Fn(String, &'static str, String) -> BoxFuture<'static, Result<Output, LinkError>> + Send + Sync>;

/// What a tablet's Vellum has, as it was read last.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub present: bool,
    /// the tablet's software (`IMG_VERSION`) and the one Vellum was last set up for
    pub os: String,
    pub osver: String,
    pub arch: String,
    pub machine: String,
    /// whether the packages need `vellum reenable` after a software update: ok, needed or unneeded
    pub reenable: String,
    pub installed: BTreeMap<String, String>,
    pub world: Vec<String>,
    /// packages with a file that differs from what Vellum installed, or is gone
    pub changed: BTreeSet<String>,
    pub read_at: String,
    /// when the tablet's start guard lets a Vellum action through again, when it said at the read that it would not
    /// (a dispatcher that says so); empty when it would, or did not say
    #[serde(default)]
    pub starts_clear_at: String,
}

/// The seconds a start guard of the given time could be past: every start it counts is within the last 10 minutes.
pub const GUARD_WINDOW: u64 = 600;

/// The tablet's start guard held a Vellum action back: the interface was started `count` times in the last 10
/// minutes, and Vellum may start it again. `clear_in` is how long until it lets the action through, when the
/// dispatcher says (`homecloud-link starts count=N clear-in=S`); else at most [`GUARD_WINDOW`].
#[derive(Debug, Clone, PartialEq)]
pub struct Wait {
    pub count: u32,
    pub clear_in: Option<u64>,
}

impl Wait {
    /// The seconds to wait, at least one.
    pub fn seconds(&self) -> u64 {
        self.clear_in.unwrap_or(GUARD_WINDOW).max(1)
    }

    /// "Try again in N minutes", rounded up; "in up to 10 minutes" when the tablet did not say.
    pub fn when(&self) -> String {
        match self.clear_in {
            None => "in up to 10 minutes".into(),
            Some(s) if s <= 60 => "in a minute".into(),
            Some(s) => format!("in {} minutes", s.div_ceil(60)),
        }
    }
}

/// The dispatcher's `homecloud-link starts count=N clear-in=S` line, when it has one.
fn starts_line(said: &str) -> Option<(u32, u64)> {
    let line = said.lines().rev().find_map(|l| l.strip_prefix("homecloud-link starts "))?;
    let kv: BTreeMap<&str, &str> = line.split_whitespace().filter_map(|w| w.split_once('=')).collect();
    Some((kv.get("count")?.parse().ok()?, kv.get("clear-in")?.parse().ok()?))
}

/// Whether a Vellum action was refused by the tablet's start guard, and for how long.
pub fn held_back(out: &Output) -> Option<Wait> {
    let said = out.stderr.split("the interface was started ").nth(1)?;
    if out.code != Some(4) || !said.contains(" times in the last 10 minutes") {
        return None;
    }
    let count = said.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(2);
    let clear_in = starts_line(&out.stdout).map(|(_, s)| s).filter(|s| *s <= GUARD_WINDOW);
    Some(Wait { count, clear_in })
}

/// apk's checksum of a file, `Q1` and the base64 of its sha1, against the sha1 the tablet read, in hex.
fn same_sum(z: &str, hex: &str) -> bool {
    let Some(b64) = z.strip_prefix("Q1") else { return true };
    match base64::engine::general_purpose::STANDARD.decode(b64) {
        Ok(raw) => hex::encode(raw).eq_ignore_ascii_case(hex),
        // a checksum this server does not read is not held against the file
        Err(_) => true,
    }
}

/// Reads the answer of `vellum-state`.
pub fn parse(said: &str) -> Option<State> {
    let mut lines = said.lines();
    let head = lines.find_map(|l| l.strip_prefix("homecloud-link vellum-state"))?;
    let kv: BTreeMap<&str, &str> = head.split_whitespace().filter_map(|w| w.split_once('=')).collect();
    let get = |k: &str| kv.get(k).copied().unwrap_or("").to_string();
    let mut s = State {
        present: kv.get("present") == Some(&"yes"),
        os: get("os"),
        osver: get("osver"),
        arch: get("arch"),
        machine: get("machine").replace('_', " "),
        reenable: get("reenable"),
        read_at: crate::util::now_rfc3339nano(),
        ..State::default()
    };
    if let Some((_, wait)) = starts_line(said).filter(|(_, w)| (1..=GUARD_WINDOW).contains(w)) {
        s.starts_clear_at = (chrono::Utc::now() + chrono::Duration::seconds(wait as i64)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    }
    for line in lines {
        let w: Vec<&str> = line.split_whitespace().collect();
        match w.as_slice() {
            ["installed", name, version] if super::valid_name(name) => {
                s.installed.insert(name.to_string(), version.to_string());
            }
            ["world", entry] => s.world.push(entry.to_string()),
            // `file NAME Z SHA1 PATH` (dispatcher 22), or without the path
            ["file", name, z, hex, ..] if super::valid_name(name) && (*hex == "missing" || !same_sum(z, hex)) => {
                s.changed.insert(name.to_string());
            }
            _ => {}
        }
    }
    Some(s)
}

/// apk's architecture names, from `uname -m`.
pub fn apk_arch(uname: &str) -> &'static str {
    match uname {
        "armv7l" | "armv7" => "armv7",
        _ => "aarch64",
    }
}

/// What a writing action said, from the dispatcher's last line (`homecloud-link vellum ACTION ARG code=N ui=STATE
/// back=B`): the action's exit code (7 when it was taken back for another version or an interface that did not
/// settle), the interface's state after it (running, started, restored without the mods, down, or held: not started
/// again because that would be its 5th start in 10 minutes), whether it was taken back (none, taken, failed, or earlier:
/// an earlier action that did not finish was taken back first), and Vellum's lines.
pub fn outcome(out: &Output) -> Result<(i32, String, String, Vec<String>), String> {
    let lines: Vec<String> = out.stdout.lines().map(str::to_string).collect();
    let last = lines.iter().rev().find_map(|l| l.strip_prefix("homecloud-link vellum "));
    let word = |k: &str| last.and_then(|l| l.split_whitespace().find_map(|w| w.strip_prefix(k)).map(str::to_string));
    let code = word("code=").and_then(|c| c.parse().ok());
    let ui = word("ui=").unwrap_or_default();
    let back = word("back=").unwrap_or_default();
    match (out.code, code) {
        (Some(0), Some(c)) => Ok((c, ui, back, lines.into_iter().filter(|l| !l.starts_with("homecloud-link ")).collect())),
        (Some(3), _) => Err(LinkError::Failing.to_string()),
        (Some(5), _) => Err("another Vellum action runs on the tablet: wait for it, then try again".into()),
        (Some(6), _) => Err("Vellum is not installed on the tablet".into()),
        _ => Err(format!("the tablet did not run Vellum: {}", out.stderr.trim().trim_start_matches("homecloud-link: "))),
    }
}

/// Why the dispatcher took a Vellum action back, in words, from the reason it gave; else Vellum's exit code.
pub fn why(lines: &[String], code: i32) -> String {
    let has = |s: &str| lines.iter().any(|l| l.contains(s));
    if has("the interface did not settle") {
        "the tablet's interface did not keep running with it".into()
    } else if has("homecloud-link: Vellum installed ") {
        "Vellum installed another version than planned".into()
    } else if has("was ended at its time or memory limit") {
        "Vellum ran past its time or memory limit".into()
    } else {
        format!("Vellum ended with exit code {code}")
    }
}

/// The lines of Vellum's output worth showing when it failed: apk's errors, or else its last lines.
pub fn failure_lines(lines: &[String]) -> Vec<String> {
    let errors: Vec<String> = lines.iter().filter(|l| l.contains("ERROR") || l.contains("error:") || l.contains("Error")).take(8).cloned().collect();
    if errors.is_empty() {
        lines.iter().rev().take(6).rev().cloned().collect()
    } else {
        errors
    }
}
