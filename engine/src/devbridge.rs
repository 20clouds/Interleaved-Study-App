// Development only (debug builds, and only when INTERLEAVED_STUDY_DEV_PORT is set): the same `api` calls and
// events over loopback HTTP, so a running debug build can be driven and inspected from a script.
use crate::queue::AppRef;
use serde_json::{json, Value};
use std::sync::OnceLock;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::broadcast;

static EVENTS: OnceLock<broadcast::Sender<String>> = OnceLock::new();

pub fn publish(ev: &str, payload: &Value) {
    if let Some(tx) = EVENTS.get() { let _ = tx.send(json!({ "event": ev, "payload": payload }).to_string()); }
}

/// Only local tools such as curl or a Node script may use the bridge. A browser always sends `Origin` on a
/// cross-site request, and a Host other than loopback means a DNS-rebinding page, so any web page the developer
/// has open is refused instead of being able to read and change their study data.
fn allowed(head: &str, port: u16) -> bool {
    let mut host_ok = false;
    for line in head.lines().skip(1) {
        let Some((name, value)) = line.split_once(':') else { continue };
        let name = name.trim().to_ascii_lowercase();
        if name == "origin" { return false }
        if name == "host" {
            let v = value.trim();
            host_ok = v == format!("127.0.0.1:{port}") || v == format!("localhost:{port}");
        }
    }
    host_ok
}

/// No `api` call needs more than a few kilobytes, so a body over this is refused before it is read.
const MAX_BODY: usize = 8 * 1024 * 1024;

/// The request's `Content-Length` (0 when absent), or None when it is over `MAX_BODY` or not a number: the
/// bridge reads the body into memory, so it must not take a client's word for any size.
fn body_len(head: &str) -> Option<usize> {
    let Some(v) = head.lines().skip(1).find_map(|l| l.split_once(':').filter(|(n, _)| n.trim().eq_ignore_ascii_case("content-length")).map(|(_, v)| v.trim())) else { return Some(0) };
    v.parse::<usize>().ok().filter(|&n| n <= MAX_BODY)
}

pub fn start(app: AppRef) {
    let Some(port) = std::env::var("INTERLEAVED_STUDY_DEV_PORT").ok().and_then(|p| p.parse::<u16>().ok()) else { return };
    let (tx, _) = broadcast::channel(256);
    let _ = EVENTS.set(tx);
    tokio::spawn(async move {
        let Ok(listener) = tokio::net::TcpListener::bind(("127.0.0.1", port)).await else { return };
        loop {
            let Ok((mut sock, _)) = listener.accept().await else { continue };
            let app = app.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 8192];
                let head_end = loop {
                    let Ok(n) = sock.read(&mut tmp).await else { return };
                    if n == 0 { return }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") { break i + 4 }
                    if buf.len() > 65536 { return }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let first = head.lines().next().unwrap_or("");
                if !allowed(&head, port) {
                    let _ = sock.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").await;
                } else if first.starts_with("GET /events") {
                    let Some(mut rx) = EVENTS.get().map(|t| t.subscribe()) else { return };
                    if sock.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\n\r\n").as_bytes()).await.is_err() { return }
                    while let Ok(msg) = rx.recv().await {
                        if sock.write_all(format!("data: {msg}\n\n").as_bytes()).await.is_err() { return }
                    }
                } else if first.starts_with("POST /api") {
                    let Some(len) = body_len(&head) else {
                        let _ = sock.write_all(b"HTTP/1.1 413 Content Too Large\r\nContent-Length: 0\r\n\r\n").await;
                        return;
                    };
                    while buf.len() < head_end + len {
                        let Ok(n) = sock.read(&mut tmp).await else { return };
                        if n == 0 { break }
                        buf.extend_from_slice(&tmp[..n]);
                    }
                    let req: Value = serde_json::from_slice(&buf[head_end..buf.len().min(head_end + len)]).unwrap_or(Value::Null);
                    let args = req["args"].as_array().cloned().unwrap_or_default();
                    let out = match crate::commands::dispatch(&app, req["method"].as_str().unwrap_or(""), args).await {
                        Ok(v) => json!({ "ok": true, "value": v }),
                        Err(e) => json!({ "ok": false, "error": e }),
                    }.to_string();
                    let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{out}", out.len()).as_bytes()).await;
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{allowed, body_len, MAX_BODY};

    #[test]
    fn only_local_tools_get_in() {
        assert!(allowed("POST /api HTTP/1.1\r\nHost: 127.0.0.1:5184\r\n\r\n", 5184));
        assert!(allowed("GET /events HTTP/1.1\r\nhost: localhost:5184\r\n\r\n", 5184));
        assert!(!allowed("POST /api HTTP/1.1\r\nHost: 127.0.0.1:5184\r\nOrigin: https://example.com\r\n\r\n", 5184));
        assert!(!allowed("POST /api HTTP/1.1\r\nHost: evil.example:5184\r\n\r\n", 5184));
        assert!(!allowed("POST /api HTTP/1.1\r\n\r\n", 5184));
    }

    #[test]
    fn huge_or_bad_bodies_are_refused() {
        assert_eq!(body_len("POST /api HTTP/1.1\r\nContent-Length: 42\r\n\r\n"), Some(42));
        assert_eq!(body_len("POST /api HTTP/1.1\r\ncontent-length:7\r\n\r\n"), Some(7));
        assert_eq!(body_len("POST /api HTTP/1.1\r\nHost: 127.0.0.1:5184\r\n\r\n"), Some(0));
        assert_eq!(body_len(&format!("POST /api HTTP/1.1\r\nContent-Length: {MAX_BODY}\r\n\r\n")), Some(MAX_BODY));
        assert_eq!(body_len(&format!("POST /api HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_BODY + 1)), None);
        assert_eq!(body_len("POST /api HTTP/1.1\r\nContent-Length: 99999999999999999999999\r\n\r\n"), None);
        assert_eq!(body_len("POST /api HTTP/1.1\r\nContent-Length: -1\r\n\r\n"), None);
    }
}
