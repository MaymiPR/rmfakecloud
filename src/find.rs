//! Find anything (`GET /ui/api/find`): one box for the signed-in person's tablets, documents, connections, the pages and actions of the
//! web ui and, for an administrator, the mods in the package index this server keeps.
//!
//! It is not `/ui/api/search`, the documents' text search, which stays as it is. Only names are searched here, never
//! what a document holds, and only the caller's own: documents of their own account,
//! tablets paired with it. Nothing is fetched to answer: the package index is the copy already kept here.

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::api::{Web, S};

/// The longest query taken, in characters: a name is never longer.
pub const LONGEST_QUERY: usize = 100;
/// Results when the page asks for no number, and the most it can ask for.
const DEFAULT_LIMIT: usize = 20;
const MOST: usize = 50;

pub fn routes() -> Router<S> {
    Router::new().route("/ui/api/find", get(find_route))
}

#[derive(Deserialize)]
struct Ask {
    #[serde(default)]
    q: String,
    #[serde(default)]
    limit: Option<usize>,
}

async fn find_route(State(app): State<S>, web: Web, Query(ask): Query<Ask>) -> Response {
    if ask.q.chars().count() > LONGEST_QUERY {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": format!("a search is at most {LONGEST_QUERY} characters")}))).into_response();
    }
    let limit = ask.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MOST);
    Json(find(&app, &web.uid, web.admin, web.sync15, &ask.q, limit)).into_response()
}

/// A place in the web ui a person can go or start from: `(title, sub, href, administrators only)`.
type Place = (&'static str, &'static str, &'static str, bool);

/// The pages of the web ui by what people call them.
const PAGES: &[Place] = &[
    ("Your account", "Name, e-mail and password", "/account", false),
    ("Change your password", "Your account", "/account", false),
    ("Devices and apps", "What is paired with your account", "/devices", false),
    ("Connections", "Obsidian, Paprika and storage", "/integrations", false),
    ("Activity", "What changed lately", "/activity", false),
    ("Archive", "Documents kept off the tablet", "/archive", false),
    ("Trash", "Documents you removed", "/trash", false),
    ("Users", "Server settings", "/admin", true),
    ("Server updates", "Server settings", "/admin", true),
    ("Mods", "Add and update what the tablet runs", "/integrations/mods", true),
];

/// What a person can start from the web ui, by what they would call it.
const ACTIONS: &[Place] = &[
    ("Add a tablet", "Pair a tablet with this server", "/devices", false),
    ("Upload a document", "Documents", "/documents", false),
    ("Screen share", "Show a tablet's screen here", "/screenshare", false),
];

/// What can be done on one of an administrator's tablets, and the section of its page that does it.
const TABLET_ACTIONS: &[(&str, &str)] = &[("Back up", "tools"), ("Keep awake", "tools"), ("Update the software of", "os"), ("Reconnect", "cloud")];

/// The kinds in the order they come when they match as well: what a person most likely wants first.
const ORDER: [&str; 7] = ["tablet", "action", "setting", "connection", "mod", "folder", "document"];

/// How well `title` answers `words` (lower case): 0 it starts with the query, 1 a word of it does, 2 it holds every
/// word; None it does not answer.
fn rank(title: &str, query: &str, words: &[&str]) -> Option<u8> {
    let t = title.to_lowercase();
    if !words.iter().all(|w| t.contains(w)) {
        return None;
    }
    Some(if t.starts_with(query) {
        0
    } else if t.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(words[0])) {
        1
    } else {
        2
    })
}

/// The best `limit` results for `q`, for `uid`.
fn find(app: &S, uid: &str, admin: bool, sync15: bool, q: &str, limit: usize) -> Vec<Value> {
    let query = q.trim().to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u8, usize, String, Value)> = Vec::new();
    let mut add = |kind: &str, title: &str, sub: &str, href: String| {
        if let Some(r) = rank(title, &query, &words) {
            let order = ORDER.iter().position(|k| *k == kind).unwrap_or(ORDER.len());
            hits.push((r, order, title.to_lowercase(), json!({"kind": if kind == "folder" { "document" } else { kind }, "title": title, "sub": sub, "href": href})));
        }
    };
    // the caller's own paired tablets, and for an administrator what can be done on each
    let tablets: Vec<(String, String)> = app.db.devices(uid).unwrap_or_default().iter().filter_map(|d| Some((d["id"].as_str()?.to_string(), d["description"].as_str().unwrap_or("").to_string()))).collect();
    for (id, name) in &tablets {
        let name = if name.is_empty() { "Tablet" } else { name.as_str() };
        add("tablet", name, "Tablet", format!("/devices/{id}"));
        if admin {
            for (verb, section) in TABLET_ACTIONS {
                add("action", &format!("{verb} {name}"), name, format!("/devices/{id}/{section}"));
            }
        }
    }
    for (title, sub, href, only_admin) in PAGES {
        if admin || !only_admin {
            add("setting", title, sub, href.to_string());
        }
    }
    for (title, sub, href, only_admin) in ACTIONS {
        if admin || !only_admin {
            add("action", title, sub, href.to_string());
        }
    }
    // the account's connections: its integrations, and Obsidian and Paprika once set up
    if let Ok(user) = app.st.get_user(uid) {
        for i in &user.integrations {
            add("connection", &i.name, &i.provider, "/integrations".into());
        }
    }
    if app.obsidian.connected(uid) {
        add("connection", "Obsidian", "Your vault", "/integrations/obsidian".into());
    }
    if app.paprika.connected(uid) {
        add("connection", "Paprika", "Your recipes", "/integrations/paprika".into());
    }
    // the mods in the index kept here, for an administrator: the package manager is theirs
    if admin {
        let mut seen = std::collections::HashSet::new();
        for arch in ["aarch64", "armv7"] {
            for p in app.mods.packages(arch).iter().flat_map(|l| l.iter()) {
                if seen.insert(p.name.clone()) {
                    add("mod", &p.name, &p.description, "/integrations/mods".into());
                }
            }
        }
    }
    // the account's own documents and folders, by name only; what is in the trash is left out
    for (id, name, folder, parent) in documents(app, uid, sync15) {
        add(if folder { "folder" } else { "document" }, &name, &parent, format!("/documents/{id}"));
    }
    hits.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    hits.into_iter().take(limit).map(|h| h.3).collect()
}

/// The account's documents and folders: id, name, whether it is a folder, and the name of the folder it is in.
fn documents(app: &S, uid: &str, sync15: bool) -> Vec<(String, String, bool, String)> {
    // (id, name, folder, parent id)
    let all: Vec<(String, String, bool, String)> = if sync15 {
        let Ok(t) = app.st.cached_tree(uid) else { return Vec::new() };
        t.docs.iter().filter(|d| !d.meta.deleted).map(|d| (d.entry.entry_name.clone(), d.meta.document_name.clone(), d.meta.collection_type == "CollectionType", d.meta.parent.clone())).collect()
    } else {
        let Ok(docs) = app.st.get_all_metadata(uid) else { return Vec::new() };
        docs.into_iter().map(|d| (d.id, d.vissible_name, d.typ == "CollectionType", d.parent)).collect()
    };
    let names: HashMap<String, String> = all.iter().filter(|d| d.2).map(|d| (d.0.clone(), d.1.clone())).collect();
    // in the trash, or in a folder that is: left out
    let trashed = |first: &str| {
        let mut parent = first.to_string();
        for _ in 0..64 {
            if parent == "trash" {
                return true;
            }
            match all.iter().find(|d| d.0 == parent) {
                Some(d) => parent = d.3.clone(),
                None => return false,
            }
        }
        false
    };
    all.iter()
        .filter(|d| !trashed(&d.3))
        .map(|d| (d.0.clone(), d.1.clone(), d.2, names.get(&d.3).cloned().unwrap_or_else(|| "My files".into())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(l: &[Value]) -> Vec<String> {
        l.iter().map(|v| v["title"].as_str().unwrap().to_string()).collect()
    }

    /// Only the caller's own documents are found, by name, with the folder they are in; another account's names never
    /// appear, nor what is in the trash.
    #[test]
    fn a_search_finds_the_caller_s_own_documents_only() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = crate::config::Config::for_tests();
        cfg.data_dir = dir.path().to_path_buf();
        let app = crate::api::App::new(std::sync::Arc::new(cfg)).unwrap();
        for id in ["alice", "bob"] {
            app.st.update_user(&crate::user::User::new(id, "CHANGE_ME").unwrap()).unwrap();
            app.st.create_empty_root(id).unwrap();
        }
        // each upload takes its file
        let pdf = || {
            let p = dir.path().join(format!("{}.pdf", uuid::Uuid::new_v4()));
            std::fs::write(&p, b"%PDF-1.4\n%%EOF\n").unwrap();
            p
        };
        let work = app.st.create_blob_folder("alice", "Work", "").unwrap();
        app.st.create_blob_document("alice", "Weekly plan.pdf", &work.id, &pdf()).unwrap();
        app.st.create_blob_document("alice", "Old plan.pdf", "trash", &pdf()).unwrap();
        app.st.create_blob_document("bob", "Secret plan.pdf", "", &pdf()).unwrap();
        let mine = find(&app, "alice", false, true, "plan", 20);
        assert_eq!(titles(&mine), ["Weekly plan"], "{mine:?}");
        assert_eq!(mine[0]["kind"], "document");
        assert_eq!(mine[0]["sub"], "Work");
        assert!(mine[0]["href"].as_str().unwrap().starts_with("/documents/"));
        let bobs = find(&app, "bob", true, true, "plan", 20);
        assert_eq!(titles(&bobs), ["Secret plan"], "bob sees his own only, also as an administrator");
        assert!(find(&app, "alice", true, true, "secret", 20).is_empty(), "another account's names never appear");
        // a folder is found as a document, by its name
        let folder = find(&app, "alice", false, true, "work", 20);
        assert_eq!(titles(&folder), ["Work"]);
        assert_eq!(folder[0]["sub"], "My files");
    }

    /// Tablets are the caller's own; administrators find what they can do on each and their pages; nobody finds
    /// another account's tablet. The best match comes first, and the limit holds.
    #[test]
    fn tablets_pages_and_actions_are_the_caller_s() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = crate::config::Config::for_tests();
        cfg.data_dir = dir.path().to_path_buf();
        let app = crate::api::App::new(std::sync::Arc::new(cfg)).unwrap();
        for id in ["alice", "bob"] {
            app.st.update_user(&crate::user::User::new(id, "CHANGE_ME").unwrap()).unwrap();
        }
        app.db.device_paired("alice", "tablet1", "Paper Pro Move").unwrap();
        app.db.device_paired("bob", "tablet2", "reMarkable 2").unwrap();
        let user = find(&app, "alice", false, true, "paper", 20);
        assert_eq!(titles(&user), ["Paper Pro Move"], "a person who is not an administrator finds the tablet, no link actions");
        assert_eq!(user[0]["href"], "/devices/tablet1");
        let admin = find(&app, "alice", true, true, "paper", 20);
        assert_eq!(titles(&admin), ["Paper Pro Move", "Back up Paper Pro Move", "Keep awake Paper Pro Move", "Reconnect Paper Pro Move", "Update the software of Paper Pro Move"]);
        assert_eq!(admin[1]["href"], "/devices/tablet1/tools");
        assert!(find(&app, "alice", true, true, "remarkable 2", 20).is_empty(), "bob's tablet is not alice's");
        // pages: an administrator's are theirs alone
        assert_eq!(titles(&find(&app, "alice", false, true, "users", 20)), Vec::<String>::new());
        assert_eq!(titles(&find(&app, "alice", true, true, "users", 20)), ["Users"]);
        assert_eq!(titles(&find(&app, "alice", false, true, "password", 20)), ["Change your password"]);
        // every word must be there, in any order; the limit holds
        assert_eq!(titles(&find(&app, "alice", true, true, "move back", 20)), ["Back up Paper Pro Move"]);
        assert_eq!(find(&app, "alice", true, true, "a", 2).len(), 2);
        assert!(find(&app, "alice", true, true, "   ", 20).is_empty(), "an empty query finds nothing");
    }

    /// A query longer than a name is refused; a limit beyond the most is held to it.
    #[tokio::test]
    async fn a_long_query_is_refused_and_the_limit_is_held() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = crate::config::Config::for_tests();
        cfg.data_dir = dir.path().to_path_buf();
        let app = crate::api::App::new(std::sync::Arc::new(cfg)).unwrap();
        app.st.update_user(&crate::user::User::new("alice", "CHANGE_ME").unwrap()).unwrap();
        let web = || Web { uid: "alice".into(), browser_id: "b".into(), admin: true, sync15: true };
        let ask = |q: String, limit: Option<usize>| Query(Ask { q, limit });
        let r = find_route(State(app.clone()), web(), ask("a".repeat(LONGEST_QUERY + 1), None)).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        let r = find_route(State(app.clone()), web(), ask("é".repeat(LONGEST_QUERY), None)).await;
        assert_eq!(r.status(), StatusCode::OK, "counted in characters, not bytes");
        let r = find_route(State(app.clone()), web(), ask("e".into(), Some(10_000))).await;
        let got: Vec<Value> = serde_json::from_slice(&axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap()).unwrap();
        assert!(!got.is_empty() && got.len() <= MOST, "{}", got.len());
    }

    #[test]
    fn a_title_that_starts_with_the_query_comes_first() {
        assert_eq!(rank("Paper Pro Move", "paper", &["paper"]), Some(0));
        assert_eq!(rank("Back up Paper Pro Move", "paper", &["paper"]), Some(1));
        assert_eq!(rank("Newspaper", "paper", &["paper"]), Some(2));
        assert_eq!(rank("Notes", "paper", &["paper"]), None);
    }
}
