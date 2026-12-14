//! The integration against a Paprika that runs in the test: every address the app on the reMarkable calls, what
//! reaches Paprika, and how the server behaves when Paprika refuses.

use super::client::{Client, Error};
use super::model::{tidy_line, Core, Line};
use axum::extract::{Multipart, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Json;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PASSWORD: &str = "the-right-one";

/// A stand-in for Paprika's cloud: it signs in, counts changes, serves the lists and takes uploads.
#[derive(Default)]
struct Fake {
    lists: std::collections::HashMap<&'static str, Vec<Value>>,
    counters: std::collections::HashMap<&'static str, u64>,
    uploads: Vec<(&'static str, Vec<Value>)>,
    calls: Vec<String>,
    logins: usize,
    notified: usize,
    /// answer everything but the sign-in with HTTP 429
    too_many: bool,
    /// answer the next requests with HTTP 500
    failing: usize,
    /// what MyScript reads
    label: String,
}

type Shared = Arc<Mutex<Fake>>;

fn fake() -> Shared {
    let mut f = Fake::default();
    f.lists.insert("groceryaisles", vec![json!({"uid": "A2", "name": "Dairy", "order_flag": 2}), json!({"uid": "A1", "name": "Produce", "order_flag": 1})]);
    f.lists.insert("grocerylists", vec![json!({"uid": "L2", "name": "Costco", "is_default": false, "order_flag": 1}), json!({"uid": "L1", "name": "Groceries", "is_default": true, "order_flag": 5})]);
    f.lists.insert(
        "groceries",
        vec![
            json!({"uid": "G1", "name": "2 apples", "ingredient": "apples", "list_uid": "L1", "aisle": "Produce", "aisle_uid": "A1", "purchased": false, "recipe": "Pie", "quantity": "2", "kept": "as it came"}),
            json!({"uid": "G2", "name": "Milk", "ingredient": "milk", "list_uid": "L1", "aisle": "Dairy", "aisle_uid": "A2", "purchased": true, "recipe": null, "quantity": "1 l"}),
            json!({"uid": "G3", "name": "paper towels", "ingredient": "paper towels", "list_uid": "L2", "aisle": "", "aisle_uid": null, "purchased": false, "recipe": null}),
        ],
    );
    f.lists.insert("pantry", vec![json!({"uid": "P1", "ingredient": "Butter", "quantity": "2 sticks", "aisle": "Dairy", "aisle_uid": "A2", "in_stock": true}), json!({"uid": "P2", "ingredient": "Rice", "quantity": "1 kg", "aisle": "", "aisle_uid": null, "in_stock": false})]);
    f.lists.insert("groceryingredients", vec![json!({"uid": "I1", "name": "banana", "aisle_uid": "A1"})]);
    Arc::new(Mutex::new(f))
}

fn gzip(v: &Value) -> Vec<u8> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(v.to_string().as_bytes()).unwrap();
    gz.finish().unwrap()
}

/// What every address but the sign-in does first: count the call, fail when told to, check the session.
fn gate(f: &mut Fake, headers: &HeaderMap, what: &str) -> Option<Response> {
    f.calls.push(what.to_string());
    if f.failing > 0 {
        f.failing -= 1;
        return Some(StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }
    if f.too_many {
        return Some(StatusCode::TOO_MANY_REQUESTS.into_response());
    }
    (headers.get("authorization").and_then(|h| h.to_str().ok()) != Some("Bearer session-1")).then(|| StatusCode::UNAUTHORIZED.into_response())
}

async fn fake_login(State(f): State<Shared>, headers: HeaderMap, body: String) -> Response {
    let mut f = f.lock().unwrap();
    f.logins += 1;
    let basic = headers.get("authorization").and_then(|h| h.to_str().ok()).unwrap_or("").to_string();
    if body.contains(&format!("password={PASSWORD}")) && body.contains("email=cook%40example.com") && basic.starts_with("Basic ") {
        Json(json!({"result": {"token": "session-1"}})).into_response()
    } else {
        (StatusCode::FORBIDDEN, Json(json!({"error": {"code": 0, "message": "Invalid or missing credentials"}}))).into_response()
    }
}

async fn fake_list(f: Shared, headers: HeaderMap, name: &'static str) -> Response {
    let mut f = f.lock().unwrap();
    if let Some(r) = gate(&mut f, &headers, name) {
        return r;
    }
    // Paprika compresses its answers
    gzip(&json!({"result": f.lists.get(name).cloned().unwrap_or_default()})).into_response()
}

async fn fake_status(State(f): State<Shared>, headers: HeaderMap) -> Response {
    let mut f = f.lock().unwrap();
    if let Some(r) = gate(&mut f, &headers, "status") {
        return r;
    }
    Json(json!({"result": f.counters})).into_response()
}

async fn fake_upload(f: Shared, headers: HeaderMap, mut form: Multipart, name: &'static str) -> Response {
    let field = form.next_field().await.unwrap().unwrap();
    assert_eq!(field.name(), Some("data"));
    let mut plain = String::new();
    flate2::read::GzDecoder::new(&field.bytes().await.unwrap()[..]).read_to_string(&mut plain).unwrap();
    let records: Vec<Value> = serde_json::from_str(&plain).unwrap();
    let mut f = f.lock().unwrap();
    if let Some(r) = gate(&mut f, &headers, name) {
        return r;
    }
    let list = f.lists.entry(name).or_default();
    for r in &records {
        list.retain(|x| x["uid"] != r["uid"]);
        if r["deleted"] != true {
            list.push(r.clone());
        }
    }
    *f.counters.entry(name).or_default() += 1;
    f.uploads.push((name, records));
    Json(json!({"result": true})).into_response()
}

async fn fake_notify(State(f): State<Shared>, headers: HeaderMap) -> Response {
    let mut f = f.lock().unwrap();
    if let Some(r) = gate(&mut f, &headers, "notify") {
        return r;
    }
    f.notified += 1;
    Json(json!({"result": true})).into_response()
}

async fn fake_myscript(State(f): State<Shared>, headers: HeaderMap, body: String) -> Response {
    assert!(headers.contains_key("hmac") && headers["applicationKey"] == "app");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["contentType"], "Text");
    assert_eq!(v["strokeGroups"][0]["strokes"][0]["x"][0], 10.0, "strokes start 10 units from the edge");
    Json(json!({"type": "Text", "label": f.lock().unwrap().label})).into_response()
}

/// Paprika and MyScript on a port of this machine. Returns the address.
async fn serve_fake(f: Shared) -> String {
    macro_rules! list {
        ($name:literal) => {{
            let (a, b) = (f.clone(), f.clone());
            get(move |h: HeaderMap| fake_list(a, h, $name)).post(move |h: HeaderMap, m: Multipart| fake_upload(b, h, m, $name))
        }};
    }
    let app = axum::Router::new()
        .route("/api/v1/account/login/", post(fake_login))
        .route("/api/v2/sync/status/", get(fake_status))
        .route("/api/v2/sync/notify/", post(fake_notify))
        .route("/api/v2/sync/grocerylists/", list!("grocerylists"))
        .route("/api/v2/sync/groceries/", list!("groceries"))
        .route("/api/v2/sync/groceryaisles/", list!("groceryaisles"))
        .route("/api/v2/sync/groceryingredients/", list!("groceryingredients"))
        .route("/api/v3/sync/pantry/", list!("pantry"))
        .route("/api/v4.0/iink/batch", post(fake_myscript))
        .with_state(f);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    host
}

/// A server with one account whose Paprika is the fake, and the app's side of it.
struct Bench {
    _dir: tempfile::TempDir,
    app: crate::api::S,
    fake: Shared,
    url: String,
    web: String,
    token: String,
    http: reqwest::Client,
}

impl Bench {
    async fn start() -> Bench {
        let fake = fake();
        let host = serve_fake(fake.clone()).await;
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = crate::config::Config::for_tests();
        cfg.data_dir = dir.path().to_path_buf();
        cfg.storage_url = "https://cloud.example.com".into();
        cfg.hwr_application_key = "app".into();
        cfg.hwr_hmac = "hmac".into();
        cfg.hwr_host = host.clone();
        let app = crate::api::App::new(Arc::new(cfg)).unwrap();
        app.paprika.set_api(&format!("{host}/api"));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let router = crate::api::router(app.clone()).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let http = reqwest::Client::new();
        let web = http.post(format!("{url}/ui/api/login")).json(&json!({"email": "cook", "password": "kitchen-pass"})).send().await.unwrap().text().await.unwrap();
        let mut b = Bench { _dir: dir, app, fake, url, web, token: String::new(), http };
        let (code, v) = b.ui("POST", "connect", json!({"email": " cook@example.com ", "password": PASSWORD})).await;
        assert_eq!((code, &v["ok"]), (200, &json!(true)), "{v}");
        let (_, v) = b.ui("POST", "token", json!({})).await;
        b.token = v["token"].as_str().unwrap().to_string();
        assert_eq!(v["url"], "https://cloud.example.com/paprika");
        assert!(v["configQml"].as_str().unwrap().contains(&format!("property string token: \"{}\"", b.token)));
        b.loaded().await;
        b
    }

    /// A call of the web ui.
    async fn ui(&self, method: &str, path: &str, body: Value) -> (u16, Value) {
        let path = if path.is_empty() { String::new() } else { format!("/{path}") };
        let r = self.http.request(method.parse().unwrap(), format!("{}/ui/api/paprika{path}", self.url)).bearer_auth(&self.web).json(&body).send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }

    /// A call of the app on the reMarkable.
    async fn get(&self, path: &str) -> (u16, Value) {
        let r = self.http.get(format!("{}/paprika/api/{path}", self.url)).bearer_auth(&self.token).send().await.unwrap();
        assert_eq!(r.headers()["cache-control"], "no-store");
        (r.status().as_u16(), r.json().await.unwrap())
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        let r = self.http.post(format!("{}/paprika/api/{path}", self.url)).bearer_auth(&self.token).json(&body).send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap())
    }

    /// A change that must be taken: its new state.
    async fn ok(&self, path: &str, body: Value) -> Value {
        let (code, v) = self.post(path, body).await;
        assert_eq!((code, &v["ok"]), (200, &json!(true)), "{path}: {v}");
        v
    }

    async fn loaded(&self) {
        for _ in 0..100 {
            if self.get("state").await.1["sections"].as_array().is_some_and(|s| !s.is_empty()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("Paprika was never read");
    }

    /// The records Paprika got in its next upload of one kind.
    async fn uploaded(&self, kind: &str) -> Vec<Value> {
        for _ in 0..120 {
            let found = {
                let mut f = self.fake.lock().unwrap();
                f.uploads.iter().position(|(k, _)| *k == kind).map(|at| f.uploads.remove(at).1)
            };
            if let Some(records) = found {
                return records;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("nothing was sent to Paprika's {kind}");
    }
}

/// The items of one tab as "group: text [detail] flags".
fn rows(state: &Value, key: &str) -> Vec<String> {
    let section = state["sections"].as_array().unwrap().iter().find(|s| s["key"] == key).unwrap_or_else(|| panic!("no section {key} in {state}"));
    let mut out = Vec::new();
    for g in section["groups"].as_array().unwrap() {
        for i in g["items"].as_array().unwrap() {
            let flag = if i["checked"] == true { " checked" } else if i["dim"] == true { " dim" } else { "" };
            out.push(format!("{}: {} [{}]{flag}", g["name"].as_str().unwrap(), i["text"].as_str().unwrap(), i["detail"].as_str().unwrap()));
        }
    }
    out
}

fn section<'a>(state: &'a Value, key: &str) -> &'a Value {
    state["sections"].as_array().unwrap().iter().find(|s| s["key"] == key).unwrap()
}

#[tokio::test]
async fn the_state_is_drawn_as_the_app_expects() {
    let b = Bench::start().await;
    let (code, state) = b.get("state").await;
    assert_eq!(code, 200);
    assert!(state["version"].as_str().is_some_and(|v| v.len() == 40));
    assert_eq!(state["sending"], false);
    assert_eq!(state["paprika_paused_until"], 0.0);
    let keys: Vec<&str> = state["sections"].as_array().unwrap().iter().map(|s| s["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["pantry", "L1", "L2"], "the pantry, then the default list, then the others");
    let pantry = section(&state, "pantry");
    assert_eq!((pantry["kind"].as_str(), pantry["title"].as_str(), pantry["write_in"].as_bool()), (Some("pantry"), Some("Pantry"), Some(false)));
    assert_eq!(pantry["actions"], json!([{"uid": "action:to-groceries", "text": "Move 1 out-of-stock item to Groceries"}]));
    assert_eq!(rows(&state, "pantry"), ["Dairy: Butter [2 sticks]", "Other: Rice [1 kg] dim"]);
    let list = section(&state, "L1");
    assert_eq!((list["kind"].as_str(), list["title"].as_str(), list["write_in"].as_bool()), (Some("list"), Some("Groceries"), Some(true)));
    assert_eq!(list["subtitle"], "1 item to buy. Tick when it's in the cart; tick again to undo.");
    assert_eq!(list["actions"], json!([{"uid": "action:to-pantry", "text": "Move 1 purchased item to the pantry"}]));
    assert_eq!(rows(&state, "L1"), ["Produce: 2 apples [Pie]", "Dairy: Milk [] checked"], "aisles in Paprika's order");
    assert_eq!(rows(&state, "L2"), ["Other: paper towels []"]);
    assert_eq!(section(&state, "L2")["actions"], json!([]));
    // every item has exactly the fields the app reads
    let item = &list["groups"][0]["items"][0];
    assert_eq!(item, &json!({"uid": "G1", "text": "2 apples", "detail": "Pie", "dim": false, "checked": false}));
}

#[tokio::test]
async fn health_needs_no_token_and_everything_else_does() {
    let b = Bench::start().await;
    let r = b.http.get(format!("{}/paprika/api/health", b.url)).send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.json::<Value>().await.unwrap()), (200, json!({"ok": true})));
    for token in ["", "short", "0123456789012345678901234567890123456789"] {
        for (method, path) in [("GET", "state"), ("POST", "toggle"), ("POST", "refresh")] {
            let r = b.http.request(method.parse().unwrap(), format!("{}/paprika/api/{path}", b.url)).bearer_auth(token).send().await.unwrap();
            assert_eq!((r.status().as_u16(), r.json::<Value>().await.unwrap()), (401, json!({"ok": false, "error": "missing or wrong token"})));
        }
    }
    assert_eq!(b.get("nothing").await, (404, json!({"ok": false, "error": "no such address"})));
    assert_eq!(b.post("nothing", json!({})).await, (404, json!({"ok": false, "error": "no such address"})));
    // a new token ends the old one
    let (_, v) = b.ui("POST", "token", json!({})).await;
    assert_eq!(b.get("state").await.0, 401);
    assert_ne!(v["token"].as_str().unwrap(), b.token);
}

#[tokio::test]
async fn a_tick_shows_at_once_and_reaches_paprika() {
    let b = Bench::start().await;
    let v = b.ok("toggle", json!({"section": "L1", "uid": "G1", "value": true})).await;
    assert_eq!(v["summary"], "1 bought");
    assert_eq!(v["state"]["sending"], true);
    assert_eq!(rows(&v["state"], "L1"), ["Produce: 2 apples [Pie] checked", "Dairy: Milk [] checked"]);
    // the same request again (the app sends it twice after a lost answer) changes nothing
    let again = b.ok("toggle", json!({"section": "L1", "uid": "G1", "value": true})).await;
    assert_eq!(again["summary"], "");
    // an item that is gone is not an error either
    assert_eq!(b.ok("toggle", json!({"section": "L1", "uid": "gone", "value": true})).await["summary"], "");
    // the pantry in the same couple of seconds: one upload per kind
    let v = b.ok("toggle", json!({"section": "pantry", "uid": "P1", "value": true})).await;
    assert_eq!(v["summary"], "1 out of stock");
    assert_eq!(rows(&v["state"], "pantry"), ["Dairy: Butter [2 sticks] dim", "Other: Rice [1 kg] dim"]);
    let sent = b.uploaded("groceries").await;
    assert_eq!(sent.len(), 1);
    assert_eq!((&sent[0]["uid"], &sent[0]["purchased"], &sent[0]["kept"]), (&json!("G1"), &json!(true), &json!("as it came")), "the whole record goes back, with fields the server does not know");
    let sent = b.uploaded("pantry").await;
    assert_eq!((&sent[0]["uid"], &sent[0]["in_stock"]), (&json!("P1"), &json!(false)));
    for _ in 0..60 {
        if b.fake.lock().unwrap().notified > 0 && b.get("state").await.1["sending"] == false {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(b.fake.lock().unwrap().notified, 1, "Paprika's apps are told to sync once");
    assert_eq!(b.get("state").await.1["sending"], false);
    // without "value" a toggle flips
    assert_eq!(b.ok("toggle", json!({"section": "L1", "uid": "G1"})).await["summary"], "1 unbought");
    // what is wrong with a request is said
    assert_eq!(b.post("toggle", json!({"section": "L1"})).await, (400, json!({"ok": false, "error": "\"uid\" is missing or has the wrong type"})));
    assert_eq!(b.post("toggle", json!({"section": "L9", "uid": "G1"})).await, (404, json!({"ok": false, "error": "no such list"})));
    assert_eq!(b.post("toggle", json!({"section": "L1", "uid": "G1", "value": "yes"})).await.0, 400);
    let r = b.http.post(format!("{}/paprika/api/toggle", b.url)).bearer_auth(&b.token).body("[1]").send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.json::<Value>().await.unwrap()["error"].clone()), (400, json!("the body must be a JSON object")));
    let r = b.http.post(format!("{}/paprika/api/toggle", b.url)).bearer_auth(&b.token).body("{").send().await.unwrap();
    assert_eq!(r.status().as_u16(), 400);
}

#[tokio::test]
async fn an_item_is_renamed_given_a_quantity_and_deleted() {
    let b = Bench::start().await;
    let v = b.ok("edit", json!({"section": "L2", "uid": "G3", "name": "  Paper napkins "})).await;
    assert_eq!(v["summary"], "1 changed");
    assert_eq!(rows(&v["state"], "L2"), ["Other: Paper napkins []"]);
    let v = b.ok("edit", json!({"section": "pantry", "uid": "P1", "name": "Salted butter", "quantity": "1 stick"})).await;
    assert_eq!(rows(&v["state"], "pantry"), ["Dairy: Salted butter [1 stick]", "Other: Rice [1 kg] dim"]);
    let sent = b.uploaded("groceries").await;
    assert_eq!((&sent[0]["name"], &sent[0]["ingredient"]), (&json!("Paper napkins"), &json!("paper napkins")), "a line that was its own ingredient stays so");
    let sent = b.uploaded("pantry").await;
    assert_eq!((&sent[0]["ingredient"], &sent[0]["quantity"]), (&json!("Salted butter"), &json!("1 stick")));
    // "2 apples" is the line and "apples" what it is: only the line changes
    b.ok("edit", json!({"section": "L1", "uid": "G1", "name": "3 apples"})).await;
    let sent = b.uploaded("groceries").await;
    assert_eq!((&sent[0]["name"], &sent[0]["ingredient"]), (&json!("3 apples"), &json!("apples")));
    let v = b.ok("delete", json!({"section": "L1", "uid": "G1"})).await;
    assert_eq!(v["summary"], "1 removed");
    assert_eq!(rows(&v["state"], "L1"), ["Dairy: Milk [] checked"]);
    assert_eq!(b.uploaded("groceries").await[0]["deleted"], true);
    // an item of another list, or one that is gone
    assert_eq!(b.post("edit", json!({"section": "L1", "uid": "G3", "name": "x"})).await, (404, json!({"ok": false, "error": "no such item"})));
    assert_eq!(b.post("delete", json!({"section": "L1", "uid": "G1"})).await.0, 404);
    assert_eq!(b.post("edit", json!({"section": "pantry", "uid": "P1", "quantity": 2})).await, (400, json!({"ok": false, "error": "\"quantity\" has the wrong type"})));
}

#[tokio::test]
async fn ticked_items_move_between_the_pantry_and_a_list_or_are_removed() {
    let b = Bench::start().await;
    // out of stock goes onto the default list and leaves the pantry
    let v = b.ok("move", json!({"from": "pantry"})).await;
    assert_eq!(v["summary"], "1 moved to groceries");
    assert_eq!(rows(&v["state"], "pantry"), ["Dairy: Butter [2 sticks]"]);
    assert_eq!(rows(&v["state"], "L1"), ["Produce: 2 apples [Pie]", "Dairy: Milk [] checked", "Other: Rice []"]);
    let sent = b.uploaded("groceries").await;
    assert_eq!((&sent[0]["name"], &sent[0]["ingredient"], &sent[0]["list_uid"], &sent[0]["quantity"], &sent[0]["purchased"]), (&json!("Rice"), &json!("rice"), &json!("L1"), &json!("1 kg"), &json!(false)));
    assert_eq!(sent[0]["uid"].as_str().unwrap().len(), 36);
    assert_eq!(b.uploaded("pantry").await[0], json!({"uid": "P2", "ingredient": "Rice", "quantity": "1 kg", "aisle": "", "aisle_uid": null, "in_stock": false, "deleted": true}));
    // purchased goes into the pantry, in stock, and leaves the list
    let v = b.ok("move", json!({"from": "L1"})).await;
    assert_eq!(v["summary"], "1 moved to the pantry");
    assert_eq!(rows(&v["state"], "L1"), ["Produce: 2 apples [Pie]", "Other: Rice []"]);
    assert_eq!(rows(&v["state"], "pantry"), ["Dairy: Butter [2 sticks]", "Dairy: milk [1 l]"]);
    let sent = b.uploaded("pantry").await;
    assert_eq!((&sent[0]["ingredient"], &sent[0]["aisle_uid"], &sent[0]["in_stock"], &sent[0]["quantity"]), (&json!("milk"), &json!("A2"), &json!(true), &json!("1 l")));
    assert_eq!((&b.uploaded("groceries").await[0]["uid"], true), (&json!("G2"), true));
    // something bought that the pantry has already: it is back in stock, not there twice
    b.ok("toggle", json!({"section": "pantry", "uid": "P1", "value": true})).await;
    b.ok("add", json!({"list": "L1", "name": "Butter"})).await;
    let state = b.get("state").await.1;
    let butter = section(&state, "L1")["groups"].as_array().unwrap().iter().flat_map(|g| g["items"].as_array().unwrap()).find(|i| i["text"] == "Butter").unwrap()["uid"].as_str().unwrap().to_string();
    b.ok("toggle", json!({"section": "L1", "uid": butter, "value": true})).await;
    let v = b.ok("move", json!({"from": "L1"})).await;
    assert_eq!(rows(&v["state"], "pantry"), ["Dairy: Butter [2 sticks]", "Dairy: milk [1 l]"]);
    // remove deletes the ticked ones without moving them
    b.ok("toggle", json!({"section": "L1", "uid": "G1", "value": true})).await;
    let v = b.ok("remove", json!({"from": "L1"})).await;
    assert_eq!(v["summary"], "1 removed");
    assert_eq!(rows(&v["state"], "L1"), ["Other: Rice []"]);
    b.ok("toggle", json!({"section": "pantry", "uid": "P1", "value": true})).await;
    let v = b.ok("remove", json!({"from": "pantry"})).await;
    assert_eq!(rows(&v["state"], "pantry"), ["Dairy: milk [1 l]"]);
    assert_eq!(b.post("move", json!({"from": "nowhere"})).await.0, 404);
    assert_eq!(b.post("remove", json!({})).await.0, 400);
}

#[tokio::test]
async fn a_typed_item_is_filed_under_its_aisle() {
    let b = Bench::start().await;
    // Paprika's own ingredient list knows bananas; the plural finds the singular
    let v = b.ok("add", json!({"list": "L2", "name": " Bananas "})).await;
    assert_eq!(v["summary"], "1 added");
    assert_eq!(rows(&v["state"], "L2"), ["Produce: Bananas []", "Other: paper towels []"]);
    // filed before on another list: the same aisle again; the built-in list knows cheese goes with dairy
    let v = b.ok("add", json!({"list": "L2", "name": "Milk"})).await;
    let v2 = b.ok("add", json!({"list": "L2", "name": "goat cheese"})).await;
    assert_eq!(rows(&v2["state"], "L2"), ["Produce: Bananas []", "Dairy: goat cheese []", "Dairy: Milk []", "Other: paper towels []"]);
    assert_eq!(v["summary"], "1 added");
    // on the list already: not twice
    assert_eq!(b.ok("add", json!({"list": "L2", "name": "bananas"})).await["summary"], "");
    // no list named: the default one
    let v = b.ok("add", json!({"list": null, "name": "Saffron"})).await;
    assert!(rows(&v["state"], "L1").contains(&"Other: Saffron []".to_string()));
    let sent = b.uploaded("groceries").await;
    let banana = sent.iter().find(|r| r["name"] == "Bananas").unwrap();
    assert_eq!((&banana["aisle"], &banana["aisle_uid"], &banana["ingredient"], &banana["list_uid"]), (&json!("Produce"), &json!("A1"), &json!("bananas"), &json!("L2")));
    let saffron = sent.iter().find(|r| r["name"] == "Saffron").unwrap();
    assert_eq!((&saffron["aisle"], &saffron["aisle_uid"]), (&json!(""), &Value::Null), "Paprika files what nobody knows");
    assert_eq!(b.post("add", json!({"list": "L2", "name": "  "})).await.0, 400);
    assert_eq!(b.post("add", json!({"list": "pantry", "name": "Salt"})).await, (404, json!({"ok": false, "error": "no such list"})));
}

#[tokio::test]
async fn a_written_line_is_read_and_an_unclear_one_is_asked_about() {
    let b = Bench::start().await;
    let strokes = json!([[[120.5, 40.0, 0.5], [130.0, 44.0, 0.5]], [[150.0, 41.0], [160.0, 47.0]]]);
    b.fake.lock().unwrap().label = " Oat  milk. ".into();
    let v = b.ok("write", json!({"list": "L1", "strokes": strokes})).await;
    assert_eq!(v["summary"], "1 added");
    assert!(rows(&v["state"], "L1").contains(&"Dairy: Oat milk []".to_string()), "{:?}", rows(&v["state"], "L1"));
    // a line MyScript is not sure of waits under "Check these"
    b.fake.lock().unwrap().label = "x#".into();
    let v = b.ok("write", json!({"list": "L1", "strokes": strokes})).await;
    assert_eq!(v["summary"], "1 to check");
    let check = section(&v["state"], "L1")["groups"].as_array().unwrap().last().unwrap().clone();
    assert_eq!((&check["name"], &check["items"][0]["text"], &check["items"][0]["detail"]), (&json!("Check these"), &json!("x#?"), &json!("handwritten")));
    let uid = check["items"][0]["uid"].as_str().unwrap().to_string();
    assert!(uid.starts_with("review:"));
    assert_eq!(section(&v["state"], "L1")["subtitle"], "2 items to buy. Tick when it's in the cart; tick again to undo.");
    // Add takes it as read
    let v = b.ok("review", json!({"list": "L1", "id": &uid[7..], "accept": true})).await;
    assert_eq!(v["summary"], "1 added");
    assert!(rows(&v["state"], "L1").contains(&"Other: x# []".to_string()));
    // Drop forgets it
    b.fake.lock().unwrap().label = String::new();
    let v = b.ok("write", json!({"list": "L2", "strokes": strokes})).await;
    let uid = section(&v["state"], "L2")["groups"].as_array().unwrap().last().unwrap()["items"][0]["uid"].as_str().unwrap().to_string();
    assert_eq!(section(&v["state"], "L2")["groups"].as_array().unwrap().last().unwrap()["items"][0]["text"], "unreadable?");
    let v = b.ok("review", json!({"list": "L2", "id": &uid[7..], "accept": false})).await;
    assert_eq!(v["summary"], "1 dropped");
    assert_eq!(rows(&v["state"], "L2"), ["Other: paper towels []"]);
    assert_eq!(b.post("write", json!({"list": "L1", "strokes": []})).await, (400, json!({"ok": false, "error": "\"strokes\" has no points"})));
    assert_eq!(b.post("write", json!({"list": "L1", "strokes": [["a"]]})).await.0, 400);
    assert_eq!(b.post("write", json!({"list": "L1"})).await.0, 400);
    assert_eq!(b.post("review", json!({"list": "L1", "id": "nope"})).await.0, 400);
}

#[tokio::test]
async fn a_waiting_request_answers_when_the_phone_changes_something() {
    let b = Bench::start().await;
    let version = b.get("state").await.1["version"].as_str().unwrap().to_string();
    // nothing changes: the answer comes when the wait is over, with the same version
    let started = std::time::Instant::now();
    let (_, same) = b.get(&format!("state?version={version}&wait=0.4")).await;
    assert!(started.elapsed() >= Duration::from_millis(350));
    assert_eq!(same["version"], version.as_str());
    // a change on the phone, then "check now" on the reMarkable: the waiting request answers with it
    let waiting = {
        let (http, url, token, version) = (b.http.clone(), b.url.clone(), b.token.clone(), version.clone());
        tokio::spawn(async move { http.get(format!("{url}/paprika/api/state?version={version}&wait=25")).bearer_auth(token).send().await.unwrap().json::<Value>().await.unwrap() })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    {
        let mut f = b.fake.lock().unwrap();
        f.lists.get_mut("groceries").unwrap().push(json!({"uid": "G9", "name": "Eggs", "ingredient": "eggs", "list_uid": "L2", "aisle": "Dairy", "aisle_uid": "A2", "purchased": false}));
        *f.counters.entry("groceries").or_default() += 1;
        f.calls.clear();
    }
    // inside five seconds of the last check a refresh answers with what the server has
    let v = b.ok("refresh", json!({})).await;
    assert_eq!(v["state"]["version"], version.as_str());
    b.app.paprika.runner("cook").unwrap().core.lock().unwrap().state.checked -= 10.0;
    let v = b.ok("refresh", json!({})).await;
    assert_eq!(rows(&v["state"], "L2"), ["Dairy: Eggs []", "Other: paper towels []"]);
    let state = tokio::time::timeout(Duration::from_secs(5), waiting).await.expect("the waiting request answers").unwrap();
    assert_eq!(state["version"], v["state"]["version"]);
    assert_eq!(b.fake.lock().unwrap().calls, ["status", "groceries"], "one small question, then only the list that changed");
}

#[tokio::test]
async fn paprika_is_left_alone_after_too_many_requests() {
    let b = Bench::start().await;
    let r = b.app.paprika.runner("cook").unwrap();
    r.core.lock().unwrap().state.checked -= 10.0;
    b.fake.lock().unwrap().too_many = true;
    assert_eq!(b.post("refresh", json!({})).await, (429, json!({"ok": false, "error": "Paprika says too many requests; leaving it alone for a few minutes"})));
    let (_, state) = b.get("state").await;
    let until = state["paprika_paused_until"].as_f64().unwrap();
    assert!(until > super::model::now() + 290.0, "the app is told until when");
    assert_eq!(r.core.lock().unwrap().state.interval, 75, "and Paprika is asked less often afterwards");
    // during the pause nothing is asked or sent, and the app's taps are kept
    let calls = b.fake.lock().unwrap().calls.len();
    assert_eq!(b.post("refresh", json!({})).await, (429, json!({"ok": false, "error": "Paprika asked for a pause; it will be checked again when that ends"})));
    b.ok("toggle", json!({"section": "L1", "uid": "G1", "value": true})).await;
    tokio::time::sleep(Duration::from_millis(2600)).await;
    assert_eq!(b.fake.lock().unwrap().calls.len(), calls);
    assert_eq!(b.get("state").await.1["sending"], true);
    let (_, v) = b.ui("GET", "", json!({})).await;
    assert_eq!((&v["status"]["waiting"], v["status"]["pausedUntil"].as_f64()), (&json!(1), Some(until)));
    // when the pause ends the tap goes out
    b.fake.lock().unwrap().too_many = false;
    r.core.lock().unwrap().state.pause_until = 0.0;
    assert_eq!(b.uploaded("groceries").await[0]["purchased"], true);
}

#[tokio::test]
async fn the_web_ui_sets_it_up() {
    let b = Bench::start().await;
    let (_, v) = b.ui("GET", "", json!({})).await;
    assert_eq!((&v["connected"], &v["email"], &v["token"], &v["url"], &v["handwriting"]), (&json!(true), &json!("cook@example.com"), &json!(true), &json!("https://cloud.example.com/paprika"), &json!(true)));
    assert_eq!((&v["interval"], &v["idle"], &v["status"]["loaded"], &v["status"]["pantry"], &v["status"]["appOpen"]), (&json!(60), &json!(900), &json!(true), &json!(2), &json!(true)));
    assert_eq!(v["status"]["lists"], json!([{"name": "Groceries", "toBuy": 1}, {"name": "Costco", "toBuy": 1}]));
    assert!(v["status"]["appSeen"].as_f64().unwrap() > 0.0, "when the app last asked is told, for the setup guide's done mark");
    assert!(!v.to_string().contains(PASSWORD), "the password never comes back");
    // the login is kept for this account only, and the token only as a hash
    let saved = std::fs::read_to_string(b.app.st.user_path("cook").unwrap().join("paprika/config.json")).unwrap();
    assert!(saved.contains(PASSWORD) && !saved.contains(&b.token));
    // a login Paprika refuses is not saved
    let (code, v) = b.ui("POST", "connect", json!({"email": "cook@example.com", "password": "wrong"})).await;
    assert_eq!(code, 400);
    assert!(v["error"].as_str().unwrap().starts_with("Paprika refused the e-mail address or password"), "{v}");
    assert_eq!(b.get("state").await.0, 200, "and the working one stays");
    assert_eq!(b.ui("POST", "connect", json!({"email": "", "password": ""})).await.0, 400);
    // the pace: 0 is never, anything else has a floor
    let (_, v) = b.ui("PUT", "settings", json!({"interval": 5, "idle": 0, "heartbeat": " https://status.example.com/push "})).await;
    assert_eq!(v, json!({"ok": true, "interval": 15, "idle": 0, "heartbeat": "https://status.example.com/push", "page": false, "folder": "Kitchen"}));
    assert_eq!(b.ui("PUT", "settings", json!({"heartbeat": "ftp://x"})).await.0, 400);
    assert_eq!(b.ui("POST", "check", json!({})).await.0, 200);
    // disconnecting forgets the login and ends the token
    assert_eq!(b.ui("DELETE", "", json!({})).await.0, 200);
    assert_eq!(b.ui("GET", "", json!({})).await.1, json!({"connected": false, "handwriting": true}));
    assert_eq!(b.get("state").await.0, 401);
    assert!(!b.app.st.user_path("cook").unwrap().join("paprika").exists());
    assert_eq!(b.ui("POST", "token", json!({})).await.0, 409);
}

#[tokio::test]
async fn the_client_signs_in_again_and_tries_a_failing_request_again() {
    let f = fake();
    let host = serve_fake(f.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("session"), "an-old-session").unwrap();
    let mut c = Client::new(&format!("{host}/api/"), "cook@example.com", PASSWORD, Some(dir.path().join("session")));
    c.retry = Duration::from_millis(1);
    // the kept session has expired: one sign-in, then the answer
    assert_eq!(c.part("aisles").await.unwrap().len(), 2);
    assert_eq!(f.lock().unwrap().logins, 1);
    assert_eq!(std::fs::read_to_string(dir.path().join("session")).unwrap(), "session-1");
    // a server error is tried again
    f.lock().unwrap().failing = 2;
    assert_eq!(c.part("pantry").await.unwrap().len(), 2);
    f.lock().unwrap().failing = 9;
    assert!(matches!(c.status().await, Err(Error::Other(m)) if m.contains("HTTP 500")));
    f.lock().unwrap().failing = 0;
    f.lock().unwrap().too_many = true;
    assert!(matches!(c.status().await, Err(Error::RateLimited)));
    let wrong = Client::new(&format!("{host}/api"), "cook@example.com", "wrong", None);
    match wrong.login().await {
        Err(Error::Login(m)) => assert!(!m.contains("wrong"), "the password is in no message"),
        other => panic!("{:?}", other.err()),
    }
    let nowhere = {
        let mut c = Client::new("http://127.0.0.1:9/api", "a", "b", None);
        c.retry = Duration::from_millis(1);
        c
    };
    assert!(matches!(nowhere.status().await, Err(Error::Other(m)) if m.starts_with("no answer from Paprika")));
}

#[test]
fn changes_not_sent_yet_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("state.json");
    let status = json!({});
    let mut core = Core::load(file.clone());
    core.store("grocery_lists", vec![json!({"uid": "L1", "name": "Groceries", "is_default": true})], &status);
    core.store("groceries", vec![json!({"uid": "G1", "name": "Tea", "ingredient": "tea", "list_uid": "L1", "purchased": false})], &status);
    core.store("aisles", vec![], &status);
    core.store("pantry", vec![], &status);
    core.rebuild();
    let tick: BTreeSet<_> = [("L1".to_string(), "G1".to_string())].into();
    assert_eq!(core.apply(&tick, &BTreeSet::new(), &[Line { list: "L1".into(), text: "??".into(), clear: false }], &[]), "1 bought, 1 to check");
    drop(core);

    // the server starts again and reads Paprika, which has not heard of the tick
    let mut core = Core::load(file);
    assert!(core.pending_since.is_some());
    core.store("grocery_lists", vec![json!({"uid": "L1", "name": "Groceries", "is_default": true})], &status);
    core.store("groceries", vec![json!({"uid": "G1", "name": "Tea", "ingredient": "tea", "list_uid": "L1", "purchased": false})], &status);
    core.store("aisles", vec![], &status);
    core.store("pantry", vec![], &status);
    assert!(core.rebuild());
    assert_eq!(core.ticked("L1", "G1"), Some(true), "the tick is laid over what Paprika sent");
    assert_eq!(core.sections[1].groups.last().unwrap().items[0].text, "???");
    let (groceries, pantry) = core.take_pending();
    assert_eq!((groceries.len(), pantry.len()), (1, 0));
    // a tap while the upload is on its way stays queued
    core.apply(&tick, &BTreeSet::new(), &[], &[]);
    core.sent("groceries", &groceries);
    assert_eq!(core.take_pending().0[0]["purchased"], false);
    let again = core.take_pending().0;
    core.sent("groceries", &again);
    assert!(core.pending_since.is_none() && core.pending_count() == 0);
}

#[test]
fn only_a_plain_line_is_added_without_asking() {
    assert_eq!(tidy_line("  Olive   oil. "), ("Olive oil".into(), true));
    assert_eq!(tidy_line("2 l milk (1.5%)"), ("2 l milk (1.5%)".into(), true));
    assert_eq!(tidy_line("Jalapeño & lime"), ("Jalapeño & lime".into(), true));
    assert_eq!(tidy_line("a"), ("a".into(), false), "one letter is a slip of the pen");
    assert_eq!(tidy_line("m!lk"), ("m!lk".into(), false));
    assert_eq!(tidy_line("(milk"), ("(milk".into(), false));
    assert_eq!(tidy_line(" - "), (String::new(), false));
}

#[test]
fn the_built_in_list_follows_the_accounts_own_aisle_names() {
    let aisles = vec![("a".to_string(), "Fresh Fruit & Veg".to_string()), ("b".to_string(), "Herbs and Spices".to_string())];
    let found = super::common_items::lookup(&aisles);
    assert_eq!(found.get("apple").map(String::as_str), Some("a"));
    assert_eq!(found.get("pepper").map(String::as_str), Some("a"), "the earlier group wins");
    assert_eq!(found.get("cumin").map(String::as_str), Some("b"));
    assert_eq!(found.get("milk"), None, "no aisle of that kind");
}

// ---------------------------------------------------------------- the page in the library

use super::page::{self, PageLayout, Spot};
use crate::obsidian::account::Account;

/// A pen stroke through these points of a page (PDF points), as the reMarkable stores it.
fn pen(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    points.iter().map(|p| page::to_units(p.0, p.1)).collect()
}

fn account(b: &Bench) -> (Account, String) {
    let uid = b.app.st.get_users().unwrap()[0].id.clone();
    (Account::new(b.app.st.clone(), &uid, b.app.hub.clone(), None), uid)
}

/// The size the library shows for a document is the sum of its files' sizes, and each is the size of its content.
fn sizes_add_up(b: &Bench, uid: &str, id: &str) {
    let tree = b.app.st.cached_tree(uid).unwrap();
    let doc = tree.find_doc(id).unwrap();
    let blobs = b.app.st.blobs(uid);
    for f in &doc.files {
        assert_eq!(blobs.read(&f.hash).unwrap().len() as i64, f.size, "{}", f.entry_name);
    }
    assert_eq!(doc.entry.size, doc.files.iter().map(|f| f.size).sum::<i64>());
}

async fn until<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    for _ in 0..200 {
        if let Some(v) = ready() {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what}");
}

#[tokio::test]
async fn the_page_in_the_library_is_drawn_and_its_pen_marks_reach_paprika() {
    let b = Bench::start().await;
    let (mut acc, uid) = account(&b);
    let (code, v) = b.ui("PUT", "settings", json!({"folder": "trash"})).await;
    assert_eq!(code, 400, "{v}");
    let (code, v) = b.ui("PUT", "settings", json!({"page": true, "folder": "/Kitchen/"})).await;
    assert_eq!((code, &v["page"], &v["folder"]), (200, &json!(true), &json!("Kitchen")), "{v}");
    assert_eq!(b.ui("GET", "", json!({})).await.1["pageName"], "Pantry and groceries");

    // the document appears in the folder, one PDF page per layout page
    let id = until("the page was never made", || acc.list().unwrap().docs.get("Kitchen/Pantry and groceries").map(|n| n.id.clone())).await;
    let runner = b.app.paprika.runner(&uid).unwrap();
    let layout: Vec<PageLayout> = until("the layout was never kept", || Some(runner.core.lock().unwrap().state.page.layout.clone()).filter(|l| !l.is_empty())).await;
    let files = acc.files(&id).unwrap();
    let pdf = lopdf::Document::load_mem(&files[&format!("{id}.pdf")]).unwrap();
    assert_eq!(pdf.get_pages().len(), layout.len());
    assert_eq!(layout.iter().map(|p| p.section.as_str()).collect::<Vec<_>>(), ["pantry", "L1", "L2"]);
    sizes_add_up(&b, &uid, &id);

    // the reMarkable opens it (it makes the page list) and the pen ticks "2 apples" and writes a line
    let at = layout.iter().position(|p| p.section == "L1").unwrap();
    let spot: &Spot = layout[at].boxes.iter().find(|s| s.uid == "G1").unwrap();
    let area = layout[at].write_area.unwrap();
    let (x, y) = (spot.rect[0], spot.rect[1]);
    let tick = pen(&[(x + 2.0, y + 5.0), (x + 4.0, y + 8.0), (x + 8.0, y + 2.0)]);
    let word = pen(&[(area[0] + 5.0, area[1] + 6.0), (area[0] + 30.0, area[1] + 14.0), (area[0] + 60.0, area[1] + 8.0)]);
    let ids: Vec<String> = (0..layout.len()).map(|_| uuid::Uuid::new_v4().to_string()).collect();
    let pages: Vec<Value> = ids.iter().enumerate().map(|(i, p)| json!({"id": p, "idx": {"timestamp": "1:2", "value": format!("b{}", (b'a' + i as u8) as char)}, "redir": {"timestamp": "1:2", "value": i}})).collect();
    let content = json!({"fileType": "pdf", "pageCount": layout.len(), "cPages": {"pages": pages, "uuids": [{"first": "the-tablet", "second": 1}]}});
    b.fake.lock().unwrap().label = "Bananas".into();
    acc.put_files(&id, &[(format!("{id}.content"), serde_json::to_vec(&content).unwrap()), (format!("{id}/{}.rm", ids[at]), crate::pages::tests::rm_v5(&[(2, &tick), (2, &word)]))]).unwrap();

    let sent = b.uploaded("groceries").await;
    assert!(sent.iter().any(|g| g["uid"] == "G1" && g["purchased"] == true), "{sent:?}");
    assert!(sent.iter().any(|g| g["name"] == "Bananas" && g["list_uid"] == "L1" && g["aisle"] == "Produce"), "{sent:?}");

    // the page is drawn again in place: the marks are gone, the page list follows the new PDF
    let files = until("the page was never drawn again", || Some(acc.files(&id).unwrap()).filter(|f| !f.keys().any(|n| n.ends_with(".rm")))).await;
    let content: Value = serde_json::from_slice(&files[&format!("{id}.content")]).unwrap();
    let pages = lopdf::Document::load_mem(&files[&format!("{id}.pdf")]).unwrap().get_pages().len();
    assert_eq!(crate::obsidian::account::pdf_pages(&content).iter().map(|p| p.1).collect::<Vec<_>>(), (0..pages).map(Some).collect::<Vec<_>>());
    assert_eq!(content["sizeInBytes"], files[&format!("{id}.pdf")].len().to_string());
    assert_eq!(content["cPages"]["uuids"].as_array().unwrap().len(), 2);
    sizes_add_up(&b, &uid, &id);
    assert_eq!(acc.list().unwrap().docs.len(), 1);
    let state = b.get("state").await.1;
    assert!(rows(&state, "L1").iter().any(|r| r.contains("Bananas")), "{state}");

    let (code, v) = b.ui("PUT", "settings", json!({"page": false})).await;
    assert_eq!((code, &v["page"]), (200, &json!(false)));
}

#[test]
fn pen_marks_are_told_apart_by_where_and_how_long_they_are() {
    let row = |uid: &str, top: f32| Spot { uid: uid.into(), section: "L1".into(), rect: [16.0, top + 5.5, 26.0, top + 15.5], row: [16.0, top, 244.0, top + 21.0] };
    let layout = PageLayout { section: "L1".into(), boxes: vec![row("a", 60.0), row("b", 81.0), row("c", 102.0)], write_area: Some([16.0, 200.0, 244.0, 410.0]) };
    let stroke = |pts: &[(f64, f64)]| pts.iter().map(|p| (p.0, p.1, 0.5)).collect::<Vec<_>>();
    let m = page::classify(
        &[
            stroke(&[(18.0, 70.0), (20.0, 74.0), (25.0, 66.0)]),   // a tick in the box of "a"
            stroke(&[(30.0, 92.0), (120.0, 91.0)]),                // a line through "b"
            stroke(&[(100.0, 104.0), (110.0, 122.0), (125.0, 104.0)]), // a scribble on the row of "c"
            stroke(&[(20.0, 205.0), (60.0, 215.0)]),               // writing on the first ruled line
            stroke(&[(70.0, 208.0), (90.0, 214.0)]),
            stroke(&[(20.0, 250.0), (60.0, 255.0)]),               // and on the third
            stroke(&[(100.0, 20.0), (110.0, 25.0)]),               // a doodle in the margin
        ],
        &layout,
    );
    let mark = |uid: &str| ("L1".to_string(), uid.to_string());
    assert_eq!(m.ticks, BTreeSet::from([mark("a")]));
    assert_eq!(m.strikes, BTreeSet::from([mark("b")]));
    assert_eq!(m.lines.iter().map(|(n, s)| (*n, s.len())).collect::<Vec<_>>(), [(0, 2), (2, 1)]);
    assert_eq!(m.stray.len(), 2, "{:?}", m.stray);
}

#[test]
fn long_lists_run_over_columns_and_pages_with_their_aisle_repeated() {
    use super::model::{Action, Entry, Group, Section};
    let items = |n: usize, tag: &str| (0..n).map(|i| Entry { uid: format!("{tag}{i}"), text: format!("Item {tag} {i} with a name that is far too long for its column"), detail: "2 kg".into(), dim: i % 2 == 0, checked: i % 3 == 0 }).collect();
    let pantry = Section { key: "pantry".into(), kind: "pantry".into(), title: "Pantry".into(), subtitle: "Tick when you run out.".into(), write_in: false, actions: vec![Action { uid: "action:to-groceries".into(), text: "Move 3 out-of-stock items".into() }], groups: vec![Group { name: "Dairy".into(), items: items(70, "p") }] };
    let list = Section { key: "L1".into(), kind: "list".into(), title: "Groceries".into(), subtitle: String::new(), write_in: true, actions: Vec::new(), groups: vec![Group { name: "Produce".into(), items: items(17, "g") }] };
    let empty = Section { key: "L2".into(), kind: "list".into(), title: "Costco".into(), subtitle: String::new(), write_in: true, actions: Vec::new(), groups: Vec::new() };
    let (pdf, layout) = page::render(&[pantry.clone(), list, empty], "2026-01-01 10:00").unwrap();
    assert_eq!(lopdf::Document::load_mem(&pdf).unwrap().get_pages().len(), layout.len());
    // every item has one box, inside the page; the action row is the first of its section
    let boxes: Vec<&Spot> = layout.iter().flat_map(|p| &p.boxes).collect();
    assert_eq!(boxes.len(), 70 + 1 + 17);
    assert_eq!(boxes[0].uid, "action:to-groceries");
    assert!(boxes.iter().all(|s| s.row[0] >= 15.9 && s.row[2] <= page::PAGE_W - 15.9 && s.row[1] > 20.0 && s.row[3] <= page::PAGE_H - 23.9), "a row leaves the page");
    assert!(layout.iter().filter(|p| p.section == "pantry").count() >= 2);
    // 17 items leave too little room to write under them: the write-in area moves to a page of its own
    let l1: Vec<&PageLayout> = layout.iter().filter(|p| p.section == "L1").collect();
    assert_eq!((l1.len(), l1[0].write_area, l1[1].boxes.len()), (2, None, 0));
    let area = l1[1].write_area.unwrap();
    assert!((area[3] - area[1]) / page::ROW >= 5.0);
    assert!(layout.last().unwrap().write_area.is_some());
    // the same lists give the same fingerprint, whatever time is printed
    let same = page::fingerprint(std::slice::from_ref(&pantry));
    assert_eq!(same, page::fingerprint(std::slice::from_ref(&pantry)));
    let mut other = pantry;
    other.groups[0].items[0].dim = false;
    assert_ne!(same, page::fingerprint(&[other]));
}

#[test]
fn the_page_list_follows_a_redrawn_pdf() {
    let page_of = |id: &str, idx: &str, redir: u64| json!({"id": id, "idx": {"timestamp": "1:2", "value": idx}, "redir": {"timestamp": "1:2", "value": redir}});
    let mut content = json!({"pageCount": 2, "originalPageCount": 2, "cPages": {"pages": [page_of("two", "bb", 1), page_of("one", "ba", 0)], "uuids": [{"first": "the-tablet", "second": 1}]}});
    page::fit_pages(&mut content, 3, "the-server", 1234);
    assert_eq!((&content["pageCount"], &content["originalPageCount"], &content["sizeInBytes"]), (&json!(3), &json!(3), &json!("1234")));
    assert_eq!(content["cPages"]["uuids"][1], json!({"first": "the-server", "second": 2}));
    let pages = crate::obsidian::account::pdf_pages(&content);
    assert_eq!(pages.iter().map(|p| p.1).collect::<Vec<_>>(), [Some(0), Some(1), Some(2)]);
    assert_eq!((pages[0].0.as_str(), pages[1].0.as_str()), ("one", "two"));
    assert_eq!(content["cPages"]["pages"][2]["idx"], json!({"timestamp": "2:3", "value": "bc"}));

    // fewer pages: the last ones are marked deleted with a newer timestamp, and the server stays one author
    page::fit_pages(&mut content, 1, "the-server", 99);
    assert_eq!(crate::obsidian::account::pdf_pages(&content), [("one".to_string(), Some(0))]);
    assert_eq!(content["cPages"]["pages"][0]["deleted"], json!({"timestamp": "2:4", "value": 1}));
    assert_eq!(content["cPages"]["uuids"].as_array().unwrap().len(), 2);

    // a document the reMarkable has not opened yet has no page list to keep
    let mut plain = json!({"pages": ["a", "b"], "redirectionPageMap": [0, 1]});
    page::fit_pages(&mut plain, 1, "the-server", 5);
    assert_eq!(plain, json!({"pageCount": 1, "sizeInBytes": "5"}));
}
