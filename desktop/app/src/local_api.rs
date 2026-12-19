// SPDX-License-Identifier: GPL-3.0-or-later
//! Local authenticated HTTP/JSON automation API (`127.0.0.1:<port>`, default
//! `53320`, off by default): lets local tools (such as the NectarLink PowerToys
//! Command Palette / Run extension, Raycast scripts, AutoHotkey, or CLI scripts)
//! list paired phones, send files/links/clipboard text, trigger Continuity
//! Camera, ring a phone, or read recent timeline and clipboard items.
//!
//! API level 2 adds what a panel for a phone needs (first written for
//! @vladikchi's Noctalia plugin, D511): a phone's switches and sessions, typing
//! on it, and its Messages, Calls, Photos, Apps and the Deck a page at a time,
//! with the actions on them (`local_api/`).
//!
//! Security model:
//! - Strictly bound to loopback (`127.0.0.1`).
//! - Every request must carry `Authorization: Bearer <token>` matching the
//!   256-bit random hex secret in `<data_dir>/api-token.json` (verified in
//!   constant time).
//! - Any request carrying an `Origin` header is rejected with `403 Forbidden`
//!   so web pages opened in a browser cannot invoke the loopback API.
//! - A phone's notifications, messages, call history and photos answer only
//!   while their own switch is on (`localApiPrivate`), and apps hidden on this
//!   PC stay out.

mod controls;
mod pages;
mod privacy;

use std::{
    collections::HashMap,
    fs,
    io::Write,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use data_encoding::HEXLOWER;
use nectarlink_core::{DeviceId, FeatureState, LinkState, TaskNotify};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{Semaphore, oneshot},
};

use crate::settings::{DEFAULT_LOCAL_API_PORT, Settings};

/// Default loopback TCP port (`127.0.0.1:53320`).
pub const DEFAULT_PORT: u16 = DEFAULT_LOCAL_API_PORT;

/// What this API offers, in `GET /v1/devices` (`api`): 2 added sessions,
/// switches, typing and pages (docs/api.md). Routes and fields only ever get
/// added within `/v1`.
pub const API_LEVEL: u32 = 2;

/// File name inside `<data_dir>` storing the active port and 256-bit bearer token.
pub const TOKEN_FILE_NAME: &str = "api-token.json";

const MAX_REQUEST_BYTES: usize = 256 * 1024;
/// Maximum concurrent accepted connections handled at once.
const MAX_CONCURRENT_CONNECTIONS: usize = 64;
/// How long a client gets to send its request, and to take the answer.
const IO_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a route gets to answer: a page waits up to 20 seconds for a phone.
const ROUTE_TIMEOUT: Duration = Duration::from_secs(25);

/// An answer: status code, reason phrase and JSON body.
type Reply = (u16, &'static str, Value);

/// Contents of `<data_dir>/api-token.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiTokenFile {
    pub port: u16,
    pub token: String,
}

/// Handle to a running loopback API server instance.
#[derive(Debug)]
pub struct ServerHandle {
    port: u16,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl ServerHandle {
    /// Stops the server loop.
    pub fn stop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }

    fn stop_and_take_task(&mut self) -> Option<tokio::task::JoinHandle<()>> {
        self.stop();
        self.task.take()
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Default)]
struct ServerSlot {
    /// Bumped on every intent change (start, port change, or immediate stop)
    /// so pending async starts from older intents never publish or overwrite
    /// `api-token.json`.
    generation: u64,
    handle: Option<ServerHandle>,
    /// Accept loops already told to stop whose listeners may still be closing.
    stopping: Vec<tokio::task::JoinHandle<()>>,
    /// Latest intended listening port (`None` when stopped/disabled).
    desired: Option<u16>,
}

static RUNNING: OnceLock<Mutex<ServerSlot>> = OnceLock::new();
static TOKEN_LOCK: Mutex<()> = Mutex::new(());
static LIFECYCLE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

fn running_slot() -> &'static Mutex<ServerSlot> {
    RUNNING.get_or_init(|| Mutex::new(ServerSlot::default()))
}

fn lifecycle_lock() -> &'static tokio::sync::Mutex<()> {
    LIFECYCLE_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// Returns the path to `<data_dir>/api-token.json` for a specific `data_dir`.
pub fn token_file_path_in(data_dir: &Path) -> PathBuf {
    data_dir.join(TOKEN_FILE_NAME)
}

/// Returns the path to `<data_dir>/api-token.json` for the running desktop host.
pub fn token_file_path() -> PathBuf {
    token_file_path_in(&crate::core_host::host().data_dir)
}

/// Generates a 256-bit (32-byte) cryptographically random token formatted as
/// 64 lowercase hexadecimal characters, from the system's secure random generator.
/// `None` if no secure source answered: the API then stays off rather than run with a
/// guessable token.
pub fn generate_token() -> Option<String> {
    let mut bytes = [0u8; 32];
    crate::platform::secure_random(&mut bytes).then(|| HEXLOWER.encode(&bytes))
}

fn is_valid_token_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Reads and validates `<data_dir>/api-token.json` if present.
pub fn read_token_file(data_dir: &Path) -> Option<ApiTokenFile> {
    let text = fs::read_to_string(token_file_path_in(data_dir)).ok()?;
    let parsed: ApiTokenFile = serde_json::from_str(&text).ok()?;
    if parsed.port > 0 && is_valid_token_hex(&parsed.token) { Some(parsed) } else { None }
}

/// Atomically writes `<data_dir>/api-token.json` with `port` and `token`.
pub fn write_token_file(data_dir: &Path, port: u16, token: &str) -> std::io::Result<PathBuf> {
    fs::create_dir_all(data_dir)?;
    let path = token_file_path_in(data_dir);
    let tmp = path.with_extension("json.tmp");
    let data = ApiTokenFile { port, token: token.to_owned() };
    {
        let mut file = crate::settings::create_private_file(&tmp)?;
        file.write_all(serde_json::to_string_pretty(&data)?.as_bytes())?;
        file.sync_all()?;
    }
    fs::rename(&tmp, &path)?;
    Ok(path)
}

/// Ensures `<data_dir>/api-token.json` exists with a 64-hex-char 256-bit token
/// and the given `port`.
#[cfg(test)]
fn ensure_token_file(data_dir: &Path, port: u16) -> std::io::Result<ApiTokenFile> {
    let token = match read_token_file(data_dir) {
        Some(existing) => existing.token,
        None => generate_token()
            .ok_or_else(|| std::io::Error::other("no secure random source for the API token"))?,
    };
    write_token_file(data_dir, port, &token)?;
    Ok(ApiTokenFile { port, token })
}

/// Removes `<data_dir>/api-token.json` when the local API is disabled.
pub fn remove_token_file(data_dir: &Path) {
    let path = token_file_path_in(data_dir);
    if path.exists() {
        let _ = fs::remove_file(path);
    }
}

/// Constant-time string comparison for bearer tokens.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let max_len = ab.len().max(bb.len());
    let mut diff = ab.len() ^ bb.len();
    for i in 0..max_len {
        let x = ab.get(i).copied().unwrap_or(0);
        let y = bb.get(i).copied().unwrap_or(0);
        diff |= usize::from(x ^ y);
    }
    diff == 0
}

/// Synchronizes the running localhost API server with `desktop-settings.json`.
pub fn sync_from_settings() {
    let data_dir = crate::core_host::host().data_dir.clone();
    let settings = Settings::load(&data_dir);
    apply_settings(&data_dir, &settings);
}

/// Holds the API to `settings` at once: off, it stops answering; private
/// data off, a phone's notifications, messages, calls and photos stop
/// answering. Saving, the token file and starting the server follow off the
/// GUI thread ([`sync_from_settings`] once saved).
pub fn set_switches_now(settings: &Settings) {
    set_private(settings.local_api_enabled && settings.local_api_private);
    if !settings.local_api_enabled {
        stop();
    }
}

/// Initializes the localhost API server from `settings` on startup.
pub fn init(settings: &Settings) {
    let data_dir = crate::core_host::host().data_dir.clone();
    apply_settings(&data_dir, settings);
}

/// Stops the running localhost API server, if any, and invalidates any
/// in-flight start so it cannot publish afterwards.
pub fn stop() {
    let mut slot = running_slot().lock().unwrap_or_else(|e| e.into_inner());
    slot.generation = slot.generation.wrapping_add(1);
    slot.desired = None;
    if let Some(mut handle) = slot.handle.take()
        && let Some(task) = handle.stop_and_take_task()
    {
        slot.stopping.push(task);
    }
}

/// Whether a phone's notifications, messages, call history and photos answer
/// (`localApiPrivate`, its own switch, off by default): the low bit. Every
/// change moves the whole value on, so a read that started before the switch
/// went off (or off and on again) can tell, and answers nothing.
static PRIVATE: AtomicU64 = AtomicU64::new(0);

fn set_private(allowed: bool) {
    let _ = PRIVATE.try_update(Ordering::AcqRel, Ordering::Acquire, |now| {
        (now & 1 != u64::from(allowed)).then(|| now.wrapping_add(1))
    });
}

/// While private reads are allowed, which time they've been turned on.
fn private_epoch() -> Option<u64> {
    let now = PRIVATE.load(Ordering::Acquire);
    (now & 1 == 1).then_some(now)
}

fn is_current_generation(generation: u64) -> bool {
    running_slot().lock().unwrap_or_else(|e| e.into_inner()).generation == generation
}

fn clear_desired_if_current(generation: u64) {
    let mut slot = running_slot().lock().unwrap_or_else(|e| e.into_inner());
    if slot.generation == generation {
        slot.desired = None;
    }
}

async fn drain_stopping() {
    let tasks = {
        let mut slot = running_slot().lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut slot.stopping)
    };
    for task in tasks {
        let _ = task.await;
    }
}

fn disable_and_remove_token(data_dir: &Path) {
    let _token_guard = TOKEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    stop();
    remove_token_file(data_dir);
}

fn begin_start(data_dir: &Path, port: u16) -> Option<u64> {
    let _token_guard = TOKEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let has_token = read_token_file(data_dir).is_some_and(|tf| tf.port == port);
    let mut slot = running_slot().lock().unwrap_or_else(|e| e.into_inner());
    if slot.desired == Some(port) {
        if slot.handle.as_ref().is_some_and(|h| h.port == port) && has_token {
            return None;
        }
        slot.handle.as_ref()?;
    }
    slot.generation = slot.generation.wrapping_add(1);
    slot.desired = Some(port);
    if let Some(mut handle) = slot.handle.take()
        && let Some(task) = handle.stop_and_take_task()
    {
        slot.stopping.push(task);
    }
    Some(slot.generation)
}

async fn finish_start(dir: PathBuf, port: u16, generation: u64) {
    let _serial = lifecycle_lock().lock().await;
    if !is_current_generation(generation) {
        return;
    }
    drain_stopping().await;
    if !is_current_generation(generation) {
        return;
    }
    let token = {
        let _token_guard = TOKEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        match read_token_file(&dir) {
            Some(existing) => existing.token,
            None => match generate_token() {
                Some(t) => t,
                None => {
                    clear_desired_if_current(generation);
                    tracing::warn!("can't write api-token.json: no secure random source");
                    return;
                }
            },
        }
    };
    match start_on_port(port, token.clone()).await {
        Ok((addr, handle)) => {
            let unused = {
                let _token_guard = TOKEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                if !is_current_generation(generation) {
                    Some(handle)
                } else if let Err(e) = write_token_file(&dir, addr.port(), &token) {
                    tracing::warn!(error = %e, "can't write api-token.json");
                    clear_desired_if_current(generation);
                    Some(handle)
                } else {
                    let mut slot = running_slot().lock().unwrap_or_else(|e| e.into_inner());
                    if slot.generation == generation {
                        slot.handle = Some(handle);
                        None
                    } else {
                        let should_remove = slot.desired.is_none();
                        drop(slot);
                        if should_remove {
                            remove_token_file(&dir);
                        }
                        Some(handle)
                    }
                }
            };
            if let Some(mut unused) = unused {
                if let Some(task) = unused.stop_and_take_task() {
                    let _ = task.await;
                }
                return;
            }
            tracing::info!(%addr, "started local automation API");
        }
        Err(e) => {
            clear_desired_if_current(generation);
            tracing::warn!(port, error = %e, "can't bind local automation API");
        }
    }
}

fn apply_settings(data_dir: &Path, settings: &Settings) {
    set_private(settings.local_api_enabled && settings.local_api_private);
    let port = if settings.local_api_port == 0 { DEFAULT_PORT } else { settings.local_api_port };
    if !settings.local_api_enabled {
        disable_and_remove_token(data_dir);
        return;
    }
    if let Some(generation) = begin_start(data_dir, port) {
        crate::core_host::spawn(finish_start(data_dir.to_path_buf(), port, generation));
    }
}

/// Starts the localhost HTTP/JSON server on `127.0.0.1:<port>` (pass `0` in
/// tests for an OS-assigned ephemeral port).
pub async fn start_on_port(port: u16, token: String) -> std::io::Result<(SocketAddr, ServerHandle)> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let addr = listener.local_addr()?;
    let actual_port = addr.port();
    let (tx, mut rx) = oneshot::channel::<()>();
    let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_CONNECTIONS));

    let task = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut rx => break,
                accepted = listener.accept() => {
                    let Ok((stream, _peer)) = accepted else { continue };
                    let Ok(permit) = permits.clone().try_acquire_owned() else {
                        drop(stream);
                        continue;
                    };
                    let expected_token = token.clone();
                    tokio::spawn(async move {
                        let _permit = permit;
                        let _ = handle_connection(stream, &expected_token).await;
                    });
                }
            }
        }
    });

    Ok((addr, ServerHandle { port: actual_port, shutdown: Some(tx), task: Some(task) }))
}

#[derive(Debug)]
pub(crate) struct HttpRequest {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) query: HashMap<String, String>,
    pub(crate) headers: HashMap<String, String>,
    pub(crate) body: Vec<u8>,
}

pub(crate) async fn read_http_request(stream: &mut TcpStream) -> std::io::Result<Option<HttpRequest>> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let header_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() >= MAX_REQUEST_BYTES {
            return Ok(None);
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&chunk[..n]);
    };

    let header_bytes = &buf[..header_end];
    let header_text = String::from_utf8_lossy(header_bytes);
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_ascii_uppercase();
    let raw_target = parts.next().unwrap_or("/");
    if method.is_empty() {
        return Ok(None);
    }

    let (path, query) = parse_target(raw_target);
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }

    let content_len = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0)
        .min(MAX_REQUEST_BYTES);

    let body_start = header_end + 4;
    let mut body = Vec::with_capacity(content_len);
    if buf.len() > body_start {
        let available = (buf.len() - body_start).min(content_len);
        body.extend_from_slice(&buf[body_start..body_start + available]);
    }
    while body.len() < content_len {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        let take = n.min(content_len - body.len());
        body.extend_from_slice(&chunk[..take]);
    }

    Ok(Some(HttpRequest { method, path, query, headers, body }))
}

fn parse_target(target: &str) -> (String, HashMap<String, String>) {
    let mut query = HashMap::new();
    let (path, qs) = match target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (target, None),
    };
    if let Some(qs) = qs {
        for pair in qs.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            query.insert(percent_decode(k), percent_decode(v));
        }
    }
    (path.to_owned(), query)
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (from_hex(bytes[i + 1]), from_hex(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub(crate) async fn write_json_response(
    stream: &mut TcpStream,
    status_code: u16,
    status_text: &str,
    body: &Value,
) -> std::io::Result<()> {
    let payload = serde_json::to_vec(body).unwrap_or_else(|_| b"{}".to_vec());
    let header = format!(
        "HTTP/1.1 {status_code} {status_text}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(&payload).await?;
    stream.flush().await
}

async fn handle_connection(mut stream: TcpStream, expected_token: &str) -> std::io::Result<()> {
    let Ok(read) = tokio::time::timeout(IO_TIMEOUT, read_http_request(&mut stream)).await else {
        return Ok(());
    };
    let Some(req) = read? else {
        return Ok(());
    };
    let (status, reason, payload) = answer(req, expected_token).await;
    tokio::time::timeout(IO_TIMEOUT, write_json_response(&mut stream, status, reason, &payload))
        .await
        .unwrap_or(Ok(()))
}

/// The answer to an authenticated request, or why there's none.
async fn answer(req: HttpRequest, expected_token: &str) -> Reply {
    // 1. Reject browser cross-origin requests carrying an `Origin` header.
    if req.headers.contains_key("origin") {
        return (403, "Forbidden", json!({ "ok": false, "error": "forbidden" }));
    }

    // 2. Verify `Authorization: Bearer <token>` in constant time.
    let provided = req.headers.get("authorization").map(String::as_str).and_then(bearer_token).unwrap_or("");
    if provided.is_empty() || !constant_time_eq(provided, expected_token) {
        return (401, "Unauthorized", json!({ "ok": false, "error": "unauthorized" }));
    }

    tokio::time::timeout(ROUTE_TIMEOUT, route_request(req))
        .await
        .unwrap_or_else(|_| (504, "Gateway Timeout", json!({ "ok": false, "error": "timeout" })))
}

#[cfg(not(test))]
fn with_state<T>(f: impl FnOnce(&crate::state::AppState) -> T) -> Option<T> {
    Some(crate::core_host::host().hub.read(f))
}

#[cfg(test)]
fn with_state<T>(_f: impl FnOnce(&crate::state::AppState) -> T) -> Option<T> {
    None
}

#[cfg(not(test))]
fn try_node() -> Option<nectarlink_core::Node> {
    crate::core_host::node()
}

#[cfg(test)]
fn try_node() -> Option<nectarlink_core::Node> {
    None
}

#[cfg(test)]
static TEST_CLIPBOARD: Mutex<String> = Mutex::new(String::new());

pub(crate) fn read_pc_clipboard() -> String {
    #[cfg(test)]
    {
        return TEST_CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner()).clone();
    }
    #[cfg(not(test))]
    {
        match crate::platform::clipboard::read() {
            crate::platform::clipboard::Clip::Text { text, .. } => text,
            _ => String::new(),
        }
    }
}

pub(crate) fn write_pc_clipboard(text: &str) -> Result<(), String> {
    #[cfg(test)]
    {
        *TEST_CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner()) = text.to_owned();
        Ok(())
    }
    #[cfg(not(test))]
    {
        crate::platform::clipboard::write(text)
    }
}

/// The paired device `query` names: its full ID, the start of one, its name,
/// or part of its name. `None` when it names no paired device, or more than
/// one: a request never goes to a phone it didn't name.
fn match_device<'a>(query: &str, devices: impl IntoIterator<Item = (DeviceId, &'a str)>) -> Option<DeviceId> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    let devices = devices.into_iter().collect::<Vec<_>>();
    if let Ok(id) = query.parse::<DeviceId>() {
        return devices.iter().find(|(d, _)| *d == id).map(|(d, _)| *d);
    }
    let lower = query.to_lowercase();
    let named = devices.iter().filter(|(_, name)| name.to_lowercase() == lower).collect::<Vec<_>>();
    if let [(id, _)] = named.as_slice() {
        return Some(*id);
    }
    let mut found = devices
        .iter()
        .filter(|(id, name)| id.to_string().starts_with(&lower) || name.to_lowercase().contains(&lower))
        .map(|(id, _)| *id);
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// A named device that isn't paired (or names more than one).
#[derive(Debug, PartialEq, Eq)]
struct NoSuchDevice;

/// The phone a request goes to: the one it names, or without a name, the
/// first online phone, else the first paired one (`None` with none paired).
fn target_device(requested: Option<&str>) -> Result<Option<DeviceId>, NoSuchDevice> {
    match requested.map(str::trim).filter(|s| !s.is_empty()) {
        Some(query) => {
            with_state(|s| match_device(query, s.devices.iter().map(|d| (d.id, d.info.name.as_str()))))
                .flatten()
                .map(Some)
                .ok_or(NoSuchDevice)
        }
        None => Ok(with_state(|s| {
            s.devices
                .iter()
                .find(|d| matches!(d.link, LinkState::Online { .. }))
                .or_else(|| s.devices.first())
                .map(|d| d.id)
        })
        .flatten()),
    }
}

fn no_device() -> Reply {
    (409, "Conflict", json!({ "ok": false, "error": "no_device" }))
}

/// A device ID as `GET /v1/devices` writes it. Core messages carry the 32
/// raw bytes instead; that form isn't accepted here.
fn device_id<'de, D: Deserializer<'de>>(deserializer: D) -> Result<DeviceId, D::Error> {
    String::deserialize(deserializer)?.trim().parse().map_err(serde::de::Error::custom)
}

/// Whether `device` is paired and connected.
fn online(s: &crate::state::AppState, device: DeviceId) -> bool {
    s.device(&device).is_some_and(|d| matches!(d.link, LinkState::Online { .. }))
}

/// How `feature` stands on `device`; `None` while it isn't online, or hasn't
/// said what it can do.
fn feature_state(s: &crate::state::AppState, device: DeviceId, feature: &str) -> Option<FeatureState> {
    if !online(s, device) {
        return None;
    }
    s.matrices.get(&device)?.state(feature)
}

/// Whether `feature` works on `device` (fully or with a limit); `None` as
/// for [`feature_state`].
fn feature_access(s: &crate::state::AppState, device: DeviceId, feature: &str) -> Option<bool> {
    feature_state(s, device, feature)
        .map(|state| matches!(state, FeatureState::Available | FeatureState::Partial { .. }))
}

async fn route_request(req: HttpRequest) -> Reply {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/devices") => handle_get_devices(),
        ("POST", "/v1/send") => handle_post_send(&req.body).await,
        ("GET", "/v1/clipboard") => handle_get_clipboard(),
        ("POST", "/v1/clipboard") => handle_post_clipboard(&req.body).await,
        ("POST", "/v1/notify") => handle_post_notify(&req.body).await,
        ("POST", "/v1/ring") => handle_post_ring(&req.body).await,
        ("POST", "/v1/play-on-phone") => handle_post_play_on_phone(&req.body),
        ("POST", "/v1/camera") => handle_post_camera(&req.body),
        ("GET", "/v1/timeline") => handle_get_timeline(&req.query),
        ("GET", "/v1/notifications") => handle_get_notifications(&req.query),
        ("GET", "/v1/messages") => handle_get_messages(&req.query).await,
        ("GET", "/v1/sessions") => controls::sessions(),
        ("POST", "/v1/session") => controls::set_session(&req.body).await,
        ("POST", "/v1/type") => controls::type_text(&req.body),
        ("POST", "/v1/phone-toggle") => controls::set_toggle(&req.body).await,
        ("POST", "/v1/page") => pages::read(&req.body).await,
        ("POST", "/v1/page-action") => pages::act(&req.body).await,
        _ => (404, "Not Found", json!({ "ok": false, "error": "not_found" })),
    }
}

fn battery_json(battery: &nectarlink_core::Battery) -> Value {
    json!({
        "level": battery.level,
        "charging": battery.charging,
        // Minutes to full, while charging and the phone can tell.
        "fullInMinutes": battery.full_in.filter(|&minutes| battery.charging && minutes > 0),
    })
}

fn handle_get_devices() -> Reply {
    let epoch = private_epoch();
    let (ready, devices, policy) = with_state(|s| {
        let devices = s
            .devices
            .iter()
            .map(|d| {
                let (online, link_kind) = match &d.link {
                    LinkState::Online { path, .. } => (
                        true,
                        match path {
                            nectarlink_core::ConnectionPath::Lan => "lan",
                            nectarlink_core::ConnectionPath::Usb => "usb",
                            nectarlink_core::ConnectionPath::Relay => "relay",
                            nectarlink_core::ConnectionPath::Bluetooth => "bluetooth",
                            nectarlink_core::ConnectionPath::UsbNetwork => "usbnet",
                        },
                    ),
                    LinkState::Connecting => (false, "connecting"),
                    LinkState::Offline { .. } => (false, "offline"),
                };
                json!({
                    "id": d.id.to_string(),
                    "name": d.info.name,
                    "platform": d.info.os,
                    "online": online,
                    "link": link_kind,
                    "battery": d.battery.as_ref().map(battery_json),
                    "ringing": s.ringing_devices.contains(&d.id),
                    "smsAllowed": feature_access(s, d.id, "messages.sms"),
                    "appWindowsAllowed": feature_access(s, d.id, "mirroring.app_windows"),
                    "controls": controls::controls_json(s, d.id),
                })
            })
            .collect::<Vec<_>>();
        let ready = matches!(s.status, Some(crate::state::CoreStatus::Ready { .. }));
        (ready, devices, epoch.and_then(|_| privacy::policy(s)))
    })
    .unwrap_or_default();
    // Turned off while this was read: say so, with nothing private.
    let epoch = epoch.filter(|&e| private_epoch() == Some(e));
    (
        200,
        "OK",
        json!({
            "ok": true,
            "api": API_LEVEL,
            "devices": devices,
            "devicesReady": ready,
            "privateMessages": epoch.is_some(),
            "privateReadEpoch": epoch.map(|e| e.to_string()),
            "notificationPolicy": epoch.and(policy),
            "localMessageThreads": true,
            "pageCacheV2": true,
        }),
    )
}

#[derive(Debug, Default, Deserialize)]
struct SendPayload {
    #[serde(default)]
    device: Option<String>,
    #[serde(default)]
    paths: Vec<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    url: Option<String>,
}

async fn handle_post_send(body: &[u8]) -> (u16, &'static str, Value) {
    let payload: SendPayload = match serde_json::from_slice(body) {
        Ok(p) => p,
        Err(_) => return (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" })),
    };
    if payload.paths.is_empty()
        && payload.text.as_deref().unwrap_or("").trim().is_empty()
        && payload.url.as_deref().unwrap_or("").trim().is_empty()
    {
        return (400, "Bad Request", json!({ "ok": false, "error": "empty_send_payload" }));
    }

    let Ok(target) = target_device(payload.device.as_deref()) else { return no_device() };
    if let (Some(device), Some(node)) = (target, try_node()) {
        if !payload.paths.is_empty() {
            let paths: Vec<PathBuf> = payload.paths.iter().map(PathBuf::from).collect();
            match tokio::task::spawn_blocking(move || nectarlink_core::outgoing_paths(&paths)).await {
                Ok(Ok(outgoing)) if !outgoing.is_empty() => {
                    if let Err(err) = node.send_files(device, outgoing).await {
                        return core_send_error(err);
                    }
                }
                Ok(Ok(_)) => {}
                Ok(Err(err)) => return core_send_error(err),
                Err(_) => {
                    return (500, "Internal Server Error", json!({ "ok": false, "error": "send_failed" }));
                }
            }
        }
        if let Some(url) = payload.url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            crate::links::send_to(device, url.to_owned());
        }
        if let Some(text) = payload.text.as_deref().filter(|s| !s.is_empty())
            && let Err(err) = node.send_clipboard(device, text.to_owned()).await
        {
            return core_send_error(err);
        }
    }

    (200, "OK", json!({ "ok": true }))
}

fn core_send_error(err: nectarlink_core::Error) -> (u16, &'static str, Value) {
    match err {
        nectarlink_core::Error::QueueFull(q) => (
            429,
            "Too Many Requests",
            json!({ "ok": false, "error": "queue_full", "message": q.to_string() }),
        ),
        nectarlink_core::Error::Denied => (403, "Forbidden", json!({ "ok": false, "error": "denied" })),
        nectarlink_core::Error::TooLarge => {
            (413, "Payload Too Large", json!({ "ok": false, "error": "too_large" }))
        }
        nectarlink_core::Error::NotFound => (404, "Not Found", json!({ "ok": false, "error": "not_found" })),
        nectarlink_core::Error::Offline => (409, "Conflict", json!({ "ok": false, "error": "offline" })),
        other => (
            500,
            "Internal Server Error",
            json!({ "ok": false, "error": "send_failed", "message": other.to_string() }),
        ),
    }
}

fn handle_get_clipboard() -> (u16, &'static str, Value) {
    let text = read_pc_clipboard();
    let history = try_node()
        .map(|node| {
            node.clipboard_history(None)
                .into_iter()
                .take(20)
                .map(|item| {
                    let kind = match item.kind {
                        nectarlink_core::ClipboardItemKind::Text => "text",
                        nectarlink_core::ClipboardItemKind::Image => "image",
                    };
                    json!({
                        "id": item.id,
                        "kind": kind,
                        "preview": item.text,
                        "deviceName": item.device_name,
                        "incoming": item.incoming,
                        "timestamp": item.timestamp,
                        "pinned": item.pinned,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    (200, "OK", json!({ "ok": true, "text": text, "history": history }))
}

#[derive(Debug, Default, Deserialize)]
struct ClipboardPayload {
    text: String,
    #[serde(default)]
    device: Option<String>,
}

async fn handle_post_clipboard(body: &[u8]) -> (u16, &'static str, Value) {
    let payload: ClipboardPayload = match serde_json::from_slice(body) {
        Ok(p) => p,
        Err(_) => return (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" })),
    };
    // A phone that isn't paired leaves the PC's clipboard alone too.
    let Ok(target) = target_device(payload.device.as_deref()) else { return no_device() };
    if let Err(e) = write_pc_clipboard(&payload.text) {
        return (500, "Internal Server Error", json!({ "ok": false, "error": e }));
    }
    if let (Some(device), Some(node)) = (target, try_node()) {
        let _ = node.send_clipboard(device, payload.text).await;
    }
    (200, "OK", json!({ "ok": true }))
}

#[derive(Debug, Default, Deserialize)]
struct NotifyPayload {
    title: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    device: Option<String>,
}

async fn handle_post_notify(body: &[u8]) -> (u16, &'static str, Value) {
    let payload: NotifyPayload = match serde_json::from_slice(body) {
        Ok(p) => p,
        Err(_) => return (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" })),
    };
    if payload.title.trim().is_empty() {
        return (400, "Bad Request", json!({ "ok": false, "error": "missing_title" }));
    }
    let full_title = match payload.body.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(b) => format!("{}: {b}", payload.title.trim()),
        None => payload.title.trim().to_owned(),
    };
    let task = TaskNotify {
        id: format!("api-{}", SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis())),
        title: full_title,
        active: false,
        elapsed_ms: 0,
        exit_code: Some(0),
    };
    let Ok(target) = target_device(payload.device.as_deref()) else { return no_device() };
    if let Some(node) = try_node() {
        let _ = node.task_notify(target, task).await;
    }
    (200, "OK", json!({ "ok": true }))
}

#[derive(Debug, Deserialize)]
struct RingPayload {
    #[serde(default)]
    device: Option<String>,
    /// `false` stops the ringing.
    #[serde(default = "ring_on")]
    on: bool,
}

fn ring_on() -> bool {
    true
}

impl Default for RingPayload {
    fn default() -> Self {
        Self { device: None, on: ring_on() }
    }
}

async fn handle_post_ring(body: &[u8]) -> Reply {
    let payload: RingPayload = if body.is_empty() {
        RingPayload::default()
    } else {
        match serde_json::from_slice(body) {
            Ok(p) => p,
            Err(_) => return (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" })),
        }
    };
    let (Ok(Some(device)), Some(node)) = (target_device(payload.device.as_deref()), try_node()) else {
        return no_device();
    };
    if node.ring(device, payload.on).await.is_err() {
        return (502, "Bad Gateway", json!({ "ok": false, "error": "ring_failed" }));
    }
    (200, "OK", json!({ "ok": true, "on": payload.on }))
}

#[derive(Debug, Default, Deserialize)]
struct PlayOnPhonePayload {
    /// The PC player's ID; by default the one playing (else the first).
    #[serde(default)]
    player: Option<String>,
}

/// Play on phone: what a player of this PC plays, on the phone.
fn handle_post_play_on_phone(body: &[u8]) -> (u16, &'static str, Value) {
    let payload: PlayOnPhonePayload = if body.is_empty() {
        PlayOnPhonePayload::default()
    } else {
        match serde_json::from_slice(body) {
            Ok(p) => p,
            Err(_) => return (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" })),
        }
    };
    let players = crate::media::local_views();
    let player = match payload.player {
        Some(id) => players.iter().find(|v| v.player.id == id),
        None => players.iter().find(|v| v.player.playing).or_else(|| players.first()),
    };
    let Some(player) = player.map(|v| v.player.id.clone()) else {
        return (404, "Not Found", json!({ "ok": false, "error": "nothing_playing" }));
    };
    if crate::play_on_phone::phone().is_none() {
        return (409, "Conflict", json!({ "ok": false, "error": "no_phone" }));
    }
    crate::play_on_phone::play(player.clone());
    (200, "OK", json!({ "ok": true, "player": player }))
}

#[derive(Debug, Default, Deserialize)]
struct CameraPayload {
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    device: Option<String>,
}

fn handle_post_camera(body: &[u8]) -> (u16, &'static str, Value) {
    let payload: CameraPayload = if body.is_empty() {
        CameraPayload::default()
    } else {
        match serde_json::from_slice(body) {
            Ok(p) => p,
            Err(_) => return (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" })),
        }
    };
    let mode = match payload.mode.as_deref().map(str::trim) {
        Some("scan") => "scan",
        Some("photo") | None | Some("") => "photo",
        Some(_) => return (400, "Bad Request", json!({ "ok": false, "error": "invalid_mode" })),
    };
    let Ok(Some(device)) = target_device(payload.device.as_deref()) else { return no_device() };
    if !crate::continuity_camera::start_for_device(device, mode) {
        return (409, "Conflict", json!({ "ok": false, "error": "camera_unavailable" }));
    }
    (200, "OK", json!({ "ok": true, "mode": mode }))
}

fn handle_get_timeline(query: &HashMap<String, String>) -> (u16, &'static str, Value) {
    let limit = query
        .get("limit")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(20)
        .clamp(1, nectarlink_core::MAX_TIMELINE_PAGE_LIMIT);
    let search = query.get("q").map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());

    let items = try_node()
        .and_then(|node| {
            node.timeline_page(&nectarlink_core::TimelineQuery {
                kind: None,
                device: None,
                search,
                offset: 0,
                limit,
            })
            .ok()
        })
        .map(|page| {
            page.entries
                .into_iter()
                .map(|entry| {
                    json!({
                        "id": entry.id,
                        "kind": entry.kind.as_str(),
                        "direction": if entry.incoming { "incoming" } else { "outgoing" },
                        "deviceId": entry.device_id.to_string(),
                        "timestamp": entry.timestamp,
                        "title": entry.title,
                        "detail": entry.detail,
                        "target": entry.target,
                        "sizeBytes": entry.size_bytes,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    (200, "OK", json!({ "ok": true, "items": items }))
}

/// Most notifications in one answer.
const MAX_NOTIFICATIONS: u32 = 100;
/// Most SMS conversations asked of each phone.
const SMS_THREADS: u32 = 60;
/// How long a phone gets to send its conversation list.
const SMS_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// The answer while reading notifications and messages is turned off.
fn not_allowed() -> (u16, &'static str, Value) {
    (403, "Forbidden", json!({ "ok": false, "error": "not_allowed" }))
}

/// The paired device `?device=` names (an ID, an ID's start, or part of its
/// name); `Err` when it names none. No `?device=` is `Ok(None)`: all devices.
fn device_filter(query: &HashMap<String, String>) -> Result<Option<DeviceId>, NoSuchDevice> {
    let Some(q) = query.get("device").map(|s| s.trim()).filter(|s| !s.is_empty()) else { return Ok(None) };
    with_state(|s| match_device(q, s.devices.iter().map(|d| (d.id, d.info.name.as_str()))))
        .flatten()
        .map(Some)
        .ok_or(NoSuchDevice)
}

fn unknown_device() -> (u16, &'static str, Value) {
    (404, "Not Found", json!({ "ok": false, "error": "unknown_device" }))
}

/// `GET /v1/notifications`: the phone notifications on this PC, newest first
/// (ongoing ones first, as in the feed). Apps hidden on the PC stay out.
fn handle_get_notifications(query: &HashMap<String, String>) -> (u16, &'static str, Value) {
    let Some(epoch) = private_epoch() else { return not_allowed() };
    let Ok(device) = device_filter(query) else { return unknown_device() };
    let limit =
        query.get("limit").and_then(|s| s.parse::<u32>().ok()).unwrap_or(20).clamp(1, MAX_NOTIFICATIONS)
            as usize;
    let items = with_state(|s| {
        s.notifications
            .iter()
            .filter(|n| device.is_none_or(|d| n.device == d))
            .filter(|n| s.app_rule(&n.notification.app) != crate::state::AppRule::Hidden)
            .take(limit)
            .map(|n| {
                let x = &n.notification;
                json!({
                    "id": x.key,
                    "key": x.key,
                    "deviceId": n.device.to_string(),
                    "app": x.app,
                    "appScope": privacy::app_scope(&x.app),
                    "appName": x.app_name,
                    "title": x.title,
                    "text": x.text,
                    "sub": x.sub,
                    "timestamp": x.when / 1000,
                    "timestampMs": x.when,
                    "silent": x.silent,
                    "ongoing": x.ongoing,
                })
            })
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    if private_epoch() != Some(epoch) {
        return not_allowed();
    }
    (200, "OK", json!({ "ok": true, "notifications": items }))
}

/// `GET /v1/messages`: conversations, newest first, with unread counts: SMS
/// and MMS from each connected phone, and chats from notifications (WhatsApp,
/// Signal...) kept on this PC.
async fn handle_get_messages(query: &HashMap<String, String>) -> (u16, &'static str, Value) {
    let Some(epoch) = private_epoch() else { return not_allowed() };
    let Ok(device) = device_filter(query) else { return unknown_device() };
    let devices = with_state(|s| {
        s.devices
            .iter()
            .filter(|d| device.is_none_or(|id| d.id == id))
            .map(|d| {
                (
                    d.id,
                    matches!(d.link, LinkState::Online { .. }) && d.info.os.eq_ignore_ascii_case("android"),
                )
            })
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    // Chats from apps hidden on the PC stay out, as their notifications do (#530).
    let hidden = with_state(crate::state::AppState::hidden_apps).unwrap_or_default();
    let mut threads: Vec<(i64, Value)> = Vec::new();
    let mut unread_total: u64 = 0;
    if let Some(node) = try_node() {
        for (id, ask_phone) in devices {
            for t in node.chat_threads(id).into_iter().filter(|t| !hidden.contains(&t.app)) {
                unread_total += u64::from(t.unread);
                threads.push((
                    t.updated_ms,
                    json!({
                        "id": t.thread_id,
                        "deviceId": id.to_string(),
                        "kind": "chat",
                        "app": t.app,
                        "appName": if t.app_name.trim().is_empty() { &t.app } else { &t.app_name },
                        "title": t.title,
                        "group": t.is_group,
                        "lastMessage": t.snippet,
                        "unread": t.unread,
                        "timestamp": t.updated_ms / 1000,
                    }),
                ));
            }
            if !ask_phone {
                continue;
            }
            // A phone that doesn't answer in time leaves its SMS out.
            if let Ok(Ok(list)) = tokio::time::timeout(SMS_WAIT, node.sms_threads(id, SMS_THREADS)).await {
                for t in list {
                    unread_total += u64::from(t.unread);
                    threads.push((
                        t.date,
                        json!({
                            "id": t.id,
                            "deviceId": id.to_string(),
                            "kind": "sms",
                            "app": "",
                            "appName": "SMS",
                            "title": crate::messages::title_of(&t),
                            "group": t.addresses.len() > 1,
                            "lastMessage": t.snippet,
                            "unread": t.unread,
                            "timestamp": t.date / 1000,
                        }),
                    ));
                }
            }
        }
    }
    // Turned off while the phones answered: nothing goes out.
    if private_epoch() != Some(epoch) {
        return not_allowed();
    }
    threads.sort_by_key(|t| std::cmp::Reverse(t.0));
    let threads = threads.into_iter().map(|(_, t)| t).collect::<Vec<_>>();
    (200, "OK", json!({ "ok": true, "unreadTotal": unread_total, "threads": threads }))
}

/// The token in an `Authorization: Bearer <token>` value.
pub(crate) fn bearer_token(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    // `get`: byte 7 may fall inside a multi-byte character.
    match (trimmed.get(..7), trimmed.get(7..)) {
        (Some(scheme), Some(token)) if scheme.eq_ignore_ascii_case("bearer ") => Some(token.trim()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn bearer_tokens_are_read_without_slicing_inside_a_character() {
        assert_eq!(bearer_token("Bearer abc"), Some("abc"));
        assert_eq!(bearer_token("  bearer   abc  "), Some("abc"));
        assert_eq!(bearer_token("123456é"), None);
        assert_eq!(bearer_token("Basic abc"), None);
        assert_eq!(bearer_token("Bear"), None);
    }

    use super::*;

    async fn raw_http_call(addr: SocketAddr, raw_request: &str) -> (u16, Value) {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw_request.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).await.unwrap();
        let (head, body) = resp.split_once("\r\n\r\n").unwrap();
        let status_line = head.lines().next().unwrap();
        let code: u16 = status_line.split_whitespace().nth(1).unwrap().parse().unwrap();
        let json: Value = serde_json::from_str(body).unwrap();
        (code, json)
    }

    #[test]
    fn generates_64_hex_char_token_and_persists_api_token_json() {
        let dir = tempfile::tempdir().unwrap();
        let tok = generate_token().expect("secure random");
        assert_eq!(tok.len(), 64);
        assert!(tok.chars().all(|c| c.is_ascii_hexdigit()));

        let created = ensure_token_file(dir.path(), 53320).unwrap();
        assert_eq!(created.port, 53320);
        assert_eq!(created.token.len(), 64);

        let loaded = read_token_file(dir.path()).unwrap();
        assert_eq!(loaded, created);

        // Calling ensure_token_file again preserves the existing token.
        let again = ensure_token_file(dir.path(), 54000).unwrap();
        assert_eq!(again.token, created.token);
        assert_eq!(again.port, 54000);

        remove_token_file(dir.path());
        assert!(read_token_file(dir.path()).is_none());
    }

    #[tokio::test]
    async fn enforces_bearer_auth_blocks_origin_header_and_serves_v1_routes() {
        let token = generate_token().expect("secure random");
        let (addr, mut handle) = start_on_port(0, token.clone()).await.unwrap();

        // 1. Missing Authorization header -> 401 Unauthorized.
        let (code, body) = raw_http_call(addr, "GET /v1/devices HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
        assert_eq!(code, 401);
        assert_eq!(body["ok"], false);
        assert_eq!(body["error"], "unauthorized");

        // 2. Wrong Bearer token -> 401 Unauthorized.
        let (code, body) = raw_http_call(
            addr,
            "GET /v1/devices HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer deadbeef\r\n\r\n",
        )
        .await;
        assert_eq!(code, 401);
        assert_eq!(body["error"], "unauthorized");

        // 3. Request with Origin header (even with valid token) -> 403 Forbidden.
        let (code, body) = raw_http_call(
            addr,
            &format!(
                "GET /v1/devices HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.example\r\nAuthorization: Bearer {token}\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(code, 403);
        assert_eq!(body["ok"], false);
        assert_eq!(body["error"], "forbidden");

        // 4. Valid GET /v1/devices -> 200 OK.
        let (code, body) = raw_http_call(
            addr,
            &format!("GET /v1/devices HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\n\r\n"),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["ok"], true);
        assert!(body["devices"].is_array());
        assert_eq!(body["api"], API_LEVEL);
        assert_eq!(body["privateMessages"], false);
        assert!(body["notificationPolicy"].is_null());

        // 5. Valid POST /v1/clipboard and GET /v1/clipboard -> 200 OK.
        let clip_body = r#"{"text":"hello from local api"}"#;
        let (code, body) = raw_http_call(
            addr,
            &format!(
                "POST /v1/clipboard HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{clip_body}",
                clip_body.len()
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["ok"], true);

        let (code, body) = raw_http_call(
            addr,
            &format!(
                "GET /v1/clipboard HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["ok"], true);
        assert_eq!(body["text"], "hello from local api");

        // 6. Notifications and messages stay closed until their own switch is on.
        for path in ["/v1/notifications", "/v1/messages"] {
            let (code, body) = raw_http_call(
                addr,
                &format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\n\r\n"),
            )
            .await;
            assert_eq!(code, 403, "{path}");
            assert_eq!(body["error"], "not_allowed", "{path}");
        }
        // So do the pages with a phone's messages, calls and photos.
        let post = |path: &str, body: &str| {
            format!(
                "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
        };
        let phone = DeviceId([7; 32]).to_string();
        let page = |page: &str| json!({ "device": phone, "page": page }).to_string();
        for private in ["messages", "calls", "photos"] {
            let (code, body) = raw_http_call(addr, &post("/v1/page", &page(private))).await;
            assert_eq!(code, 403, "{private}");
            assert_eq!(body["error"], "not_allowed", "{private}");
        }
        // With it on, they answer (nothing paired in tests), and a device that
        // isn't paired is an error, not every device.
        let off = private_epoch();
        set_private(true);
        let get = |path: &str| {
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\n\r\n")
        };
        let (code, body) = raw_http_call(addr, &get("/v1/devices")).await;
        assert_eq!(code, 200);
        assert_eq!(body["privateMessages"], true);
        assert_eq!(body["privateReadEpoch"], json!(private_epoch().unwrap().to_string()));
        // Tests have no app state to read hidden apps from, so there is no policy
        // to send; privacy.rs tests the policy itself.
        assert!(body["notificationPolicy"].is_null());
        for private in ["messages", "calls", "photos"] {
            let (code, body) = raw_http_call(addr, &post("/v1/page", &page(private))).await;
            assert_eq!(code, 409, "{private}");
            assert_eq!(body["error"], "unavailable", "{private}");
        }
        let (code, body) = raw_http_call(addr, &get("/v1/notifications?limit=5")).await;
        assert_eq!(code, 200);
        assert_eq!(body["notifications"], json!([]));
        let (code, body) = raw_http_call(addr, &get("/v1/messages")).await;
        assert_eq!(code, 200);
        assert_eq!(body["unreadTotal"], 0);
        assert_eq!(body["threads"], json!([]));
        let (code, body) = raw_http_call(addr, &get("/v1/messages?device=nobody")).await;
        assert_eq!(code, 404);
        assert_eq!(body["error"], "unknown_device");
        // Off and on again is a new time on: reads from before can tell.
        let on = private_epoch();
        set_private(false);
        assert!(private_epoch().is_none());
        set_private(true);
        assert!(private_epoch().is_some());
        assert_ne!(private_epoch(), on);
        assert_ne!(private_epoch(), off);
        set_private(false);
        assert!(private_epoch().is_none());

        // 7. Ringing and the camera need a phone; without one paired they say so.
        let (code, body) = raw_http_call(addr, &post("/v1/ring", "{}")).await;
        assert_eq!(code, 409);
        assert_eq!(body["error"], "no_device");
        let (code, body) = raw_http_call(addr, &post("/v1/camera", r#"{"mode":"scan"}"#)).await;
        assert_eq!(code, 409);
        assert_eq!(body["error"], "no_device");
        let (code, body) = raw_http_call(addr, &post("/v1/camera", r#"{"mode":"video"}"#)).await;
        assert_eq!(code, 400);
        assert_eq!(body["error"], "invalid_mode");

        // A phone that isn't paired is never swapped for another, and the
        // PC's clipboard stays as it was.
        for (path, payload) in [
            ("/v1/ring", r#"{"device":"not-a-phone"}"#),
            ("/v1/camera", r#"{"device":"not-a-phone"}"#),
            ("/v1/notify", r#"{"device":"not-a-phone","title":"Test"}"#),
            ("/v1/send", r#"{"device":"not-a-phone","url":"https://nectarlink.dev"}"#),
            ("/v1/clipboard", r#"{"device":"not-a-phone","text":"changed"}"#),
        ] {
            let (code, body) = raw_http_call(addr, &post(path, payload)).await;
            assert_eq!(code, 409, "{path}");
            assert_eq!(body["error"], "no_device", "{path}");
        }
        let (_, body) = raw_http_call(addr, &get("/v1/clipboard")).await;
        assert_eq!(body["text"], "hello from local api");

        // The level 2 routes check what they're asked before anything else.
        for (path, payload, error) in [
            ("/v1/session", "{", "invalid_json"),
            ("/v1/type", "{", "invalid_json"),
            ("/v1/phone-toggle", "{", "invalid_json"),
            ("/v1/page", "{", "invalid_json"),
            ("/v1/page-action", "{", "invalid_json"),
        ] {
            let (code, body) = raw_http_call(addr, &post(path, payload)).await;
            assert_eq!(code, 400, "{path}");
            assert_eq!(body["error"], error, "{path}");
        }
        let session = json!({ "device": phone, "kind": "screen", "on": true }).to_string();
        let (code, body) = raw_http_call(addr, &post("/v1/session", &session)).await;
        assert_eq!(code, 409);
        assert_eq!(body["error"], "no_device");
        let (code, body) = raw_http_call(addr, &get("/v1/sessions")).await;
        assert_eq!(code, 200);
        assert_eq!(body["devices"], json!([]));
        let unconfirmed =
            json!({ "device": phone, "action": "dial", "request_id": "http-test-request-0001", "text": "1" });
        let (code, body) = raw_http_call(addr, &post("/v1/page-action", &unconfirmed.to_string())).await;
        assert_eq!(code, 400);
        assert_eq!(body["error"], "invalid_action");
        let (code, body) = raw_http_call(addr, &post("/v1/page", &page("deck"))).await;
        assert_eq!(code, 200);
        assert_eq!(body["complete"], true);

        let notify_body = r#"{"title":"Build finished","body":"0 errors"}"#;
        let (code, _) = raw_http_call(
            addr,
            &format!(
                "POST /v1/notify HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{notify_body}",
                notify_body.len()
            ),
        )
        .await;
        assert_eq!(code, 200);

        let send_body = r#"{"url":"https://nectarlink.dev"}"#;
        let (code, _) = raw_http_call(
            addr,
            &format!(
                "POST /v1/send HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{send_body}",
                send_body.len()
            ),
        )
        .await;
        assert_eq!(code, 200);

        let (code, body) = raw_http_call(
            addr,
            &format!(
                "GET /v1/timeline?limit=10&q=test HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["ok"], true);
        assert!(body["items"].is_array());

        handle.stop();
    }

    #[test]
    fn a_named_phone_is_the_only_one_a_request_goes_to() {
        let work = DeviceId([1; 32]);
        let home = DeviceId([2; 32]);
        let pixel = DeviceId([3; 32]);
        let paired = [(work, "Work Phone"), (home, "Home Phone"), (pixel, "Pixel")];
        let find = |query: &str| match_device(query, paired);
        assert_eq!(find(&home.to_string()), Some(home));
        assert_eq!(find(&format!(" {work} ")), Some(work));
        assert_eq!(find(&home.to_string()[..6]), Some(home));
        assert_eq!(find("home"), Some(home));
        assert_eq!(find("PIXEL"), Some(pixel));
        // Part of two names is neither.
        assert_eq!(find("phone"), None);
        assert_eq!(find("tablet"), None);
        assert_eq!(find(""), None);
        // A well-formed ID that isn't paired isn't a phone to send to.
        assert_eq!(find(&DeviceId([9; 32]).to_string()), None);
        // A whole name wins over the same words in a longer one.
        let pixels = [(pixel, "Pixel"), (home, "Pixel 9")];
        assert_eq!(match_device("pixel", pixels), Some(pixel));
        assert_eq!(match_device("pixel 9", pixels), Some(home));
    }

    #[test]
    fn requests_take_device_ids_as_the_api_writes_them() {
        #[derive(Debug, Deserialize)]
        struct Named {
            #[serde(deserialize_with = "device_id")]
            device: DeviceId,
        }
        let id = DeviceId([7; 32]);
        let named: Named = serde_json::from_value(json!({ "device": id.to_string() })).unwrap();
        assert_eq!(named.device, id);
        assert!(serde_json::from_value::<Named>(json!({ "device": "Pixel" })).is_err());
        assert!(serde_json::from_value::<Named>(json!({ "device": id })).is_err());
    }

    #[test]
    fn ringing_starts_unless_told_to_stop() {
        assert!(RingPayload::default().on);
        assert!(serde_json::from_str::<RingPayload>("{}").unwrap().on);
        let stop: RingPayload = serde_json::from_str(r#"{"device":"Pixel","on":false}"#).unwrap();
        assert!(!stop.on);
        assert_eq!(stop.device.as_deref(), Some("Pixel"));
        assert!(serde_json::from_str::<RingPayload>(r#"{"on":"false"}"#).is_err());
    }

    #[test]
    fn a_charge_estimate_shows_only_while_charging() {
        let mut battery = nectarlink_core::Battery {
            level: 42,
            charging: true,
            full_in: Some(75),
            plugged: None,
            cell_bars: None,
            cell_type: None,
            wifi_bars: None,
            unplug_at: None,
            plug_in_at: None,
        };
        assert_eq!(battery_json(&battery), json!({ "level": 42, "charging": true, "fullInMinutes": 75 }));
        for (charging, full_in) in [(false, Some(75)), (true, None), (true, Some(0))] {
            battery.charging = charging;
            battery.full_in = full_in;
            assert!(battery_json(&battery)["fullInMinutes"].is_null());
        }
    }

    #[tokio::test]
    async fn only_an_authenticated_request_without_an_origin_reaches_its_route() {
        let token = generate_token().expect("secure random");
        let request = |headers: &[(&str, String)]| HttpRequest {
            method: "GET".into(),
            path: "/v1/devices".into(),
            query: HashMap::new(),
            headers: headers.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect(),
            body: Vec::new(),
        };
        let bearer = ("authorization", format!("Bearer {token}"));
        let (code, _, body) = answer(request(std::slice::from_ref(&bearer)), &token).await;
        assert_eq!(code, 200);
        assert_eq!(body["api"], API_LEVEL);
        let (code, _, _) = answer(request(&[]), &token).await;
        assert_eq!(code, 401);
        let (code, _, _) = answer(request(&[bearer, ("origin", "https://example.com".into())]), &token).await;
        assert_eq!(code, 403);
    }

    #[tokio::test]
    async fn pending_starts_respect_immediate_stop_port_changes_and_same_port_restart() {
        let dir = tempfile::tempdir().unwrap();
        let free_port = || async {
            let l = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            l.local_addr().unwrap().port()
        };
        let port_a = free_port().await;
        let port_b = free_port().await;

        // 1. Immediate stop invalidates a pending start before it publishes.
        let gen_stopped = begin_start(dir.path(), port_a).expect("initial start");
        stop();
        finish_start(dir.path().to_path_buf(), port_a, gen_stopped).await;
        assert!(read_token_file(dir.path()).is_none());
        assert!(running_slot().lock().unwrap_or_else(|e| e.into_inner()).handle.is_none());

        // 2. Rapid port change: newer port wins even if older start task finishes afterwards.
        let gen_a = begin_start(dir.path(), port_a).expect("start port_a");
        let gen_b = begin_start(dir.path(), port_b).expect("start port_b");
        finish_start(dir.path().to_path_buf(), port_b, gen_b).await;
        finish_start(dir.path().to_path_buf(), port_a, gen_a).await;
        let token = read_token_file(dir.path()).expect("token for port_b");
        assert_eq!(token.port, port_b);
        assert_eq!(
            running_slot().lock().unwrap_or_else(|e| e.into_inner()).handle.as_ref().map(|h| h.port),
            Some(port_b)
        );
        // Same-port start short-circuits while already running with valid token file.
        assert!(begin_start(dir.path(), port_b).is_none());

        // 3. Same-port stop + restart waits for previous listener shutdown and rebinds cleanly.
        stop();
        let gen_re = begin_start(dir.path(), port_b).expect("same-port restart");
        finish_start(dir.path().to_path_buf(), port_b, gen_re).await;
        let restarted = read_token_file(dir.path()).expect("restarted token");
        assert_eq!(restarted.port, port_b);
        assert_eq!(restarted.token, token.token);
        assert_eq!(
            running_slot().lock().unwrap_or_else(|e| e.into_inner()).handle.as_ref().map(|h| h.port),
            Some(port_b)
        );

        disable_and_remove_token(dir.path());
        drain_stopping().await;
        assert!(read_token_file(dir.path()).is_none());
    }

    /// Every route the API answers, by method and path. Routes only ever get
    /// added within `/v1` (docs/api.md), so a change here is a change to the API.
    const ROUTES: [(&str, &str); 17] = [
        ("GET", "/v1/devices"),
        ("POST", "/v1/send"),
        ("GET", "/v1/clipboard"),
        ("POST", "/v1/clipboard"),
        ("POST", "/v1/notify"),
        ("POST", "/v1/ring"),
        ("POST", "/v1/play-on-phone"),
        ("POST", "/v1/camera"),
        ("GET", "/v1/timeline"),
        ("GET", "/v1/notifications"),
        ("GET", "/v1/messages"),
        ("GET", "/v1/sessions"),
        ("POST", "/v1/session"),
        ("POST", "/v1/type"),
        ("POST", "/v1/phone-toggle"),
        ("POST", "/v1/page"),
        ("POST", "/v1/page-action"),
    ];

    #[tokio::test]
    async fn every_route_answers_and_nothing_else_does() {
        assert_eq!(API_LEVEL, 2);
        assert_eq!(DEFAULT_PORT, 53320);
        assert_eq!(TOKEN_FILE_NAME, "api-token.json");

        let request = |method: &str, path: &str, body: &[u8]| HttpRequest {
            method: method.into(),
            path: path.into(),
            query: HashMap::new(),
            headers: HashMap::new(),
            body: body.to_vec(),
        };
        let not_found = || (404, "Not Found", json!({ "ok": false, "error": "not_found" }));
        let invalid_json = (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" }));
        for (method, path) in ROUTES {
            // Every POST route reads its body first, so a body that isn't JSON
            // is answered the same way before anything else is looked at.
            let answer = route_request(request(method, path, b"{")).await;
            if method == "POST" {
                assert_eq!(answer, invalid_json, "{method} {path}");
            } else {
                assert_ne!(answer, not_found(), "{method} {path}");
            }
        }

        // Another method on a route's path, or a path close to one, isn't a route.
        let paths: std::collections::BTreeSet<&str> = ROUTES.iter().map(|(_, path)| *path).collect();
        for path in paths {
            for method in ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "get", "post"] {
                if !ROUTES.contains(&(method, path)) {
                    let answer = route_request(request(method, path, b"{}")).await;
                    assert_eq!(answer, not_found(), "{method} {path}");
                }
            }
        }
        for path in
            ["/", "/v1", "/v1/", "/v1/devices/", "/V1/devices", "/v2/devices", "/v1/device", "/devices"]
        {
            let answer = route_request(request("GET", path, b"")).await;
            assert_eq!(answer, not_found(), "GET {path}");
        }
    }
}
