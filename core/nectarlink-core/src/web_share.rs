// SPDX-License-Identifier: MPL-2.0
//! Share by QR code (#1229): a phone or computer on the same network, with
//! no NectarLink on it, opens a link in its browser to take files this
//! device offers and to send files back.
//!
//! Everything stays on the local network. This device serves the page
//! itself; there is no outside website and no relay (the browser transfers in
//! PR #745 were turned down for those). The link carries a random 128-bit
//! token, every request without it gets a 404, peers outside this device's
//! own networks are refused, and the share ends by itself after
//! [`LIFETIME`] or when it's stopped. Transfers already running when the
//! link ends are finished; stopping the share ends those too.
//!
//! The page is plain HTTP: browsers won't trust a self-signed certificate
//! without a warning a visitor can't judge. The token keeps strangers out,
//! but someone who can watch the network's traffic could see the files, so
//! the app says to use it on networks you trust.

use std::{
    collections::{HashMap, VecDeque},
    fmt,
    io::ErrorKind,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use serde::Serialize;
use serde_json::json;
use tokio::{
    fs::File,
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
};
use tokio_util::sync::CancellationToken;

use crate::transfer::{safe_file_name, save_received};

/// How long a link works after it's made (or after [`WebShare::extend`]).
pub const LIFETIME: Duration = Duration::from_secs(10 * 60);

/// Connections served at once; more wait in the OS's queue until one ends.
const MAX_CONNECTIONS: usize = 32;
/// A request's line and headers; the page's requests are far smaller.
const MAX_HEAD_BYTES: usize = 16 * 1024;
/// How long a browser gets to send a request's head.
const HEAD_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a transfer may stall (no bytes either way) before it's given up.
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
/// How often progress is reported while bytes flow.
const PROGRESS_EVERY: Duration = Duration::from_millis(200);
/// Transfers remembered in [`WebShareStatus::activity`], newest first.
const MAX_ACTIVITY: usize = 50;
const CHUNK: usize = 256 * 1024;

const PAGE: &str = include_str!("web_share/page.html");

/// The page's words, in the sharing device's language (the app fills them
/// in; [`Default`] is English, for tests and the CLI).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PageText {
    /// The page title and heading, such as "Files from Bee's PC".
    pub title: String,
    pub files_heading: String,
    pub no_files: String,
    pub download: String,
    /// The heading over the upload area, such as "Send files to Bee's PC".
    pub send_heading: String,
    pub choose: String,
    pub drop: String,
    pub sending: String,
    pub sent: String,
    pub failed: String,
    /// Shown when the link no longer answers.
    pub ended: String,
}

impl Default for PageText {
    fn default() -> Self {
        Self {
            title: "Files from this computer".into(),
            files_heading: "Files".into(),
            no_files: "Nothing to download yet.".into(),
            download: "Download".into(),
            send_heading: "Send files to this computer".into(),
            choose: "Choose files".into(),
            drop: "or drop them here".into(),
            sending: "Sending…".into(),
            sent: "Sent".into(),
            failed: "Didn't go through".into(),
            ended: "This share has ended. Ask for a new QR code.".into(),
        }
    }
}

/// What to share.
#[derive(Debug, Clone)]
pub struct WebShareConfig {
    /// Files a browser can download. More can be added later.
    pub files: Vec<PathBuf>,
    /// Where files sent from a browser are saved; `None` doesn't take any.
    pub receive_dir: Option<PathBuf>,
    pub text: PageText,
    /// The TCP port to listen on; 0 lets the OS pick one.
    pub port: u16,
}

/// A file a browser can download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferedFile {
    pub id: u32,
    pub name: String,
    pub size: u64,
    pub path: PathBuf,
}

/// Which way a transfer goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// A browser downloads a file from here.
    ToBrowser,
    /// A browser sends a file here.
    FromBrowser,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityState {
    Running,
    Done,
    Failed,
}

/// One download or upload through the link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    pub id: u64,
    pub way: Way,
    pub name: String,
    /// The browser's address on the network.
    pub peer: IpAddr,
    pub done: u64,
    pub total: u64,
    pub state: ActivityState,
    /// Where a received file was saved.
    pub saved: Option<PathBuf>,
}

/// Why a share no longer takes new requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Stopped,
    Expired,
}

/// The share as the app shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebShareStatus {
    /// The link on each of this device's local networks, best first.
    pub urls: Vec<String>,
    pub expires_at: SystemTime,
    pub files: Vec<OfferedFile>,
    pub accepts_uploads: bool,
    /// Newest first.
    pub activity: Vec<Activity>,
    pub ended: Option<Ended>,
}

/// Why a share couldn't start.
#[derive(Debug)]
pub enum StartError {
    /// This device has no local network address to share on.
    NoNetwork,
    Io(std::io::Error),
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoNetwork => f.write_str("no local network"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for StartError {}

/// Called whenever a share's status changes.
pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// A running share. It ends when dropped.
pub struct WebShare {
    inner: Arc<Inner>,
}

impl fmt::Debug for WebShare {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebShare").field("status", &self.status()).finish_non_exhaustive()
    }
}

struct Inner {
    token: String,
    text: PageText,
    receive_dir: Option<PathBuf>,
    own_nets: Vec<netdev::ipnet::IpNet>,
    state: Mutex<State>,
    notify: Notify,
    last_notify: Mutex<Instant>,
    /// Ends everything, running transfers too.
    stop: CancellationToken,
    /// Ends new requests (expiry); running transfers go on.
    closed: CancellationToken,
    next_activity: AtomicU64,
}

struct State {
    urls: Vec<String>,
    expires_at: Instant,
    files: Vec<OfferedFile>,
    next_file: u32,
    activity: VecDeque<Activity>,
    ended: Option<Ended>,
}

impl WebShare {
    /// Starts serving on every local network, on `config.port`. `notify` is
    /// called (from the runtime's threads) whenever [`status`](Self::status)
    /// changes; progress at most every 200 ms.
    pub async fn start(config: WebShareConfig, notify: Notify) -> Result<Self, StartError> {
        let interfaces = netdev::get_interfaces();
        let addresses = share_addresses(&interfaces, default_route_ipv4());
        if addresses.is_empty() {
            return Err(StartError::NoNetwork);
        }
        let own_nets = interfaces
            .iter()
            .filter(|nic| nic.is_up())
            .flat_map(|nic| {
                let v4 = nic.ipv4.iter().map(|n| netdev::ipnet::IpNet::V4(*n));
                v4.chain(nic.ipv6.iter().map(|n| netdev::ipnet::IpNet::V6(*n))).collect::<Vec<_>>()
            })
            .collect();
        let listener =
            TcpListener::bind((Ipv4Addr::UNSPECIFIED, config.port)).await.map_err(StartError::Io)?;
        let port = listener.local_addr().map_err(StartError::Io)?.port();
        let token = data_encoding::HEXLOWER.encode(&rand::random::<[u8; 16]>());
        let urls = addresses.iter().map(|ip| format!("http://{ip}:{port}/{token}/")).collect();
        let mut state = State {
            urls,
            expires_at: Instant::now() + LIFETIME,
            files: Vec::new(),
            next_file: 1,
            activity: VecDeque::new(),
            ended: None,
        };
        add_files(&mut state, &config.files);
        let inner = Arc::new(Inner {
            token,
            text: config.text,
            receive_dir: config.receive_dir,
            own_nets,
            state: Mutex::new(state),
            notify,
            last_notify: Mutex::new(Instant::now()),
            stop: CancellationToken::new(),
            closed: CancellationToken::new(),
            next_activity: AtomicU64::new(1),
        });
        tokio::spawn(accept_loop(inner.clone(), listener));
        tokio::spawn(expire_when_due(inner.clone()));
        tracing::info!(port, "share by QR code started");
        Ok(Self { inner })
    }

    pub fn status(&self) -> WebShareStatus {
        let state = self.inner.lock();
        WebShareStatus {
            urls: state.urls.clone(),
            expires_at: to_system_time(state.expires_at),
            files: state.files.clone(),
            accepts_uploads: self.inner.receive_dir.is_some(),
            activity: state.activity.iter().cloned().collect(),
            ended: state.ended,
        }
    }

    /// Offers more files. Folders and files that can't be read are skipped.
    pub fn add_files(&self, paths: &[PathBuf]) {
        add_files(&mut self.inner.lock(), paths);
        self.inner.changed(true);
    }

    /// Stops offering a file. A download already running finishes.
    pub fn remove_file(&self, id: u32) {
        self.inner.lock().files.retain(|f| f.id != id);
        self.inner.changed(true);
    }

    /// Gives the link another [`LIFETIME`] from now, while it still works.
    pub fn extend(&self) {
        let mut state = self.inner.lock();
        if state.ended.is_none() {
            state.expires_at = Instant::now() + LIFETIME;
        }
        drop(state);
        self.inner.changed(true);
    }

    /// Ends the link and every transfer through it.
    pub fn stop(&self) {
        self.inner.end(Ended::Stopped);
        self.inner.stop.cancel();
    }
}

impl Drop for WebShare {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Inner {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Tells the app something changed; `urgent` for anything but progress.
    fn changed(&self, urgent: bool) {
        {
            let mut last = self.last_notify.lock().unwrap_or_else(|e| e.into_inner());
            if !urgent && last.elapsed() < PROGRESS_EVERY {
                return;
            }
            *last = Instant::now();
        }
        (self.notify)();
    }

    fn end(&self, why: Ended) {
        let mut state = self.lock();
        if state.ended.is_none() {
            state.ended = Some(why);
        }
        // A stop also fails what's still running (it's being cut off).
        if why == Ended::Stopped {
            for a in state.activity.iter_mut().filter(|a| a.state == ActivityState::Running) {
                a.state = ActivityState::Failed;
            }
        }
        drop(state);
        self.closed.cancel();
        self.changed(true);
    }

    fn begin(&self, way: Way, name: &str, peer: IpAddr, total: u64) -> u64 {
        let id = self.next_activity.fetch_add(1, Ordering::Relaxed);
        let mut state = self.lock();
        state.activity.push_front(Activity {
            id,
            way,
            name: name.to_owned(),
            peer,
            done: 0,
            total,
            state: ActivityState::Running,
            saved: None,
        });
        // Forget the oldest finished ones; running ones always stay.
        while state.activity.len() > MAX_ACTIVITY {
            match state.activity.iter().rposition(|a| a.state != ActivityState::Running) {
                Some(oldest) => {
                    state.activity.remove(oldest);
                }
                None => break,
            }
        }
        drop(state);
        self.changed(true);
        id
    }

    fn progress(&self, id: u64, done: u64) {
        if let Some(a) = self.lock().activity.iter_mut().find(|a| a.id == id) {
            a.done = done;
        }
        self.changed(false);
    }

    fn finish(&self, id: u64, ok: bool, saved: Option<PathBuf>) {
        if let Some(a) = self.lock().activity.iter_mut().find(|a| a.id == id) {
            // A stop already marked it failed.
            if a.state == ActivityState::Running {
                a.state = if ok { ActivityState::Done } else { ActivityState::Failed };
                if ok {
                    a.done = a.total;
                }
                a.saved = saved;
            }
        }
        self.changed(true);
    }

    fn file(&self, id: u32) -> Option<OfferedFile> {
        self.lock().files.iter().find(|f| f.id == id).cloned()
    }

    /// Whether a browser at `ip` may use the link: on a local network, or on
    /// one of this device's own (an office numbered from a public range).
    fn admits(&self, ip: IpAddr) -> bool {
        let ip = ip.to_canonical();
        !ip.is_loopback()
            && (crate::session::is_lan_ip(ip) || crate::session::is_on_own_link(ip, &self.own_nets))
    }
}

fn add_files(state: &mut State, paths: &[PathBuf]) {
    for path in paths {
        let Ok(meta) = std::fs::metadata(path) else { continue };
        if !meta.is_file() || state.files.iter().any(|f| f.path == *path) {
            continue;
        }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let id = state.next_file;
        state.next_file += 1;
        state.files.push(OfferedFile {
            id,
            name: safe_file_name(&name),
            size: meta.len(),
            path: path.clone(),
        });
    }
}

fn to_system_time(at: Instant) -> SystemTime {
    let now = Instant::now();
    match at.checked_duration_since(now) {
        Some(left) => SystemTime::now() + left,
        None => SystemTime::now() - now.duration_since(at),
    }
}

/// This device's IPv4 addresses a browser nearby can reach, best first: the
/// one the default route leaves from, then other private ones, then
/// Tailscale's, then any other non-link-local one. Link-local addresses
/// only when there's nothing else.
fn share_addresses(interfaces: &[netdev::Interface], default_route: Option<Ipv4Addr>) -> Vec<Ipv4Addr> {
    let mut all: Vec<Ipv4Addr> = interfaces
        .iter()
        .filter(|nic| nic.is_up() && !nic.is_loopback())
        .flat_map(|nic| nic.ipv4.iter().map(|net| net.addr()))
        .filter(|ip| !ip.is_loopback() && !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast())
        .collect();
    let rank = |ip: &Ipv4Addr| -> u8 {
        if Some(*ip) == default_route {
            0
        } else if ip.is_private() {
            1
        } else if crate::session::is_tailnet_ip(IpAddr::V4(*ip)) {
            2
        } else if ip.is_link_local() {
            4
        } else {
            3
        }
    };
    all.sort_by_key(rank);
    let mut seen = Vec::new();
    all.retain(|ip| {
        let first = !seen.contains(ip);
        seen.push(*ip);
        first
    });
    if all.iter().any(|ip| !ip.is_link_local()) {
        all.retain(|ip| !ip.is_link_local());
    }
    all
}

/// The address this device sends from towards the internet, if it has a
/// route there. Connecting a UDP socket sends nothing.
fn default_route_ipv4() -> Option<Ipv4Addr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()? {
        SocketAddr::V4(local) if !local.ip().is_unspecified() => Some(*local.ip()),
        _ => None,
    }
}

async fn expire_when_due(inner: Arc<Inner>) {
    loop {
        let due = inner.lock().expires_at;
        tokio::select! {
            _ = inner.closed.cancelled() => return,
            _ = tokio::time::sleep_until(due.into()) => {}
        }
        // Extended meanwhile: wait for the new time.
        if Instant::now() >= inner.lock().expires_at {
            inner.end(Ended::Expired);
            tracing::info!("share by QR code expired");
            return;
        }
    }
}

async fn accept_loop(inner: Arc<Inner>, listener: TcpListener) {
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let permit = tokio::select! {
            _ = inner.closed.cancelled() => return,
            permit = slots.clone().acquire_owned() => match permit {
                Ok(permit) => permit,
                Err(_) => return,
            },
        };
        let accepted = tokio::select! {
            _ = inner.closed.cancelled() => return,
            accepted = listener.accept() => accepted,
        };
        let (stream, peer) = match accepted {
            Ok(accepted) => accepted,
            Err(_) => {
                // Out of sockets or the like: don't spin while it lasts.
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        if !inner.admits(peer.ip()) {
            continue;
        }
        let _ = stream.set_nodelay(true);
        let inner = inner.clone();
        tokio::spawn(async move {
            let stop = inner.stop.clone();
            tokio::select! {
                _ = stop.cancelled() => {}
                _ = serve(&inner, stream, peer.ip()) => {}
            }
            drop(permit);
        });
    }
}

/// A request's line and headers, and any body bytes read with them.
#[derive(Debug)]
struct Head {
    method: String,
    target: String,
    headers: HashMap<String, String>,
    rest: Vec<u8>,
}

async fn read_head<S: AsyncRead + Unpin>(stream: &mut S) -> std::io::Result<Option<Head>> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > MAX_HEAD_BYTES {
            return Ok(None);
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let text = String::from_utf8_lossy(&buf[..end]);
    let mut lines = text.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split_whitespace();
    let method = first.next().unwrap_or_default().to_owned();
    let target = first.next().unwrap_or_default().to_owned();
    if method.is_empty() || !target.starts_with('/') {
        return Ok(None);
    }
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    Ok(Some(Head { method, target, headers, rest: buf[end + 4..].to_vec() }))
}

/// What a request asks for.
#[derive(Debug, PartialEq, Eq)]
enum Route {
    Page,
    /// The link without its last slash: the page's relative links need it.
    AddSlash,
    List,
    File(u32),
    Upload(String),
    NotFound,
    BadMethod,
}

fn route(token: &str, method: &str, target: &str) -> Route {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let Some(rest) = path.strip_prefix('/') else { return Route::NotFound };
    let (given, rest) = rest.split_once('/').map_or((rest, None), |(t, r)| (t, Some(r)));
    if !same_token(given, token) {
        return Route::NotFound;
    }
    let read = matches!(method, "GET" | "HEAD");
    let found = match rest {
        None => Route::AddSlash,
        Some("") => Route::Page,
        Some("list") => Route::List,
        Some("upload") => {
            let name = url::form_urlencoded::parse(query.as_bytes())
                .find(|(k, _)| k == "name")
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default();
            return if method == "PUT" { Route::Upload(name) } else { Route::BadMethod };
        }
        Some(file) => match file.strip_prefix("f/").and_then(|id| id.parse::<u32>().ok()) {
            Some(id) => Route::File(id),
            None => return Route::NotFound,
        },
    };
    if read { found } else { Route::BadMethod }
}

/// Compares the token in constant time, so timing doesn't give it away.
fn same_token(given: &str, token: &str) -> bool {
    let (a, b) = (given.as_bytes(), token.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn serve(inner: &Inner, mut stream: TcpStream, peer: IpAddr) {
    let Ok(Ok(Some(head))) = tokio::time::timeout(HEAD_TIMEOUT, read_head(&mut stream)).await else {
        return;
    };
    let head_only = head.method == "HEAD";
    let _ = match route(&inner.token, &head.method, &head.target) {
        Route::Page => {
            let page = PAGE.as_bytes();
            respond(
                &mut stream,
                200,
                "OK",
                "text/html; charset=utf-8",
                &[("Content-Security-Policy", CSP)],
                page,
                head_only,
            )
            .await
        }
        Route::AddSlash => {
            let location = format!("/{}/", inner.token);
            respond(
                &mut stream,
                301,
                "Moved Permanently",
                "text/plain",
                &[("Location", location.as_str())],
                b"",
                head_only,
            )
            .await
        }
        Route::List => {
            let body = list_json(inner).to_string();
            respond(&mut stream, 200, "OK", "application/json", &[], body.as_bytes(), head_only).await
        }
        Route::File(id) => match inner.file(id) {
            Some(file) => send_file(inner, &mut stream, peer, &file, head_only).await,
            None => respond(&mut stream, 404, "Not Found", "text/plain", &[], b"", head_only).await,
        },
        Route::Upload(name) => receive_file(inner, &mut stream, peer, &head, &name).await,
        Route::NotFound => respond(&mut stream, 404, "Not Found", "text/plain", &[], b"", head_only).await,
        Route::BadMethod => {
            respond(&mut stream, 405, "Method Not Allowed", "text/plain", &[], b"", head_only).await
        }
    };
    let _ = tokio::time::timeout(STALL_TIMEOUT, stream.shutdown()).await;
}

/// The page runs only its own inline script and talks only to this device.
const CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
                   connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; \
                   frame-ancestors 'none'";

fn list_json(inner: &Inner) -> serde_json::Value {
    let state = inner.lock();
    let files: Vec<_> =
        state.files.iter().map(|f| json!({ "id": f.id, "name": f.name, "size": f.size })).collect();
    json!({
        "text": inner.text,
        "files": files,
        "upload": inner.receive_dir.is_some(),
    })
}

async fn respond<S: AsyncWrite + Unpin>(
    stream: &mut S,
    code: u16,
    reason: &str,
    content_type: &str,
    extra: &[(&str, &str)],
    body: &[u8],
    head_only: bool,
) -> std::io::Result<()> {
    let head = response_head(code, reason, content_type, body.len() as u64, extra);
    tokio::time::timeout(STALL_TIMEOUT, async {
        stream.write_all(head.as_bytes()).await?;
        if !head_only {
            stream.write_all(body).await?;
        }
        stream.flush().await
    })
    .await
    .map_err(|_| std::io::Error::from(ErrorKind::TimedOut))?
}

fn response_head(code: u16, reason: &str, content_type: &str, length: u64, extra: &[(&str, &str)]) -> String {
    let mut head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {length}\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\
         X-Frame-Options: DENY\r\nConnection: close\r\n"
    );
    for (name, value) in extra {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    head
}

/// `attachment` with the name for every browser: an ASCII stand-in, and the
/// real name encoded as RFC 6266 / 5987 says.
fn content_disposition(name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| if (c.is_ascii_graphic() && c != '"' && c != '\\') || c == ' ' { c } else { '_' })
        .collect();
    let mut encoded = String::with_capacity(name.len() * 3);
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&b) {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

async fn send_file(
    inner: &Inner,
    stream: &mut TcpStream,
    peer: IpAddr,
    file: &OfferedFile,
    head_only: bool,
) -> std::io::Result<()> {
    let opened = File::open(&file.path).await;
    let size = match &opened {
        Ok(f) => f.metadata().await.map(|m| m.len()).ok(),
        Err(_) => None,
    };
    let (Ok(mut source), Some(size)) = (opened, size) else {
        return respond(stream, 410, "Gone", "text/plain", &[], b"", head_only).await;
    };
    let disposition = content_disposition(&file.name);
    let head = response_head(
        200,
        "OK",
        "application/octet-stream",
        size,
        &[("Content-Disposition", disposition.as_str())],
    );
    tokio::time::timeout(STALL_TIMEOUT, stream.write_all(head.as_bytes()))
        .await
        .map_err(|_| std::io::Error::from(ErrorKind::TimedOut))??;
    if head_only {
        return Ok(());
    }
    let id = inner.begin(Way::ToBrowser, &file.name, peer, size);
    let sent = copy_counted(&mut source, stream, size, |done| inner.progress(id, done)).await;
    let ok = sent.is_ok();
    inner.finish(id, ok, None);
    sent
}

/// Copies exactly `len` bytes, giving up if either side stalls; reports the
/// running count after every chunk.
async fn copy_counted<R, W>(
    from: &mut R,
    to: &mut W,
    len: u64,
    mut on_progress: impl FnMut(u64),
) -> std::io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut buf = vec![0u8; CHUNK];
    let mut done = 0u64;
    while done < len {
        let want = (len - done).min(CHUNK as u64) as usize;
        let n = tokio::time::timeout(STALL_TIMEOUT, from.read(&mut buf[..want]))
            .await
            .map_err(|_| std::io::Error::from(ErrorKind::TimedOut))??;
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        tokio::time::timeout(STALL_TIMEOUT, to.write_all(&buf[..n]))
            .await
            .map_err(|_| std::io::Error::from(ErrorKind::TimedOut))??;
        done += n as u64;
        on_progress(done);
    }
    tokio::time::timeout(STALL_TIMEOUT, to.flush())
        .await
        .map_err(|_| std::io::Error::from(ErrorKind::TimedOut))?
}

/// Whether a request's `Origin`, when it has one, is the page itself: other
/// sites a visitor has open can't send files here.
fn same_origin(headers: &HashMap<String, String>) -> bool {
    match (headers.get("origin"), headers.get("host")) {
        (None, _) => true,
        (Some(origin), Some(host)) => origin.strip_prefix("http://") == Some(host.as_str()),
        (Some(_), None) => false,
    }
}

async fn receive_file(
    inner: &Inner,
    stream: &mut TcpStream,
    peer: IpAddr,
    head: &Head,
    name: &str,
) -> std::io::Result<()> {
    let Some(dir) = inner.receive_dir.clone() else {
        return respond(stream, 403, "Forbidden", "text/plain", &[], b"", false).await;
    };
    if !same_origin(&head.headers) {
        return respond(stream, 403, "Forbidden", "text/plain", &[], b"", false).await;
    }
    if head.headers.contains_key("transfer-encoding") {
        return respond(stream, 411, "Length Required", "text/plain", &[], b"", false).await;
    }
    let Some(len) = head.headers.get("content-length").and_then(|v| v.parse::<u64>().ok()) else {
        return respond(stream, 411, "Length Required", "text/plain", &[], b"", false).await;
    };
    let name = safe_file_name(name);
    let id = inner.begin(Way::FromBrowser, &name, peer, len);
    let saved = receive_into(inner, stream, &head.rest, len, &dir, &name, id).await;
    let ok = saved.is_ok();
    if let Err(e) = &saved {
        tracing::info!(error = %e, "a file sent through the QR code link didn't arrive");
    }
    inner.finish(id, ok, saved.ok());
    if ok {
        respond(stream, 200, "OK", "application/json", &[], b"{\"ok\":true}", false).await
    } else {
        respond(stream, 500, "Internal Server Error", "application/json", &[], b"{\"ok\":false}", false).await
    }
}

/// Writes the body to a hidden file beside where it goes, then saves it under
/// its own name the way received files are (a free name, marked as from
/// elsewhere). The partial file is removed if anything goes wrong.
async fn receive_into(
    inner: &Inner,
    stream: &mut TcpStream,
    already: &[u8],
    len: u64,
    dir: &Path,
    name: &str,
    id: u64,
) -> std::io::Result<PathBuf> {
    tokio::fs::create_dir_all(dir).await?;
    let partial = Partial(
        dir.join(format!(".nectarlink-{}.part", data_encoding::HEXLOWER.encode(&rand::random::<[u8; 8]>()))),
    );
    let mut out = File::create(&partial.0).await?;
    let first = &already[..already.len().min(usize::try_from(len).unwrap_or(usize::MAX))];
    out.write_all(first).await?;
    let done = first.len() as u64;
    inner.progress(id, done);
    copy_counted(stream, &mut out, len - done, |more| inner.progress(id, done + more)).await?;
    out.sync_all().await?;
    drop(out);
    let (dir, name, from) = (dir.to_path_buf(), name.to_owned(), partial.0.clone());
    tokio::task::spawn_blocking(move || save_received(&dir, &name, &from))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

/// A file being received, removed unless it was saved: on an error, and when
/// stopping the share drops the transfer halfway. Once saved it's gone from
/// here, and removing it does nothing.
struct Partial(PathBuf);

impl Drop for Partial {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    const TOKEN: &str = "00112233445566778899aabbccddeeff";

    #[test]
    fn only_the_token_opens_the_link() {
        assert_eq!(route(TOKEN, "GET", &format!("/{TOKEN}/")), Route::Page);
        assert_eq!(route(TOKEN, "GET", &format!("/{TOKEN}")), Route::AddSlash);
        assert_eq!(route(TOKEN, "GET", &format!("/{TOKEN}/list")), Route::List);
        assert_eq!(route(TOKEN, "HEAD", &format!("/{TOKEN}/f/3")), Route::File(3));
        assert_eq!(route(TOKEN, "GET", "/"), Route::NotFound);
        assert_eq!(route(TOKEN, "GET", "/favicon.ico"), Route::NotFound);
        assert_eq!(route(TOKEN, "GET", "/00112233445566778899aabbccddeefe/"), Route::NotFound);
        assert_eq!(route(TOKEN, "GET", &format!("/{TOKEN}x/")), Route::NotFound);
        assert_eq!(route(TOKEN, "GET", &format!("/{TOKEN}/f/x")), Route::NotFound);
        assert_eq!(route(TOKEN, "GET", &format!("/{TOKEN}/../list")), Route::NotFound);
    }

    #[test]
    fn uploads_take_a_put_with_the_name_in_the_query() {
        assert_eq!(
            route(TOKEN, "PUT", &format!("/{TOKEN}/upload?name=caf%C3%A9%20menu.pdf")),
            Route::Upload("café menu.pdf".into())
        );
        assert_eq!(route(TOKEN, "POST", &format!("/{TOKEN}/upload?name=a")), Route::BadMethod);
        assert_eq!(route(TOKEN, "PUT", &format!("/{TOKEN}/list")), Route::BadMethod);
        assert_eq!(route("other", "PUT", &format!("/{TOKEN}/upload?name=a")), Route::NotFound);
    }

    #[test]
    fn other_sites_cant_send_files() {
        let headers = |pairs: &[(&str, &str)]| -> HashMap<String, String> {
            pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
        };
        assert!(same_origin(&headers(&[("host", "192.168.1.5:5000")])));
        assert!(same_origin(&headers(&[
            ("host", "192.168.1.5:5000"),
            ("origin", "http://192.168.1.5:5000")
        ])));
        assert!(!same_origin(&headers(&[("host", "192.168.1.5:5000"), ("origin", "https://evil.example")])));
        assert!(!same_origin(&headers(&[("origin", "http://192.168.1.5:5000")])));
    }

    #[test]
    fn download_names_survive_every_browser() {
        assert_eq!(
            content_disposition("Résumé \"final\".pdf"),
            "attachment; filename=\"R_sum_ _final_.pdf\"; filename*=UTF-8''R%C3%A9sum%C3%A9%20%22final%22.pdf"
        );
        assert_eq!(content_disposition("a.txt"), "attachment; filename=\"a.txt\"; filename*=UTF-8''a.txt");
    }

    // IFF_UP is a u32 on Windows and a C int elsewhere.
    #[allow(clippy::unnecessary_cast)]
    fn nic(addrs: &[(&str, u8)]) -> netdev::Interface {
        let mut nic = netdev::Interface::dummy();
        nic.flags = netdev::interface::flags::IFF_UP as u32;
        nic.ipv4 =
            addrs.iter().map(|(a, p)| netdev::ipnet::Ipv4Net::new(a.parse().unwrap(), *p).unwrap()).collect();
        nic
    }

    #[test]
    fn the_default_route_comes_first_and_link_local_only_alone() {
        let nics = [
            nic(&[("169.254.3.4", 16)]),
            nic(&[("100.101.102.103", 32)]),
            nic(&[("10.0.0.7", 24)]),
            nic(&[("192.168.1.20", 24)]),
        ];
        let got = share_addresses(&nics, Some("192.168.1.20".parse().unwrap()));
        let want: Vec<Ipv4Addr> =
            ["192.168.1.20", "10.0.0.7", "100.101.102.103"].iter().map(|a| a.parse().unwrap()).collect();
        assert_eq!(got, want);

        let alone = share_addresses(&[nic(&[("169.254.3.4", 16)])], None);
        assert_eq!(alone, vec!["169.254.3.4".parse::<Ipv4Addr>().unwrap()]);
        assert!(share_addresses(&[], None).is_empty());
    }

    #[tokio::test]
    async fn a_request_head_and_the_body_after_it() {
        let raw = b"PUT /t/upload?name=a HTTP/1.1\r\nHost: x:1\r\nContent-Length: 5\r\n\r\nhel";
        let head = read_head(&mut &raw[..]).await.unwrap().unwrap();
        assert_eq!(head.method, "PUT");
        assert_eq!(head.target, "/t/upload?name=a");
        assert_eq!(head.headers.get("content-length").map(String::as_str), Some("5"));
        assert_eq!(head.rest, b"hel");

        let huge = vec![b'a'; MAX_HEAD_BYTES * 2];
        assert!(read_head(&mut &huge[..]).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn copying_stops_at_the_length_and_counts() {
        let data = vec![7u8; CHUNK + 10];
        let mut out = Vec::new();
        let mut seen = Vec::new();
        copy_counted(&mut &data[..], &mut out, CHUNK as u64 + 5, |n| seen.push(n)).await.unwrap();
        assert_eq!(out.len(), CHUNK + 5);
        assert_eq!(seen, vec![CHUNK as u64, CHUNK as u64 + 5]);

        let short = [1u8; 3];
        let mut sink = Vec::new();
        let err = copy_counted(&mut &short[..], &mut sink, 10, |_| {}).await.unwrap_err();
        assert_eq!(err.kind(), ErrorKind::UnexpectedEof);
    }

    /// A share on loopback can't be reached from loopback (it's for other
    /// devices), so these tests drive [`serve`] over a socket pair.
    fn share(dir: &Path, files: Vec<PathBuf>) -> (WebShare, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let notify: Notify = Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        });
        let inner = Arc::new(Inner {
            token: TOKEN.into(),
            text: PageText::default(),
            receive_dir: Some(dir.to_path_buf()),
            own_nets: Vec::new(),
            state: Mutex::new(State {
                urls: vec![format!("http://192.168.1.2:1/{TOKEN}/")],
                expires_at: Instant::now() + LIFETIME,
                files: Vec::new(),
                next_file: 1,
                activity: VecDeque::new(),
                ended: None,
            }),
            notify,
            last_notify: Mutex::new(Instant::now()),
            stop: CancellationToken::new(),
            closed: CancellationToken::new(),
            next_activity: AtomicU64::new(1),
        });
        add_files(&mut inner.lock(), &files);
        (WebShare { inner }, calls)
    }

    async fn exchange(share: &WebShare, request: Vec<u8>) -> String {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let client = tokio::spawn(async move {
            let mut s = TcpStream::connect(addr).await.unwrap();
            s.write_all(&request).await.unwrap();
            let mut answer = Vec::new();
            s.read_to_end(&mut answer).await.unwrap();
            answer
        });
        let (stream, _) = listener.accept().await.unwrap();
        serve(&share.inner, stream, "192.168.1.9".parse().unwrap()).await;
        String::from_utf8_lossy(&client.await.unwrap()).into_owned()
    }

    #[tokio::test]
    async fn a_browser_downloads_an_offered_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.txt");
        std::fs::write(&path, b"hello there").unwrap();
        let (share, _) = share(dir.path(), vec![path.clone(), dir.path().to_path_buf()]);
        assert_eq!(share.status().files.len(), 1, "folders aren't offered");

        let list =
            exchange(&share, format!("GET /{TOKEN}/list HTTP/1.1\r\nHost: h\r\n\r\n").into_bytes()).await;
        assert!(list.starts_with("HTTP/1.1 200"));
        assert!(list.contains("\"name\":\"notes.txt\"") && list.contains("\"size\":11"));

        let got =
            exchange(&share, format!("GET /{TOKEN}/f/1 HTTP/1.1\r\nHost: h\r\n\r\n").into_bytes()).await;
        assert!(got.starts_with("HTTP/1.1 200"));
        assert!(got.contains("Content-Length: 11\r\n"));
        assert!(got.ends_with("\r\n\r\nhello there"));
        let activity = &share.status().activity[0];
        assert_eq!((activity.way, activity.state, activity.done), (Way::ToBrowser, ActivityState::Done, 11));

        share.remove_file(1);
        let gone =
            exchange(&share, format!("GET /{TOKEN}/f/1 HTTP/1.1\r\nHost: h\r\n\r\n").into_bytes()).await;
        assert!(gone.starts_with("HTTP/1.1 404"));
    }

    #[tokio::test]
    async fn a_browser_sends_a_file_here() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("photo.jpg"), b"older").unwrap();
        let (share, calls) = share(dir.path(), Vec::new());
        let body = b"0123456789";
        let mut request = format!(
            "PUT /{TOKEN}/upload?name=..%2Fphoto.jpg HTTP/1.1\r\nHost: 192.168.1.2:1\r\nOrigin: http://192.168.1.2:1\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        request.extend_from_slice(body);
        let answer = exchange(&share, request).await;
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");

        let activity = share.status().activity[0].clone();
        assert_eq!((activity.way, activity.state), (Way::FromBrowser, ActivityState::Done));
        let saved = activity.saved.unwrap();
        assert_eq!(saved, dir.path().join("photo (2).jpg"), "kept inside the folder, under a free name");
        assert_eq!(std::fs::read(&saved).unwrap(), body);
        assert!(calls.load(Ordering::Relaxed) >= 2);
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[tokio::test]
    async fn a_cut_off_upload_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let (share, _) = share(dir.path(), Vec::new());
        let request = format!(
            "PUT /{TOKEN}/upload?name=big.bin HTTP/1.1\r\nHost: h\r\nContent-Length: 100\r\n\r\nonly-this"
        )
        .into_bytes();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let client = tokio::spawn(async move {
            let mut s = TcpStream::connect(addr).await.unwrap();
            s.write_all(&request).await.unwrap();
            // Hangs up before the rest of the body.
        });
        let (stream, _) = listener.accept().await.unwrap();
        client.await.unwrap();
        serve(&share.inner, stream, "192.168.1.9".parse().unwrap()).await;
        assert_eq!(share.status().activity[0].state, ActivityState::Failed);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn uploads_need_a_length_and_another_site_cant_send() {
        let dir = tempfile::tempdir().unwrap();
        let (share, _) = share(dir.path(), Vec::new());
        let chunked = format!(
            "PUT /{TOKEN}/upload?name=a HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
        );
        assert!(exchange(&share, chunked.into_bytes()).await.starts_with("HTTP/1.1 411"));
        let foreign = format!(
            "PUT /{TOKEN}/upload?name=a HTTP/1.1\r\nHost: h\r\nOrigin: https://evil.example\r\nContent-Length: 1\r\n\r\nx"
        );
        assert!(exchange(&share, foreign.into_bytes()).await.starts_with("HTTP/1.1 403"));
        assert!(share.status().activity.is_empty());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn the_page_is_locked_down() {
        let dir = tempfile::tempdir().unwrap();
        let (share, _) = share(dir.path(), Vec::new());
        let page = exchange(&share, format!("GET /{TOKEN}/ HTTP/1.1\r\nHost: h\r\n\r\n").into_bytes()).await;
        assert!(page.starts_with("HTTP/1.1 200"));
        assert!(page.contains("Content-Security-Policy: default-src 'none'"));
        assert!(page.contains("Referrer-Policy: no-referrer"));
        let wrong = exchange(&share, b"GET /nope/ HTTP/1.1\r\nHost: h\r\n\r\n".to_vec()).await;
        assert!(wrong.starts_with("HTTP/1.1 404"));
    }

    #[tokio::test]
    async fn stopping_ends_the_link_and_marks_running_transfers() {
        let dir = tempfile::tempdir().unwrap();
        let (share, _) = share(dir.path(), Vec::new());
        let id = share.inner.begin(Way::ToBrowser, "a", "192.168.1.9".parse().unwrap(), 10);
        share.stop();
        let status = share.status();
        assert_eq!(status.ended, Some(Ended::Stopped));
        assert_eq!(status.activity[0].state, ActivityState::Failed);
        assert!(share.inner.closed.is_cancelled() && share.inner.stop.is_cancelled());
        share.inner.finish(id, true, None);
        assert_eq!(share.status().activity[0].state, ActivityState::Failed, "a stop isn't undone");
        share.extend();
        assert!(share.status().expires_at <= SystemTime::now() + LIFETIME);
    }

    #[test]
    fn finished_activity_makes_room_but_running_stays() {
        let calls: Notify = Arc::new(|| {});
        let inner = Inner {
            token: TOKEN.into(),
            text: PageText::default(),
            receive_dir: None,
            own_nets: Vec::new(),
            state: Mutex::new(State {
                urls: Vec::new(),
                expires_at: Instant::now(),
                files: Vec::new(),
                next_file: 1,
                activity: VecDeque::new(),
                ended: None,
            }),
            notify: calls,
            last_notify: Mutex::new(Instant::now()),
            stop: CancellationToken::new(),
            closed: CancellationToken::new(),
            next_activity: AtomicU64::new(1),
        };
        let peer: IpAddr = "10.0.0.2".parse().unwrap();
        let running = inner.begin(Way::FromBrowser, "keep", peer, 1);
        for _ in 0..MAX_ACTIVITY + 5 {
            let id = inner.begin(Way::ToBrowser, "x", peer, 1);
            inner.finish(id, true, None);
        }
        let state = inner.lock();
        assert_eq!(state.activity.len(), MAX_ACTIVITY);
        assert!(state.activity.iter().any(|a| a.id == running));
    }

    #[test]
    fn only_nearby_browsers_are_admitted() {
        let calls: Notify = Arc::new(|| {});
        let inner = Inner {
            token: TOKEN.into(),
            text: PageText::default(),
            receive_dir: None,
            own_nets: vec!["203.0.113.10/24".parse().unwrap()],
            state: Mutex::new(State {
                urls: Vec::new(),
                expires_at: Instant::now(),
                files: Vec::new(),
                next_file: 1,
                activity: VecDeque::new(),
                ended: None,
            }),
            notify: calls,
            last_notify: Mutex::new(Instant::now()),
            stop: CancellationToken::new(),
            closed: CancellationToken::new(),
            next_activity: AtomicU64::new(1),
        };
        assert!(inner.admits("192.168.1.9".parse().unwrap()));
        assert!(inner.admits("203.0.113.77".parse().unwrap()), "an office numbered from a public range");
        assert!(!inner.admits("8.8.8.8".parse().unwrap()));
        assert!(!inner.admits("127.0.0.1".parse().unwrap()));
    }
}
