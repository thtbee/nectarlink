// SPDX-License-Identifier: GPL-3.0-or-later
//! `nectarlink-ptrun`: an example of a launcher (PowerToys Command Palette or
//! Run) using NectarLink's local API (`docs/api.md`). See README.md.
//!
//! Usage:
//! - `nectarlink-ptrun [--data-dir <dir>] query "<search>"`
//! - `nectarlink-ptrun [--data-dir <dir>] invoke <action> [arg]`

use std::{
    env, fs,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiTokenFile {
    pub port: u16,
    pub token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaletteItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub action: String,
    pub arg: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Query { data_dir: PathBuf, search: String },
    Invoke { data_dir: PathBuf, action: String, arg: Option<String> },
}

pub fn default_data_dir() -> PathBuf {
    env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(env::temp_dir).join("Nectarlink")
}

pub fn parse_args<I, S>(iter: I) -> Result<Command, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut data_dir = default_data_dir();
    let mut rest = Vec::new();
    let mut it = iter.into_iter().map(Into::into);
    while let Some(arg) = it.next() {
        if arg == "--data-dir" {
            let dir = it.next().ok_or_else(|| "missing value for --data-dir".to_owned())?;
            data_dir = PathBuf::from(dir);
        } else {
            rest.push(arg);
        }
    }
    let Some(sub) = rest.first().map(|s| s.as_str()) else {
        return Err("usage: nectarlink-ptrun [--data-dir <dir>] <query|invoke> ...".into());
    };
    match sub {
        "query" => {
            let search = rest.get(1).cloned().unwrap_or_default();
            Ok(Command::Query { data_dir, search })
        }
        "invoke" => {
            let action = rest
                .get(1)
                .cloned()
                .ok_or_else(|| "usage: nectarlink-ptrun invoke <action> [arg]".to_owned())?;
            let arg = rest.get(2).cloned();
            Ok(Command::Invoke { data_dir, action, arg })
        }
        other => Err(format!("unknown subcommand: {other}")),
    }
}

pub fn read_token_file(data_dir: &Path) -> Result<ApiTokenFile, String> {
    let path = data_dir.join("api-token.json");
    let raw = fs::read_to_string(&path).map_err(|e| {
        format!("can't read {} ({e}); enable the Local automation API in NectarLink Settings", path.display())
    })?;
    serde_json::from_str(&raw).map_err(|e| format!("invalid api-token.json: {e}"))
}

pub fn build_query_items(search: &str, timeline_items: &[Value]) -> Vec<PaletteItem> {
    let q = search.trim();
    let q_lower = q.to_ascii_lowercase();

    let mut base = vec![
        PaletteItem {
            id: "send-clipboard".into(),
            title: "Send clipboard to phone".into(),
            subtitle: "Push this PC's current clipboard to your paired phone".into(),
            action: "send-clipboard".into(),
            arg: String::new(),
        },
        PaletteItem {
            id: "ring-phone".into(),
            title: "Ring phone".into(),
            subtitle: "Make your paired phone ring at full volume".into(),
            action: "ring".into(),
            arg: String::new(),
        },
        PaletteItem {
            id: "take-photo".into(),
            title: "Take photo with phone".into(),
            subtitle: "Capture a photo from your phone's camera onto this PC".into(),
            action: "camera".into(),
            arg: "photo".into(),
        },
        PaletteItem {
            id: "scan-document".into(),
            title: "Scan document with phone".into(),
            subtitle: "Scan a document with your phone's camera onto this PC".into(),
            action: "camera".into(),
            arg: "scan".into(),
        },
    ];

    if !q.is_empty() {
        if q.starts_with("http://") || q.starts_with("https://") {
            base.insert(
                0,
                PaletteItem {
                    id: "send-url".into(),
                    title: format!("Open URL on phone: {q}"),
                    subtitle: "Send link to your phone via NectarLink".into(),
                    action: "send-url".into(),
                    arg: q.to_owned(),
                },
            );
        } else {
            base.push(PaletteItem {
                id: "send-text".into(),
                title: format!("Send text to phone: {q}"),
                subtitle: "Copy text to your phone's clipboard".into(),
                action: "send-text".into(),
                arg: q.to_owned(),
            });
        }
    }

    let mut filtered: Vec<PaletteItem> = base
        .into_iter()
        .filter(|item| {
            q_lower.is_empty()
                || item.title.to_ascii_lowercase().contains(&q_lower)
                || item.subtitle.to_ascii_lowercase().contains(&q_lower)
                || item.action.starts_with("send-")
        })
        .collect();

    filtered.extend(timeline_items.iter().filter_map(recent_item).take(5));

    filtered
}

/// What choosing an entry of `GET /v1/timeline` does: a link opens on the
/// phone, a file goes there again, copied text goes to its clipboard. `None`
/// for what can't be sent, such as a mirroring session.
fn recent_item(entry: &Value) -> Option<PaletteItem> {
    let text = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or_default();
    let title = text("title");
    // Several files are one entry, their paths on lines of their own.
    let target = text("target").lines().next().unwrap_or_default();
    let (action, arg) = match text("kind") {
        "link" => ("send-url", target),
        "file" | "photo" | "recording" => ("send-file", target),
        "clip" => ("send-text", title),
        _ => return None,
    };
    if title.is_empty() || arg.is_empty() {
        return None;
    }
    let subtitle =
        if text("direction") == "incoming" { "Recent, from your phone" } else { "Recent, sent from this PC" };
    Some(PaletteItem {
        id: format!("timeline-{}", entry.get("id").and_then(Value::as_i64)?),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        action: action.to_owned(),
        arg: arg.to_owned(),
    })
}

fn parse_http_status(headers: &str) -> Option<u16> {
    let status_line = headers.lines().next()?.trim();
    let rest = status_line.strip_prefix("HTTP/")?;
    let (_, after_ver) = rest.split_once(char::is_whitespace)?;
    after_ver.split_whitespace().next()?.parse::<u16>().ok()
}

fn api_request(cfg: &ApiTokenFile, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], cfg.port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|e| format!("can't connect to NectarLink Local API at {addr}: {e}"))?;
    // NectarLink may ask you about a file or a link first, and answers once you have.
    let wait = if path == "/v1/send" { 60 } else { 3 };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(wait)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

    let body_bytes = body.map(|v| serde_json::to_vec(v).unwrap_or_default()).unwrap_or_default();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        cfg.port,
        cfg.token,
        body_bytes.len()
    );
    stream.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    if !body_bytes.is_empty() {
        stream.write_all(&body_bytes).map_err(|e| e.to_string())?;
    }
    stream.flush().map_err(|e| e.to_string())?;

    let mut resp = String::new();
    stream.read_to_string(&mut resp).map_err(|e| e.to_string())?;
    let (headers, json_body) = resp
        .split_once("\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response from NectarLink Local API".to_owned())?;
    let status = parse_http_status(headers)
        .ok_or_else(|| "malformed HTTP status line from NectarLink Local API".to_owned())?;
    if !(200..300).contains(&status) {
        let detail = serde_json::from_str::<Value>(json_body)
            .ok()
            .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned))
            .filter(|s| !s.is_empty());
        return match detail {
            Some(err) => Err(format!("NectarLink Local API returned HTTP {status}: {err}")),
            None => Err(format!("NectarLink Local API returned HTTP {status}")),
        };
    }
    serde_json::from_str(json_body).map_err(|e| format!("invalid JSON from Local API: {e}"))
}

fn invoke_action(cfg: &ApiTokenFile, action: &str, arg: Option<String>) -> Result<Value, String> {
    match action {
        "ring" => api_request(cfg, "POST", "/v1/ring", Some(&json!({}))),
        "camera" => {
            let mode = arg.as_deref().unwrap_or("photo");
            api_request(cfg, "POST", "/v1/camera", Some(&json!({ "mode": mode })))
        }
        "send-clipboard" => {
            let resp = api_request(cfg, "GET", "/v1/clipboard", None)?;
            let current = resp
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| "NectarLink Local API clipboard response missing text field".to_owned())?;
            api_request(cfg, "POST", "/v1/clipboard", Some(&json!({ "text": current })))
        }
        "send-url" => {
            let url = arg.unwrap_or_default();
            api_request(cfg, "POST", "/v1/send", Some(&json!({ "url": url })))
        }
        "send-text" => {
            let text = arg.unwrap_or_default();
            api_request(cfg, "POST", "/v1/send", Some(&json!({ "text": text })))
        }
        "send-file" => {
            let path = arg.unwrap_or_default();
            api_request(cfg, "POST", "/v1/send", Some(&json!({ "paths": [path] })))
        }
        "notify" => {
            let title = arg.unwrap_or_else(|| "NectarLink".into());
            api_request(cfg, "POST", "/v1/notify", Some(&json!({ "title": title })))
        }
        other => Err(format!("unknown action: {other}")),
    }
}

fn main() -> ExitCode {
    let cmd = match parse_args(env::args().skip(1)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("nectarlink-ptrun: {e}");
            return ExitCode::FAILURE;
        }
    };

    match cmd {
        Command::Query { data_dir, search } => {
            let timeline = read_token_file(&data_dir)
                .ok()
                .and_then(|cfg| api_request(&cfg, "GET", "/v1/timeline?limit=5", None).ok())
                .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
                .unwrap_or_default();
            let items = build_query_items(&search, &timeline);
            println!("{}", serde_json::to_string_pretty(&items).unwrap_or_else(|_| "[]".into()));
            ExitCode::SUCCESS
        }
        Command::Invoke { data_dir, action, arg } => {
            let cfg = match read_token_file(&data_dir) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("nectarlink-ptrun: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let result = invoke_action(&cfg, &action, arg);
            match result {
                Ok(resp) => {
                    println!("{resp}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("nectarlink-ptrun: {e}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_query_and_invoke_cli_arguments() {
        let q = parse_args(["--data-dir", r"C:\TestDir", "query", "ring"]).unwrap();
        assert_eq!(q, Command::Query { data_dir: PathBuf::from(r"C:\TestDir"), search: "ring".into() });

        let inv = parse_args(["--data-dir", r"C:\TestDir", "invoke", "camera", "scan"]).unwrap();
        assert_eq!(
            inv,
            Command::Invoke {
                data_dir: PathBuf::from(r"C:\TestDir"),
                action: "camera".into(),
                arg: Some("scan".into()),
            }
        );

        assert!(parse_args::<[&str; 0], &str>([]).is_err());
    }

    #[test]
    fn builds_palette_items_for_empty_url_and_filtered_queries() {
        let items = build_query_items("", &[]);
        assert_eq!(items.len(), 4);
        assert_eq!(items[0].id, "send-clipboard");
        assert_eq!(items[1].id, "ring-phone");

        let url_items = build_query_items("https://example.org", &[]);
        assert_eq!(url_items[0].id, "send-url");
        assert_eq!(url_items[0].arg, "https://example.org");

        let ring_items = build_query_items("ring", &[]);
        assert!(ring_items.iter().any(|i| i.id == "ring-phone"));
        assert!(ring_items.iter().any(|i| i.id == "send-text"));
    }

    #[test]
    fn recent_items_send_what_the_api_says_they_are() {
        // The fields GET /v1/timeline answers with (docs/api.md).
        let entry = |id: i64, kind: &str, title: &str, target: &str| {
            json!({ "id": id, "kind": kind, "direction": "incoming", "deviceId": "a1b2", "timestamp": 1730000000,
                    "title": title, "detail": "", "target": target, "sizeBytes": 0 })
        };
        let items = build_query_items(
            "nothing matches this",
            &[
                entry(42, "link", "Example", "https://example.org/a"),
                entry(43, "file", "2 files", "C:\\a.txt\nC:\\b.txt"),
                entry(44, "clip", "copied words", ""),
                entry(45, "session", "Mirroring", ""),
            ],
        );
        let recent: Vec<_> = items
            .iter()
            .filter(|i| i.id.starts_with("timeline-"))
            .map(|i| (i.id.as_str(), i.action.as_str(), i.arg.as_str()))
            .collect();
        assert_eq!(
            recent,
            [
                ("timeline-42", "send-url", "https://example.org/a"),
                ("timeline-43", "send-file", "C:\\a.txt"),
                ("timeline-44", "send-text", "copied words"),
            ]
        );
    }

    fn spawn_mock_api(
        responses: Vec<String>,
    ) -> (ApiTokenFile, std::sync::Arc<std::sync::Mutex<Vec<String>>>, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_bg = std::sync::Arc::clone(&seen);
        let handle = std::thread::spawn(move || {
            for response in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut raw = Vec::new();
                let mut buf = [0u8; 1024];
                loop {
                    match stream.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            raw.extend_from_slice(&buf[..n]);
                            if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                                let headers = String::from_utf8_lossy(&raw[..pos]);
                                let content_len = headers
                                    .lines()
                                    .find_map(|l| {
                                        let (k, v) = l.split_once(':')?;
                                        k.trim()
                                            .eq_ignore_ascii_case("content-length")
                                            .then(|| v.trim().parse::<usize>().ok())
                                            .flatten()
                                    })
                                    .unwrap_or(0);
                                if raw.len() >= pos + 4 + content_len {
                                    break;
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                seen_bg.lock().unwrap().push(String::from_utf8_lossy(&raw).into_owned());
                stream.write_all(response.as_bytes()).unwrap();
                let _ = stream.flush();
            }
        });
        (ApiTokenFile { port, token: "test-token".into() }, seen, handle)
    }

    #[test]
    fn api_request_rejects_non_2xx_http_status() {
        let (cfg, seen, handle) = spawn_mock_api(vec![
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\n\r\n{\"ok\":false,\"error\":\"unauthorized\"}".into(),
        ]);
        let err = invoke_action(&cfg, "ring", None).unwrap_err();
        assert!(err.contains("401"), "{err}");
        assert!(err.contains("unauthorized"), "{err}");
        handle.join().unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn send_clipboard_fails_without_posting_when_get_fails_or_text_missing() {
        // Non-2xx GET stops before POST.
        let (cfg, seen, handle) = spawn_mock_api(vec![
            "HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\n\r\n{\"ok\":false,\"error\":\"unavailable\"}".into(),
        ]);
        let err = invoke_action(&cfg, "send-clipboard", None).unwrap_err();
        assert!(err.contains("500"), "{err}");
        handle.join().unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert!(seen.lock().unwrap()[0].starts_with("GET /v1/clipboard "));

        // 200 GET missing the `text` field stops before POST.
        let (cfg, seen, handle) = spawn_mock_api(vec![
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"ok\":true}".into(),
        ]);
        let err = invoke_action(&cfg, "send-clipboard", None).unwrap_err();
        assert!(err.contains("missing text"), "{err}");
        handle.join().unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn send_clipboard_preserves_intentional_empty_and_non_empty_text() {
        // Intentional empty string still POSTs {"text":""}.
        let (cfg, seen, handle) = spawn_mock_api(vec![
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"ok\":true,\"text\":\"\"}".into(),
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"ok\":true}".into(),
        ]);
        assert_eq!(invoke_action(&cfg, "send-clipboard", None).unwrap(), json!({ "ok": true }));
        handle.join().unwrap();
        let reqs = seen.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert!(reqs[1].starts_with("POST /v1/clipboard "));
        assert!(reqs[1].ends_with("{\"text\":\"\"}"), "{}", reqs[1]);

        // Non-empty text POSTs exact text.
        let (cfg, seen, handle) = spawn_mock_api(vec![
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"ok\":true,\"text\":\"hello\"}"
                .into(),
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"ok\":true}".into(),
        ]);
        assert_eq!(invoke_action(&cfg, "send-clipboard", None).unwrap(), json!({ "ok": true }));
        handle.join().unwrap();
        let reqs = seen.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert!(reqs[1].ends_with("{\"text\":\"hello\"}"), "{}", reqs[1]);
    }
}
