// Development only (debug builds, and only when INTERLEAVED_STUDY_DEV_PORT is set): the same `api` calls and
// events over loopback HTTP, so a running debug build can be driven and inspected from a script.
use crate::queue::AppRef;
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::sync::broadcast;
use tokio::time::{timeout_at, Instant};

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

/// Largest request head read before the connection is dropped.
const MAX_HEAD: usize = 64 * 1024;

/// A client has this long to send its whole request (head and body). Without it, one that connects and then
/// stalls would hold a task and its buffer open for as long as the app runs.
const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// Read into `buf` until the blank line that ends the head, and return where the body starts. None when the
/// client closes, errs, sends a head over `MAX_HEAD`, or the deadline passes first.
async fn read_head(sock: &mut (impl AsyncRead + Unpin), buf: &mut Vec<u8>, deadline: Instant) -> Option<usize> {
    let mut tmp = [0u8; 8192];
    timeout_at(deadline, async {
        loop {
            let n = sock.read(&mut tmp).await.ok().filter(|&n| n > 0)?;
            buf.extend_from_slice(&tmp[..n]);
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") { return Some(i + 4) }
            if buf.len() > MAX_HEAD { return None }
        }
    }).await.ok().flatten()
}

/// Read until `buf` holds `want` bytes or the client stops sending. False when reading errs or the deadline passes.
async fn read_to(sock: &mut (impl AsyncRead + Unpin), buf: &mut Vec<u8>, want: usize, deadline: Instant) -> bool {
    let mut tmp = [0u8; 8192];
    timeout_at(deadline, async {
        while buf.len() < want {
            match sock.read(&mut tmp).await {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
                Err(_) => return false,
            }
        }
        true
    }).await.unwrap_or(false)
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
                let deadline = Instant::now() + READ_TIMEOUT;
                let mut buf = Vec::new();
                let Some(head_end) = read_head(&mut sock, &mut buf, deadline).await else { return };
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
                    if !read_to(&mut sock, &mut buf, head_end + len, deadline).await { return }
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
    use super::{allowed, body_len, read_head, read_to, MAX_BODY};
    use std::time::Duration;
    use tokio::io::AsyncWriteExt;
    use tokio::time::Instant;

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

    #[tokio::test]
    async fn reads_a_whole_request() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        client.write_all(b"POST /api HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut buf = Vec::new();
        let head_end = read_head(&mut server, &mut buf, deadline).await.unwrap();
        assert!(read_to(&mut server, &mut buf, head_end + 2, deadline).await);
        assert_eq!(&buf[head_end..], b"{}");
    }

    #[tokio::test]
    async fn a_stalled_client_is_dropped() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        let soon = || Instant::now() + Duration::from_millis(50);
        // The head never ends.
        client.write_all(b"POST /api HTTP/1.1\r\nHost: 127.0.0.1:5184\r\n").await.unwrap();
        assert_eq!(read_head(&mut server, &mut Vec::new(), soon()).await, None);
        // The body stops short of its Content-Length while the connection stays open.
        let mut buf = b"{".to_vec();
        assert!(!read_to(&mut server, &mut buf, 10, soon()).await);
    }

    #[tokio::test]
    async fn an_oversized_head_is_dropped() {
        let (mut client, mut server) = tokio::io::duplex(super::MAX_HEAD * 2);
        client.write_all(&vec![b'a'; super::MAX_HEAD + 1]).await.unwrap();
        assert_eq!(read_head(&mut server, &mut Vec::new(), Instant::now() + Duration::from_secs(5)).await, None);
    }
}
