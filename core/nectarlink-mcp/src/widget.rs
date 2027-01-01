// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `nectarlink-agent widget`: what a desktop widget shows, as JSON on stdout,
//! and its buttons (docs/api.md, `/v1/widget`). For widgets that can run a
//! command but can't read the local API's token themselves, such as Plasma's.
//! `send` passes files on to `/v1/send`.
//!
//! It isn't agent access: it goes through the local API, with that one's own
//! switch and token.

use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::Result;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

use crate::{
    cli::print,
    client::{HELLO_TIMEOUT, app_dir, hello},
};

/// Longer than the app holds an answer back for a change (20 seconds).
const TIMEOUT: Duration = Duration::from_secs(30);
/// A file from a folder the user hasn't chosen waits for their answer in NectarLink, up to 45
/// seconds. With the hello before it, it stays under the minute the KDE widget gives a command.
const SEND_TIMEOUT: Duration = Duration::from_secs(48);
const MAX_RESPONSE: u64 = 1024 * 1024;
/// How long to wait after an error before the app is asked again.
const RETRY: Duration = Duration::from_secs(5);

/// A button to press.
#[derive(Debug, Clone, Copy, Default)]
pub struct Press<'a> {
    pub action: &'a str,
    pub device: Option<&'a str>,
    pub player: Option<&'a str>,
    /// A notification, by its `key`.
    pub key: Option<&'a str>,
}

impl Press<'_> {
    fn body(&self) -> Value {
        let mut body = json!({ "action": self.action });
        let given = [("device", self.device), ("player", self.player), ("key", self.key)];
        for (name, value) in given {
            if let Some(value) = value {
                body[name] = json!(value);
            }
        }
        body
    }
}

/// What `POST /v1/send` takes for `files`, or `None` when a name isn't one JSON
/// can hold. The app has a folder of its own, so a path from here is written whole.
fn send_body(device: Option<&str>, files: &[PathBuf]) -> Option<Value> {
    let paths = files
        .iter()
        .map(|file| std::path::absolute(file).ok()?.into_os_string().into_string().ok())
        .collect::<Option<Vec<_>>>()?;
    let mut body = json!({ "paths": paths });
    if let Some(device) = device {
        body["device"] = json!(device);
    }
    Some(body)
}

fn error(code: &str) -> Value {
    json!({ "ok": false, "error": code })
}

fn is_ok(reply: &Value) -> bool {
    reply.get("ok").and_then(Value::as_bool) == Some(true)
}

fn revision(reply: &Value) -> Option<String> {
    reply.get("revision").and_then(Value::as_str).map(str::to_owned)
}

/// `nectarlink-agent widget <action>`: presses a button and prints the answer.
pub async fn press(press: Press<'_>) -> Result<i32> {
    let reply = ask("POST", "/v1/widget", Some(&press.body())).await;
    print(&reply, false)?;
    Ok(exit_code(&reply))
}

/// `nectarlink-agent widget send <files>`: sends files and folders to a device
/// and prints the answer.
pub async fn send_files(device: Option<&str>, files: &[PathBuf]) -> Result<i32> {
    let reply = match send_body(device, files) {
        Some(body) => ask("POST", "/v1/send", Some(&body)).await,
        None => error("invalid_path"),
    };
    print(&reply, false)?;
    Ok(exit_code(&reply))
}

/// `nectarlink-agent widget`: prints what there is, or with `since` waits for
/// something else first. `notifications`: the phones' notifications too.
pub async fn show(since: Option<&str>, notifications: bool) -> Result<i32> {
    let reply = read(since, notifications).await;
    if since.is_some() && !is_ok(&reply) {
        // A widget that runs this again each time it ends would never rest
        // while NectarLink is closed.
        tokio::time::sleep(RETRY).await;
    }
    print(&reply, false)?;
    Ok(exit_code(&reply))
}

/// `nectarlink-agent widget --follow`: a line now and one for each change,
/// until stopped. Says once that NectarLink is closed, and goes on when it's back.
pub async fn follow(notifications: bool) -> Result<i32> {
    let mut last: Option<Value> = None;
    loop {
        let since = last.as_ref().and_then(revision);
        let reply = read(since.as_deref(), notifications).await;
        if is_new(last.as_ref(), &reply) {
            print(&reply, false)?;
        }
        let ok = is_ok(&reply);
        last = Some(reply);
        if !ok {
            tokio::time::sleep(RETRY).await;
        }
    }
}

/// Whether `reply` says something `last` didn't.
fn is_new(last: Option<&Value>, reply: &Value) -> bool {
    let Some(last) = last else { return true };
    match (revision(last), revision(reply)) {
        (Some(before), Some(now)) => before != now,
        _ => last != reply,
    }
}

fn exit_code(reply: &Value) -> i32 {
    if is_ok(reply) {
        return 0;
    }
    match reply.get("error").and_then(Value::as_str) {
        Some("app_closed" | "api_off") => 3,
        _ => 1,
    }
}

async fn read(since: Option<&str>, notifications: bool) -> Value {
    ask("GET", &address(since, notifications), None).await
}

fn address(since: Option<&str>, notifications: bool) -> String {
    // Only a revision the app gave can go in the address.
    let since = since.filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()));
    let since = since.map(|s| format!("since={s}"));
    let wanted = since.into_iter().chain(notifications.then(|| "notifications=1".to_owned()));
    let query = wanted.collect::<Vec<_>>().join("&");
    if query.is_empty() { "/v1/widget".to_owned() } else { format!("/v1/widget?{query}") }
}

async fn ask(method: &str, path: &str, body: Option<&Value>) -> Value {
    let Some(dir) = app_dir() else { return error("app_closed") };
    // Read each time: the port and the token can change while a widget runs.
    let Some((port, token)) = access(&dir) else { return error("api_off") };
    call(port, &token, method, path, body).await
}

/// Makes sure NectarLink answers on `port` (`nectarlink_actions::hello`), then
/// asks it with the token.
async fn call(port: u16, token: &str, method: &str, path: &str, body: Option<&Value>) -> Value {
    let nonce = data_encoding::HEXLOWER.encode(&rand::random::<[u8; 16]>());
    let hello = format!("/v1/hello?nonce={nonce}");
    let answer = within(HELLO_TIMEOUT, send(port, None, "GET", &hello, None)).await;
    if answer.get("proof").and_then(Value::as_str) != Some(hello::api_proof(token, &nonce, port).as_str()) {
        // NectarLink itself can be slow, or have too much to do.
        let busy = ["timeout", "too_many_requests"];
        let code = answer.get("error").and_then(Value::as_str).filter(|code| busy.contains(code));
        return error(code.unwrap_or("app_closed"));
    }
    let limit = if path == "/v1/send" { SEND_TIMEOUT } else { TIMEOUT };
    within(limit, send(port, Some(token), method, path, body)).await
}

async fn within(limit: Duration, reply: impl Future<Output = io::Result<Value>>) -> Value {
    match tokio::time::timeout(limit, reply).await {
        Ok(Ok(reply)) => reply,
        Ok(Err(_)) => error("app_closed"),
        Err(_) => error("timeout"),
    }
}

/// The local API's port and token. The file is there only while it's on.
fn access(dir: &Path) -> Option<(u16, String)> {
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("api-token.json")).ok()?).ok()?;
    let port = u16::try_from(file.get("port")?.as_u64()?).ok().filter(|&port| port > 0)?;
    let token = file.get("token")?.as_str()?;
    let valid = token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit());
    valid.then(|| (port, token.to_owned()))
}

async fn send(
    port: u16,
    token: Option<&str>,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> io::Result<Value> {
    let auth = token.map(|token| format!("Authorization: Bearer {token}\r\n")).unwrap_or_default();
    let body = body.map(Value::to_string).unwrap_or_default();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await?;
    let mut answer = Vec::new();
    stream.take(MAX_RESPONSE).read_to_end(&mut answer).await?;
    let start = answer.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4);
    // No answer: the app closed while it was asked.
    let start = start.ok_or(io::ErrorKind::UnexpectedEof)?;
    Ok(serde_json::from_slice(&answer[start..])?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_file_is_read_only_when_it_is_whole() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(access(dir.path()), None, "off");
        let token = "ab".repeat(32);
        let write = |text: String| std::fs::write(dir.path().join("api-token.json"), text).unwrap();
        write(json!({ "port": 53320, "token": token }).to_string());
        assert_eq!(access(dir.path()), Some((53320, token.clone())));
        for broken in [
            "not json".to_owned(),
            json!({ "port": 0, "token": token }).to_string(),
            json!({ "port": 70_000, "token": token }).to_string(),
            json!({ "port": 53320, "token": "short" }).to_string(),
            json!({ "port": 53320, "token": format!("{}\r\nX: y", "ab".repeat(29)) }).to_string(),
        ] {
            write(broken.clone());
            assert_eq!(access(dir.path()), None, "{broken}");
        }
    }

    #[test]
    fn a_line_is_printed_only_for_something_new() {
        let one = json!({ "ok": true, "revision": "a", "media": { "positionAt": 1 } });
        let later = json!({ "ok": true, "revision": "a", "media": { "positionAt": 2 } });
        let two = json!({ "ok": true, "revision": "b" });
        assert!(is_new(None, &one));
        assert!(!is_new(Some(&one), &later), "only the position moved on");
        assert!(is_new(Some(&one), &two));
        let closed = error("app_closed");
        assert!(is_new(Some(&one), &closed));
        assert!(!is_new(Some(&closed), &closed), "said once");
        assert!(is_new(Some(&closed), &error("api_off")));
        assert!(is_new(Some(&closed), &one), "it's back");
    }

    #[test]
    fn a_button_names_only_what_it_was_given() {
        let press = Press { action: "pause", player: Some("music"), ..Press::default() };
        assert_eq!(press.body(), json!({ "action": "pause", "player": "music" }));
        let ring = Press { action: "ring", device: Some("a\"b"), ..Press::default() };
        assert_eq!(ring.body(), json!({ "action": "ring", "device": "a\"b" }));
        let dismiss = Press { action: "dismiss", device: Some("a"), key: Some("0|k"), ..Press::default() };
        assert_eq!(dismiss.body(), json!({ "action": "dismiss", "device": "a", "key": "0|k" }));
    }

    #[test]
    fn an_address_asks_for_what_is_wanted() {
        assert_eq!(address(None, false), "/v1/widget");
        assert_eq!(address(Some("5f0c"), false), "/v1/widget?since=5f0c");
        assert_eq!(address(None, true), "/v1/widget?notifications=1");
        assert_eq!(address(Some("5f0c"), true), "/v1/widget?since=5f0c&notifications=1");
        assert_eq!(address(Some("a&b=c"), false), "/v1/widget");
    }

    #[test]
    fn files_are_sent_by_their_whole_path_and_exactly_as_named() {
        let dir = tempfile::tempdir().unwrap();
        let odd = dir.path().join("a \"b\" 'c'\n$(d).txt");
        let body = send_body(Some("a1b2"), std::slice::from_ref(&odd)).unwrap();
        assert_eq!(body, json!({ "device": "a1b2", "paths": [odd.to_str().unwrap()] }));
        let near = send_body(None, &[PathBuf::from("notes.txt")]).unwrap();
        let whole = std::env::current_dir().unwrap().join("notes.txt");
        assert_eq!(near, json!({ "paths": [whole.to_str().unwrap()] }));
        assert_eq!(send_body(None, &[PathBuf::new()]), None, "no path at all");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_name_json_cant_hold_is_refused_rather_than_changed() {
        use std::os::unix::ffi::OsStringExt;
        let file = PathBuf::from(std::ffi::OsString::from_vec(b"/tmp/\xff.txt".to_vec()));
        assert_eq!(send_body(None, &[PathBuf::from("/tmp/a.txt"), file]), None);
    }

    #[test]
    fn exit_codes_tell_closed_from_refused() {
        assert_eq!(exit_code(&json!({ "ok": true })), 0);
        assert_eq!(exit_code(&error("app_closed")), 3);
        assert_eq!(exit_code(&error("api_off")), 3);
        assert_eq!(exit_code(&error("no_device")), 1);
    }

    #[tokio::test]
    async fn a_request_carries_the_token_and_a_dropped_one_is_an_error() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = vec![0u8; 4096];
            let n = stream.read(&mut request).await.unwrap();
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}").await.unwrap();
            drop(stream);
            // The app closes while it's asked.
            let (stream, _) = listener.accept().await.unwrap();
            drop(stream);
            String::from_utf8_lossy(&request[..n]).into_owned()
        });
        let token = "ab".repeat(32);
        let body = json!({ "action": "open" });
        let reply = send(port, Some(&token), "POST", "/v1/widget", Some(&body)).await.unwrap();
        assert_eq!(reply, json!({ "ok": true }));
        assert!(send(port, Some(&token), "GET", "/v1/widget", None).await.is_err());
        let seen = app.await.unwrap();
        assert!(seen.starts_with("POST /v1/widget HTTP/1.1\r\n"), "{seen}");
        assert!(seen.contains(&format!("\r\nAuthorization: Bearer {token}\r\n")), "{seen}");
        assert!(!seen.to_lowercase().contains("\r\norigin:"), "{seen}");
        assert!(seen.ends_with(r#"{"action":"open"}"#), "{seen}");
    }

    /// Answers each connection with what `reply` makes of its request, and
    /// hands over the requests once no more come.
    async fn answering(
        reply: impl Fn(u16, &str) -> Value + Send + 'static,
    ) -> (u16, tokio::task::JoinHandle<Vec<String>>) {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = tokio::spawn(async move {
            let mut seen = Vec::new();
            while let Ok(Ok((mut stream, _))) =
                tokio::time::timeout(Duration::from_millis(500), listener.accept()).await
            {
                let mut request = vec![0u8; 4096];
                let n = stream.read(&mut request).await.unwrap();
                let request = String::from_utf8_lossy(&request[..n]).into_owned();
                let answer = format!("HTTP/1.1 200 OK\r\n\r\n{}", reply(port, &request));
                stream.write_all(answer.as_bytes()).await.unwrap();
                seen.push(request);
            }
            seen
        });
        (port, requests)
    }

    fn nonce_in(request: &str) -> Option<&str> {
        request.strip_prefix("GET /v1/hello?nonce=")?.split(' ').next()
    }

    #[tokio::test]
    async fn nectarlink_shows_itself_before_it_is_asked() {
        let token = "ab".repeat(32);
        let known = token.clone();
        let (port, requests) = answering(move |port, request| match nonce_in(request) {
            Some(nonce) => json!({ "ok": true, "proof": hello::api_proof(&known, nonce, port) }),
            None => json!({ "ok": true, "revision": "a" }),
        })
        .await;
        let body = json!({ "paths": ["/tmp/private.txt"] });
        let reply = call(port, &token, "POST", "/v1/send", Some(&body)).await;
        assert_eq!(reply, json!({ "ok": true, "revision": "a" }));
        let seen = requests.await.unwrap();
        assert_eq!(seen.len(), 2);
        assert!(!seen[0].contains(&token) && !seen[0].contains("private.txt"), "{}", seen[0]);
        assert!(seen[1].contains(&token) && seen[1].contains("private.txt"), "{}", seen[1]);
    }

    #[tokio::test]
    async fn anything_else_on_the_port_counts_as_closed() {
        let token = "ab".repeat(32);
        let answers: [fn(u16, &str) -> Value; 5] = [
            |_, _| json!({ "ok": true, "devices": [] }),
            |_, _| json!({ "ok": true, "proof": "no idea" }),
            // For another port, another nonce, and the agents' own.
            |port, r| json!({ "proof": hello::api_proof(&"ab".repeat(32), nonce_in(r).unwrap(), port ^ 1) }),
            |port, _| json!({ "proof": hello::api_proof(&"ab".repeat(32), &"0".repeat(32), port) }),
            |port, r| json!({ "proof": hello::proof(&"ab".repeat(32), nonce_in(r).unwrap(), port) }),
        ];
        for answer in answers {
            let (port, requests) = answering(answer).await;
            assert_eq!(call(port, &token, "GET", "/v1/widget", None).await, error("app_closed"));
            let seen = requests.await.unwrap();
            assert_eq!(seen.len(), 1, "{seen:?}");
            assert!(!seen[0].contains(&token), "{}", seen[0]);
        }
        let (port, _requests) = answering(|_, _| error("too_many_requests")).await;
        assert_eq!(call(port, &token, "GET", "/v1/widget", None).await, error("too_many_requests"));
    }
}
