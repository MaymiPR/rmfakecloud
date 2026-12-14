//! What the integration remembers (per user, in the data folder), the settings it follows (the rMObsidian plugin's
//! settings file in the vault, which this server's web ui writes too), and the status it reports back (the
//! plugin's status file).
//!
//! The state has rMObsidian's shape, so a state file of the rMObsidian Server can be brought over as it is.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const IMPORT_DIR: &str = "reMarkable";
pub const SETTINGS_FILE: &str = "reMarkable/rMObsidian settings.json";
pub const STATUS_FILE: &str = "reMarkable/rMObsidian status.json";
pub const TOP_LEVEL: &str = "(top level)";
pub const TRASH_DAYS: f64 = 30.0;

pub fn now() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64 / 1000.0
}

pub fn sha1_hex(data: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    hex::encode(Sha1::digest(data))
}

// ------------------------------------------------------------------ settings

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub id: String,
    pub typ: String,
    pub target: Option<String>,
    pub kind: Option<String>,
    pub to: Option<String>,
}

/// The plugin's settings, with rMObsidian's defaults for whatever a file leaves out.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub paused: bool,
    /// vault folder -> on/off, only folders chosen by hand ("" is the top level)
    pub send: BTreeMap<String, bool>,
    /// reMarkable folder -> on/off, likewise
    pub import: BTreeMap<String, bool>,
    pub text_size: String,
    pub write_back: bool,
    pub page_images: bool,
    pub bring_back: bool,
    /// ask, join, remarkable or obsidian
    pub conflicts: String,
    /// keep, restore or delete
    pub copy_deleted: String,
    /// trash or permanent
    pub removal: String,
    pub agreed: bool,
    pub requests: Vec<Request>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            paused: false,
            send: BTreeMap::new(),
            import: BTreeMap::new(),
            text_size: "medium".into(),
            write_back: true,
            page_images: true,
            bring_back: true,
            conflicts: "ask".into(),
            copy_deleted: "keep".into(),
            removal: "trash".into(),
            agreed: false,
            requests: Vec::new(),
        }
    }
}

impl Settings {
    /// Reads a settings file: unknown keys are ignored and missing ones take their default, so an older or newer
    /// plugin does no harm.
    pub fn from_json(data: &Value) -> Settings {
        let mut s = Settings { paused: data.get("paused") == Some(&Value::Bool(true)), ..Default::default() };
        for (kind, slot) in [("send", &mut s.send), ("import", &mut s.import)] {
            if let Some(m) = data.get(kind).and_then(|v| v.as_object()) {
                *slot = m.iter().filter_map(|(k, v)| v.as_bool().map(|b| (k.trim_matches('/').to_string(), b))).collect();
            }
        }
        if let Some(t) = data.pointer("/pdf/textSize").and_then(|v| v.as_str()).filter(|t| ["small", "medium", "large"].contains(t)) {
            s.text_size = t.into();
        }
        if let Some(m) = data.pointer("/conflicts/mode").and_then(|v| v.as_str()).filter(|t| ["ask", "join", "remarkable", "obsidian"].contains(t)) {
            s.conflicts = m.into();
        }
        for (ptr, slot) in [("/notebooks/writeBack", &mut s.write_back), ("/notebooks/pageImages", &mut s.page_images), ("/ink/bringBack", &mut s.bring_back)] {
            if let Some(b) = data.pointer(ptr).and_then(|v| v.as_bool()) {
                *slot = b;
            }
        }
        if let Some(d) = data.get("deletions") {
            if let Some(c) = d.get("copyDeleted").and_then(|v| v.as_str()).filter(|t| ["keep", "restore", "delete"].contains(t)) {
                s.copy_deleted = c.into();
            }
            if let Some(r) = d.get("removal").and_then(|v| v.as_str()).filter(|t| ["trash", "permanent"].contains(t)) {
                s.removal = r.into();
            }
            s.agreed = d.get("agreed") == Some(&Value::Bool(true));
        }
        if let Some(rs) = data.get("requests").and_then(|v| v.as_array()) {
            let txt = |r: &Value, k: &str| r.get(k).and_then(|v| v.as_str()).map(String::from);
            s.requests = rs
                .iter()
                .filter_map(|r| Some(Request { id: txt(r, "id")?, typ: txt(r, "type")?, target: txt(r, "target"), kind: txt(r, "kind"), to: txt(r, "to") }))
                .take(50)
                .collect();
        }
        s
    }

    /// The settings written into `base` (the file as it is), keeping whatever else it holds.
    pub fn to_json(&self, base: &Value) -> Value {
        let mut v = if base.is_object() { base.clone() } else { json!({}) };
        if v.get("version").is_none() {
            v["version"] = 1.into();
        }
        v["paused"] = self.paused.into();
        v["send"] = json!(self.send);
        v["import"] = json!(self.import);
        let mut set = |group: &str, key: &str, val: Value| {
            if !v.get(group).is_some_and(|g| g.is_object()) {
                v[group] = json!({});
            }
            v[group][key] = val;
        };
        set("pdf", "textSize", self.text_size.clone().into());
        set("notebooks", "writeBack", self.write_back.into());
        set("notebooks", "pageImages", self.page_images.into());
        set("ink", "bringBack", self.bring_back.into());
        set("conflicts", "mode", self.conflicts.clone().into());
        set("deletions", "copyDeleted", self.copy_deleted.clone().into());
        set("deletions", "removal", self.removal.clone().into());
        set("deletions", "agreed", self.agreed.into());
        let reqs: Vec<Value> = self
            .requests
            .iter()
            .map(|r| {
                let mut o = json!({"id": r.id, "type": r.typ});
                for (k, val) in [("target", &r.target), ("kind", &r.kind), ("to", &r.to)] {
                    if let Some(x) = val {
                        o[k] = x.clone().into();
                    }
                }
                o
            })
            .collect();
        v["requests"] = reqs.into();
        v
    }

    pub fn permanent(&self) -> bool {
        self.removal == "permanent" && self.agreed
    }
}

/// The folders that sync: a folder's own choice, else its nearest parent's, else no. The top level ("") is a choice
/// of its own and no folder's parent.
pub fn chosen(explicit: &BTreeMap<String, bool>, paths: impl IntoIterator<Item = String>) -> std::collections::BTreeSet<String> {
    let on = |path: &str| {
        let mut p = path;
        loop {
            if let Some(v) = explicit.get(p) {
                return *v;
            }
            match p.rsplit_once('/') {
                Some((parent, _)) => p = parent,
                None => return false,
            }
        }
    };
    let mut all: std::collections::BTreeSet<String> = paths.into_iter().collect();
    all.insert(String::new());
    all.into_iter().filter(|p| on(p)).collect()
}

// ------------------------------------------------------------------ state

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PageState {
    pub name: String,
    pub text: String,
    pub written: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format_after: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_from: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_to: Option<u64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub force: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Notebook {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stamp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    pub files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    pub pages: BTreeMap<String, PageState>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub on: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dropped: bool,
    /// put in the server's archive: off the reMarkable for now, its notes kept; it syncs again once restored
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_was: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_now: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Sent {
    pub hash: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dropped: bool,
    /// its copy was put in this server's archive (dropped too)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tagged: bool,
    /// the reMarkable's text at the last look (None right after the server wrote the page)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub md: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seen: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tries: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fresh: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format_after: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pushed: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_from: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_to: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_was: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_now: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub force: bool,
    /// the notebook this PDF was drawn from, now in this server's archive: switching to a notebook again brings it
    /// back while the note is unchanged
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shelf: Option<Box<Shelf>>,
    /// the document this one took the place of at the last switch: a request that still names it (a second tap
    /// before the reMarkable synced) was answered by that switch already
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced: Option<String>,
}

/// A notebook put away by Back to PDF, with what is needed to take it up again.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Shelf {
    /// its id in the archive
    pub notebook: String,
    /// the note's hash when it was put away
    pub hash: String,
    /// its record as a notebook
    pub record: Sent,
    /// the note's text the notebook was last in step with
    pub base: String,
    /// the dated ink note and its files, drawn from it for the vault
    pub ink: Vec<String>,
}

impl Sent {
    /// Forgets everything about editing as a notebook.
    pub fn clear_edit(&mut self) {
        let keep = Sent { hash: self.hash.clone(), path: self.path.clone(), id: self.id.clone(), dropped: self.dropped, archived: self.archived, replaced: self.replaced.clone(), ..Default::default() };
        *self = keep;
    }
    pub fn notebook(&self) -> bool {
        self.mode.as_deref() == Some("notebook")
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Ink {
    pub stamp: String,
    pub files: Vec<String>,
    pub v: u32,
    /// the document the files were drawn from: a later document at the same place leaves them alone
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TrashItem {
    pub id: String,
    pub r#where: String,
    pub path: String,
    pub from: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Conflict {
    pub id: String,
    pub note: String,
    pub copy: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Waiting {
    pub id: String,
    pub count: usize,
    pub items: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct State {
    pub notebooks: BTreeMap<String, Notebook>,
    pub sent: BTreeMap<String, Sent>,
    pub ink: BTreeMap<String, Ink>,
    pub trash: Vec<TrashItem>,
    pub conflicts: Vec<Conflict>,
    pub done: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<Waiting>,
    /// the note text each notebook was last in step with (rMObsidian kept these as files beside its state)
    pub edit_base: BTreeMap<String, String>,
    /// removals allowed from the web ui or the plugin (rMObsidian kept these in memory)
    pub approved: Vec<String>,
    /// folders made for a note and its ink ("Trip/" for "Trip.md"): they stay the note's, also without an ink note
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub note_folders: BTreeSet<String>,
}

impl State {
    /// rMObsidian's state.json brought over. Its folder choices lived in the settings file already; what it knew
    /// of notebooks, sent notes, ink, the trash and conflicts carries over.
    pub fn from_rmobsidian(v: &Value) -> anyhow::Result<State> {
        let mut s: State = serde_json::from_value(json!({
            "notebooks": v.get("notebooks").cloned().unwrap_or(json!({})),
            "sent": v.get("sent").cloned().unwrap_or(json!({})),
            "ink": v.get("ink").cloned().unwrap_or(json!({})),
            "trash": v.get("trash").cloned().unwrap_or(json!([])),
            "conflicts": v.get("conflicts").cloned().unwrap_or(json!([])),
            "done": v.get("done").cloned().unwrap_or(json!([])),
        }))?;
        // the stamps were rmapi's ("version|modified"): every notebook and ink note is looked at again once
        for nb in s.notebooks.values_mut() {
            nb.stamp = None;
        }
        for ink in s.ink.values_mut() {
            ink.stamp.clear();
        }
        // a notebook being edited is compared again with the note as it is now
        for sent in s.sent.values_mut() {
            if sent.notebook() {
                sent.seen = None;
            }
        }
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_read_and_written() {
        let s = Settings::from_json(&json!({"paused": true, "send": {"Notes/": true, "x": "no"}, "pdf": {"textSize": "huge"},
            "conflicts": {"mode": "join"}, "deletions": {"removal": "permanent", "agreed": true}, "requests": [{"id": "1", "type": "allow", "target": "w"}, {"type": "bad"}],
            "display": {"remarkableNumbers": true}}));
        assert!(s.paused && s.send.get("Notes") == Some(&true) && s.send.len() == 1);
        assert_eq!((s.text_size.as_str(), s.conflicts.as_str()), ("medium", "join"));
        assert!(s.permanent() && s.requests.len() == 1);
        // what the server does not use is kept when it writes the file
        let base = json!({"display": {"remarkableNumbers": true}});
        let out = s.to_json(&base);
        assert_eq!(out["display"]["remarkableNumbers"], true);
        assert_eq!(Settings::from_json(&out), s);
    }

    #[test]
    fn folders_follow_their_parents() {
        let explicit: BTreeMap<String, bool> = [("A".to_string(), true), ("A/B/C".to_string(), false)].into();
        let got = chosen(&explicit, ["A", "A/B", "A/B/C", "A/B/C/D", "Z"].map(String::from));
        assert_eq!(got.into_iter().collect::<Vec<_>>(), ["A", "A/B"]);
    }

    #[test]
    fn rmobsidian_state_carries_over() {
        let old = json!({"folders": {}, "notebooks": {"n1": {"stamp": "3|x", "dir": "reMarkable/Nb", "pages": {"p": {"name": "Page 01", "text": "t", "written": "w"}}, "on": true}},
            "sent": {"a.md": {"hash": "h", "path": "Obsidian/a", "mode": "notebook", "seen": "1|y"}}, "trash": [{"id": "t", "where": "vault", "path": "p", "from": "f", "at": 1}]});
        let s = State::from_rmobsidian(&old).unwrap();
        assert_eq!(s.notebooks["n1"].dir.as_deref(), Some("reMarkable/Nb"));
        assert_eq!(s.notebooks["n1"].stamp, None);
        assert_eq!(s.notebooks["n1"].pages["p"].text, "t");
        assert!(s.sent["a.md"].notebook() && s.sent["a.md"].seen.is_none());
        assert_eq!(s.trash.len(), 1);
    }
}
