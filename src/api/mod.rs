//! HTTP layer: router, shared state, authentication extractors and the embedded web ui.

mod device;
mod features;
mod oauth;
pub(crate) mod ui;

use crate::auth::{self, UserClaims, WebUserClaims};
use crate::config::Config;
use crate::hub::Hub;
use crate::mqtt::Broker;
use crate::state::{CodeConnector, PasscodeStore, RoomManager};
use crate::storage::Storage;
use crate::util::sanitize_uid;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
use tower_http::compression::Predicate;
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures::StreamExt;
use serde_json::json;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

/// Largest upload the tablet is told it may send.
pub const MAX_REQUEST_SIZE: usize = 7_000_000_000;
/// Limit for ordinary (json) request bodies, which are held in memory.
const SMALL_BODY: usize = 4 << 20;

/// Lifts the body limit for a route that takes documents or attachments.
pub fn big<T>(r: axum::routing::MethodRouter<T>) -> axum::routing::MethodRouter<T>
where
    T: Clone + Send + Sync + 'static,
{
    r.layer(DefaultBodyLimit::max(MAX_REQUEST_SIZE))
}
const COOKIE_NAME: &str = ".Authrmfakecloud";

pub struct App {
    pub cfg: Arc<Config>,
    pub st: Arc<Storage>,
    pub hub: Arc<Hub>,
    pub codes: CodeConnector,
    pub passcodes: PasscodeStore,
    pub rooms: Arc<RoomManager>,
    pub mqtt: Arc<Broker>,
    pub db: Arc<crate::db::Db>,
    pub events: Arc<crate::events::Events>,
    /// The optional S3 mirror of the sync data.
    pub s3: Option<Arc<crate::s3::S3>>,
    /// With no users at all, the first login creates the admin.
    pub create_first_user: AtomicBool,
    /// The one-time code the first account is created with, printed in the log at the start.
    pub setup_code: String,
    pub obsidian: Arc<crate::obsidian::Manager>,
    pub paprika: Arc<crate::paprika::Manager>,
    /// The opt-in SSH links to tablets.
    pub links: Arc<crate::link::Links>,
    /// The package manager for the tablets' mods.
    pub mods: Arc<crate::mods::Manager>,
    /// Failed sign-ins, by address and by account, for the limits on new tries.
    pub logins: ui::LoginLimits,
}

pub type S = Arc<App>;

impl App {
    pub fn new(cfg: Arc<Config>) -> anyhow::Result<S> {
        let st = Arc::new(Storage::new(cfg.clone())?);
        crate::integrations::drop_retired(&st);
        let no_users = no_accounts(&cfg.data_dir.join(crate::storage::USER_DIR));
        let setup_code = new_setup_code();
        if no_users {
            // straight to stderr, so no log level hides it; once there is an account it is never written again
            eprintln!("No account yet: create the first one, the administrator, on the sign-in page with the setup code {setup_code}");
        }
        let db = Arc::new(crate::db::Db::open(&cfg.data_dir.join("rmfakecloud.db"))?);
        let events = crate::events::Events::new(db.clone(), std::env::var("RM_NATS_URL").ok());
        let s3 = match crate::s3::S3Config::from_env()? {
            Some(c) => {
                tracing::info!("S3 mirror: {} bucket {}", c.endpoint, c.bucket);
                let s3 = Arc::new(crate::s3::S3::new(c)?);
                let _ = st.mirror.set(crate::s3::start_mirror(s3.clone(), cfg.data_dir.clone()));
                Some(s3)
            }
            None => None,
        };
        // a provider that replaces refresh tokens as they are used (Microsoft): keep the newest in the profile
        let saver = st.clone();
        crate::integrations::cloud::on_new_refresh_token(move |uid, id, token| {
            let saved = saver.get_user(uid).and_then(|mut u| {
                if let Some(i) = u.integrations.iter_mut().find(|i| i.id == id) {
                    i.refreshtoken = token.to_string();
                }
                saver.update_user(&u)
            });
            if let Err(e) = saved {
                tracing::error!("cannot keep the new refresh token of {uid}: {e}");
            }
        });
        for kind in crate::integrations::cloud::Kind::all() {
            if crate::integrations::cloud::app(kind).is_some() {
                tracing::info!("{} accounts can be connected", kind.provider());
            }
        }
        let rooms = RoomManager::new();
        let key = cfg.jwt_secret_key.clone();
        let mqtt = Broker::new(Box::new(move |token| validate_mqtt_token(token, &key)), rooms.clone(), cfg.ice_servers.clone());
        let hub = Hub::new();
        let obsidian = crate::obsidian::Manager::new(st.clone(), hub.clone(), db.clone());
        let paprika = crate::paprika::Manager::new(st.clone());
        let links = Arc::new(crate::link::Links::new(&cfg.data_dir));
        let mods = crate::mods::Manager::new(&cfg.data_dir, crate::mods::Manager::link_runner(links.clone()));
        Ok(Arc::new(App {
            cfg,
            st,
            hub,
            obsidian,
            paprika,
            links,
            mods,
            codes: CodeConnector::default(),
            passcodes: PasscodeStore::default(),
            rooms,
            mqtt,
            db,
            events,
            s3,
            create_first_user: AtomicBool::new(no_users),
            setup_code,
            logins: ui::LoginLimits::default(),
        }))
    }
}

/// Whether the server has no account at all: no folder in `users/`, whether its profile parses or not. A folder that
/// cannot be read counts as accounts, so the first-account window never opens by mistake.
pub(crate) fn no_accounts(users: &std::path::Path) -> bool {
    match std::fs::read_dir(users) {
        Ok(entries) => !entries.flatten().any(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(true)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => {
            tracing::error!("cannot read {}: {e}; the first account can not be created from the sign-in page", users.display());
            false
        }
    }
}

/// A one-time code of 12 letters and digits without look-alikes, in three groups: ABCD-EFGH-JKLM.
fn new_setup_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let c: Vec<char> = (0..12).map(|_| ALPHABET[rand::random::<usize>() % ALPHABET.len()] as char).collect();
    format!("{}-{}-{}", c[..4].iter().collect::<String>(), c[4..8].iter().collect::<String>(), c[8..].iter().collect::<String>())
}

/// Whether a setup code as typed is the server's: case, spaces and dashes do not count; compared in constant time.
pub(crate) fn setup_code_matches(typed: &str, code: &str) -> bool {
    let norm = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect::<Vec<char>>();
    let (a, b) = (norm(typed), norm(code));
    a.len() == b.len() && !b.is_empty() && a.iter().zip(&b).fold(0u32, |d, (x, y)| d | (*x as u32 ^ *y as u32)) == 0
}

/// MQTT clients authenticate with either a device user token or the web ui token.
fn validate_mqtt_token(token: &str, key: &[u8]) -> Option<String> {
    if token.is_empty() {
        return None;
    }
    if let Ok(c) = auth::parse::<UserClaims>(token, key) {
        if !c.profile.user_id.is_empty() && c.version == auth::TOKEN_VERSION {
            return Some(sanitize_uid(c.profile.user_id.trim_start_matches("auth0|")));
        }
    }
    match auth::parse::<WebUserClaims>(token, key) {
        Ok(c) if !c.user_id.is_empty() && c.aud.contains(auth::WEB_USAGE) => Some(sanitize_uid(&c.user_id)),
        _ => None,
    }
}

// ---- responses

pub fn status(code: StatusCode) -> Response {
    code.into_response()
}

pub fn bad_req(msg: impl std::fmt::Display) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": msg.to_string() }))).into_response()
}

pub fn err500(e: impl std::fmt::Display) -> Response {
    tracing::error!("{e}");
    StatusCode::INTERNAL_SERVER_ERROR.into_response()
}

/// Json body parsing with the Go server's failure mode: 400 and an error message.
pub fn parse_json<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Response> {
    serde_json::from_slice(body).map_err(|e| {
        tracing::warn!("bad request body: {e}");
        bad_req(e)
    })
}

pub fn file_response(path: &Path, size: Option<u64>, content_type: &str) -> Response {
    let file = match std::fs::File::open(path) {
        Ok(f) => tokio::fs::File::from_std(f),
        Err(e) => return err500(e),
    };
    let mut resp = Response::new(Body::from_stream(tokio_util::io::ReaderStream::with_capacity(file, 1 << 16)));
    if let Ok(v) = HeaderValue::from_str(content_type) {
        resp.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    if let Some(s) = size {
        resp.headers_mut().insert(header::CONTENT_LENGTH, HeaderValue::from(s));
    }
    resp
}

pub fn bytes_response(data: Vec<u8>, content_type: &str) -> Response {
    ([(header::CONTENT_TYPE, content_type.to_string())], data).into_response()
}

/// Streams a request body into `path`; the partial file is removed on failure.
pub async fn body_to_file(body: Body, path: &Path) -> anyhow::Result<u64> {
    stream_to_file(body.into_data_stream(), path).await
}

/// The same, and returns the crc32c of what was written as well as its size.
pub async fn body_to_file_crc(body: Body, path: &Path) -> anyhow::Result<(u64, u32)> {
    stream_to_file_crc(body.into_data_stream(), path).await
}

/// Writes a stream of chunks (request body, multipart field) into `path`.
pub async fn stream_to_file<St, E>(stream: St, path: &Path) -> anyhow::Result<u64>
where
    St: futures::Stream<Item = Result<axum::body::Bytes, E>>,
    E: std::fmt::Display,
{
    stream_to_file_crc(stream, path).await.map(|(n, _)| n)
}

async fn stream_to_file_crc<St, E>(stream: St, path: &Path) -> anyhow::Result<(u64, u32)>
where
    St: futures::Stream<Item = Result<axum::body::Bytes, E>>,
    E: std::fmt::Display,
{
    let res: anyhow::Result<(u64, u32)> = async {
        let mut f = tokio::fs::File::create(path).await?;
        futures::pin_mut!(stream);
        let (mut n, mut crc) = (0u64, 0u32);
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| anyhow::anyhow!("{e}"))?;
            n += chunk.len() as u64;
            crc = crc32c::crc32c_append(crc, &chunk);
            f.write_all(&chunk).await?;
        }
        f.flush().await?;
        Ok((n, crc))
    }
    .await;
    if res.is_err() {
        let _ = tokio::fs::remove_file(path).await;
    }
    res
}

// ---- authentication

/// A tablet / app authenticated with a user token.
pub struct Device {
    pub uid: String,
    pub device_id: String,
    pub device_desc: String,
    pub sync15: bool,
}

impl FromRequestParts<S> for Device {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, app: &S) -> Result<Self, Response> {
        let unauthorized = || (StatusCode::UNAUTHORIZED, "Unauthorized").into_response();
        let token = auth::bearer(&parts.headers).map_err(|_| unauthorized())?;
        let claims: UserClaims = auth::parse(&token, &app.cfg.jwt_secret_key).map_err(|e| {
            tracing::warn!("[auth-middleware] token parsing: {e}");
            unauthorized()
        })?;
        if claims.profile.user_id.is_empty() || claims.version != auth::TOKEN_VERSION {
            return Err(unauthorized());
        }
        let agent = parts.headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
        if needs_new_sign_in(crate::search::handwriting_enabled(&app.cfg), agent, &claims.scopes) {
            // the tablet keeps its token until it is refused, and only then asks for a new one
            tracing::info!("the reMarkable's sign-in is older than handwriting search: asking it to sign in again");
            return Err(unauthorized());
        }
        let sync15 = claims.scopes.split_whitespace().any(|s| s == auth::SYNC_NEW || s == auth::SYNC_NEW_LIMITED);
        // the account may have been renamed since the token was signed
        let uid = app.st.current_uid(&sanitize_uid(claims.profile.user_id.trim_start_matches("auth0|")));
        seen(app, &uid, &claims.device_id, &claims.device_desc);
        Ok(Device { uid, device_id: claims.device_id, device_desc: claims.device_desc, sync15 })
    }
}

/// Records that a device used the sync api, at most once a minute for each device, so the Devices page shows when
/// it was last active and not only when it last renewed its token (every few hours).
fn seen(app: &S, uid: &str, device_id: &str, desc: &str) {
    static LAST: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>> = std::sync::LazyLock::new(Default::default);
    if device_id.is_empty() {
        return;
    }
    let key = format!("{uid}/{device_id}");
    {
        let mut last = LAST.lock().unwrap();
        if last.get(&key).is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(60)) {
            return;
        }
        last.insert(key, std::time::Instant::now());
    }
    let _ = app.db.device_seen(uid, device_id, desc);
}

/// A reMarkable whose token was signed before handwriting search was turned on lacks the scope that turns on its
/// search: it is refused once, so it asks for a new token (other clients are left alone).
fn needs_new_sign_in(search_on: bool, agent: &str, scopes: &str) -> bool {
    search_on && agent.starts_with("xochitl/") && !scopes.split_whitespace().any(|s| s == "hws")
}

/// A browser session of the web ui.
pub struct Web {
    pub uid: String,
    pub browser_id: String,
    pub admin: bool,
    pub sync15: bool,
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).find_map(|kv| {
        let (k, v) = kv.trim().split_once('=')?;
        (k == name).then(|| v.to_string())
    })
}

impl FromRequestParts<S> for Web {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, app: &S) -> Result<Self, Response> {
        let unauthorized = || (StatusCode::UNAUTHORIZED, Json(json!({"error": "missing or incorrect token"}))).into_response();
        let token = match cookie(&parts.headers, COOKIE_NAME) {
            Some(t) => t,
            None => auth::bearer(&parts.headers).map_err(|_| unauthorized())?,
        };
        let claims: WebUserClaims = auth::parse(&token, &app.cfg.jwt_secret_key).map_err(|e| {
            tracing::warn!("[ui-authmiddleware] token verification, {e}");
            unauthorized()
        })?;
        if !claims.aud.contains(auth::WEB_USAGE) {
            return Err(unauthorized());
        }
        Ok(Web {
            uid: app.st.current_uid(&sanitize_uid(&claims.user_id)),
            browser_id: claims.browser_id,
            admin: claims.roles.iter().any(|r| r == auth::ADMIN_ROLE),
            sync15: claims.scopes.split_whitespace().any(|s| s == "sync15"),
        })
    }
}

/// A web session with the admin role.
pub struct Admin(pub Web);

impl FromRequestParts<S> for Admin {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, app: &S) -> Result<Self, Response> {
        let web = Web::from_request_parts(parts, app).await?;
        if !web.admin {
            return Err(status(StatusCode::FORBIDDEN));
        }
        Ok(Admin(web))
    }
}

// ---- embedded web ui

#[derive(rust_embed::RustEmbed)]
#[folder = "ui/dist/"]
#[allow_missing = true]
struct UiAssets;

fn asset(path: &str) -> Response {
    match UiAssets::get(path) {
        Some(f) => {
            let mime = match path.rsplit('.').next().unwrap_or("") {
                "html" => "text/html; charset=utf-8",
                "js" | "mjs" => "text/javascript; charset=utf-8",
                "css" => "text/css; charset=utf-8",
                "json" | "map" => "application/json",
                "svg" => "image/svg+xml",
                "png" => "image/png",
                "ico" => "image/x-icon",
                "jpg" | "jpeg" => "image/jpeg",
                "woff" => "font/woff",
                "woff2" => "font/woff2",
                "ttf" => "font/ttf",
                "wasm" => "application/wasm",
                "txt" => "text/plain; charset=utf-8",
                _ => "application/octet-stream",
            };
            // vite fingerprints everything below /assets, the entry page must always be fresh
            let cache = if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
            ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, cache)], f.data.into_owned()).into_response()
        }
        None => status(StatusCode::NOT_FOUND),
    }
}

async fn fallback(method: Method, uri: Uri, headers: axum::http::HeaderMap) -> Response {
    let path = uri.path();
    // the reMarkable's integrations API (/integrations/<kind> is a page of the web ui): what it asks for and this
    // server does not serve is logged as a warning, when it comes with a token as the reMarkable's requests do
    if path.starts_with("/integrations/v1/") || path.starts_with("/integrations/v2/") {
        if headers.contains_key(header::AUTHORIZATION) {
            let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
            tracing::warn!("the reMarkable ({ua}) asked for {method} {path}, which this server does not serve");
        }
        return status(StatusCode::NOT_FOUND);
    }
    if method != Method::GET || path.starts_with("/api") || path.starts_with("/ui/api") {
        // the tablet asking for something new (a feature of a newer software version): logged, so a device test shows it
        if !path.starts_with("/ui/") {
            tracing::info!("not known to this server: {method} {path}");
        }
        return status(StatusCode::NOT_FOUND);
    }
    if let Some(p) = path.strip_prefix("/assets/") {
        return asset(&format!("assets/{p}"));
    }
    match path {
        // files next to index.html (favicon, robots.txt)
        p if p.len() > 1 && !p.ends_with(".html") && UiAssets::get(&p[1..]).is_some() => asset(&p[1..]),
        // the react router owns every other path
        _ => match UiAssets::get("index.html") {
            Some(_) => asset("index.html"),
            None => (StatusCode::OK, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], "<html><body>rmfakecloud: the web ui was not built into this binary (run `pnpm build` in ui/)</body></html>").into_response(),
        },
    }
}

/// The commit the program was built from, when the build said (the published images do).
pub const REVISION: Option<&str> = option_env!("RM_REVISION");
/// "latest" for an image built from main between releases.
pub const CHANNEL: Option<&str> = option_env!("RM_CHANNEL");
/// When the commit it was built from was made (RFC 3339).
const BUILT: Option<&str> = option_env!("RM_BUILT");

/// What runs: shown in the web ui's sidebar.
async fn version() -> Json<serde_json::Value> {
    let set = |v: Option<&'static str>| v.filter(|r| !r.is_empty());
    Json(json!({"name": "rmfakecloud-rs", "version": env!("CARGO_PKG_VERSION"), "revision": set(REVISION), "channel": set(CHANNEL), "built": set(BUILT)}))
}

async fn health(State(app): State<S>) -> String {
    format!("Working, {} clients", app.hub.client_count())
}

/// A request's path as the log shows it: a sync 1.0 storage path carries its token, which is left out.
fn logged_path(path: &str) -> String {
    match path.strip_prefix("/storage/") {
        Some(rest) if !rest.is_empty() => "/storage/<redacted>".to_string(),
        _ => path.to_string(),
    }
}

/// One log line per request: failures always, everything with LOGLEVEL=debug.
/// Only the path is logged; query strings carry signatures, and a storage path its token.
async fn access_log(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let method = req.method().clone();
    let path = logged_path(req.uri().path());
    let agent = req.headers().get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("-").chars().take(60).collect::<String>();
    let started = std::time::Instant::now();
    let resp = next.run(req).await;
    let (code, ms) = (resp.status().as_u16(), started.elapsed().as_millis());
    // the screen share page asks for a room every two seconds; "none yet" is its normal answer
    let expected = code == 404 && path == "/ui/api/screenshare/room";
    // open pages ask for passcode resets every few seconds; that would crowd everything else out of the log
    let poll = code < 400 && path == "/ui/api/passcode/resets";
    if code >= 400 && !expected {
        tracing::warn!("{code} {method} {path} ({ms}ms) agent: {agent}");
    } else if !poll {
        tracing::debug!("{code} {method} {path} ({ms}ms) agent: {agent}");
    }
    resp
}

pub fn router(app: S) -> axum::Router {
    axum::Router::new()
        .route("/health", axum::routing::get(health))
        .route("/ui/api/version", axum::routing::get(version))
        .merge(device::routes())
        .merge(ui::routes())
        .merge(features::routes())
        .merge(oauth::routes())
        .merge(crate::obsidian::routes())
        .merge(crate::paprika::routes())
        .merge(crate::mods::routes())
        .merge(crate::smb::routes())
        .merge(crate::tablet::routes())
        .merge(crate::link::api::routes())
        .merge(crate::updates::routes())
        .fallback(fallback)
        .layer(DefaultBodyLimit::max(SMALL_BODY))
        // gzip for pages, scripts and json; document and blob downloads (octet-stream) and event streams are left alone
        .layer(tower_http::compression::CompressionLayer::new().compress_when(
            tower_http::compression::DefaultPredicate::new().and(tower_http::compression::predicate::NotForContentType::const_new("application/octet-stream")),
        ))
        .layer(axum::middleware::from_fn(access_log))
        .with_state(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_storage_token_is_not_logged() {
        assert_eq!(logged_path("/storage/eyJhbGciOi.secret.part"), "/storage/<redacted>");
        assert_eq!(logged_path("/storage/"), "/storage/");
        assert_eq!(logged_path("/sync/v3/root"), "/sync/v3/root");
        assert_eq!(logged_path("/ui/api/screenshare/room"), "/ui/api/screenshare/room");
    }

    #[test]
    fn an_old_tablet_token_is_renewed_for_search() {
        assert!(needs_new_sign_in(true, "xochitl/3.29.1.0 (codex 6.0.112)", "intgr screenshare sync:tortoise"));
        assert!(!needs_new_sign_in(true, "xochitl/3.29.1.0", "intgr hws sync:tortoise"));
        assert!(!needs_new_sign_in(false, "xochitl/3.29.1.0", "intgr"), "nothing changes with search off");
        assert!(!needs_new_sign_in(true, "rmapi", "intgr"), "other clients keep their tokens");
    }
}
