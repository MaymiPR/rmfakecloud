//! The two small pieces of HTTP this program speaks, with the standard library alone: the menu's requests on
//! 127.0.0.1, and the hand-over of a new document to the tablet's USB web interface.

use crate::{work, Places, VERSION};
use anyhow::{anyhow, bail, Context, Result};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::time::Duration;

/// The largest request the menu may send: a list of ids.
const MAX_BODY: usize = 1 << 20;

/// Waits for the menu on `addr`, which must be on this tablet itself.
pub fn serve(addr: &str, places: Places) -> Result<()> {
    if !addr.starts_with("127.0.0.1:") && !addr.starts_with("localhost:") {
        bail!("this program listens on 127.0.0.1 only, not on \"{addr}\"");
    }
    let listener = TcpListener::bind(addr).with_context(|| format!("cannot listen on {addr}"))?;
    println!("rm-convert {VERSION}: waiting for the menu on {addr}");
    // one convert at a time: two would hand the tablet two documents at once and could not tell them apart
    let busy = Mutex::new(());
    std::thread::scope(|scope| {
        for stream in listener.incoming().flatten() {
            let (places, busy) = (&places, &busy);
            scope.spawn(move || {
                if let Err(e) = answer(stream, places, busy) {
                    eprintln!("rm-convert: a request was not answered: {e:#}");
                }
            });
        }
    });
    Ok(())
}

fn answer(mut stream: TcpStream, places: &Places, busy: &Mutex<()>) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
    let mut length = 0usize;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                length = v.trim().parse().unwrap_or(0);
            }
        }
    }
    if length > MAX_BODY {
        return reply(&mut stream, 413, &serde_json::json!({"error": "the request is too large"}));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    match (method.as_str(), path.as_str()) {
        ("GET", "/status") => reply(&mut stream, 200, &serde_json::json!({"ok": true, "name": "rm-convert", "version": VERSION, "door": places.door.open()})),
        ("POST", "/convert") => {
            let asked: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let ids: Vec<String> = asked.get("ids").and_then(|i| i.as_array()).map(|a| a.iter().filter_map(|i| i.as_str().map(str::to_string)).collect()).unwrap_or_default();
            let to = asked.get("to").and_then(|t| t.as_str()).unwrap_or("toggle");
            if ids.is_empty() {
                return reply(&mut stream, 400, &serde_json::json!({"error": "no document was named"}));
            }
            let out = {
                let _one = busy.lock().unwrap_or_else(|p| p.into_inner());
                work::convert_all(places, &ids, to)
            };
            reply(&mut stream, 200, &out)
        }
        // what the menu last heard from a server: the documents that server converts itself
        ("POST", "/server-held") => {
            let told: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let Some(ids) = told.get("ids").and_then(|i| i.as_array()) else {
                return reply(&mut stream, 400, &serde_json::json!({"error": "no list was sent"}));
            };
            let ids: Vec<String> = ids.iter().filter_map(|i| i.as_str().map(str::to_string)).collect();
            match work::set_server_held(places, &ids) {
                Ok(()) => reply(&mut stream, 200, &serde_json::json!({"ok": true, "held": ids.len()})),
                Err(e) => reply(&mut stream, 500, &serde_json::json!({"error": format!("{e:#}")})),
            }
        }
        _ => reply(&mut stream, 404, &serde_json::json!({"error": "not found"})),
    }
}

fn reply(stream: &mut TcpStream, status: u16, body: &serde_json::Value) -> Result<()> {
    let body = serde_json::to_vec(body)?;
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        _ => "Error",
    };
    write!(stream, "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())?;
    stream.write_all(&body)?;
    Ok(stream.flush()?)
}

/// One request to the tablet's USB web interface at `addr`; returns the status and the answer's first bytes.
fn web(addr: &str, method: &str, path: &str, content_type: &str, body: &[u8]) -> Result<(u16, String)> {
    // one line of the request, whatever it was made from
    if path.chars().any(|c| c.is_whitespace() || c.is_control()) || content_type.chars().any(|c| c == '\r' || c == '\n') {
        return Err(anyhow!("the request names something that is not an address"));
    }
    let sock = std::net::ToSocketAddrs::to_socket_addrs(addr)?.next().ok_or_else(|| anyhow!("no address for {addr}"))?;
    let mut stream = TcpStream::connect_timeout(&sock, Duration::from_secs(5))?;
    stream.set_read_timeout(Some(Duration::from_secs(120)))?;
    stream.set_write_timeout(Some(Duration::from_secs(120)))?;
    // the interface answers its own page's requests: it is named as the page names it
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 10.11.99.1\r\nOrigin: http://10.11.99.1\r\nReferer: http://10.11.99.1/\r\nAccept: */*\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()?;
    let mut answer = Vec::new();
    let _ = stream.take(64 << 10).read_to_end(&mut answer);
    let text = String::from_utf8_lossy(&answer).to_string();
    let status = text.split_whitespace().nth(1).and_then(|s| s.parse().ok()).ok_or_else(|| anyhow!("the tablet's interface gave no answer"))?;
    Ok((status, text))
}

/// Whether the tablet's USB web interface answers.
pub fn web_open(addr: &str) -> bool {
    web(addr, "GET", "/documents/", "application/json", b"").map(|(s, _)| s == 200).unwrap_or(false)
}

/// Hands a document (an .rmdoc) to the tablet's interface, into the folder `parent` ("" for the top), named `name`.
pub fn web_upload(addr: &str, parent: &str, name: &str, rmdoc: &[u8]) -> Result<()> {
    // the interface puts a new document into the folder its page last listed
    let (status, _) = web(addr, "POST", &format!("/documents/{parent}"), "application/json", b"")
        .map_err(|e| anyhow!("the tablet's USB web interface does not answer ({e}); switch it on in Settings, Storage"))?;
    if status != 200 {
        bail!("the tablet's interface does not list the document's folder (it answered {status})");
    }
    let boundary = format!("----rmconvert{}", uuid::Uuid::new_v4().simple());
    let mut body = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}.rmdoc\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
    body.extend_from_slice(rmdoc);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let (status, text) = web(addr, "POST", "/upload", &format!("multipart/form-data; boundary={boundary}"), &body)?;
    if !(200..300).contains(&status) {
        let said = text.rsplit("\r\n\r\n").next().unwrap_or("").trim().chars().take(120).collect::<String>();
        bail!("the tablet's interface did not take the document (it answered {status} {said})");
    }
    Ok(())
}
