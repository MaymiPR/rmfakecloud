//! The Paprika integration: the pantry and grocery lists of a Paprika 4 account on the reMarkable, the way the
//! rMPaprika Server does it, inside this server. The rMPaprika app on the reMarkable (an AppLoad app) draws what
//! `GET /paprika/api/state` sends and posts every change back; the server keeps Paprika's cloud in step.
//!
//! It is set up in the web ui (Integrations, then Paprika) with the account's e-mail address and password. What is
//! kept per user, in `users/<name>/paprika/`: `config.json` (the Paprika login and the hash of the app's token),
//! `state.json` (lines to check, changes not sent yet, the pace Paprika asked for) and `session` (Paprika's session
//! token).
//!
//! The lists can also be kept as a PDF document in the library, for use with the pen and without the app: see
//! `library`.
//!
//! Paprika's servers refuse clients that ask too often (HTTP 429), so Paprika is asked as little as possible: at the
//! set pace only while the app is open, at the idle pace otherwise, and not at all for a while after a 429.

pub mod client;
pub mod common_items;
mod library;
pub mod model;
pub mod page;

use crate::api::{Web, S};
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use client::{Client, Error};
use model::{now, Core, Line, Mark};
use page::Stroke;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// After Paprika says "too many requests" it is left alone this long (seconds).
const BACKOFF: f64 = 300.0;
/// Without a 429 for this long, Paprika is asked a little more often again.
const EASE_AFTER: f64 = 1800.0;
/// Taps are sent to Paprika together after this many seconds.
const FLUSH_SECONDS: f64 = 2.0;
/// The app is open while it has asked for something in the last seconds; its long poll comes back every 25 s.
const WATCH_WINDOW: f64 = 90.0;
/// A second "check now" inside this window gets the current state.
const REFRESH_EVERY: f64 = 5.0;
const MAX_BODY: usize = 2_000_000;

fn default_interval() -> u64 {
    60
}
fn default_idle() -> u64 {
    900
}

#[derive(Clone, Serialize, Deserialize)]
struct Config {
    email: String,
    password: String,
    /// sha256 of the token the app on the reMarkable sends
    #[serde(default)]
    token_sha256: String,
    /// seconds between questions to Paprika while the app is open; 0: only when the app asks
    #[serde(default = "default_interval")]
    interval: u64,
    /// the same while the app is closed; 0: never
    #[serde(default = "default_idle")]
    idle: u64,
    /// an address called after a good check, at most once a minute (an Uptime Kuma push monitor, for example)
    #[serde(default)]
    heartbeat: String,
    /// keep the lists as a PDF document in the library as well
    #[serde(default)]
    page: bool,
    /// the library folder of that document
    #[serde(default = "default_folder")]
    folder: String,
}

fn default_folder() -> String {
    library::DEFAULT_FOLDER.to_string()
}

/// A number of seconds: 0 means never, anything else is at least `least`.
fn pace(value: u64, least: u64) -> u64 {
    if value == 0 {
        0
    } else {
        value.max(least)
    }
}

fn sha256(s: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(s.as_bytes()))
}

pub struct Runner {
    uid: String,
    st: Arc<crate::storage::Storage>,
    hub: Arc<crate::hub::Hub>,
    /// the server's settings: the keys for reading handwriting
    server: Arc<crate::config::Config>,
    /// when the library was last looked at
    page_at: Mutex<f64>,
    client: Client,
    core: Mutex<Core>,
    cfg: Mutex<Config>,
    /// one thing at a time talks to Paprika
    net: tokio::sync::Mutex<()>,
    /// counts the changes of what the app shows; wakes the requests that wait for one
    changed: tokio::sync::watch::Sender<u64>,
    wake: tokio::sync::Notify,
    stop: AtomicBool,
    /// when the app last asked for anything
    seen: Mutex<f64>,
    /// what went wrong at the last check, for the settings page
    error: Mutex<Option<String>>,
    /// Paprika refused the login: it is not tried again until someone asks
    login_refused: AtomicBool,
    /// after a failure: no check, and no sending, before these times
    retry_at: Mutex<(f64, f64)>,
    beat: Mutex<Option<std::time::Instant>>,
}

pub struct Manager {
    st: Arc<crate::storage::Storage>,
    hub: Arc<crate::hub::Hub>,
    server: Arc<crate::config::Config>,
    /// Paprika's address; another one only in tests
    api: Mutex<String>,
    runners: Mutex<HashMap<String, Arc<Runner>>>,
}

impl Runner {
    fn publish(&self, core: &mut Core) {
        if core.rebuild() {
            self.changed.send_modify(|n| *n += 1);
        }
    }

    fn watching(&self) -> bool {
        now() - *self.seen.lock().unwrap() < WATCH_WINDOW
    }

    /// The pace while the app is open: the set one, or slower when Paprika asked for fewer requests.
    fn interval(&self, core: &Core) -> u64 {
        pace(self.cfg.lock().unwrap().interval, 15).max(core.state.interval)
    }

    /// Whether it is time to ask Paprika if anything changed: only as often as someone can benefit.
    fn due(&self, t: f64) -> bool {
        if self.login_refused.load(Ordering::SeqCst) || t < self.retry_at.lock().unwrap().0 {
            return false;
        }
        let mut core = self.core.lock().unwrap();
        if t < core.state.pause_until {
            return false;
        }
        if !core.ready() || core.state.checked == 0.0 {
            return true;
        }
        let (set, idle) = {
            let c = self.cfg.lock().unwrap();
            (pace(c.interval, 15), pace(c.idle, 60))
        };
        let watched = self.watching();
        let every = match (watched, set) {
            (true, 0) => 0,
            (true, _) => self.interval(&core),
            (false, _) => idle,
        };
        if core.watched != Some(watched) {
            core.watched = Some(watched);
            let how = if every > 0 { format!("every {every}s") } else if watched { "only when the app asks".into() } else { "only when the app opens again".into() };
            tracing::debug!("paprika ({}): the app is {}: asking Paprika {how}", self.uid, if watched { "open" } else { "closed" });
        }
        every > 0 && t - core.state.checked >= every as f64
    }

    /// After a 429 Paprika is asked less often. That is undone 15 s at a time, one step for every half hour without
    /// another 429.
    fn ease_off(&self, core: &mut Core, t: f64) {
        let set = pace(self.cfg.lock().unwrap().interval, 15);
        if core.state.interval <= set {
            return;
        }
        if t - core.state.pause_until.max(core.state.eased) >= EASE_AFTER {
            core.state.interval = set.max(core.state.interval - 15);
            core.state.eased = t;
            tracing::info!("paprika ({}): no complaints from Paprika for a while; asking every {}s again", self.uid, core.state.interval);
        }
    }

    /// Paprika said HTTP 429: it is left alone for five minutes and asked 15 s less often after that (up to 2 min).
    fn too_many(&self) {
        let mut core = self.core.lock().unwrap();
        core.state.pause_until = now() + BACKOFF;
        core.state.interval = (self.interval(&core) + 15).min(120);
        core.save();
        tracing::warn!("paprika ({}): Paprika says too many requests; leaving it alone for 5 minutes, then asking every {}s", self.uid, core.state.interval);
    }

    /// Asks Paprika what changed and downloads only the lists whose counter moved.
    async fn check(&self) -> Result<(), Error> {
        let _net = self.net.lock().await;
        {
            let mut core = self.core.lock().unwrap();
            let t = now();
            core.state.checked = t;
            self.ease_off(&mut core, t);
        }
        let status = self.client.status().await?;
        let stale = self.core.lock().unwrap().stale(&status);
        let mut fetched = Vec::new();
        for part in stale {
            fetched.push((part, self.client.part(part).await?));
        }
        let mut core = self.core.lock().unwrap();
        for (part, records) in fetched {
            core.store(part, records, &status);
        }
        core.save();
        self.publish(&mut core);
        Ok(())
    }

    /// A check, with what its failure means for the next ones.
    async fn checked(&self) -> Result<(), Error> {
        let res = self.check().await;
        match &res {
            Ok(()) => {
                *self.error.lock().unwrap() = None;
                self.login_refused.store(false, Ordering::SeqCst);
            }
            Err(Error::RateLimited) => {
                self.too_many();
                *self.error.lock().unwrap() = Some("Paprika asked for fewer requests; it is checked again in a few minutes".into());
            }
            Err(Error::Login(m)) => {
                self.login_refused.store(true, Ordering::SeqCst);
                *self.error.lock().unwrap() = Some(format!("{m}. Enter the Paprika login again under Integrations"));
                tracing::warn!("paprika ({}): {m}; not trying again until the login is entered again", self.uid);
            }
            Err(Error::Other(m)) => {
                self.retry_at.lock().unwrap().0 = now() + 60.0;
                *self.error.lock().unwrap() = Some(m.clone());
                tracing::warn!("paprika ({}): {m}", self.uid);
            }
        }
        res
    }

    /// Sends the queued changes, one upload per kind, and tells Paprika's apps to fetch them.
    async fn flush(&self) -> Result<(), Error> {
        let _net = self.net.lock().await;
        let (groceries, pantry) = self.core.lock().unwrap().take_pending();
        if !groceries.is_empty() {
            self.client.save_groceries(&groceries).await?;
            self.core.lock().unwrap().sent("groceries", &groceries);
        }
        if !pantry.is_empty() {
            self.client.save_pantry(&pantry).await?;
            self.core.lock().unwrap().sent("pantry", &pantry);
        }
        if !(groceries.is_empty() && pantry.is_empty()) {
            if let Err(e) = self.client.notify().await {
                tracing::debug!("paprika ({}): Paprika's apps were not told to sync: {e}", self.uid);
            }
        }
        Ok(())
    }

    /// Once a second: queued changes go out when they have waited a moment, so a run of taps is one upload; then
    /// Paprika is asked for changes when that is due.
    async fn step(self: &Arc<Self>) {
        let t = now();
        let send = {
            let core = self.core.lock().unwrap();
            core.pending_since.is_some_and(|since| t - since >= FLUSH_SECONDS) && t >= core.state.pause_until && t >= self.retry_at.lock().unwrap().1
        };
        if send {
            match self.flush().await {
                Ok(()) => {}
                Err(Error::RateLimited) => self.too_many(),
                Err(e) => {
                    self.retry_at.lock().unwrap().1 = now() + 30.0;
                    tracing::warn!("paprika ({}): sending to Paprika failed, trying again in a moment: {e}", self.uid);
                }
            }
        }
        if self.due(now()) && self.checked().await.is_ok() {
            let url = self.cfg.lock().unwrap().heartbeat.clone();
            let due = self.beat.lock().unwrap().is_none_or(|b| b.elapsed() >= Duration::from_secs(60));
            if !url.is_empty() && due {
                *self.beat.lock().unwrap() = Some(std::time::Instant::now());
                tokio::spawn(async move {
                    if let Err(e) = reqwest::Client::new().get(&url).timeout(Duration::from_secs(10)).send().await {
                        tracing::warn!("paprika: the heartbeat address did not answer: {}", e.without_url());
                    }
                });
            }
        }
        self.page_step().await;
    }
}

impl Manager {
    pub fn new(st: Arc<crate::storage::Storage>, hub: Arc<crate::hub::Hub>, server: Arc<crate::config::Config>) -> Arc<Manager> {
        let api = std::env::var("RM_PAPRIKA_API").ok().filter(|a| !a.is_empty()).unwrap_or_else(|| client::DEFAULT_API.to_string());
        Arc::new(Manager { st, hub, server, api: Mutex::new(api), runners: Mutex::new(HashMap::new()) })
    }

    #[cfg(test)]
    pub fn set_api(&self, api: &str) {
        *self.api.lock().unwrap() = api.to_string();
    }

    fn dir(&self, uid: &str) -> anyhow::Result<PathBuf> {
        Ok(self.st.user_path(uid)?.join("paprika"))
    }

    fn config(&self, uid: &str) -> Option<Config> {
        serde_json::from_slice(&std::fs::read(self.dir(uid).ok()?.join("config.json")).ok()?).ok()
    }

    fn save_config(&self, uid: &str, c: &Config) -> anyhow::Result<()> {
        let dir = self.dir(uid)?;
        std::fs::create_dir_all(&dir)?;
        crate::storage::write_atomic(&dir.join("config.json"), &serde_json::to_vec_pretty(c)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dir.join("config.json"), std::fs::Permissions::from_mode(0o600));
        }
        if let Some(r) = self.runner(uid) {
            *r.cfg.lock().unwrap() = c.clone();
        }
        Ok(())
    }

    fn runner(&self, uid: &str) -> Option<Arc<Runner>> {
        self.runners.lock().unwrap().get(uid).cloned()
    }

    /// The account whose app token this is.
    fn by_token(&self, token: &str) -> Option<Arc<Runner>> {
        if token.len() < 32 {
            return None;
        }
        let hash = sha256(token);
        self.runners.lock().unwrap().values().find(|r| r.cfg.lock().unwrap().token_sha256 == hash).cloned()
    }

    /// Starts the integration of every user who set it up.
    pub fn start(self: &Arc<Self>) {
        for u in self.st.get_users().unwrap_or_default() {
            if let Some(cfg) = self.config(&u.id) {
                self.launch(&u.id, cfg);
            }
        }
    }

    fn launch(self: &Arc<Self>, uid: &str, cfg: Config) {
        let dir = self.dir(uid).unwrap_or_default();
        let client = Client::new(&self.api.lock().unwrap(), &cfg.email, &cfg.password, Some(dir.join("session")));
        let r = Arc::new(Runner {
            uid: uid.to_string(),
            st: self.st.clone(),
            hub: self.hub.clone(),
            server: self.server.clone(),
            page_at: Mutex::new(0.0),
            client,
            core: Mutex::new(Core::load(dir.join("state.json"))),
            cfg: Mutex::new(cfg),
            net: tokio::sync::Mutex::new(()),
            changed: tokio::sync::watch::channel(0).0,
            wake: tokio::sync::Notify::new(),
            stop: AtomicBool::new(false),
            seen: Mutex::new(0.0),
            error: Mutex::new(None),
            login_refused: AtomicBool::new(false),
            retry_at: Mutex::new((0.0, 0.0)),
            beat: Mutex::new(None),
        });
        if let Some(old) = self.runners.lock().unwrap().insert(uid.to_string(), r.clone()) {
            old.stop.store(true, Ordering::SeqCst);
            old.wake.notify_one();
        }
        tokio::spawn(async move {
            tracing::info!("paprika ({}): started", r.uid);
            while !r.stop.load(Ordering::SeqCst) {
                r.step().await;
                tokio::select! { _ = r.wake.notified() => {}, _ = tokio::time::sleep(Duration::from_secs(1)) => {} }
            }
            tracing::info!("paprika ({}): stopped", r.uid);
        });
    }

    fn stop(&self, uid: &str) {
        if let Some(r) = self.runners.lock().unwrap().remove(uid) {
            r.stop.store(true, Ordering::SeqCst);
            r.wake.notify_one();
        }
    }
}

// ---------------------------------------------------------------- the app on the reMarkable

/// An answer the app shows in its header: {"ok": false, "error"}.
struct ApiError(StatusCode, String);

fn refuse(code: StatusCode, msg: impl Into<String>) -> ApiError {
    ApiError(code, msg.into())
}

fn reply(code: StatusCode, body: Value) -> Response {
    (code, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        reply(self.0, json!({"ok": false, "error": self.1}))
    }
}

/// A text field of the request: present and not blank, unless it may be left out.
fn need<'a>(body: &'a Value, key: &str, optional: bool) -> Result<Option<&'a str>, ApiError> {
    match body.get(key) {
        None | Some(Value::Null) if optional => Ok(None),
        Some(Value::String(v)) if !v.trim().is_empty() => Ok(Some(v)),
        _ => Err(refuse(StatusCode::BAD_REQUEST, format!("\"{key}\" is missing or has the wrong type"))),
    }
}

fn text<'a>(body: &'a Value, key: &str) -> Result<&'a str, ApiError> {
    Ok(need(body, key, false)?.unwrap_or(""))
}

fn cut(s: &str, n: usize) -> String {
    s.trim().chars().take(n).collect()
}

fn section_of<'a>(core: &Core, body: &'a Value, key: &str) -> Result<&'a str, ApiError> {
    let section = text(body, key)?;
    if !core.has_section(section) {
        return Err(refuse(StatusCode::NOT_FOUND, "no such list"));
    }
    Ok(section)
}

fn list_of<'a>(core: &Core, body: &'a Value, key: &str) -> Result<&'a str, ApiError> {
    let list = text(body, key)?;
    if !core.has_list(list) {
        return Err(refuse(StatusCode::NOT_FOUND, "no such list"));
    }
    Ok(list)
}

/// The pen strokes of a request: [[[x, y, pressure 0..1], ...], ...].
fn strokes_of(body: &Value) -> Result<Vec<Stroke>, ApiError> {
    let wrong = || refuse(StatusCode::BAD_REQUEST, "the body is not valid JSON for this address");
    let raw = body.get("strokes").and_then(Value::as_array).ok_or_else(|| refuse(StatusCode::BAD_REQUEST, "\"strokes\" is missing or has the wrong type"))?;
    let mut out = Vec::new();
    for stroke in raw.iter().take(400) {
        let mut points = Vec::new();
        for pt in stroke.as_array().ok_or_else(wrong)?.iter().take(5000) {
            let Some(pt) = pt.as_array().filter(|p| p.len() >= 2) else { continue };
            let n = |i: usize| pt[i].as_f64().ok_or_else(wrong);
            points.push((n(0)?, n(1)?, if pt.len() > 2 { n(2)? } else { 0.5 }));
        }
        if !points.is_empty() {
            out.push(points);
        }
    }
    if out.is_empty() {
        return Err(refuse(StatusCode::BAD_REQUEST, "\"strokes\" has no points"));
    }
    Ok(out)
}

/// One handwritten line read by MyScript, with the keys the server has for the reMarkable's own "Convert to text".
/// The strokes are in the reMarkable's page units (226 per inch).
async fn read_line(server: &crate::config::Config, strokes: &[Stroke]) -> anyhow::Result<(String, bool)> {
    let min = |f: fn(&(f64, f64, f64)) -> f64| strokes.iter().flatten().map(f).fold(f64::INFINITY, f64::min);
    let (min_x, min_y) = (min(|p| p.0), min(|p| p.1));
    let round = |v: f64| (v * 10.0).round() / 10.0;
    let mut t = 0;
    let mut payload = Vec::new();
    for stroke in strokes {
        let (mut xs, mut ys, mut ts, mut ps) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (x, y, p) in stroke {
            xs.push(round(x - min_x + 10.0));
            ys.push(round(y - min_y + 10.0));
            ts.push(t);
            ps.push(p.clamp(0.01, 0.99));
            t += 10;
        }
        t += 200;
        payload.push(json!({"x": xs, "y": ys, "t": ts, "p": ps, "pointerType": "PEN"}));
    }
    let request = json!({
        "xDPI": 226, "yDPI": 226, "contentType": "Text",
        "configuration": {"lang": "en_US", "export": {"jiix": {"strokes": false}}},
        "strokeGroups": [{"strokes": payload}],
    });
    let answer = crate::hwr::send_request(server, &serde_json::to_vec(&request)?).await?;
    let jiix: Value = serde_json::from_slice(&answer)?;
    Ok(model::tidy_line(jiix["label"].as_str().unwrap_or("")))
}

impl Runner {
    fn done(&self, core: &mut Core, summary: &str) -> Value {
        self.publish(core);
        if !summary.is_empty() {
            tracing::info!("paprika ({}): from the app: {summary}", self.uid);
        }
        self.wake.notify_one();
        json!({"ok": true, "summary": summary, "state": core.snapshot()})
    }

    /// The lists, once Paprika has been read.
    fn lists(&self) -> Result<std::sync::MutexGuard<'_, Core>, ApiError> {
        let core = self.core.lock().unwrap();
        if !core.ready() {
            return Err(refuse(StatusCode::SERVICE_UNAVAILABLE, "the server has not read Paprika yet; try again in a moment"));
        }
        Ok(core)
    }

    /// Runs marks and added items through the rules and answers with the new state.
    fn act(&self, core: &mut Core, ticks: &[Mark], drop: &[Mark], lines: &[Line], adds: &[(Option<String>, String)]) -> Value {
        let summary = core.apply(&ticks.iter().cloned().collect::<BTreeSet<_>>(), &drop.iter().cloned().collect(), lines, adds);
        self.done(core, &summary)
    }

    async fn post(&self, server: &crate::config::Config, path: &str, body: &Value) -> Result<Value, ApiError> {
        let mark = |a: &str, b: &str| (a.to_string(), b.to_string());
        match path {
            "toggle" => {
                let mut core = self.lists()?;
                let (section, uid) = (section_of(&core, body, "section")?, text(body, "uid")?);
                let wanted = match body.get("value") {
                    None | Some(Value::Null) => None,
                    Some(Value::Bool(b)) => Some(*b),
                    _ => return Err(refuse(StatusCode::BAD_REQUEST, "\"value\" is missing or has the wrong type")),
                };
                // "value" says what the tick becomes, so a request that is sent twice does no harm
                if wanted.is_some_and(|w| core.ticked(section, uid).is_none_or(|now| now == w)) {
                    return Ok(json!({"ok": true, "summary": "", "state": core.snapshot()}));
                }
                Ok(self.act(&mut core, &[mark(section, uid)], &[], &[], &[]))
            }
            "edit" | "delete" => {
                let mut core = self.lists()?;
                let (section, uid) = (section_of(&core, body, "section")?, text(body, "uid")?);
                let name = need(body, "name", true)?.map(|n| cut(n, 120));
                let quantity = match body.get("quantity") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(q)) => Some(cut(q, 60)),
                    _ => return Err(refuse(StatusCode::BAD_REQUEST, "\"quantity\" has the wrong type")),
                };
                let summary = core.change_item(section, uid, name.as_deref(), quantity.as_deref(), path == "delete").ok_or_else(|| refuse(StatusCode::NOT_FOUND, "no such item"))?;
                Ok(self.done(&mut core, summary))
            }
            "move" => {
                let mut core = self.lists()?;
                let from = section_of(&core, body, "from")?;
                let action = if from == "pantry" { model::ACTION_TO_GROCERIES } else { model::ACTION_TO_PANTRY };
                Ok(self.act(&mut core, &[mark(from, action)], &[], &[], &[]))
            }
            "remove" => {
                let mut core = self.lists()?;
                let from = section_of(&core, body, "from")?;
                Ok(self.act(&mut core, &[mark(from, model::ACTION_REMOVE)], &[], &[], &[]))
            }
            "add" => {
                let mut core = self.lists()?;
                let list = match need(body, "list", true)? {
                    Some(_) => Some(list_of(&core, body, "list")?.to_string()),
                    None => None,
                };
                let name = cut(text(body, "name")?, 120);
                Ok(self.act(&mut core, &[], &[], &[], &[(list, name)]))
            }
            "write" => {
                if server.hwr_application_key.is_empty() || server.hwr_hmac.is_empty() {
                    return Err(refuse(StatusCode::SERVICE_UNAVAILABLE, "handwriting needs the server's MyScript keys (RMAPI_HWR_APPLICATIONKEY and RMAPI_HWR_HMAC)"));
                }
                let list = list_of(&*self.lists()?, body, "list")?.to_string();
                let strokes = strokes_of(body)?;
                let (text, clear) = read_line(server, &strokes).await.map_err(|e| refuse(StatusCode::BAD_GATEWAY, format!("MyScript could not read the line: {e}")))?;
                let mut core = self.lists()?;
                Ok(self.act(&mut core, &[], &[], &[Line { list, text, clear }], &[]))
            }
            "review" => {
                let mut core = self.lists()?;
                let key = mark(list_of(&core, body, "list")?, &format!("review:{}", text(body, "id")?));
                match body.get("accept") {
                    Some(Value::Bool(true)) => Ok(self.act(&mut core, &[key], &[], &[], &[])),
                    Some(Value::Bool(false)) => Ok(self.act(&mut core, &[], &[key], &[], &[])),
                    _ => Err(refuse(StatusCode::BAD_REQUEST, "\"accept\" is missing or has the wrong type")),
                }
            }
            "refresh" => self.refresh().await,
            _ => Err(refuse(StatusCode::NOT_FOUND, "no such address")),
        }
    }

    /// Checks Paprika now, whatever the regular pace is: for "I just changed something on my phone" and for the
    /// moment the app opens.
    async fn refresh(&self) -> Result<Value, ApiError> {
        let (paused, checked) = {
            let core = self.core.lock().unwrap();
            (now() < core.state.pause_until, core.state.checked)
        };
        if paused {
            return Err(refuse(StatusCode::TOO_MANY_REQUESTS, "Paprika asked for a pause; it will be checked again when that ends"));
        }
        if now() - checked >= REFRESH_EVERY {
            match self.checked().await {
                Ok(()) => {}
                Err(Error::RateLimited) => return Err(refuse(StatusCode::TOO_MANY_REQUESTS, "Paprika says too many requests; leaving it alone for a few minutes")),
                Err(Error::Login(_)) => return Err(refuse(StatusCode::BAD_GATEWAY, "Paprika refused the login. Enter it again in the web ui, under Integrations")),
                Err(Error::Other(e)) => return Err(refuse(StatusCode::BAD_GATEWAY, format!("could not reach Paprika: {e}"))),
            }
        }
        Ok(json!({"ok": true, "summary": "", "state": self.core.lock().unwrap().snapshot()}))
    }
}

fn runner_of(app: &S, headers: &HeaderMap) -> Result<Arc<Runner>, ApiError> {
    let token = headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()).and_then(|h| h.strip_prefix("Bearer ")).unwrap_or("").trim();
    app.paprika.by_token(token).ok_or_else(|| refuse(StatusCode::UNAUTHORIZED, "missing or wrong token"))
}

/// GET /paprika/api/state: the pantry and lists as the app draws them. With `?version=V&wait=25` the answer waits up
/// to 25 s until it differs from V (long polling: the app asks again as soon as it answers).
async fn tablet_get(State(app): State<S>, Path(path): Path<String>, RawQuery(query): RawQuery, headers: HeaderMap) -> Response {
    let r = match runner_of(&app, &headers) {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    if path != "state" {
        return refuse(StatusCode::NOT_FOUND, "no such address").into_response();
    }
    *r.seen.lock().unwrap() = now();
    let mut version = None;
    let mut wait = 0.0;
    for pair in query.as_deref().unwrap_or("").split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let v = urlencoding::decode(v).map(|c| c.into_owned()).unwrap_or_default();
        match k {
            "version" if !v.is_empty() => version = Some(v),
            "wait" => wait = v.parse::<f64>().ok().filter(|w| w.is_finite()).unwrap_or(0.0).clamp(0.0, 55.0),
            _ => {}
        }
    }
    if let (Some(version), true) = (version, wait > 0.0) {
        let mut rx = r.changed.subscribe();
        let differs = || r.core.lock().unwrap().version.as_deref() != Some(&version);
        let _ = tokio::time::timeout(Duration::from_secs_f64(wait), async {
            while !differs() {
                if rx.changed().await.is_err() {
                    return;
                }
            }
        })
        .await;
        *r.seen.lock().unwrap() = now();
    }
    r.wake.notify_one();
    let snapshot = r.core.lock().unwrap().snapshot();
    reply(StatusCode::OK, snapshot)
}

/// POST /paprika/api/<change>: every change answers with {"ok", "summary", "state"}. The change shows in "state" at
/// once and is sent to Paprika a moment later, together with any other taps.
async fn tablet_post(State(app): State<S>, Path(path): Path<String>, headers: HeaderMap, body: Bytes) -> Response {
    let r = match runner_of(&app, &headers) {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    if body.len() > MAX_BODY {
        return refuse(StatusCode::PAYLOAD_TOO_LARGE, "request too large").into_response();
    }
    let body: Value = match serde_json::from_slice(if body.is_empty() { b"{}" } else { &body }) {
        Ok(v @ Value::Object(_)) => v,
        Ok(_) => return refuse(StatusCode::BAD_REQUEST, "the body must be a JSON object").into_response(),
        Err(_) => return refuse(StatusCode::BAD_REQUEST, "the body is not valid JSON for this address").into_response(),
    };
    *r.seen.lock().unwrap() = now();
    match r.post(&app.cfg, &path, &body).await {
        Ok(v) => reply(StatusCode::OK, v),
        Err(e) => e.into_response(),
    }
}

// ---------------------------------------------------------------- the web ui

fn err(code: StatusCode, msg: impl std::fmt::Display) -> Response {
    (code, Json(json!({ "error": msg.to_string() }))).into_response()
}

/// The address the app on the reMarkable is given: its `url`.
fn app_url(app: &S) -> String {
    format!("{}/paprika", app.cfg.storage_url.trim_end_matches('/'))
}

async fn overview(State(app): State<S>, web: Web) -> Response {
    let handwriting = !app.cfg.hwr_application_key.is_empty() && !app.cfg.hwr_hmac.is_empty();
    let Some(cfg) = app.paprika.config(&web.uid) else { return Json(json!({"connected": false, "handwriting": handwriting})).into_response() };
    let mut out = json!({
        "connected": true, "email": cfg.email, "token": !cfg.token_sha256.is_empty(), "url": app_url(&app),
        "interval": pace(cfg.interval, 15), "idle": pace(cfg.idle, 60), "heartbeat": cfg.heartbeat, "handwriting": handwriting,
        "page": cfg.page, "folder": cfg.folder, "pageName": library::DOC_NAME,
    });
    if let Some(r) = app.paprika.runner(&web.uid) {
        let core = r.core.lock().unwrap();
        let mut status = core.counts();
        status["loaded"] = core.ready().into();
        status["checked"] = core.state.checked.into();
        status["pausedUntil"] = core.state.pause_until.into();
        status["waiting"] = core.pending_count().into();
        status["toCheck"] = core.state.review.values().map(Vec::len).sum::<usize>().into();
        status["appOpen"] = r.watching().into();
        // 0 until the app has asked since the server started
        status["appSeen"] = (*r.seen.lock().unwrap()).into();
        status["error"] = r.error.lock().unwrap().clone().into();
        out["status"] = status;
    }
    Json(out).into_response()
}

#[derive(Deserialize)]
struct Connect {
    email: String,
    password: String,
}

/// Signs in at Paprika with the login given; only a login Paprika accepts is saved.
async fn connect(State(app): State<S>, web: Web, body: Bytes) -> Response {
    let c: Connect = match serde_json::from_slice(&body) {
        Ok(c) => c,
        Err(e) => return err(StatusCode::BAD_REQUEST, e),
    };
    let email = c.email.trim();
    if email.is_empty() || c.password.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Enter the e-mail address and the password of the Paprika account.");
    }
    let m = &app.paprika;
    let api = m.api.lock().unwrap().clone();
    match Client::new(&api, email, &c.password, None).login().await {
        Ok(()) => {}
        Err(Error::Login(e)) => return err(StatusCode::BAD_REQUEST, format!("{e}. It is the login of Paprika's cloud sync, the one its apps use.")),
        Err(e) => return err(StatusCode::BAD_GATEWAY, e),
    }
    let old = m.config(&web.uid);
    let cfg = Config {
        email: email.to_string(),
        password: c.password,
        token_sha256: old.as_ref().map(|o| o.token_sha256.clone()).unwrap_or_default(),
        interval: old.as_ref().map_or(default_interval(), |o| o.interval),
        idle: old.as_ref().map_or(default_idle(), |o| o.idle),
        heartbeat: old.as_ref().map(|o| o.heartbeat.clone()).unwrap_or_default(),
        page: old.as_ref().is_some_and(|o| o.page),
        folder: old.as_ref().map_or(default_folder(), |o| o.folder.clone()),
    };
    // another account's lists must not be mixed with this one's
    if old.is_some_and(|o| o.email != cfg.email) {
        m.stop(&web.uid);
        if let Ok(dir) = m.dir(&web.uid) {
            let _ = std::fs::remove_file(dir.join("state.json"));
            let _ = std::fs::remove_file(dir.join("session"));
        }
    }
    if let Err(e) = m.save_config(&web.uid, &cfg) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    m.launch(&web.uid, cfg);
    tracing::info!("paprika ({}): connected", web.uid);
    app.events.publish(&web.uid, "paprika.connected", json!({}));
    Json(json!({"ok": true})).into_response()
}

async fn disconnect(State(app): State<S>, web: Web) -> Response {
    let m = &app.paprika;
    m.stop(&web.uid);
    if let Ok(dir) = m.dir(&web.uid) {
        for f in ["config.json", "state.json", "session"] {
            let _ = std::fs::remove_file(dir.join(f));
        }
        let _ = std::fs::remove_dir(dir);
    }
    app.events.publish(&web.uid, "paprika.disconnected", json!({}));
    Json(json!({"ok": true})).into_response()
}

#[derive(Deserialize)]
struct Settings {
    interval: Option<u64>,
    idle: Option<u64>,
    heartbeat: Option<String>,
    page: Option<bool>,
    folder: Option<String>,
}

/// How often Paprika is asked, the address called after a good check, and the page in the library.
async fn put_settings(State(app): State<S>, web: Web, body: Bytes) -> Response {
    let s: Settings = match serde_json::from_slice(&body) {
        Ok(s) => s,
        Err(e) => return err(StatusCode::BAD_REQUEST, e),
    };
    let m = &app.paprika;
    let Some(mut cfg) = m.config(&web.uid) else { return err(StatusCode::CONFLICT, "Paprika is not set up") };
    if let Some(url) = s.heartbeat {
        let url = url.trim().to_string();
        if !url.is_empty() && !(url.starts_with("http://") || url.starts_with("https://")) {
            return err(StatusCode::BAD_REQUEST, "the address starts with http:// or https://");
        }
        cfg.heartbeat = url;
    }
    if let Some(folder) = s.folder {
        let folder = library::tidy_folder(&folder);
        if folder.chars().count() > 200 || folder.split('/').any(|p| p == "trash" || p.starts_with('.')) {
            return err(StatusCode::BAD_REQUEST, "that is not a folder of the library");
        }
        cfg.folder = folder;
    }
    cfg.page = s.page.unwrap_or(cfg.page);
    cfg.interval = pace(s.interval.unwrap_or(cfg.interval), 15);
    cfg.idle = pace(s.idle.unwrap_or(cfg.idle), 60);
    if let Err(e) = m.save_config(&web.uid, &cfg) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    if let Some(r) = m.runner(&web.uid) {
        r.wake.notify_one();
    }
    Json(json!({"ok": true, "interval": cfg.interval, "idle": cfg.idle, "heartbeat": cfg.heartbeat, "page": cfg.page, "folder": cfg.folder})).into_response()
}

/// A new token for the app on the reMarkable: shown once, only its hash is kept. The one before stops working.
async fn new_token(State(app): State<S>, web: Web) -> Response {
    let m = &app.paprika;
    let Some(mut cfg) = m.config(&web.uid) else { return err(StatusCode::CONFLICT, "Paprika is not set up") };
    let token: String = {
        use rand::Rng;
        let mut rng = rand::thread_rng();
        (0..40).map(|_| rng.sample(rand::distributions::Alphanumeric) as char).collect()
    };
    cfg.token_sha256 = sha256(&token);
    if let Err(e) = m.save_config(&web.uid, &cfg) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    let url = app_url(&app);
    let qml = format!("import QtQuick 2.5\n\nQtObject {{\n    property string url: \"{url}\"\n    property string token: \"{token}\"\n    property bool tickedLast: false\n    property bool scrolling: false\n}}\n");
    Json(json!({"token": token, "url": url, "configQml": qml})).into_response()
}

/// "Check now" in the web ui: asks Paprika at once.
async fn check_now(State(app): State<S>, web: Web) -> Response {
    let Some(r) = app.paprika.runner(&web.uid) else { return err(StatusCode::CONFLICT, "Paprika is not set up") };
    match r.refresh().await {
        Ok(_) => Json(json!({"ok": true})).into_response(),
        Err(ApiError(code, msg)) => err(code, msg),
    }
}

pub fn routes() -> Router<S> {
    Router::new()
        .route("/ui/api/paprika", get(overview).delete(disconnect))
        .route("/ui/api/paprika/connect", post(connect))
        .route("/ui/api/paprika/settings", axum::routing::put(put_settings))
        .route("/ui/api/paprika/token", post(new_token))
        .route("/ui/api/paprika/check", post(check_now))
        .route("/paprika/api/health", get(|| async { reply(StatusCode::OK, json!({"ok": true})) }))
        .route("/paprika/api/{*path}", get(tablet_get).post(tablet_post))
}

#[cfg(test)]
mod tests;
