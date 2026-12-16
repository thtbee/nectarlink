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
//! link ends are finished; stopping the share ends those too. It listens
//! only on the addresses it shows, not on every interface.
//!
//! Files sent from a browser are written to a staging folder first and only
//! taken when the drive has room for them (with a margin), and one share
//! takes at most [`MAX_RECEIVED`] in all.
//!
//! Besides files, a share can offer whole folders, each downloaded as one
//! ZIP file made as it's sent (`zip.rs`), and plain text, shown on the page
//! with a Copy button (#1351).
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
        Arc, LazyLock, Mutex,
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

use crate::transfer::{
    SPACE_MARGIN, create_web_share_part, free_space, is_real_dir, is_symlink_or_redirect_path,
    remove_empty_staging_sub_dir, safe_file_name, save_received, storable_name,
};

mod zip;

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
/// The most one share takes from browsers, all files together, so a link
/// left open can't fill the drive bit by bit.
pub const MAX_RECEIVED: u64 = 64 * 1024 * 1024 * 1024;
/// A partial upload in the staging folder untouched this long is a leftover
/// (the app closed mid-upload) and is removed when a share starts.
const STALE_PART: Duration = Duration::from_secs(60);
/// The most text one item offers, in bytes; longer text is cut there.
pub const MAX_TEXT_BYTES: usize = 64 * 1024;
/// How much of a text its name shows, in characters.
const TEXT_NAME_CHARS: usize = 60;
/// How long a folder's ZIP, as laid out, serves the next request for it
/// (a GET after a HEAD) while nothing in the folder changed.
const ZIP_PLAN_KEPT: Duration = Duration::from_secs(120);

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
    /// Shown for a file the sharing device has no room for.
    pub no_room: String,
    /// Shown when the link no longer answers.
    pub ended: String,
    /// The heading over text shared, such as "Text".
    pub text_heading: String,
    pub copy: String,
    pub copied: String,
    /// Shown when the browser won't copy: the text is selected instead.
    pub select_to_copy: String,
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
            no_room: "Not enough room on this computer".into(),
            ended: "This share has ended. Ask for a new QR code.".into(),
            text_heading: "Text".into(),
            copy: "Copy".into(),
            copied: "Copied".into(),
            select_to_copy: "Selected. Copy it from your browser's menu.".into(),
        }
    }
}

/// What to share.
#[derive(Debug, Clone)]
pub struct WebShareConfig {
    /// Files and folders a browser can download (a folder as a ZIP file).
    /// More can be added later.
    pub files: Vec<PathBuf>,
    /// Text the page shows to copy.
    pub texts: Vec<String>,
    /// Where files sent from a browser are saved; `None` doesn't take any.
    pub receive_dir: Option<PathBuf>,
    /// Where files sent from a browser are written until they're complete:
    /// a folder of the app's own, used only by shares. Leftovers from an
    /// earlier run are removed when a share starts.
    pub staging_dir: PathBuf,
    pub text: PageText,
    /// The TCP port to listen on; 0 lets the OS pick one.
    pub port: u16,
}

/// What an offered item is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfferedKind {
    File,
    /// A folder, downloaded as one ZIP file; `files` is how many files it
    /// held when it was offered.
    Folder {
        files: u64,
    },
    /// Text the page shows to read and copy.
    Text(String),
}

/// Something a browser can take: a file, a folder or text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferedFile {
    pub id: u32,
    /// The file's name; a folder's with `.zip` after it, as it downloads; a
    /// text's start.
    pub name: String,
    /// Bytes: a folder's files together when it was offered, a text's in UTF-8.
    pub size: u64,
    /// The file or folder (empty for text).
    pub path: PathBuf,
    pub kind: OfferedKind,
}

/// A file or folder looked at before it's offered ([`scan`]), so the walk
/// through a big folder happens away from the app's UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scanned {
    path: PathBuf,
    name: String,
    size: u64,
    kind: OfferedKind,
}

/// Why something picked to share isn't offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotOffered {
    /// A folder with more than [`MAX_FOLDER_ENTRIES`] files and folders in it.
    TooMany,
    /// It's gone, or can't be read.
    Unreadable,
}

/// The most files and folders a shared folder may hold.
pub const MAX_FOLDER_ENTRIES: usize = zip::MAX_ENTRIES;

/// Something picked to share that isn't offered, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected {
    pub path: PathBuf,
    pub why: NotOffered,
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

/// The share as the app shows it. Its `Debug` leaves out the links: they
/// carry the token, and logs get shared.
#[derive(Clone, PartialEq, Eq)]
pub struct WebShareStatus {
    /// The link on each of this device's local networks, best first.
    pub urls: Vec<String>,
    pub expires_at: SystemTime,
    pub files: Vec<OfferedFile>,
    pub accepts_uploads: bool,
    /// Newest first.
    pub activity: Vec<Activity>,
    pub ended: Option<Ended>,
    /// What the last files and folders offered left out, and why.
    pub rejected: Vec<Rejected>,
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

impl fmt::Debug for WebShareStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebShareStatus")
            .field("urls", &self.urls.len())
            .field("expires_at", &self.expires_at)
            .field("files", &self.files.len())
            .field("accepts_uploads", &self.accepts_uploads)
            .field("activity", &self.activity.len())
            .field("ended", &self.ended)
            .field("rejected", &self.rejected.len())
            .finish()
    }
}

/// Without the links or the token, like [`WebShareStatus`]'s.
impl fmt::Debug for WebShare {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.status(), f)
    }
}

struct Inner {
    token: String,
    text: PageText,
    receive_dir: Option<PathBuf>,
    staging_dir: PathBuf,
    own_nets: Vec<netdev::ipnet::IpNet>,
    state: Mutex<State>,
    notify: Notify,
    last_notify: Mutex<Instant>,
    /// Ends everything, running transfers too.
    stop: CancellationToken,
    /// Ends new requests (expiry); running transfers go on.
    closed: CancellationToken,
    next_activity: AtomicU64,
    /// The ZIP laid out last, for the next request for the same folder.
    zip_cache: Mutex<Option<ZipCache>>,
}

/// A folder's ZIP as laid out, and the folder as it was then.
struct ZipCache {
    folder: PathBuf,
    walk: zip::Walk,
    made: Instant,
    plan: Arc<zip::Plan>,
}

struct State {
    urls: Vec<String>,
    expires_at: Instant,
    files: Vec<OfferedFile>,
    next_file: u32,
    activity: VecDeque<Activity>,
    ended: Option<Ended>,
    /// Bytes of uploads under way, set aside when each began.
    in_flight: u64,
    /// Bytes of uploads saved so far, counted against [`MAX_RECEIVED`].
    received: u64,
    /// What the last offer left out.
    rejected: Vec<Rejected>,
}

impl State {
    fn new(urls: Vec<String>, expires_at: Instant) -> Self {
        Self {
            urls,
            expires_at,
            files: Vec::new(),
            next_file: 1,
            activity: VecDeque::new(),
            ended: None,
            in_flight: 0,
            received: 0,
            rejected: Vec::new(),
        }
    }
}

impl WebShare {
    /// Starts serving on this device's local network addresses, on
    /// `config.port`. `notify` is called (from the runtime's threads) whenever
    /// [`status`](Self::status) changes; progress at most every 200 ms.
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
        let (listeners, port) = bind_each(&addresses, config.port).await?;
        if config.receive_dir.is_some() {
            let staging = config.staging_dir.clone();
            let _ = tokio::task::spawn_blocking(move || sweep_staging(&staging)).await;
        }
        let files = config.files;
        let (scanned, rejected) = tokio::task::spawn_blocking(move || scan(&files)).await.unwrap_or_default();
        let token = data_encoding::HEXLOWER.encode(&rand::random::<[u8; 16]>());
        let urls = listeners.iter().map(|(ip, _)| format!("http://{ip}:{port}/{token}/")).collect();
        let mut state = State::new(urls, Instant::now() + LIFETIME);
        offer(&mut state, scanned, rejected);
        for text in &config.texts {
            add_text(&mut state, text);
        }
        let inner = Arc::new(Inner {
            token,
            text: config.text,
            receive_dir: config.receive_dir,
            staging_dir: config.staging_dir,
            own_nets,
            state: Mutex::new(state),
            notify,
            last_notify: Mutex::new(Instant::now()),
            stop: CancellationToken::new(),
            closed: CancellationToken::new(),
            next_activity: AtomicU64::new(1),
            zip_cache: Mutex::new(None),
        });
        let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        for (_, listener) in listeners {
            tokio::spawn(accept_loop(inner.clone(), listener, slots.clone()));
        }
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
            rejected: state.rejected.clone(),
        }
    }

    /// Offers more files and folders; what can't be read is skipped. A big
    /// folder takes a while to walk: off the UI thread, [`scan`] them first
    /// and [`offer`](Self::offer) what it found.
    pub fn add_files(&self, paths: &[PathBuf]) {
        let (scanned, rejected) = scan(paths);
        self.offer(scanned, rejected);
    }

    /// Offers files and folders [`scan`] looked at; `rejected`, what it left
    /// out, shows in [`WebShareStatus::rejected`] until the next offer.
    pub fn offer(&self, scanned: Vec<Scanned>, rejected: Vec<Rejected>) {
        offer(&mut self.inner.lock(), scanned, rejected);
        self.inner.changed(true);
    }

    /// Offers text for the page to show; blank text is skipped, and text past
    /// [`MAX_TEXT_BYTES`] is cut there.
    pub fn add_text(&self, text: &str) {
        add_text(&mut self.inner.lock(), text);
        self.inner.changed(true);
    }

    /// Stops offering a file, folder or text. A download already running finishes.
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
        let staging_dir = self.inner.staging_dir.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn_blocking(move || remove_empty_staging_sub_dir(&staging_dir));
        } else {
            std::thread::spawn(move || remove_empty_staging_sub_dir(&staging_dir));
        }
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

    /// The ZIP for `folder`, with its entries under `top/`: the one laid out
    /// for it lately when nothing in it changed since (so a GET after a HEAD
    /// doesn't read the folder twice), else a new one.
    async fn zip_plan(&self, folder: &Path, top: &str) -> Result<Arc<zip::Plan>, zip::PlanError> {
        let (path, top) = (folder.to_path_buf(), top.to_owned());
        let walk = tokio::task::spawn_blocking(move || zip::walk(&path, &top))
            .await
            .map_err(|_| zip::PlanError::Gone)??;
        if let Some(plan) = self.cached_zip(folder, &walk) {
            return Ok(plan);
        }
        let kept = walk.clone();
        let plan =
            tokio::task::spawn_blocking(move || zip::plan(walk)).await.map_err(|_| zip::PlanError::Gone)?;
        let plan = Arc::new(plan);
        *self.zip_cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(ZipCache {
            folder: folder.to_path_buf(),
            walk: kept,
            made: Instant::now(),
            plan: plan.clone(),
        });
        Ok(plan)
    }

    fn cached_zip(&self, folder: &Path, walk: &zip::Walk) -> Option<Arc<zip::Plan>> {
        let cache = self.zip_cache.lock().unwrap_or_else(|e| e.into_inner());
        let cached = cache.as_ref()?;
        (cached.folder == folder && cached.made.elapsed() < ZIP_PLAN_KEPT && cached.walk == *walk)
            .then(|| cached.plan.clone())
    }

    fn file(&self, id: u32) -> Option<OfferedFile> {
        self.lock().files.iter().find(|f| f.id == id).cloned()
    }

    /// Whether a browser at `ip` may use the link: on a local network, or on
    /// one of this device's own (an office numbered from a public range).
    /// `100.64.0.0/10` only when this device has an address there too (it's
    /// on a tailnet): otherwise it's a carrier's shared range, and those
    /// aren't neighbours.
    fn admits(&self, ip: IpAddr) -> bool {
        let ip = ip.to_canonical();
        if ip.is_loopback() {
            return false;
        }
        if ip.is_ipv4() && crate::session::is_tailnet_ip(ip) {
            return self
                .own_nets
                .iter()
                .any(|net| net.addr().is_ipv4() && crate::session::is_tailnet_ip(net.addr()));
        }
        crate::session::is_lan_ip(ip) || crate::session::is_on_own_link(ip, &self.own_nets)
    }

    /// Sets `len` bytes aside for an upload, if this share may take that
    /// many more and the drives it's written to have room for them.
    async fn reserve(&self, dir: &Path, len: u64) -> Result<Reservation<'_>, Refused> {
        let places = [self.staging_dir.clone(), dir.to_path_buf()];
        let free = tokio::task::spawn_blocking(move || {
            places.iter().map(|place| free_space(place.as_path())).collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        let mut state = self.lock();
        room_for(state.received, state.in_flight, len, &free)?;
        state.in_flight += len;
        Ok(Reservation { inner: self, len, kept: false })
    }
}

/// Whether an upload of `len` bytes fits: the share has taken `received`
/// and has `in_flight` set aside for uploads under way, and `free` is what
/// each drive it's written to has free (`None` when that can't be told,
/// which doesn't refuse it).
fn room_for(received: u64, in_flight: u64, len: u64, free: &[Option<u64>]) -> Result<(), Refused> {
    if received.saturating_add(in_flight).saturating_add(len) > MAX_RECEIVED {
        return Err(Refused::TooBig);
    }
    let needed = in_flight.saturating_add(len).saturating_add(SPACE_MARGIN);
    if free.iter().flatten().any(|free| *free < needed) {
        return Err(Refused::NoRoom);
    }
    Ok(())
}

/// Why an upload wasn't taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refused {
    /// Past what one share takes ([`MAX_RECEIVED`]).
    TooBig,
    /// The drive would be left with less than [`SPACE_MARGIN`].
    NoRoom,
}

/// Bytes set aside for an upload under way. Given back when dropped, and
/// counted as received when [kept](Self::keep).
struct Reservation<'a> {
    inner: &'a Inner,
    len: u64,
    kept: bool,
}

impl Reservation<'_> {
    fn keep(mut self) {
        self.kept = true;
    }
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        let mut state = self.inner.lock();
        state.in_flight = state.in_flight.saturating_sub(self.len);
        if self.kept {
            state.received = state.received.saturating_add(self.len);
        }
    }
}

/// Listens on each of `addresses` on one port: `port`, or one the OS picks
/// for the first and the rest then share. An address that can't be listened
/// on is left out; none at all is an error.
async fn bind_each(
    addresses: &[Ipv4Addr],
    mut port: u16,
) -> Result<(Vec<(Ipv4Addr, TcpListener)>, u16), StartError> {
    let mut listeners = Vec::new();
    let mut last_error = None;
    for ip in addresses {
        match TcpListener::bind((*ip, port)).await {
            Ok(listener) => {
                if port == 0 {
                    port = listener.local_addr().map_err(StartError::Io)?.port();
                }
                listeners.push((*ip, listener));
            }
            Err(e) => {
                tracing::info!(
                    error = %e,
                    kind = crate::session::address_kind(IpAddr::V4(*ip)),
                    "can't share by QR code on one address"
                );
                last_error = Some(e);
            }
        }
    }
    match (listeners.is_empty(), last_error) {
        (true, Some(e)) => Err(StartError::Io(e)),
        (true, None) => Err(StartError::NoNetwork),
        (false, _) => Ok((listeners, port)),
    }
}

/// Removes partial uploads an earlier run left in `dir` (the app closed
/// mid-upload). Recent ones may still be written by a share that's ending,
/// which removes its own.
fn sweep_staging(dir: &Path) {
    if !is_real_dir(dir) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if is_symlink_or_redirect_path(&path, &meta) || !meta.is_file() {
            continue;
        }
        let stale = meta.modified().is_ok_and(|t| t.elapsed().unwrap_or_default() > STALE_PART);
        let part = entry.file_name().to_string_lossy().ends_with(".part");
        if part && stale {
            let _ = std::fs::remove_file(&path);
        }
    }
    remove_empty_staging_sub_dir(dir);
}

/// Looks at files and folders before they're offered: a file's size, and
/// how many files a folder holds and their size. What can't be read, and a
/// folder past [`MAX_FOLDER_ENTRIES`], is left out and said so. Blocking: a
/// big folder takes a while.
pub fn scan(paths: &[PathBuf]) -> (Vec<Scanned>, Vec<Rejected>) {
    let mut out = Vec::new();
    let mut rejected = Vec::new();
    for path in paths {
        let reject = |why| Rejected { path: path.clone(), why };
        let meta = match std::fs::metadata(path) {
            Ok(meta) if meta.is_file() || meta.is_dir() => meta,
            _ => {
                rejected.push(reject(NotOffered::Unreadable));
                continue;
            }
        };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if meta.is_file() {
            let name = safe_file_name(&name);
            out.push(Scanned { path: path.clone(), name, size: meta.len(), kind: OfferedKind::File });
            continue;
        }
        match zip::walk(path, &name) {
            Ok(walk) => {
                let (files, size) = walk.totals();
                let name = zip_name(&name);
                out.push(Scanned { path: path.clone(), name, size, kind: OfferedKind::Folder { files } });
            }
            Err(zip::PlanError::TooMany) => rejected.push(reject(NotOffered::TooMany)),
            Err(zip::PlanError::Gone) => rejected.push(reject(NotOffered::Unreadable)),
        }
    }
    (out, rejected)
}

/// What a folder downloads as: its name, made safe, with `.zip` after it.
fn zip_name(folder: &str) -> String {
    let name = if folder.trim().is_empty() { "folder".to_owned() } else { safe_file_name(folder) };
    format!("{name}.zip")
}

/// The folder a ZIP's entries sit in: its download name without `.zip`.
fn zip_top(name: &str) -> &str {
    name.strip_suffix(".zip").unwrap_or(name)
}

fn offer(state: &mut State, scanned: Vec<Scanned>, rejected: Vec<Rejected>) {
    state.rejected = rejected;
    for item in scanned {
        if state.files.iter().any(|f| f.path == item.path) {
            continue;
        }
        let id = state.next_file;
        state.next_file += 1;
        state.files.push(OfferedFile {
            id,
            name: item.name,
            size: item.size,
            path: item.path,
            kind: item.kind,
        });
    }
}

fn add_text(state: &mut State, text: &str) {
    let text = cut_text(text);
    if text.trim().is_empty() || state.files.iter().any(|f| f.kind == OfferedKind::Text(text.clone())) {
        return;
    }
    let id = state.next_file;
    state.next_file += 1;
    let name = text_name(&text);
    let size = text.len() as u64;
    state.files.push(OfferedFile { id, name, size, path: PathBuf::new(), kind: OfferedKind::Text(text) });
}

/// `text` up to [`MAX_TEXT_BYTES`], cut between characters, with Windows'
/// line ends made plain ones.
fn cut_text(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let mut end = text.len().min(MAX_TEXT_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// A text's name: its first line that has something on it, shortened.
fn text_name(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let mut name: String = line.chars().take(TEXT_NAME_CHARS).collect();
    if line.chars().count() > TEXT_NAME_CHARS {
        name.push('…');
    }
    name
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

/// Takes connections on one of the share's addresses until the link ends;
/// the listener closes when it returns. `slots` is shared by all of them.
async fn accept_loop(inner: Arc<Inner>, listener: TcpListener, slots: Arc<Semaphore>) {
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
            serve_until_stopped(inner, stream, peer.ip()).await;
            drop(permit);
        });
    }
}

/// Serves one connection, cut off when the share is stopped. Dropping the
/// transfer halfway removes a partial upload ([`Partial`]).
async fn serve_until_stopped(inner: Arc<Inner>, stream: TcpStream, peer: IpAddr) {
    let stop = inner.stop.clone();
    tokio::select! {
        _ = stop.cancelled() => {}
        _ = serve(&inner, stream, peer) => {}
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
                &[("Content-Security-Policy", CSP.as_str())],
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
            Some(file) if file.kind == OfferedKind::File => {
                send_file(inner, &mut stream, peer, &file, head_only).await
            }
            Some(folder) if matches!(folder.kind, OfferedKind::Folder { .. }) => {
                send_folder(inner, &mut stream, peer, &folder, head_only).await
            }
            // Text is on the page itself.
            _ => respond(&mut stream, 404, "Not Found", "text/plain", &[], b"", head_only).await,
        },
        Route::Upload(name) => receive_file(inner, &mut stream, peer, &head, &name).await,
        Route::NotFound => respond(&mut stream, 404, "Not Found", "text/plain", &[], b"", head_only).await,
        Route::BadMethod => {
            respond(&mut stream, 405, "Method Not Allowed", "text/plain", &[], b"", head_only).await
        }
    };
    let _ = tokio::time::timeout(STALL_TIMEOUT, stream.shutdown()).await;
}

/// The page runs only its own inline script, named by its hash, and talks
/// only to this device.
static CSP: LazyLock<String> = LazyLock::new(|| {
    format!(
        "default-src 'none'; script-src 'sha256-{}'; style-src 'unsafe-inline'; connect-src 'self'; \
         img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        script_hash(PAGE)
    )
});

/// The base64 SHA-256 of the page's one inline script, as CSP wants it: the
/// exact text between `<script>` and `</script>`.
fn script_hash(page: &str) -> String {
    use sha2::Digest;
    let script = page
        .split_once("<script>")
        .and_then(|(_, rest)| rest.split_once("</script>"))
        .map_or("", |(script, _)| script);
    data_encoding::BASE64.encode(&sha2::Sha256::digest(script.as_bytes()))
}

fn list_json(inner: &Inner) -> serde_json::Value {
    let state = inner.lock();
    let mut files = Vec::new();
    let mut texts = Vec::new();
    for f in &state.files {
        match &f.kind {
            OfferedKind::File | OfferedKind::Folder { .. } => files.push(json!({
                "id": f.id,
                "name": f.name,
                "size": f.size,
                "folder": f.kind != OfferedKind::File,
            })),
            OfferedKind::Text(text) => texts.push(json!({ "id": f.id, "text": text })),
        }
    }
    json!({
        "text": inner.text,
        "files": files,
        "texts": texts,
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

/// Sends a folder as one ZIP file, laid out first so its length is known.
async fn send_folder(
    inner: &Inner,
    stream: &mut TcpStream,
    peer: IpAddr,
    folder: &OfferedFile,
    head_only: bool,
) -> std::io::Result<()> {
    let plan = match inner.zip_plan(&folder.path, zip_top(&folder.name)).await {
        Ok(plan) => plan,
        Err(zip::PlanError::Gone) => {
            return respond(stream, 410, "Gone", "text/plain", &[], b"", head_only).await;
        }
        Err(zip::PlanError::TooMany) => {
            return respond(stream, 413, "Content Too Large", "text/plain", &[], b"", head_only).await;
        }
    };
    let disposition = content_disposition(&folder.name);
    let head = response_head(
        200,
        "OK",
        "application/zip",
        plan.len,
        &[("Content-Disposition", disposition.as_str())],
    );
    tokio::time::timeout(STALL_TIMEOUT, stream.write_all(head.as_bytes()))
        .await
        .map_err(|_| std::io::Error::from(ErrorKind::TimedOut))??;
    if head_only {
        return Ok(());
    }
    let id = inner.begin(Way::ToBrowser, &folder.name, peer, plan.len);
    let mut out = tokio::io::BufWriter::with_capacity(64 * 1024, &mut *stream);
    let sent = zip::send(&plan, &mut out, |done| inner.progress(id, done)).await;
    inner.finish(id, sent.is_ok(), None);
    sent
}

/// Copies exactly `len` bytes, giving up if either side stalls; reports the
/// running count after every chunk.
async fn copy_counted<R, W>(
    from: &mut R,
    to: &mut W,
    len: u64,
    on_progress: impl FnMut(u64),
) -> std::io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    copy_inspected(from, to, len, |_| {}, on_progress).await
}

/// [`copy_counted`], showing `inspect` each chunk on its way.
async fn copy_inspected<R, W>(
    from: &mut R,
    to: &mut W,
    len: u64,
    mut inspect: impl FnMut(&[u8]),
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
        inspect(&buf[..n]);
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
    let reservation = match inner.reserve(&dir, len).await {
        Ok(reservation) => reservation,
        Err(Refused::TooBig) => {
            return respond(stream, 413, "Content Too Large", "text/plain", &[], b"", false).await;
        }
        Err(Refused::NoRoom) => {
            return respond(stream, 507, "Insufficient Storage", "text/plain", &[], b"", false).await;
        }
    };
    let name = storable_name(&safe_file_name(name));
    let id = inner.begin(Way::FromBrowser, &name, peer, len);
    let saved = receive_into(inner, stream, &head.rest, len, &dir, &name, id).await;
    let ok = saved.is_ok();
    match &saved {
        Ok(_) => reservation.keep(),
        Err(e) => tracing::info!(error = %e, "a file sent through the QR code link didn't arrive"),
    }
    inner.finish(id, ok, saved.ok());
    if ok {
        respond(stream, 200, "OK", "application/json", &[], b"{\"ok\":true}", false).await
    } else {
        respond(stream, 500, "Internal Server Error", "application/json", &[], b"{\"ok\":false}", false).await
    }
}

/// Writes the body to a file in the staging folder, then saves it under its
/// own name the way received files are (a free name, marked as from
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
    let staging_dir = inner.staging_dir.clone();
    let file_name = format!("{}.part", data_encoding::HEXLOWER.encode(&rand::random::<[u8; 8]>()));
    let (part_path, std_out) =
        tokio::task::spawn_blocking(move || create_web_share_part(&staging_dir, &file_name))
            .await
            .map_err(|e| std::io::Error::other(e.to_string()))??;
    let mut partial = Partial(Some(part_path));
    let mut out = File::from_std(std_out);
    let write_res: std::io::Result<()> = async {
        let first = &already[..already.len().min(usize::try_from(len).unwrap_or(usize::MAX))];
        out.write_all(first).await?;
        let done = first.len() as u64;
        inner.progress(id, done);
        copy_counted(stream, &mut out, len - done, |more| inner.progress(id, done + more)).await?;
        out.sync_all().await
    }
    .await;
    drop(out);
    if let Err(e) = write_res {
        if let Some(path) = partial.0.take() {
            let _ = tokio::task::spawn_blocking(move || cleanup_partial_blocking(&path)).await;
        }
        return Err(e);
    }
    let from = partial.0.take().unwrap_or_default();
    let (dir, name) = (dir.to_path_buf(), name.to_owned());
    tokio::task::spawn_blocking(move || {
        let res = save_received(&dir, &name, &from);
        if res.is_err() {
            let _ = std::fs::remove_file(&from);
        }
        if let Some(parent) = from.parent() {
            remove_empty_staging_sub_dir(parent);
        }
        res
    })
    .await
    .map_err(|e| std::io::Error::other(e.to_string()))?
}

fn cleanup_partial_blocking(path: &Path) {
    let _ = std::fs::remove_file(path);
    if let Some(parent) = path.parent() {
        remove_empty_staging_sub_dir(parent);
    }
}

/// A file being received, removed if the upload task is cancelled mid-flight.
/// Normal completion and I/O errors take ownership and clean up on a blocking
/// thread so Tokio worker threads never block on staging locks.
struct Partial(Option<PathBuf>);

impl Drop for Partial {
    fn drop(&mut self) {
        let Some(path) = self.0.take() else { return };
        let _ = std::fs::remove_file(&path);
        if let Some(parent) = path.parent().map(Path::to_path_buf) {
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn_blocking(move || remove_empty_staging_sub_dir(&parent));
            } else {
                std::thread::spawn(move || remove_empty_staging_sub_dir(&parent));
            }
        }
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

    fn test_inner(
        receive_dir: Option<PathBuf>,
        staging_dir: PathBuf,
        own_nets: Vec<netdev::ipnet::IpNet>,
        notify: Notify,
    ) -> Inner {
        Inner {
            token: TOKEN.into(),
            text: PageText::default(),
            receive_dir,
            staging_dir,
            own_nets,
            state: Mutex::new(State::new(
                vec![format!("http://192.168.1.2:1/{TOKEN}/")],
                Instant::now() + LIFETIME,
            )),
            notify,
            last_notify: Mutex::new(Instant::now()),
            stop: CancellationToken::new(),
            closed: CancellationToken::new(),
            next_activity: AtomicU64::new(1),
            zip_cache: Mutex::new(None),
        }
    }

    /// Where a test share saves files sent to it.
    fn received_dir(dir: &Path) -> PathBuf {
        dir.join("received")
    }

    /// Where a test share writes files while they arrive.
    fn staging_dir(dir: &Path) -> PathBuf {
        dir.join("staging")
    }

    /// The names in `dir` (none when it doesn't exist).
    fn names_in(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .map(|entries| {
                entries.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned()).collect()
            })
            .unwrap_or_default()
    }

    /// A share on loopback can't be reached from loopback (it's for other
    /// devices), so these tests drive [`serve`] over a socket pair.
    fn share(dir: &Path, files: Vec<PathBuf>) -> (WebShare, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let notify: Notify = Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        });
        let inner = Arc::new(test_inner(Some(received_dir(dir)), staging_dir(dir), Vec::new(), notify));
        let (scanned, rejected) = scan(&files);
        offer(&mut inner.lock(), scanned, rejected);
        (WebShare { inner }, calls)
    }

    fn upload_request(name: &str, body: &[u8]) -> Vec<u8> {
        let mut request = format!(
            "PUT /{TOKEN}/upload?name={name} HTTP/1.1\r\nHost: 192.168.1.2:1\r\nOrigin: http://192.168.1.2:1\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        request.extend_from_slice(body);
        request
    }

    async fn exchange(share: &WebShare, request: Vec<u8>) -> String {
        String::from_utf8_lossy(&exchange_bytes(share, request).await).into_owned()
    }

    async fn exchange_bytes(share: &WebShare, request: Vec<u8>) -> Vec<u8> {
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
        client.await.unwrap()
    }

    #[tokio::test]
    async fn a_browser_downloads_an_offered_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.txt");
        std::fs::write(&path, b"hello there").unwrap();
        let (share, _) = share(dir.path(), vec![path.clone(), dir.path().join("missing.txt")]);
        assert_eq!(share.status().files.len(), 1, "what can't be read isn't offered");
        assert_eq!(
            share.status().rejected,
            [Rejected { path: dir.path().join("missing.txt"), why: NotOffered::Unreadable }],
            "and it's said"
        );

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

    fn get(path: &str) -> Vec<u8> {
        format!("GET /{TOKEN}/{path} HTTP/1.1\r\nHost: h\r\n\r\n").into_bytes()
    }

    #[tokio::test]
    async fn a_folder_downloads_as_one_zip() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Holiday photos");
        std::fs::create_dir_all(folder.join("day 2")).unwrap();
        std::fs::write(folder.join("a.jpg"), b"first").unwrap();
        std::fs::write(folder.join("day 2/b.jpg"), b"second!").unwrap();
        let (share, _) = share(dir.path(), vec![folder.clone()]);
        let offered = share.status().files;
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].name, "Holiday photos.zip");
        assert_eq!((offered[0].size, offered[0].kind.clone()), (12, OfferedKind::Folder { files: 2 }));

        let list = exchange(&share, get("list")).await;
        assert!(
            list.contains("\"name\":\"Holiday photos.zip\"") && list.contains("\"folder\":true"),
            "{list}"
        );

        let raw = exchange_bytes(&share, get("f/1")).await;
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&raw[..split]).into_owned();
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
        assert!(head.contains("Content-Type: application/zip\r\n"));
        assert!(head.contains("filename*=UTF-8''Holiday%20photos.zip"));
        let length: usize = head
            .lines()
            .find_map(|l| l.strip_prefix("Content-Length: "))
            .and_then(|n| n.trim().parse().ok())
            .unwrap();
        let body = &raw[split + 4..];
        assert_eq!(body.len(), length, "the length told is the length sent");
        assert_eq!(&body[..4], b"PK\x03\x04");
        let text = String::from_utf8_lossy(body);
        assert!(text.contains("Holiday photos/day 2/b.jpg") && text.contains("second!"));
        let activity = &share.status().activity[0];
        let length = length as u64;
        assert_eq!((activity.state, activity.done, activity.total), (ActivityState::Done, length, length));

        let head =
            exchange(&share, format!("HEAD /{TOKEN}/f/1 HTTP/1.1\r\nHost: h\r\n\r\n").into_bytes()).await;
        assert!(
            head.contains(&format!("Content-Length: {length}\r\n")),
            "HEAD tells the same length: {head}"
        );
        std::fs::remove_dir_all(&folder).unwrap();
        let gone = exchange(&share, get("f/1")).await;
        assert!(gone.starts_with("HTTP/1.1 410"), "{gone}");
    }

    #[tokio::test]
    async fn text_shows_on_the_page_and_isnt_a_download() {
        let dir = tempfile::tempdir().unwrap();
        let (share, _) = share(dir.path(), Vec::new());
        share.add_text("  \n ");
        assert!(share.status().files.is_empty(), "blank text isn't offered");
        share.add_text("Wi-Fi: \"Home\"\r\npassword <b>hunter2</b>");
        share.add_text("Wi-Fi: \"Home\"\npassword <b>hunter2</b>");
        let offered = share.status().files;
        assert_eq!(offered.len(), 1, "the same text once");
        assert_eq!(offered[0].name, "Wi-Fi: \"Home\"");
        assert_eq!(offered[0].kind, OfferedKind::Text("Wi-Fi: \"Home\"\npassword <b>hunter2</b>".into()));

        let list = exchange(&share, get("list")).await;
        let body: serde_json::Value =
            serde_json::from_str(&list[list.find("\r\n\r\n").unwrap() + 4..]).unwrap();
        assert_eq!(body["texts"][0]["text"], "Wi-Fi: \"Home\"\npassword <b>hunter2</b>");
        assert_eq!(body["files"].as_array().unwrap().len(), 0);
        assert_eq!(body["text"]["copy"], "Copy");

        let id = offered[0].id;
        let file = exchange(&share, get(&format!("f/{id}"))).await;
        assert!(file.starts_with("HTTP/1.1 404"));
        share.remove_file(id);
        assert!(share.status().files.is_empty());
    }

    #[test]
    fn long_text_is_cut_between_characters_and_named_by_its_first_line() {
        let long = "é".repeat(MAX_TEXT_BYTES);
        let cut = cut_text(&long);
        assert!(cut.len() <= MAX_TEXT_BYTES && cut.len() > MAX_TEXT_BYTES - 2);
        assert!(cut.chars().all(|c| c == 'é'));
        assert_eq!(text_name("\n\n  first line \nsecond"), "first line");
        let name = text_name(&"a".repeat(100));
        assert_eq!(name.chars().count(), TEXT_NAME_CHARS + 1);
        assert!(name.ends_with('…'));
    }

    #[tokio::test]
    async fn a_get_after_a_head_reuses_the_zip_while_nothing_changed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Trip");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.jpg"), b"first").unwrap();
        let (share, _) = share(dir.path(), vec![folder.clone()]);
        let first = share.inner.zip_plan(&folder, "Trip").await.unwrap();
        let again = share.inner.zip_plan(&folder, "Trip").await.unwrap();
        assert!(Arc::ptr_eq(&first, &again), "laid out once");
        std::fs::write(folder.join("a.jpg"), b"first, then more").unwrap();
        let changed = share.inner.zip_plan(&folder, "Trip").await.unwrap();
        assert!(!Arc::ptr_eq(&first, &changed), "a file changed: laid out again");
        assert_ne!(first.len, changed.len);
    }

    #[test]
    fn folders_too_big_to_walk_are_said_so() {
        let dir = tempfile::tempdir().unwrap();
        let (scanned, rejected) = scan(&[dir.path().join("nowhere")]);
        assert!(scanned.is_empty());
        assert_eq!(rejected[0].why, NotOffered::Unreadable);
    }

    #[test]
    fn folders_download_under_their_own_name() {
        assert_eq!(zip_name("Trip"), "Trip.zip");
        assert_eq!(zip_name(""), "folder.zip");
        assert_eq!(zip_top("Trip.zip"), "Trip");
    }

    #[tokio::test]
    async fn a_browser_sends_a_file_here() {
        let dir = tempfile::tempdir().unwrap();
        let received = received_dir(dir.path());
        std::fs::create_dir_all(&received).unwrap();
        std::fs::write(received.join("photo.jpg"), b"older").unwrap();
        let (share, calls) = share(dir.path(), Vec::new());
        let body = b"0123456789";
        let answer = exchange(&share, upload_request("..%2Fphoto.jpg", body)).await;
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");

        let activity = share.status().activity[0].clone();
        assert_eq!((activity.way, activity.state), (Way::FromBrowser, ActivityState::Done));
        let saved = activity.saved.unwrap();
        assert_eq!(saved, received.join("photo (2).jpg"), "kept inside the folder, under a free name");
        assert_eq!(std::fs::read(&saved).unwrap(), body);
        assert!(calls.load(Ordering::Relaxed) >= 2);
        assert!(names_in(&staging_dir(dir.path())).is_empty(), "nothing left in the staging folder");
        let state = share.inner.lock();
        assert_eq!((state.received, state.in_flight), (body.len() as u64, 0));
    }

    #[tokio::test]
    async fn names_windows_cant_store_are_saved_under_ones_it_can() {
        let dir = tempfile::tempdir().unwrap();
        let (share, _) = share(dir.path(), Vec::new());
        for (sent, stored) in [
            ("a%3Ab.txt", "a_b.txt"),
            ("CON.txt", "_CON.txt"),
            ("aux", "_aux"),
            ("notes.txt...", "notes.txt"),
            ("report.%20.%20.", "report"),
        ] {
            let answer = exchange(&share, upload_request(sent, b"x")).await;
            assert!(answer.starts_with("HTTP/1.1 200"), "{sent}: {answer}");
            let activity = share.status().activity[0].clone();
            assert_eq!(activity.name, stored, "{sent}");
            assert_eq!(activity.saved, Some(received_dir(dir.path()).join(stored)), "{sent}");
        }
    }

    #[test]
    fn uploads_fit_the_share_and_the_drive() {
        let gib = 1024 * 1024 * 1024;
        assert_eq!(room_for(0, 0, 10, &[Some(10 * gib), None]), Ok(()));
        assert_eq!(room_for(0, 0, 10, &[None, None]), Ok(()), "unknown free space doesn't refuse");
        assert_eq!(room_for(MAX_RECEIVED - 5, 0, 10, &[None]), Err(Refused::TooBig));
        assert_eq!(
            room_for(0, MAX_RECEIVED - 5, 10, &[None]),
            Err(Refused::TooBig),
            "uploads under way count"
        );
        assert_eq!(
            room_for(0, 0, gib, &[Some(10 * gib), Some(gib)]),
            Err(Refused::NoRoom),
            "the margin stays free"
        );
        assert_eq!(
            room_for(0, 5 * gib, 5 * gib, &[Some(10 * gib)]),
            Err(Refused::NoRoom),
            "nor set-aside bytes"
        );
    }

    #[tokio::test]
    async fn a_share_takes_no_more_than_its_cap() {
        let dir = tempfile::tempdir().unwrap();
        let (share, _) = share(dir.path(), Vec::new());
        share.inner.lock().received = MAX_RECEIVED - 5;
        let answer = exchange(&share, upload_request("big.bin", b"0123456789")).await;
        assert!(answer.starts_with("HTTP/1.1 413"), "{answer}");
        assert!(share.status().activity.is_empty());
        assert!(names_in(&staging_dir(dir.path())).is_empty());
        assert_eq!(share.inner.lock().in_flight, 0);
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
        assert!(names_in(&staging_dir(dir.path())).is_empty());
        assert!(names_in(&received_dir(dir.path())).is_empty());
        let state = share.inner.lock();
        assert_eq!((state.received, state.in_flight), (0, 0), "a failed upload gives its room back");
    }

    #[tokio::test]
    async fn stopping_mid_upload_removes_the_partial_file() {
        let dir = tempfile::tempdir().unwrap();
        let (share, _) = share(dir.path(), Vec::new());
        let request = format!(
            "PUT /{TOKEN}/upload?name=big.bin HTTP/1.1\r\nHost: h\r\nContent-Length: 100000\r\n\r\nfirst-part"
        )
        .into_bytes();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let client = tokio::spawn(async move {
            let mut s = TcpStream::connect(addr).await.unwrap();
            s.write_all(&request).await.unwrap();
            // Stays connected without sending the rest, until the share cuts it off.
            let mut answer = Vec::new();
            let _ = s.read_to_end(&mut answer).await;
        });
        let (stream, _) = listener.accept().await.unwrap();
        let server =
            tokio::spawn(serve_until_stopped(share.inner.clone(), stream, "192.168.1.9".parse().unwrap()));
        let staging = staging_dir(dir.path());
        let started = Instant::now();
        while !share.status().activity.first().is_some_and(|a| a.done > 0) {
            assert!(started.elapsed() < Duration::from_secs(5), "the upload never started");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            names_in(&staging).iter().any(|n| n.ends_with(".part")),
            "it's written to the staging folder"
        );

        share.stop();
        tokio::time::timeout(Duration::from_secs(5), server).await.expect("a stop ends the upload").unwrap();
        tokio::time::timeout(Duration::from_secs(5), client).await.expect("the browser is cut off").unwrap();
        assert!(names_in(&staging).is_empty(), "the partial file is gone");
        assert!(names_in(&received_dir(dir.path())).is_empty());
        assert_eq!(share.status().activity[0].state, ActivityState::Failed);
        assert_eq!(share.inner.lock().in_flight, 0);
    }

    #[test]
    fn leftover_partial_files_are_swept() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("0011223344556677.part");
        std::fs::write(&old, b"half").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(3600))
            .unwrap();
        let fresh = dir.path().join("8899aabbccddeeff.part");
        std::fs::write(&fresh, b"being written").unwrap();
        let other = dir.path().join("keep.txt");
        std::fs::write(&other, b"not ours").unwrap();
        sweep_staging(dir.path());
        assert!(!old.exists(), "a leftover goes");
        assert!(fresh.exists(), "one still being written stays");
        assert!(other.exists(), "only partial files are touched");
        sweep_staging(&dir.path().join("missing"));
    }

    #[tokio::test]
    async fn expiry_closes_the_listener() {
        let dir = tempfile::tempdir().unwrap();
        let (share, _) = share(dir.path(), Vec::new());
        share.inner.lock().expires_at = Instant::now() + Duration::from_millis(100);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        let accepting = tokio::spawn(accept_loop(share.inner.clone(), listener, slots));
        tokio::spawn(expire_when_due(share.inner.clone()));
        tokio::time::timeout(Duration::from_secs(5), accepting)
            .await
            .expect("the listener closes when the link expires")
            .unwrap();
        assert_eq!(share.status().ended, Some(Ended::Expired));
        assert!(TcpStream::connect(addr).await.is_err(), "nothing listens on the port any more");
    }

    #[tokio::test]
    async fn the_accept_path_turns_away_browsers_it_doesnt_admit() {
        let dir = tempfile::tempdir().unwrap();
        let (share, _) = share(dir.path(), Vec::new());
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        tokio::spawn(accept_loop(share.inner.clone(), listener, slots));
        let mut s = TcpStream::connect(addr).await.unwrap();
        let _ = s.write_all(format!("GET /{TOKEN}/list HTTP/1.1\r\nHost: h\r\n\r\n").as_bytes()).await;
        let mut answer = Vec::new();
        let read = tokio::time::timeout(Duration::from_secs(5), s.read_to_end(&mut answer)).await;
        assert!(read.is_ok(), "the connection is closed at once");
        assert!(answer.is_empty(), "loopback isn't a nearby device, so it gets no answer");
    }

    #[tokio::test]
    async fn it_listens_only_on_the_addresses_it_can() {
        let unreachable: Ipv4Addr = "192.0.2.1".parse().unwrap();
        let (listeners, port) = bind_each(&[Ipv4Addr::LOCALHOST, unreachable], 0).await.unwrap();
        assert_ne!(port, 0);
        assert_eq!(listeners.len(), 1, "an address this device doesn't have is left out");
        assert_eq!(listeners[0].1.local_addr().unwrap(), SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
        assert!(matches!(bind_each(&[unreachable], 0).await, Err(StartError::Io(_))));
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
        let csp = page.lines().find(|l| l.starts_with("Content-Security-Policy:")).unwrap();
        assert!(csp.contains(&format!("script-src 'sha256-{}';", script_hash(PAGE))), "{csp}");
        assert!(!csp.contains("script-src 'unsafe-inline'"), "{csp}");
        assert!(page.contains("Referrer-Policy: no-referrer"));
        let wrong = exchange(&share, b"GET /nope/ HTTP/1.1\r\nHost: h\r\n\r\n".to_vec()).await;
        assert!(wrong.starts_with("HTTP/1.1 404"));
    }

    #[test]
    fn the_script_is_named_by_its_hash() {
        // SHA-256 of "abc", base64.
        assert_eq!(
            script_hash("<p><script>abc</script></p>"),
            "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0="
        );
        assert_eq!(PAGE.matches("<script>").count(), 1, "the CSP names one inline script");
    }

    #[test]
    fn debug_output_leaves_out_the_link() {
        let dir = tempfile::tempdir().unwrap();
        let (share, _) = share(dir.path(), Vec::new());
        let shown = format!("{share:?} {:?}", share.status());
        assert!(!shown.contains(TOKEN) && !shown.contains("http://"), "{shown}");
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
        let inner = test_inner(None, PathBuf::new(), Vec::new(), Arc::new(|| {}));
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
        let own = vec!["203.0.113.10/24".parse().unwrap()];
        let inner = test_inner(None, PathBuf::new(), own, Arc::new(|| {}));
        assert!(inner.admits("192.168.1.9".parse().unwrap()));
        assert!(inner.admits("203.0.113.77".parse().unwrap()), "an office numbered from a public range");
        assert!(!inner.admits("8.8.8.8".parse().unwrap()));
        assert!(!inner.admits("127.0.0.1".parse().unwrap()));
        assert!(!inner.admits("100.101.102.103".parse().unwrap()), "a carrier's shared range isn't nearby");

        let tailnet = vec!["192.168.1.20/24".parse().unwrap(), "100.64.1.2/32".parse().unwrap()];
        let on_tailnet = test_inner(None, PathBuf::new(), tailnet, Arc::new(|| {}));
        assert!(on_tailnet.admits("100.101.102.103".parse().unwrap()), "another device on this tailnet");
    }
}
