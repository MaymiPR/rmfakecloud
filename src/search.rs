//! Searching the text in notebooks: typed text always, handwriting when it is turned on.
//!
//! After a tablet syncs, the pages that changed are read again: their typed text is taken from the page, and, when
//! MyScript keys are set, their ink is sent to MyScript's handwriting recognition (the same service "Convert to text"
//! on the tablet uses) and the text it reads is kept. Each page is recognised once per change. MyScript counts every
//! page against the account's allowance (2,000 a month free), so search uses at most `RM_HANDWRITING_SEARCH_PAGES`
//! pages a month (default 1,000, leaving the rest to the tablet's own conversions; 0 turns it off), and at most 100
//! an hour, so a large library is read over days instead of using the month up at once. The count is kept in the
//! database. The text lives there too, next to the documents it came from.

use crate::config::Config;
use crate::db::Db;
use crate::export::{parse_rm, Archive, RmPage};
use crate::storage::Storage;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Recognition is asked for pages written in this language unless `RM_HWR_LANG_OVERRIDE` names another.
const DEFAULT_LANG: &str = "en_US";
/// How long after the last change of an account its documents are read again.
const SETTLE: Duration = Duration::from_secs(20);

/// Pages sent to MyScript for search per month at most: `RM_HANDWRITING_SEARCH_PAGES`, default 1,000.
fn monthly_pages() -> usize {
    std::env::var("RM_HANDWRITING_SEARCH_PAGES").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(1000)
}

/// Pages per hour at most, so a library is read over time.
const HOURLY_PAGES: usize = 100;

fn this_month() -> String {
    chrono::Utc::now().format("%Y-%m").to_string()
}

/// Handwriting is read when the server has MyScript keys and the monthly limit is not 0.
pub fn handwriting_enabled(cfg: &Config) -> bool {
    !cfg.hwr_application_key.is_empty() && !cfg.hwr_hmac.is_empty() && monthly_pages() > 0
}

/// The MyScript request for a page's ink: one group of strokes, in the tablet's units.
pub fn recognition_request(page: &crate::export::Page, lang: &str) -> Option<Value> {
    let mut strokes = Vec::new();
    let mut t = 0u64;
    for line in &page.lines {
        if !crate::export::is_writing(line.brush) || line.points.len() < 2 {
            continue;
        }
        let xs: Vec<f64> = line.points.iter().map(|p| (p.x as f64 * 10.0).round() / 10.0).collect();
        let ys: Vec<f64> = line.points.iter().map(|p| (p.y as f64 * 10.0).round() / 10.0).collect();
        let ts: Vec<u64> = (0..line.points.len()).map(|i| t + i as u64 * 8).collect();
        t += line.points.len() as u64 * 8 + 120;
        strokes.push(json!({"x": xs, "y": ys, "t": ts, "pointerType": "PEN"}));
    }
    if strokes.is_empty() {
        return None;
    }
    let (w, h) = page.size.unwrap_or((1404.0, 1872.0));
    Some(json!({
        "configuration": {"lang": lang, "export": {"jiix": {"text": {"chars": false, "words": false}}}},
        "xDPI": 226, "yDPI": 226,
        "contentType": "Text",
        "width": w, "height": h.max(page_bottom(page)),
        "strokeGroups": [{"strokes": strokes}],
    }))
}

fn page_bottom(page: &crate::export::Page) -> f32 {
    page.lines.iter().flat_map(|l| l.points.iter().map(|p| p.y)).fold(0.0, f32::max)
}

/// The text MyScript read, from its JIIX answer.
pub fn recognised_text(jiix: &[u8]) -> Result<String> {
    let v: Value = serde_json::from_slice(jiix)?;
    Ok(v["label"].as_str().unwrap_or("").trim().to_string())
}

/// Typed text of a page, in reading order.
fn typed_text(page: &crate::export::Page) -> String {
    let mut out = String::new();
    let mut last_y = f32::MIN;
    for run in &page.text {
        if !out.is_empty() {
            out.push(if (run.y - last_y).abs() > 1.0 { '\n' } else { ' ' });
        }
        out.push_str(run.text.trim());
        last_y = run.y;
    }
    out
}

/// Pages of one document: (page id, blob hash of its .rm file, the file).
fn pages_of(st: &Storage, uid: &str, doc: &crate::storage::tree::HashDoc) -> Result<Vec<(String, String, Vec<u8>)>> {
    let blobs = st.blobs(uid);
    let mut a = Archive::default();
    let mut hashes = HashMap::new();
    for f in &doc.files {
        let n = &f.entry_name;
        if n.ends_with(".content") {
            a.add_file(n, blobs.read(&f.hash)?);
        } else if let Some(stem) = n.strip_suffix(".rm") {
            let id = stem.rsplit('/').next().unwrap_or(stem).to_string();
            hashes.insert(id, f.hash.clone());
            a.add_file(n, blobs.read(&f.hash)?);
        }
    }
    let mut order: Vec<String> = a.pages.iter().map(|(id, _)| id.clone()).collect();
    if order.is_empty() {
        order = hashes.keys().cloned().collect();
        order.sort();
    }
    Ok(order.into_iter().filter_map(|id| Some((id.clone(), hashes.get(&id)?.clone(), a.rm.remove(&id)?))).collect())
}

/// Reads the account's documents again where they changed. Returns how many pages were sent for recognition.
pub async fn index_user(st: &Storage, db: &Db, cfg: &Config, uid: &str, budget: &mut usize) -> Result<usize> {
    let tree = st.cached_tree(uid)?;
    let handwriting = handwriting_enabled(cfg);
    let lang = if cfg.hwr_lang_override.is_empty() { DEFAULT_LANG.to_string() } else { cfg.hwr_lang_override.clone() };
    let mut live = HashSet::new();
    let mut sent = 0;
    for doc in &tree.docs {
        if doc.meta.collection_type != "DocumentType" || doc.meta.parent == "trash" {
            continue;
        }
        let id = doc.entry.entry_name.clone();
        live.insert(id.clone());
        // the document's hash changes with any of its files; with handwriting on, it is only done when every page is
        let done_mark = format!("{}{}", doc.entry.hash, if handwriting { "+hw" } else { "" });
        if db.doc_indexed(uid, &id)?.as_deref() == Some(done_mark.as_str()) {
            continue;
        }
        let pages = pages_of(st, uid, doc)?;
        let known = db.page_hashes(uid, &id)?;
        let mut complete = true;
        let mut keep = HashSet::new();
        for (n, (page_id, hash, data)) in pages.iter().enumerate() {
            keep.insert(page_id.clone());
            let Ok(RmPage::Lines(page)) = parse_rm(data) else { continue };
            let typed = typed_text(&page);
            let has_ink = page.lines.iter().any(|l| crate::export::is_writing(l.brush));
            let (old_hash, old_hw) = known.get(page_id).cloned().unwrap_or_default();
            let mut written = if old_hash == *hash { old_hw } else { None };
            if handwriting && has_ink && written.is_none() {
                if *budget == 0 {
                    complete = false;
                } else if let Some(req) = recognition_request(&page, &lang) {
                    *budget -= 1;
                    sent += 1;
                    match crate::hwr::send_request(cfg, &serde_json::to_vec(&req)?).await.and_then(|r| recognised_text(&r)) {
                        Ok(text) => written = Some(text),
                        Err(e) => {
                            tracing::warn!("handwriting search: page {} of {:?}: {e}", n + 1, doc.meta.document_name);
                            complete = false;
                        }
                    }
                }
            }
            db.put_page_text(uid, &id, page_id, n as i64 + 1, hash, &typed, written.as_deref())?;
        }
        db.drop_pages_except(uid, &id, &keep)?;
        if complete {
            db.set_doc_indexed(uid, &id, &done_mark)?;
        }
    }
    db.drop_docs_except(uid, &live)?;
    Ok(sent)
}

/// Keeps the text of every account up to date: after each sync, and once at start.
pub fn start(st: Arc<Storage>, db: Arc<Db>, cfg: Arc<Config>, events: &crate::events::Events) {
    let mut rx = events.subscribe();
    if handwriting_enabled(&cfg) {
        tracing::info!("handwriting search is on: up to {} pages a month ({} an hour) are sent to MyScript", monthly_pages(), HOURLY_PAGES);
    }
    tokio::spawn(async move {
        let mut due: HashMap<String, Instant> = HashMap::new();
        // every account once at start
        for u in st.get_users().unwrap_or_default() {
            due.insert(u.id, Instant::now());
        }
        let mut hourly = HOURLY_PAGES;
        let mut hour = Instant::now();
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        loop {
            tokio::select! {
                ev = rx.recv() => match ev {
                    // a tablet sends a sync in several steps; a change in the web ui is whole at once
                    Ok(ev) if ev.kind == crate::events::SYNC => {
                        due.insert(ev.uid.clone(), Instant::now() + SETTLE);
                    }
                    Ok(ev) if matches!(ev.kind.as_str(), "doc.uploaded" | "doc.restored" | "doc.received" | "doc.deleted" | "doc.changed") => {
                        // sooner than a sync that is still settling
                        let at = due.entry(ev.uid.clone()).or_insert_with(Instant::now);
                        *at = (*at).min(Instant::now());
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                    _ => {}
                },
                _ = tick.tick() => {
                    if hour.elapsed() >= Duration::from_secs(3600) {
                        hourly = HOURLY_PAGES;
                        hour = Instant::now();
                        // what the budget left over is due again
                        for u in st.get_users().unwrap_or_default() {
                            due.entry(u.id).or_insert_with(Instant::now);
                        }
                    }
                    let ready: Vec<String> = due.iter().filter(|(_, at)| **at <= Instant::now()).map(|(u, _)| u.clone()).collect();
                    for uid in ready {
                        due.remove(&uid);
                        let month = this_month();
                        let left = monthly_pages().saturating_sub(db.recognition_used(&month).unwrap_or(0).max(0) as usize);
                        let mut budget = hourly.min(left);
                        let before = budget;
                        if let Err(e) = index_user(&st, &db, &cfg, &uid, &mut budget).await {
                            tracing::warn!("search index of {uid}: {e}");
                        }
                        let sent = before - budget;
                        hourly -= sent;
                        if sent > 0 {
                            let _ = db.add_recognition_use(&month, sent as i64);
                            if left == sent {
                                tracing::info!("handwriting search: this month's {} pages are used; the rest is read next month", monthly_pages());
                            }
                        }
                    }
                }
            }
        }
    });
}

/// A document whose pages hold `query`, with the pages and a piece of text around each match.
pub fn search(db: &Db, uid: &str, query: &str) -> Result<Vec<Value>> {
    let q = query.trim().to_lowercase();
    if q.chars().count() < 2 {
        return Err(anyhow!("search for at least two letters"));
    }
    let mut docs: Vec<(String, Vec<Value>)> = Vec::new();
    for (doc, page, typed, written) in db.find_text(uid, &q)? {
        let hit = |text: &str, from: &str| -> Option<Value> {
            let lower = text.to_lowercase();
            let at = lower.find(&q)?;
            Some(json!({"page": page, "from": from, "snippet": snippet(text, &lower, at, q.len())}))
        };
        let Some(found) = hit(&typed, "typed").or_else(|| hit(written.as_deref().unwrap_or(""), "handwriting")) else { continue };
        match docs.iter_mut().find(|(d, _)| *d == doc) {
            Some((_, pages)) => pages.push(found),
            None => docs.push((doc, vec![found])),
        }
    }
    Ok(docs.into_iter().map(|(id, pages)| json!({"id": id, "pages": pages})).collect())
}

/// About 40 letters either side of a match, cut at letters (not inside one).
fn snippet(text: &str, lower: &str, at: usize, len: usize) -> String {
    // byte offsets of the lower-cased text map to the original where lower-casing keeps lengths; otherwise the start
    let (start, end) = if lower.len() == text.len() { (at, at + len) } else { (0, 0) };
    let from = text[..start].char_indices().rev().nth(39).map(|(i, _)| i).unwrap_or(0);
    let to = text[end..].char_indices().nth(40).map(|(i, _)| end + i).unwrap_or(text.len());
    let mut s = text[from..to].replace('\n', " ");
    if from > 0 {
        s.insert(0, '…');
    }
    if to < text.len() {
        s.push('…');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{Line, Page, Point};

    fn stroke(brush: i32, pts: &[(f32, f32)]) -> Line {
        Line { brush, color: 0, rgb: None, alpha: None, scale: 1.0, points: pts.iter().map(|&(x, y)| Point { x, y, ..Default::default() }).collect() }
    }

    #[test]
    fn a_request_holds_the_writing_only() {
        let page = Page { size: Some((954.0, 1696.0)), lines: vec![stroke(15, &[(10.0, 20.0), (11.0, 22.5)]), stroke(18, &[(0.0, 0.0), (5.0, 5.0)]), stroke(6, &[(1.0, 1.0), (2.0, 2.0)])], ..Default::default() };
        let r = recognition_request(&page, "es_ES").unwrap();
        assert_eq!(r["contentType"], "Text");
        assert_eq!(r["configuration"]["lang"], "es_ES");
        let strokes = r["strokeGroups"][0]["strokes"].as_array().unwrap();
        assert_eq!(strokes.len(), 1, "highlighter and eraser are left out");
        assert_eq!(strokes[0]["x"], json!([10.0, 11.0]));
        assert_eq!(strokes[0]["y"], json!([20.0, 22.5]));
        assert_eq!(r["width"], 954.0);
        assert!(recognition_request(&Page::default(), "en_US").is_none());
        assert_eq!(recognised_text(br#"{"type":"Text","label":" Buy milk\nCall Ana "}"#).unwrap(), "Buy milk\nCall Ana");
    }

    #[test]
    fn found_text_is_grouped_by_document() {
        let db = Db::memory();
        db.put_page_text("u", "d1", "p1", 1, "h1", "Meeting notes", Some("buy milk and bread")).unwrap();
        db.put_page_text("u", "d1", "p2", 2, "h2", "", Some("milk again")).unwrap();
        db.put_page_text("u", "d2", "p1", 1, "h3", "Milk prices", None).unwrap();
        db.put_page_text("other", "d9", "p1", 1, "h4", "milk", None).unwrap();
        let found = search(&db, "u", "MILK").unwrap();
        assert_eq!(found.len(), 2, "{found:?}");
        let d1 = found.iter().find(|d| d["id"] == "d1").unwrap();
        assert_eq!(d1["pages"].as_array().unwrap().len(), 2);
        assert_eq!(d1["pages"][0]["from"], "handwriting");
        assert_eq!(d1["pages"][0]["snippet"], "buy milk and bread");
        let d2 = found.iter().find(|d| d["id"] == "d2").unwrap();
        assert_eq!(d2["pages"][0]["from"], "typed");
        assert!(search(&db, "u", "x").is_err());
        assert!(search(&db, "u", "100%").unwrap().is_empty(), "wildcards are taken literally");
        // a page that changed is replaced, a page that went is forgotten, a document that went too
        db.drop_pages_except("u", "d1", &HashSet::from(["p1".to_string()])).unwrap();
        assert_eq!(db.page_hashes("u", "d1").unwrap().len(), 1);
        db.drop_docs_except("u", &HashSet::from(["d1".to_string()])).unwrap();
        assert!(search(&db, "u", "prices").unwrap().is_empty());
    }

    #[test]
    fn recognition_is_counted_per_month() {
        let db = Db::memory();
        assert_eq!(db.recognition_used("2026-12").unwrap(), 0);
        db.add_recognition_use("2026-12", 3).unwrap();
        db.add_recognition_use("2026-12", 4).unwrap();
        db.add_recognition_use("2027-01", 1).unwrap();
        assert_eq!((db.recognition_used("2026-12").unwrap(), db.recognition_used("2027-01").unwrap()), (7, 1));
    }

    #[test]
    fn snippets_are_cut_around_the_match() {
        let text = format!("{}needle{}", "a".repeat(100), "b".repeat(100));
        let s = snippet(&text, &text.to_lowercase(), 100, 6);
        assert!(s.starts_with('…') && s.ends_with('…') && s.contains("needle") && s.chars().count() < 100, "{s}");
    }

    /// A page of ink through the whole path: the request MyScript gets, its answer, the text found.
    #[tokio::test]
    async fn handwriting_goes_to_myscript_and_back() {
        use axum::routing::post;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = format!("http://{}", listener.local_addr().unwrap());
        let app = axum::Router::new().route("/api/v4.0/iink/batch", post(|h: axum::http::HeaderMap, body: String| async move {
            assert!(h.contains_key("hmac") && h["applicationKey"] == "app");
            let v: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(v["contentType"], "Text");
            r#"{"type":"Text","label":"shopping list"}"#
        }));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut cfg = crate::config::Config::for_tests();
        cfg.hwr_application_key = "app".into();
        cfg.hwr_hmac = "hmac".into();
        cfg.hwr_host = host;
        let page = Page { lines: vec![stroke(15, &[(10.0, 20.0), (30.0, 40.0)])], ..Default::default() };
        let req = recognition_request(&page, "en_US").unwrap();
        let answer = crate::hwr::send_request(&cfg, &serde_json::to_vec(&req).unwrap()).await.unwrap();
        assert_eq!(recognised_text(&answer).unwrap(), "shopping list");
    }
}
