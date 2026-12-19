//! The queue's routes, and the server as the queue runs through it ([`AppBackend`]).

use super::{Backend, BoxFuture, Entry, Known, Outcome, Ready};
use crate::api::{Admin, App, S};
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use axum::{Json, Router};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, Weak};

pub fn routes() -> Router<S> {
    Router::new().route("/ui/api/tablets/{device}/queue", get(list).post(add)).route("/ui/api/tablets/{device}/queue/{id}", delete(cancel))
}

/// The tablet link's actions the queue takes, with their words, whether they start the interface again, and whether
/// they run only once confirmed by name. Pair, the sleep screen, xovi's debug and Unpair are pressed on the page only.
const LINK_ACTIONS: &[(&str, &str, bool, bool)] = &[
    ("restart", "Restart the interface", true, false),
    ("reapply", "Reconnect", true, false),
    ("install-patches", "Install the cloud patches", true, false),
    ("install-tripletap", "Install triple-tap", true, false),
    ("install-obsidian", "Install the Obsidian menu entry", true, false),
    ("install-paprika", "Install rMPaprika", true, false),
    ("repair-config", "Repair a client's settings", true, false),
    ("install-converter", "Install Convert", true, false),
    ("remove-converter", "Remove Convert", true, false),
    ("rebuild-hashtable", "Rebuild the hash table", true, false),
    ("fetch-templates", "Copy the page templates", false, false),
    ("fetch-fonts", "Copy the fonts", false, false),
    ("sleep-screen-reset", "Put the sleep screen back", false, false),
    ("updates-off", "Turn automatic updates off", false, true),
    ("updates-on", "Turn automatic updates on", false, true),
    ("vellum-reenable", "Re-enable the system partition mods", true, false),
    ("vellum-uninstall", "Uninstall Vellum", true, true),
    ("vellum-uninstall-all", "Uninstall Vellum and its mods", true, true),
];

/// Whether `by` may still run an action on `device`: an administrator, and the tablet paired to them and linked.
/// The package manager's own queue asks the same.
pub fn gate(app: &App, by: &str, device: &str) -> Option<String> {
    if !app.st.get_user(by).is_ok_and(|u| u.is_admin) {
        return Some("the account that asked is no longer an administrator".into());
    }
    let paired = app.db.devices(by).unwrap_or_default().iter().any(|d| d["id"].as_str() == Some(device));
    if !paired || crate::link::unpaired(device) || !app.links.info(device).is_some_and(|i| i.linked) {
        return Some("the tablet is no longer paired and linked to that account".into());
    }
    None
}

/// The server as the queue runs through it. It holds the app weakly: the app holds the queue.
pub struct AppBackend(pub Weak<App>);

impl AppBackend {
    fn app(&self) -> Option<Arc<App>> {
        self.0.upgrade()
    }
}

/// A package action's verb and names, from `mods:<verb>` and `args.names`.
fn mods_action(action: &str, args: &Value) -> Option<(&'static str, String)> {
    let verb = match action.strip_prefix("mods:")? {
        "add" => "add",
        "remove" => "remove",
        "upgrade" => "upgrade",
        _ => return None,
    };
    let names: Vec<&str> = args["names"].as_array()?.iter().map(|n| n.as_str()).collect::<Option<_>>()?;
    let joined = names.join(",");
    crate::mods::Manager::names(verb, &joined).ok()?;
    Some((verb, joined))
}

impl Backend for AppBackend {
    fn known(&self, action: &str, args: &Value) -> Option<Known> {
        if let Some((verb, names)) = mods_action(action, args) {
            let words = match verb {
                "add" => "Install",
                "remove" => "Remove",
                _ => "Update",
            };
            let names = if names == "all" { "all mods".to_string() } else { names.replace(',', ", ") };
            // as the press and the package manager's own queue: only with the verb confirmed
            return Some(Known { label: format!("{words} {names}"), restarts: true, confirm: true });
        }
        let (_, label, restarts, confirm) = LINK_ACTIONS.iter().find(|a| a.0 == action)?;
        if action == "repair-config" && !matches!(args["client"].as_str(), Some("rmobsidian" | "rmpaprika")) {
            return None;
        }
        Some(Known { label: label.to_string(), restarts: *restarts, confirm: *confirm })
    }

    fn gate(&self, by: &str, device: &str) -> Option<String> {
        match self.app() {
            Some(app) => gate(&app, by, device),
            None => Some("the server is stopping".into()),
        }
    }

    fn ready<'a>(&'a self, device: &'a str) -> BoxFuture<'a, Ready> {
        Box::pin(async move {
            let Some(app) = self.app() else { return Ready::default() };
            // the link's quiet read of the tablet, kept 20 seconds
            let r = app.links.ready_kept(device).await;
            let busy = app.links.running(device).or_else(|| (r.reach == "busy").then(|| "another action on the tablet".to_string()));
            Ready { reachable: r.reach == "ok", busy, battery: r.battery, restarts_ok_at: r.next_ok_at() }
        })
    }

    fn run<'a>(&'a self, e: &'a Entry) -> BoxFuture<'a, Outcome> {
        Box::pin(async move {
            let Some(app) = self.app() else { return Outcome::NotNow("the server is stopping".into()) };
            if let Some((verb, names)) = mods_action(&e.action, &e.args) {
                return match app.mods.act(&e.device, verb, &names).await {
                    Ok(r) if r.get("held").is_some() => Outcome::NotNow(r["error"].as_str().unwrap_or("the tablet held it back").to_string()),
                    Ok(r) if r["ok"] == true => Outcome::Done(format!("{} done.", e.label)),
                    Ok(r) => Outcome::Failed(r["error"].as_str().unwrap_or("Vellum failed").to_string()),
                    Err(err) if err.starts_with("another package action runs") => Outcome::NotNow(err),
                    Err(err) => Outcome::Failed(err),
                };
            }
            run_link(&app, e).await
        })
    }
}

/// A link action, through the same function as a press on the page: the link checks the tablet and the account again.
async fn run_link(app: &S, e: &Entry) -> Outcome {
    let ask = ask(e.by.clone(), e.upstream.clone(), &e.args);
    match crate::link::api::run_action(app, &e.device, &e.action, &ask).await {
        Ok(_) => Outcome::Done(format!("{} done.", e.label)),
        Err(err) if not_now(&err) => Outcome::NotNow(err.to_string()),
        Err(err) => Outcome::Failed(err.to_string()),
    }
}

/// A press of a link action as the queue makes it: confirmed where its entry was, never Install anyway, now.
fn ask(uid: String, upstream: String, args: &Value) -> crate::link::api::Ask {
    crate::link::api::Ask {
        uid,
        upstream,
        replace: args["replace"] == true,
        confirmed: args["confirmed"].as_str().unwrap_or_default().to_string(),
        client: args["client"].as_str().unwrap_or_default().to_string(),
        anyway: false,
        later: false,
    }
}

/// The link's answers that mean "not now": the tablet away or held by something else.
fn not_now(e: &crate::link::LinkError) -> bool {
    use crate::link::LinkError::*;
    matches!(e, Unreachable | Busy | HeldBy(_) | Locked)
}

/// The administrator's own linked tablet, or the answer that refuses it.
fn own(app: &App, admin: &Admin, device: &str) -> Result<(), Response> {
    let devices = app.db.devices(&admin.0.uid).unwrap_or_default();
    let mine = devices.iter().any(|d| d["id"].as_str() == Some(device));
    if !crate::link::valid_device(device) || !mine || !app.links.info(device).is_some_and(|i| i.linked) {
        return Err((StatusCode::NOT_FOUND, Json(json!({"error": "not one of your linked tablets"}))).into_response());
    }
    Ok(())
}

#[derive(Deserialize)]
struct AddRequest {
    action: String,
    #[serde(default)]
    args: Value,
    when: String,
}

/// POST: queues an action; answers `{id, runAt}`.
async fn add(State(app): State<S>, ConnectInfo(addr): ConnectInfo<std::net::SocketAddr>, admin: Admin, headers: HeaderMap, Path(device): Path<String>, Json(req): Json<AddRequest>) -> Response {
    if let Err(r) = own(&app, &admin, &device) {
        return r;
    }
    let args = if req.args.is_null() { json!({}) } else { req.args };
    if !args.is_object() || args.to_string().len() > 4096 {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "args is a small object"}))).into_response();
    }
    let upstream = crate::tablet::upstream(&app, &headers, addr.ip());
    match app.queue.add(&admin.0.uid, &device, &req.action, args, &req.when, &upstream, Utc::now()) {
        Ok(e) => {
            // looked at now, not only at the next tick
            let q = app.queue.clone();
            tokio::spawn(async move { q.tick(Utc::now()).await });
            Json(json!({"id": e.id, "runAt": e.run_at})).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({"error": e}))).into_response(),
    }
}

/// GET: the tablet's entries.
async fn list(State(app): State<S>, admin: Admin, Path(device): Path<String>) -> Response {
    if let Err(r) = own(&app, &admin, &device) {
        return r;
    }
    Json(app.queue.json(&device, Utc::now())).into_response()
}

/// DELETE: cancels an entry; answers whether it was running (it then finishes, and nothing comes after it).
async fn cancel(State(app): State<S>, admin: Admin, Path((device, id)): Path<(String, u64)>) -> Response {
    if let Err(r) = own(&app, &admin, &device) {
        return r;
    }
    match app.queue.cancel(&admin.0.uid, &device, id) {
        Some(running) => Json(json!({"cancelled": true, "running": running})).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({"error": "no such waiting action"}))).into_response(),
    }
}

#[cfg(test)]
mod link_tests {
    use super::*;
    use crate::link::LinkError;

    #[test]
    fn a_waiting_link_action_presses_as_its_entry_said_and_never_anyway() {
        let a = ask("admin".into(), "up".into(), &json!({"replace": true, "confirmed": "restart", "client": "rmpaprika", "anyway": true}));
        assert_eq!((a.uid.as_str(), a.upstream.as_str(), a.replace, a.confirmed.as_str(), a.client.as_str()), ("admin", "up", true, "restart", "rmpaprika"));
        assert!(!a.anyway && !a.later);
    }

    #[test]
    fn a_package_action_waits_only_once_its_verb_is_confirmed() {
        let b = AppBackend(std::sync::Weak::new());
        for action in ["mods:add", "mods:remove", "mods:upgrade"] {
            assert!(b.known(action, &json!({"names": ["appload"]})).is_some_and(|k| k.confirm), "{action}");
        }
    }

    #[test]
    fn the_press_only_actions_are_not_queue_actions() {
        // Unlink, Unpair, Pair, Put back and taking documents back, a software install, a slot switch and a reboot
        for name in ["unlink", "unpair", "pair", "putback", "restore", "os-install", "os-slot", "os-reboot", "reboot"] {
            assert!(!LINK_ACTIONS.iter().any(|(a, ..)| *a == name), "{name} must run only on a press");
        }
    }

    #[test]
    fn only_an_away_or_held_tablet_waits_again() {
        for e in [LinkError::Unreachable, LinkError::Busy, LinkError::HeldBy("a backup".into()), LinkError::Locked] {
            assert!(not_now(&e), "{e}");
        }
        for e in [LinkError::NotLinked, LinkError::Failing, LinkError::Untested("3.99".into()), LinkError::KeyRefused] {
            assert!(!not_now(&e), "{e}");
        }
    }
}
