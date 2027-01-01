// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Talks to the running app's agent gateway on `127.0.0.1`. Finds the port in
//! `<app data>/agents/server.json` and the agent's token in
//! `<app data>/agents/<agent>.token`, or `NECTARLINK_AGENT_TOKEN`.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

/// Longest a call may take, a confirmation included: a little more than the
/// app gives it (`CALL_TIMEOUT` in desktop/app/src/agents.rs), so its answer
/// still arrives.
const CALL_TIMEOUT: Duration = Duration::from_secs(125);
/// Longest the app may take to say it's there.
pub(crate) const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RESPONSE: usize = 8 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub enum ClientError {
    /// The app isn't running (no server file).
    AppNotRunning,
    /// The app is running with agent access off.
    AccessOff,
    /// The app is running with agent access on, but couldn't start listening.
    NotListening(String),
    /// Something other than NectarLink answers on its port.
    NotTheApp,
    /// No token for this agent.
    UnknownAgent(String),
    Io(String),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientError::AppNotRunning => write!(f, "NectarLink isn't running on this PC."),
            ClientError::AccessOff => write!(f, "AI agent access is turned off in NectarLink."),
            ClientError::NotListening(e) => {
                write!(f, "NectarLink is running, but agent access couldn't start: {e}")
            }
            ClientError::NotTheApp => {
                write!(f, "Another program answers where NectarLink should be, so nothing was sent to it.")
            }
            ClientError::UnknownAgent(a) => write!(
                f,
                "There's no agent named {a:?} in NectarLink. Add it in NectarLink: Settings > AI agents."
            ),
            ClientError::Io(e) => write!(f, "Couldn't reach NectarLink: {e}"),
        }
    }
}

impl std::error::Error for ClientError {}

impl ClientError {
    /// The same shape the gateway answers with, so agents see one kind of error.
    pub fn to_json(&self) -> Value {
        let (code, user_action) = match self {
            ClientError::AppNotRunning => ("APP_NOT_RUNNING", Some("Open NectarLink on this PC.")),
            ClientError::AccessOff => {
                ("AGENT_ACCESS_OFF", Some("Turn it on in NectarLink: Settings > AI agents."))
            }
            ClientError::NotListening(_) => (
                "APP_NOT_READY",
                Some(
                    "Turn AI agent access off and on again in NectarLink (Settings > AI agents), or restart NectarLink.",
                ),
            ),
            ClientError::NotTheApp => ("APP_NOT_RUNNING", Some("Open NectarLink on this PC, or restart it.")),
            ClientError::UnknownAgent(_) => ("UNAUTHENTICATED", None),
            ClientError::Io(_) => ("APP_NOT_RUNNING", None),
        };
        let retryable = !matches!(self, ClientError::AccessOff | ClientError::UnknownAgent(_));
        let mut error = json!({ "code": code, "message": self.to_string(), "retryable": retryable });
        if let Some(what) = user_action {
            error["user_action"] = json!(what);
        }
        json!({ "ok": false, "error": error })
    }
}

/// The desktop app's data folder: `NECTARLINK_APP_DIR`, else the default.
pub fn app_dir() -> Option<PathBuf> {
    std::env::var_os("NECTARLINK_APP_DIR")
        .map(PathBuf::from)
        .or_else(|| dirs::data_local_dir().map(|d| d.join("Nectarlink")))
}

/// The gateway's port from `server.json`, which the running app keeps up to
/// date: `{ "port" }` while it listens, `{ "access": "off" }` while agent
/// access is off, `{ "error" }` when it couldn't start. No file means the
/// app isn't running.
fn gateway_port(agents_dir: &Path) -> Result<u16, ClientError> {
    let server: Value = std::fs::read_to_string(agents_dir.join("server.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .ok_or(ClientError::AppNotRunning)?;
    if let Some(port) = server.get("port").and_then(Value::as_u64).and_then(|p| u16::try_from(p).ok()) {
        return Ok(port);
    }
    if server.get("access").and_then(Value::as_str) == Some("off") {
        return Err(ClientError::AccessOff);
    }
    match server.get("error").and_then(Value::as_str) {
        Some(e) => Err(ClientError::NotListening(e.to_owned())),
        None => Err(ClientError::AppNotRunning),
    }
}

/// The other side of `nectarlink_actions::hello`: the app shows it's the app
/// before it gets the agent's token, or the widget command the local API's.
pub(crate) mod hello {
    use hmac::{Hmac, KeyInit, Mac};
    use sha2::{Digest, Sha256};

    fn keyed(token: &str, message: &str) -> String {
        let hash = data_encoding::HEXLOWER.encode(&Sha256::digest(token.as_bytes()));
        let mut mac =
            Hmac::<Sha256>::new_from_slice(hash.as_bytes()).expect("HMAC takes a key of any length");
        mac.update(message.as_bytes());
        data_encoding::HEXLOWER.encode(&mac.finalize().into_bytes())
    }

    pub fn who(token: &str) -> String {
        keyed(token, "nectarlink agents who v1")
    }

    pub fn proof(token: &str, nonce: &str, port: u16) -> String {
        keyed(token, &format!("nectarlink agents app v1|{nonce}|{port}"))
    }

    pub fn api_proof(token: &str, nonce: &str, port: u16) -> String {
        keyed(token, &format!("nectarlink local api v1|{nonce}|{port}"))
    }
}
#[cfg(test)]
pub(crate) use hello::proof as app_proof;

#[derive(Debug, Clone)]
pub struct AppClient {
    port: u16,
    token: String,
    /// `mcp-stdio` or `cli`, for the activity log.
    channel: String,
}

impl AppClient {
    /// Finds the app and the agent's token.
    pub fn connect(app_dir: &Path, agent: &str, channel: &str) -> Result<AppClient, ClientError> {
        let dir = app_dir.join("agents");
        let port = gateway_port(&dir)?;
        let token = match std::env::var("NECTARLINK_AGENT_TOKEN") {
            Ok(t) if !t.trim().is_empty() => t.trim().to_owned(),
            _ => {
                let valid =
                    !agent.is_empty() && agent.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
                if !valid {
                    return Err(ClientError::UnknownAgent(agent.to_owned()));
                }
                std::fs::read_to_string(dir.join(format!("{agent}.token")))
                    .map(|t| t.trim().to_owned())
                    .map_err(|_| ClientError::UnknownAgent(agent.to_owned()))?
            }
        };
        Ok(AppClient { port, token, channel: channel.to_owned() })
    }

    /// For tests: a client for a given port and token.
    pub fn with(port: u16, token: &str, channel: &str) -> AppClient {
        AppClient { port, token: token.to_owned(), channel: channel.to_owned() }
    }

    /// The actions this agent may use, as the app describes them.
    pub async fn actions(&self) -> Result<Vec<Value>, Value> {
        let reply = self.request("GET", "/v2/actions", None).await?;
        match reply.get("result").and_then(|r| r.get("actions")).and_then(Value::as_array) {
            Some(list) => Ok(list.clone()),
            None => Err(reply),
        }
    }

    pub async fn status(&self) -> Result<Value, Value> {
        self.request("GET", "/v2/status", None).await
    }

    /// Runs an action. `Ok` is the app's whole answer, `{ ok, result }` or
    /// `{ ok: false, error }`; `Err` means the app couldn't be reached.
    pub async fn call(&self, action: &str, args: Value) -> Result<Value, Value> {
        let safe =
            !action.is_empty() && action.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_');
        if !safe {
            return Ok(
                json!({ "ok": false, "error": { "code": "UNKNOWN_ACTION", "message": "That isn't an action name.", "retryable": false } }),
            );
        }
        self.request("POST", &format!("/v2/actions/{action}"), Some(args)).await
    }

    /// Asks the app to show it's NectarLink, and only then sends the token with
    /// the call: after a crash another program, in another account even, may
    /// hold the port `server.json` still names.
    async fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, Value> {
        let nonce = data_encoding::HEXLOWER.encode(&rand::random::<[u8; 16]>());
        let hello = format!("/v2/hello?who={}&nonce={nonce}", hello::who(&self.token));
        let answer = self.send("GET", &hello, None, false, HELLO_TIMEOUT).await?;
        if answer.pointer("/result/proof").and_then(Value::as_str)
            != Some(hello::proof(&self.token, &nonce, self.port).as_str())
        {
            // NectarLink itself says which agents it doesn't know, or that access is off.
            let known = ["UNAUTHENTICATED", "AGENT_ACCESS_OFF"];
            let code = answer.pointer("/error/code").and_then(Value::as_str);
            return Err(match code.filter(|c| known.contains(c)) {
                Some("AGENT_ACCESS_OFF") => ClientError::AccessOff.to_json(),
                Some(_) => answer,
                None => ClientError::NotTheApp.to_json(),
            });
        }
        self.send(method, path, body, true, CALL_TIMEOUT).await
    }

    async fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        with_token: bool,
        limit: Duration,
    ) -> Result<Value, Value> {
        let run = async {
            let mut stream = TcpStream::connect(("127.0.0.1", self.port)).await?;
            let body = body.map(|b| b.to_string()).unwrap_or_default();
            let auth =
                if with_token { format!("Authorization: Bearer {}\r\n", self.token) } else { String::new() };
            let head = format!(
                "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{auth}X-Nectarlink-Channel: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                self.port,
                self.channel,
                body.len()
            );
            stream.write_all(head.as_bytes()).await?;
            stream.write_all(body.as_bytes()).await?;
            stream.flush().await?;
            let mut buf = Vec::new();
            let mut chunk = [0u8; 16 * 1024];
            loop {
                let n = stream.read(&mut chunk).await?;
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > MAX_RESPONSE {
                    return Err(std::io::Error::other("answer too large"));
                }
            }
            Ok::<_, std::io::Error>(buf)
        };
        let raw = match tokio::time::timeout(limit, run).await {
            Ok(Ok(raw)) => raw,
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                return Err(ClientError::AppNotRunning.to_json());
            }
            Ok(Err(e)) => return Err(ClientError::Io(e.to_string()).to_json()),
            Err(_) => return Err(ClientError::Io("no answer in time".into()).to_json()),
        };
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4).unwrap_or(raw.len());
        serde_json::from_slice::<Value>(&raw[split..])
            .map_err(|_| ClientError::Io("the answer wasn't JSON".into()).to_json())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port_for(server_json: Option<&str>) -> Result<u16, ClientError> {
        let dir = tempfile::tempdir().unwrap();
        if let Some(text) = server_json {
            std::fs::write(dir.path().join("server.json"), text).unwrap();
        }
        gateway_port(dir.path())
    }

    /// The shapes the desktop app writes (desktop/app/src/agents.rs, `Gate`).
    #[test]
    fn server_file_says_why_the_app_cant_be_reached() {
        assert_eq!(port_for(Some(r#"{"port":53321,"pid":7}"#)), Ok(53321));
        assert_eq!(port_for(Some(r#"{"port":61873,"pid":7}"#)), Ok(61873));
        assert_eq!(port_for(None), Err(ClientError::AppNotRunning));
        assert_eq!(port_for(Some(r#"{"access":"off","pid":7}"#)), Err(ClientError::AccessOff));
        assert_eq!(
            port_for(Some(r#"{"error":"access denied","pid":7}"#)),
            Err(ClientError::NotListening("access denied".into()))
        );
        assert_eq!(port_for(Some("not json")), Err(ClientError::AppNotRunning));
        assert_eq!(port_for(Some(r#"{"port":70000}"#)), Err(ClientError::AppNotRunning));
    }

    /// The same values as in `nectarlink-actions` (hello.rs).
    #[test]
    fn both_sides_make_the_same_proof() {
        let token = "ab".repeat(32);
        assert_eq!(hello::who(&token), "016ab70d9d9c8a480e62b7664ae571809661865e57bb80dfa80a9527dec6bd81");
        assert_eq!(
            hello::proof(&token, "00112233445566778899aabbccddeeff", 53321),
            "696ede28bd276db5b09f656405d3f78444902b41f33d2ec471380f5dbda428b8"
        );
        assert_eq!(
            hello::api_proof(&token, "00112233445566778899aabbccddeeff", 53320),
            "9474eaae11d2522f2d7e9ee09b6e14d2d7d23ff4d371724dba4daf842e13c417"
        );
    }

    #[tokio::test]
    async fn a_program_that_isnt_the_app_never_gets_the_token() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let stranger = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = vec![0u8; 4096];
            let n = stream.read(&mut request).await.unwrap();
            let body = r#"{"ok":true,"result":{"proof":"no idea"}}"#;
            let reply = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
            stream.write_all(reply.as_bytes()).await.unwrap();
            drop(stream);
            // Nothing more comes after it.
            let again = tokio::time::timeout(Duration::from_millis(300), listener.accept()).await;
            assert!(again.is_err(), "the call itself was never sent");
            String::from_utf8_lossy(&request[..n]).into_owned()
        });
        let client = AppClient::with(port, "a-secret-token", "cli");
        let error = client.call("sms.send", json!({ "body": "private" })).await.unwrap_err();
        assert!(error["error"]["message"].as_str().unwrap().contains("Another program"), "{error}");
        let seen = stranger.await.unwrap();
        assert!(seen.starts_with("GET /v2/hello?who="), "{seen}");
        assert!(!seen.contains("a-secret-token") && !seen.contains("private"), "{seen}");
    }

    #[test]
    fn each_cause_has_its_own_code_and_next_step() {
        let off = ClientError::AccessOff.to_json();
        assert_eq!(off["error"]["code"], "AGENT_ACCESS_OFF");
        assert_eq!(off["error"]["retryable"], false);
        assert!(off["error"]["user_action"].as_str().unwrap().contains("Settings > AI agents"));
        assert!(!off["error"]["message"].as_str().unwrap().contains("isn't running"));

        let gone = ClientError::AppNotRunning.to_json();
        assert_eq!(gone["error"]["code"], "APP_NOT_RUNNING");
        assert_eq!(gone["error"]["retryable"], true);
        assert!(!gone["error"]["message"].as_str().unwrap().contains("access"));

        let stuck = ClientError::NotListening("in use".into()).to_json();
        assert_eq!(stuck["error"]["code"], "APP_NOT_READY");
        assert!(stuck["error"]["message"].as_str().unwrap().contains("in use"));
    }
}
