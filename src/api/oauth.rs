//! Connecting Dropbox, Google Drive and OneDrive accounts: the round trip through the provider's sign-in page.
//!
//! The web ui asks for the sign-in address (`start`), the browser goes to the provider, and the provider sends it back
//! to `callback` with a code, which the server trades for a refresh token kept in the user's profile. The `state` sent
//! along is signed by the server, names the user, and holds a nonce that is also in a cookie of the browser that
//! started (so a sign-in can not be finished in another browser) and works once, for ten minutes.

use super::{bad_req, err500, status, Web, S};
use crate::integrations::cloud::{self, Kind};
use crate::user::IntegrationConfig;
use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;

const COOKIE: &str = "rm_oauth";
const COOKIE_PATH: &str = "/ui/api/integrations/oauth";

pub fn routes() -> Router<S> {
    Router::new()
        .route("/ui/api/integrations/oauth", get(providers))
        .route("/ui/api/integrations/oauth/{provider}/start", post(start))
        .route("/ui/api/integrations/oauth/callback", get(callback))
}

/// Which providers the server has an app for.
async fn providers(_w: Web) -> Response {
    let on: serde_json::Map<String, serde_json::Value> = Kind::all().into_iter().map(|k| (k.provider().to_string(), cloud::app(k).is_some().into())).collect();
    Json(json!({ "providers": on })).into_response()
}

#[derive(Deserialize)]
struct StartReq {
    name: String,
    /// the web ui's address, as the browser shows it
    origin: String,
    /// an integration to connect again (its tokens are replaced)
    #[serde(default)]
    integration: String,
}

/// The origin's host must be the one this request came to, so the provider can only send the browser back here. The
/// forwarded host counts only when the request came from a trusted proxy (`from_proxy`).
fn origin_matches(origin: &str, headers: &HeaderMap, from_proxy: bool) -> bool {
    let Some(rest) = origin.strip_prefix("https://").or_else(|| origin.strip_prefix("http://")) else { return false };
    if rest.is_empty() || rest.contains(['/', '?', '#', '@']) {
        return false;
    }
    let host = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).map(|v| v.split(',').next().unwrap_or("").trim().to_string());
    let seen = if from_proxy { host("x-forwarded-host").or_else(|| host("host")) } else { host("host") };
    seen.is_some_and(|h| h.eq_ignore_ascii_case(rest))
}

async fn start(State(app): State<S>, ConnectInfo(addr): ConnectInfo<std::net::SocketAddr>, web: Web, Path(provider): Path<String>, headers: HeaderMap, body: axum::body::Bytes) -> Response {
    let Some(kind) = Kind::of(&provider) else { return bad_req("not a provider that is connected by signing in") };
    let Some(oauth) = cloud::app(kind) else {
        let (id, secret) = match kind {
            Kind::Dropbox => ("RM_DROPBOX_APP_KEY", "RM_DROPBOX_APP_SECRET"),
            Kind::Google => ("RM_GOOGLE_CLIENT_ID", "RM_GOOGLE_CLIENT_SECRET"),
            Kind::OneDrive => ("RM_ONEDRIVE_CLIENT_ID", "RM_ONEDRIVE_CLIENT_SECRET"),
        };
        return bad_req(format!("the server has no app for this provider: an administrator sets {id} and {secret}"));
    };
    let req: StartReq = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(e) => return bad_req(e),
    };
    if req.name.trim().is_empty() {
        return bad_req("give the integration a name");
    }
    let origin = req.origin.trim_end_matches('/').to_string();
    if !origin_matches(&origin, &headers, app.cfg.is_trusted_proxy(addr.ip())) {
        return bad_req("the address of the web ui does not match this server");
    }
    if !req.integration.is_empty() {
        match app.st.get_user(&web.uid) {
            Ok(u) if u.integrations.iter().any(|i| i.id == req.integration && i.provider == kind.provider()) => {}
            _ => return status(StatusCode::NOT_FOUND),
        }
    }
    let nonce = cloud::new_nonce();
    let state = cloud::State {
        uid: web.uid.clone(),
        provider: kind.provider().into(),
        name: req.name.trim().to_string(),
        origin: origin.clone(),
        nonce: format!("{}|{}", nonce, req.integration),
        exp: chrono::Utc::now().timestamp() + 600,
    };
    let token = match crate::auth::sign(&state, &app.cfg.jwt_secret_key) {
        Ok(t) => t,
        Err(e) => return err500(e),
    };
    let url = cloud::authorize_url(kind, &oauth, &cloud::redirect_uri(&origin), &token);
    let secure = if origin.starts_with("https://") { "; Secure" } else { "" };
    let cookie = format!("{COOKIE}={nonce}; Path={COOKIE_PATH}; Max-Age=600; HttpOnly{secure}; SameSite=Lax");
    ([(header::SET_COOKIE, cookie)], Json(json!({ "url": url }))).into_response()
}

/// Back to the integrations page, saying how it went.
fn back(query: &str) -> Response {
    let clear = format!("{COOKIE}=; Path={COOKIE_PATH}; Max-Age=0; HttpOnly; SameSite=Lax");
    (StatusCode::SEE_OTHER, [(header::LOCATION, format!("/integrations?{query}")), (header::SET_COOKIE, clear)]).into_response()
}

fn failed(why: &str) -> Response {
    tracing::warn!("connecting an account: {why}");
    back(&format!("oauth_error={}", urlencoding::encode(why)))
}

async fn callback(State(app): State<S>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    let Some(state) = q.get("state") else { return failed("the provider sent no state") };
    let st: cloud::State = match crate::auth::parse(state, &app.cfg.jwt_secret_key) {
        Ok(s) => s,
        Err(_) => return failed("the sign-in took too long or did not start here; try again"),
    };
    let (nonce, integration) = st.nonce.split_once('|').unwrap_or((st.nonce.as_str(), ""));
    let cookie = headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).find_map(|kv| kv.trim().strip_prefix(&format!("{COOKIE}=")).map(str::to_string));
    if cookie.as_deref() != Some(nonce) || !cloud::take_nonce(nonce) {
        return failed("the sign-in was started in another browser, or was used already; try again");
    }
    if let Some(e) = q.get("error") {
        let why = q.get("error_description").unwrap_or(e);
        return failed(&format!("the provider says: {why}"));
    }
    let Some(code) = q.get("code") else { return failed("the provider sent no code") };
    let Some(kind) = Kind::of(&st.provider) else { return failed("unknown provider") };
    let Some(oauth) = cloud::app(kind) else { return failed("the server has no app for this provider any more") };
    let tokens = match cloud::exchange_code(kind, &oauth, code, &cloud::redirect_uri(&st.origin)).await {
        Ok(t) => t,
        Err(e) => return failed(&e.to_string()),
    };
    let Some(refresh) = tokens.refresh else { return failed("the provider gave no lasting access; remove the app's access in your account and connect again") };
    if app.st.get_user(&st.uid).is_err() {
        return failed("the account is gone");
    }
    let saved = app.st.modify_user(&st.uid, |user| {
        Ok(if let Some(slot) = user.integrations.iter_mut().find(|i| !integration.is_empty() && i.id == integration) {
            slot.refreshtoken = refresh;
            slot.accesstoken.clear();
            slot.id.clone()
        } else {
            let int = IntegrationConfig { id: uuid::Uuid::new_v4().to_string(), provider: kind.provider().into(), name: st.name.clone(), refreshtoken: refresh, ..Default::default() };
            let id = int.id.clone();
            user.integrations.push(int);
            id
        })
    });
    match saved {
        Ok(id) => cloud::forget(&st.uid, &id),
        Err(e) => {
            tracing::error!("{e}");
            return failed("the account could not be saved");
        }
    }
    tracing::info!("[ui] {} connected {} as {:?}", st.uid, kind.provider(), st.name);
    back(&format!("connected={}", urlencoding::encode(&st.name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_origin_must_be_this_server() {
        let mut h = HeaderMap::new();
        h.insert("host", "rm.example.com".parse().unwrap());
        assert!(origin_matches("https://rm.example.com", &h, false));
        assert!(origin_matches("http://RM.example.com", &h, false));
        assert!(!origin_matches("https://evil.example.com", &h, false));
        assert!(!origin_matches("https://rm.example.com/x", &h, false));
        assert!(!origin_matches("https://rm.example.com@evil.example.com", &h, false));
        assert!(!origin_matches("javascript:alert(1)", &h, false));
        h.insert("x-forwarded-host", "public.example.com".parse().unwrap());
        assert!(origin_matches("https://public.example.com", &h, true));
        assert!(!origin_matches("https://public.example.com", &h, false));
        // the forwarded host counts only from a trusted proxy, not from any peer while RM_TRUST_PROXY is on
        let mut cfg = crate::config::Config::for_tests();
        cfg.trust_proxy = true;
        cfg.trusted_proxies = vec![("127.0.0.1".parse().unwrap(), 32)];
        let from = |peer: &str| origin_matches("https://public.example.com", &h, cfg.is_trusted_proxy(peer.parse().unwrap()));
        assert!(from("127.0.0.1"));
        assert!(!from("192.0.2.7"));
    }
}
