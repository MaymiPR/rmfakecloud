//! Event bus. Things that happen to an account (upload, rename, share, email, pairing, device sync) are
//! published here. Subscribers inside the server get them at once (the web ui's live updates); they are
//! kept in the database as the activity history; and, when `RM_NATS_URL` is set, forwarded to a NATS
//! server on the subject `rmfakecloud.<user>.<kind>` so other services can react without polling.

use crate::db::Db;
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{broadcast, mpsc};

#[derive(Clone, Debug, Serialize)]
pub struct Event {
    pub id: i64,
    pub at: String,
    #[serde(skip)]
    pub uid: String,
    pub kind: String,
    pub data: Value,
}

/// A device finished syncing. Frequent, so it is delivered live but not written to the history.
pub const SYNC: &str = "sync";

pub struct Events {
    db: Arc<Db>,
    tx: broadcast::Sender<Arc<Event>>,
    nats: Option<mpsc::Sender<Arc<Event>>>,
}

impl Events {
    pub fn new(db: Arc<Db>, nats_url: Option<String>) -> Arc<Events> {
        let (tx, _) = broadcast::channel(256);
        let nats = nats_url.filter(|u| !u.is_empty()).and_then(|url| {
            let handle = tokio::runtime::Handle::try_current().ok()?;
            let (ntx, nrx) = mpsc::channel(1024);
            handle.spawn(nats_forwarder(url, nrx));
            Some(ntx)
        });
        Arc::new(Events { db, tx, nats })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Event>> {
        self.tx.subscribe()
    }

    pub fn publish(&self, uid: &str, kind: &str, data: Value) {
        let (id, at) = if kind == SYNC {
            (0, crate::util::now_rfc3339nano())
        } else {
            match self.db.add_event(uid, kind, &data) {
                Ok(x) => x,
                Err(e) => {
                    tracing::error!("cannot store event: {e}");
                    (0, crate::util::now_rfc3339nano())
                }
            }
        };
        let ev = Arc::new(Event { id, at, uid: uid.to_string(), kind: kind.to_string(), data });
        let _ = self.tx.send(ev.clone());
        if let Some(n) = &self.nats {
            if n.try_send(ev).is_err() {
                tracing::warn!("nats queue full, dropping an event");
            }
        }
    }
}

/// NATS subjects are dot separated tokens; anything else in a user id or kind becomes `_`.
fn subject_token(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

pub fn nats_subject(ev: &Event) -> String {
    let kind: Vec<String> = ev.kind.split('.').map(subject_token).collect();
    format!("rmfakecloud.{}.{}", subject_token(&ev.uid), kind.join("."))
}

struct NatsTarget {
    addr: String,
    user: Option<String>,
    pass: Option<String>,
}

fn parse_nats_url(url: &str) -> NatsTarget {
    let rest = url.strip_prefix("nats://").unwrap_or(url);
    let (creds, host) = match rest.rsplit_once('@') {
        Some((c, h)) => (Some(c), h),
        None => (None, rest),
    };
    let host = host.trim_end_matches('/');
    let addr = if host.contains(':') { host.to_string() } else { format!("{host}:4222") };
    let (user, pass) = match creds {
        Some(c) => match c.split_once(':') {
            Some((u, p)) => (Some(u.to_string()), Some(p.to_string())),
            // a single value is a token
            None => (None, Some(c.to_string())),
        },
        None => (None, None),
    };
    NatsTarget { addr, user, pass }
}

async fn nats_session(target: &NatsTarget, rx: &mut mpsc::Receiver<Arc<Event>>) -> anyhow::Result<()> {
    let stream = tokio::time::timeout(Duration::from_secs(10), tokio::net::TcpStream::connect(&target.addr)).await??;
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    // the server greets with INFO {...}
    let info = tokio::time::timeout(Duration::from_secs(10), lines.next_line()).await??.unwrap_or_default();
    if !info.starts_with("INFO") {
        anyhow::bail!("unexpected greeting");
    }
    let mut connect = serde_json::json!({"verbose": false, "pedantic": false, "name": "rmfakecloud", "lang": "rust", "version": env!("CARGO_PKG_VERSION"), "protocol": 0});
    match (&target.user, &target.pass) {
        (Some(u), Some(p)) => {
            connect["user"] = u.as_str().into();
            connect["pass"] = p.as_str().into();
        }
        (None, Some(t)) => connect["auth_token"] = t.as_str().into(),
        _ => {}
    }
    write.write_all(format!("CONNECT {connect}\r\nPING\r\n").as_bytes()).await?;
    tracing::info!("nats: connected to {}", target.addr);
    loop {
        tokio::select! {
            line = lines.next_line() => match line? {
                Some(l) if l.starts_with("PING") => write.write_all(b"PONG\r\n").await?,
                Some(l) if l.starts_with("-ERR") => anyhow::bail!("server: {l}"),
                Some(_) => {}
                None => anyhow::bail!("connection closed"),
            },
            ev = rx.recv() => {
                let Some(ev) = ev else { return Ok(()) };
                let payload = serde_json::json!({"id": ev.id, "at": ev.at, "user": ev.uid, "kind": ev.kind, "data": ev.data}).to_string();
                let mut frame = format!("PUB {} {}\r\n", nats_subject(&ev), payload.len()).into_bytes();
                frame.extend_from_slice(payload.as_bytes());
                frame.extend_from_slice(b"\r\n");
                write.write_all(&frame).await?;
            }
        }
    }
}

/// Keeps a connection to the NATS server; events published while it is down are dropped once the queue is full.
async fn nats_forwarder(url: String, mut rx: mpsc::Receiver<Arc<Event>>) {
    let target = parse_nats_url(&url);
    let mut delay = Duration::from_secs(1);
    loop {
        match nats_session(&target, &mut rx).await {
            Ok(()) => return,
            Err(e) => tracing::warn!("nats: {e}, retrying in {}s", delay.as_secs()),
        }
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(Duration::from_secs(60));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn publish_stores_and_broadcasts() {
        let db = Arc::new(Db::memory());
        let ev = Events::new(db.clone(), None);
        let mut rx = ev.subscribe();
        ev.publish("u", "doc.uploaded", json!({"name": "a"}));
        ev.publish("u", SYNC, json!({}));
        let first = rx.recv().await.unwrap();
        assert_eq!((first.kind.as_str(), first.uid.as_str()), ("doc.uploaded", "u"));
        assert!(first.id > 0);
        assert_eq!(rx.recv().await.unwrap().kind, SYNC);
        // sync events are live only
        assert_eq!(db.events("u", 10).unwrap().len(), 1);
        assert_eq!(serde_json::to_value(&*first).unwrap()["data"]["name"], "a");
        assert!(serde_json::to_value(&*first).unwrap().get("uid").is_none());
    }

    #[test]
    fn subjects_and_urls() {
        let e = Event { id: 1, at: String::new(), uid: "me@example.com".into(), kind: "doc.uploaded".into(), data: Value::Null };
        assert_eq!(nats_subject(&e), "rmfakecloud.me_example_com.doc.uploaded");
        let t = parse_nats_url("nats://user:pw@host");
        assert_eq!((t.addr.as_str(), t.user.as_deref(), t.pass.as_deref()), ("host:4222", Some("user"), Some("pw")));
        let t = parse_nats_url("nats://tok@10.0.0.1:4333/");
        assert_eq!((t.addr.as_str(), t.user.as_deref(), t.pass.as_deref()), ("10.0.0.1:4333", None, Some("tok")));
    }

    /// A stand-in NATS server: checks the frames the forwarder writes.
    #[tokio::test]
    async fn forwards_to_nats() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            sock.write_all(b"INFO {\"server_id\":\"x\"}\r\n").await.unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 4096];
            while !String::from_utf8_lossy(&got).contains("\"kind\":\"doc.shared\"") {
                let n = tokio::time::timeout(Duration::from_secs(5), sock.read(&mut buf)).await.unwrap().unwrap();
                assert!(n > 0);
                got.extend_from_slice(&buf[..n]);
            }
            String::from_utf8(got).unwrap()
        });
        let ev = Events::new(Arc::new(Db::memory()), Some(format!("nats://tok@127.0.0.1:{port}")));
        ev.publish("bob", "doc.shared", json!({"name": "Paper"}));
        let wire = server.await.unwrap();
        assert!(wire.starts_with("CONNECT {"), "{wire}");
        assert!(wire.contains("\"auth_token\":\"tok\"") && wire.contains("\r\nPING\r\n"));
        let publ = wire.split("\r\n").position(|l| l.starts_with("PUB rmfakecloud.bob.doc.shared ")).expect("PUB frame");
        let lines: Vec<&str> = wire.split("\r\n").collect();
        let declared: usize = lines[publ].rsplit(' ').next().unwrap().parse().unwrap();
        assert_eq!(declared, lines[publ + 1].len());
    }
}
