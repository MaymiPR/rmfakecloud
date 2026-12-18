//! What of each piece the tablet link installs is on a tablet, against this server's pins. A piece is not installed,
//! installed at the pinned version, installed at an older pin this server knows (an update is available), or changed on
//! the tablet: its file matches no pin this server ever had, so it was changed by hand and is not replaced unasked.
//! The dispatcher reads the tablet's side at Check link and after each action (`pieces`); the states are worked out
//! when they are shown, so a server with newer pins shows the update without a new check.

use super::{clients, proxy, tripletap, CURRENT_DISPATCHER};
use serde::Serialize;
use std::collections::BTreeMap;

/// Each Home cloud patch this server shipped before the one it has now, by its sha256.
const HOMECLOUD_OLDER: &[&str] = &[
    "ad574728ed12d62ec89cea7ac74b31c6a3dcac187c236103b256ef386b55159a",
    "087ee682e23feb3e5a1f1e6a8ac184598653f47c172a821a45c9c65a76892831",
    "1249d00988f76ad6aa335f203161ad077fff77d7327e174b85f6a42cbb49636d",
    "60186598114ae3003e4a16e5be5c72aba88f39e4fdb2fc78b57aa3b726394289",
    "d1ba04de566a751dc1a68cf2d2ed8df07b3f7f4061eba2e223c221c7f0d6236e",
];
/// rMObsidian's menu entries this server pinned before, by sha256, with their commit.
const RMOBSIDIAN_OLDER: &[(&str, &str)] = &[
    ("e1c9774bea71aa751358326edf520e18b5465a3f244544755395adf0d02dda27", "7e2981fb"),
    ("27d837af319c77a5186a6a6706cc43a468f76a293020b27448ef632f61e5ae0a", "999b9f4c"),
    ("5891d6ad33dd45807727c448e7a2705e0ddb2d15d9cde7c0f840071b9bdbf346", "837bac4a"),
    ("2fbf8735d255134120649600cf1fb9c136f066084ed767644dd6c24e16c3cf9c", "402c81e9"),
];

/// One piece on one tablet.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Piece {
    /// "none", "current", "update" or "changed"; for the cloud proxy also "gone", when an OS update took its system
    /// files.
    pub state: &'static str,
    /// The version on the tablet, when it is one this server knows.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub installed: String,
    /// The version this server installs.
    pub pinned: String,
}

impl Piece {
    fn new(state: &'static str, installed: &str, pinned: &str) -> Piece {
        Piece { state, installed: installed.to_string(), pinned: pinned.to_string() }
    }
    /// An update is waiting, or the file was changed on the tablet.
    pub fn waiting(&self) -> bool {
        matches!(self.state, "update" | "changed")
    }
}

/// A file's state by its sha256: `current` holds the pinned sums, `older` the ones pinned before with their versions.
fn by_sum(sum: Option<&str>, current: &[&str], pinned: &str, older: &[(&str, &str)]) -> Piece {
    match sum {
        None | Some("none") => Piece::new("none", "", pinned),
        Some(s) if current.contains(&s) => Piece::new("current", pinned, pinned),
        Some(s) => match older.iter().find(|(o, _)| *o == s) {
            Some((_, version)) => Piece::new("update", version, pinned),
            None => Piece::new("changed", "", pinned),
        },
    }
}

/// The patches' version: the first eight digits of the Home cloud patch's sha256.
fn short(sum: &str) -> &str {
    &sum[..8.min(sum.len())]
}

/// The state of each piece the tablet said, by name, from what it has installed (`installed`, as the dispatcher's
/// `pieces` says it) and its dispatcher's version. A piece the tablet did not say is left out.
pub fn states(installed: &BTreeMap<String, String>, dispatcher: u32) -> BTreeMap<&'static str, Piece> {
    let get = |k: &str| installed.get(k).map(String::as_str);
    let mut out = BTreeMap::new();
    // a link not made yet has no dispatcher to update
    if dispatcher == 0 {
        return out;
    }
    out.insert(
        "dispatcher",
        if dispatcher >= CURRENT_DISPATCHER {
            Piece::new("current", &dispatcher.to_string(), &CURRENT_DISPATCHER.to_string())
        } else {
            Piece::new("update", &dispatcher.to_string(), &CURRENT_DISPATCHER.to_string())
        },
    );
    if let (Some(homecloud), Some(pairing)) = (get("homecloud"), get("pairing")) {
        let ours = super::homecloud_sum();
        let older: Vec<(&str, &str)> = HOMECLOUD_OLDER.iter().map(|s| (*s, short(s))).collect();
        let cloud = by_sum(Some(homecloud), &[&ours], short(&ours), &older);
        let pairing_sum = super::pairing_sum();
        let pair = by_sum(Some(pairing), &[&pairing_sum], short(&ours), &[]);
        // the two go together: either changed by hand is the patches changed, either missing an update
        let both = match (cloud.state, pair.state) {
            (_, "changed") | ("changed", _) => Piece::new("changed", "", short(&ours)),
            ("none", "none") => Piece::new("none", "", short(&ours)),
            ("current", "current") => cloud,
            _ => Piece::new("update", if cloud.state == "update" { &cloud.installed } else { "" }, short(&ours)),
        };
        out.insert("patches", both);
    }
    if let Some(sum) = get("installer") {
        let current: Vec<&str> = proxy::INSTALLERS.iter().map(|(_, s, _)| *s).collect();
        out.insert("proxy", by_sum(Some(sum), &current, proxy::VERSION, &[]));
    }
    if let Some(v) = get("tripletap") {
        out.insert(
            "tripletap",
            match v {
                "none" | "" => Piece::new("none", "", tripletap::VERSION),
                v if v == tripletap::VERSION => Piece::new("current", v, tripletap::VERSION),
                // a version is all the tablet says of it: any other one is the update to this server's
                v => Piece::new("update", v, tripletap::VERSION),
            },
        );
    }
    if let Some(sum) = get("rmobsidian") {
        out.insert("obsidian", by_sum(Some(sum), &[clients::RMOBSIDIAN_SHA256], short(clients::RMOBSIDIAN_REF), RMOBSIDIAN_OLDER));
    }
    // rm-convert: the program's sum against the one in this server's image; any other is an update, since only
    // this server's image ever installs it
    if let Some(sum) = get("converter") {
        match (sum, super::converter::sum()) {
            ("none", Some(ours)) => {
                out.insert("converter", Piece::new("none", "", short(&ours)));
            }
            (s, Some(ours)) if s == ours => {
                out.insert("converter", Piece::new("current", short(&ours), short(&ours)));
            }
            (s, Some(ours)) => {
                out.insert("converter", Piece::new("update", short(s), short(&ours)));
            }
            ("none", None) => {}
            (s, None) => {
                out.insert("converter", Piece::new("current", short(s), short(s)));
            }
        }
    }
    if let Some(sum) = get("rmpaprika") {
        let version = crate::tablet::RMPAPRIKA_VERSION;
        out.insert(
            "paprika",
            match (sum, get("sidebar")) {
                // the sidebar entry alone opens the app on a tablet without AppLoad; its file is the release's own
                ("none", Some(s)) if s != "none" => Piece::new("current", version, version),
                (sum, _) => by_sum(Some(sum), &[clients::RMPAPRIKA_APP[0].1], version, &[]),
            },
        );
    }
    out
}

/// What a dispatcher older than 16 says, read into the names of `pieces`: triple-tap's version, the integrations'
/// main files and the proxy's installer.
pub fn from_older(tripletap: Option<&str>, clients: Option<&str>, installer: Option<&str>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(t) = tripletap {
        out.insert("tripletap".into(), t.to_string());
    }
    if let Some(mut sums) = clients.and_then(|c| c.trim().strip_prefix("homecloud-link clients")).map(str::split_whitespace) {
        for name in ["rmobsidian", "rmpaprika", "sidebar"] {
            if let Some(s) = sums.next() {
                out.insert(name.into(), s.to_string());
            }
        }
    }
    if let Some(s) = installer.and_then(|i| i.trim().strip_prefix("homecloud-link installed ")) {
        out.insert("installer".into(), s.to_string());
    }
    out
}

/// How many pieces wait for an update, or were changed on the tablet.
pub fn waiting(states: &BTreeMap<&'static str, Piece>) -> usize {
    states.values().filter(|p| p.waiting()).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn each_piece_is_not_installed_installed_an_update_or_changed() {
        let ours = crate::link::homecloud_sum();
        let pairing = crate::link::pairing_sum();
        let none = states(&said(&[("homecloud", "none"), ("pairing", "none"), ("installer", "none"), ("tripletap", "none"), ("rmobsidian", "none"), ("rmpaprika", "none"), ("sidebar", "none")]), CURRENT_DISPATCHER);
        for name in ["patches", "proxy", "tripletap", "obsidian", "paprika"] {
            assert_eq!(none[name].state, "none", "{name}");
        }
        assert_eq!(none["dispatcher"].state, "current");
        assert_eq!(waiting(&none), 0);

        let current = states(
            &said(&[("homecloud", &ours), ("pairing", &pairing), ("installer", proxy::INSTALLERS[0].1), ("tripletap", tripletap::VERSION), ("rmobsidian", clients::RMOBSIDIAN_SHA256), ("rmpaprika", clients::RMPAPRIKA_APP[0].1)]),
            CURRENT_DISPATCHER,
        );
        assert!(current.values().all(|p| p.state == "current" && p.installed == p.pinned), "{current:?}");
        assert_eq!(current["obsidian"].pinned, &clients::RMOBSIDIAN_REF[..8]);

        let older = states(&said(&[("homecloud", HOMECLOUD_OLDER[0]), ("pairing", &pairing), ("tripletap", "v1.0.0"), ("rmobsidian", RMOBSIDIAN_OLDER[0].0)]), CURRENT_DISPATCHER - 1);
        assert_eq!(older["patches"], Piece::new("update", &HOMECLOUD_OLDER[0][..8], &ours[..8]));
        assert_eq!(older["tripletap"], Piece::new("update", "v1.0.0", tripletap::VERSION));
        assert_eq!(older["obsidian"], Piece::new("update", "7e2981fb", &clients::RMOBSIDIAN_REF[..8]));
        assert_eq!(older["dispatcher"], Piece::new("update", &(CURRENT_DISPATCHER - 1).to_string(), &CURRENT_DISPATCHER.to_string()));
        assert_eq!(waiting(&older), 4);
        assert!(!older.contains_key("proxy") && !older.contains_key("paprika"), "what the tablet did not say is left out");

        let changed = states(&said(&[("homecloud", &ours), ("pairing", &"1".repeat(64)), ("installer", &"2".repeat(64)), ("rmobsidian", &"3".repeat(64)), ("rmpaprika", &"4".repeat(64))]), CURRENT_DISPATCHER);
        for name in ["patches", "proxy", "obsidian", "paprika"] {
            assert_eq!(changed[name].state, "changed", "{name}");
            assert!(changed[name].installed.is_empty());
        }
        // one patch missing beside the other is an update, not a change
        assert_eq!(states(&said(&[("homecloud", &ours), ("pairing", "none")]), CURRENT_DISPATCHER)["patches"].state, "update");
        // the sidebar entry alone is rMPaprika installed
        assert_eq!(states(&said(&[("rmpaprika", "none"), ("sidebar", &"5".repeat(64))]), CURRENT_DISPATCHER)["paprika"].state, "current");
    }

    #[test]
    fn an_older_dispatcher_says_what_it_can() {
        let got = from_older(Some("v1.1.1"), Some("homecloud-link clients aa none bb\n"), Some("homecloud-link installed cc\n"));
        assert_eq!(got, said(&[("tripletap", "v1.1.1"), ("rmobsidian", "aa"), ("rmpaprika", "none"), ("sidebar", "bb"), ("installer", "cc")]));
        assert!(from_older(None, Some("something else"), None).is_empty());
    }

    #[test]
    fn the_known_older_pins_are_not_the_current_ones() {
        assert!(!HOMECLOUD_OLDER.contains(&crate::link::homecloud_sum().as_str()));
        assert!(!RMOBSIDIAN_OLDER.iter().any(|(s, _)| *s == clients::RMOBSIDIAN_SHA256));
    }
}
