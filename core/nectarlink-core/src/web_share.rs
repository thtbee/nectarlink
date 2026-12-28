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
//! [`LIFETIME`] (later while someone is still sending files, up to
//! [`MAX_LIFETIME`]) or when it's stopped. Transfers already running when the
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

use crate::localsend::SourceLimit;
use crate::transfer::{
    SPACE_MARGIN, create_web_share_part, free_space, is_real_dir, is_symlink_or_redirect_path,
    remove_empty_staging_sub_dir, safe_file_name, save_received, storable_name,
};

mod zip;

/// How long a link works after it's made (or after [`WebShare::extend`]).
pub const LIFETIME: Duration = Duration::from_secs(10 * 60);
/// A browser that sends many files sends them one after another, each on its own
/// connection: the link stays this long after the last one, so they all get through...
const SENDING_GRACE: Duration = Duration::from_secs(3 * 60);
/// ...but never longer than this after it was made (or extended).
pub const MAX_LIFETIME: Duration = Duration::from_secs(60 * 60);

/// Connections served at once; more wait in the OS's queue until one ends.
const MAX_CONNECTIONS: usize = 32;
/// Of those, how many one address may have: a browser opens six at most.
const MAX_CONNECTIONS_PER_SOURCE: usize = 8;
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
    /// Shown while the page tries again after a request got no answer.
    pub reconnecting: String,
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
            reconnecting: "Reconnecting…".into(),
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
    /// How many connections each address has open.
    sources: Arc<SourceLimit>,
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
    /// The latest that uploads can move `expires_at` to.
    ends_by: Instant,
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
            ends_by: expires_at + (MAX_LIFETIME - LIFETIME),
            files: Vec::new(),
            next_file: 1,
            activity: VecDeque::new(),
            ended: None,
            in_flight: 0,
            received: 0,
            rejected: Vec::new(),
        }
    }

    /// Someone is sending files: the link stays a while for the next one.
    fn keep_for_uploads(&mut self) {
        self.expires_at = self.expires_at.max((Instant::now() + SENDING_GRACE).min(self.ends_by));
    }

    fn uploading(&self) -> bool {
        self.activity.iter().any(|a| a.way == Way::FromBrowser && a.state == ActivityState::Running)
    }
}

impl WebShare {
    /// Starts serving on this device's local network addresses, on
    /// `config.port`. `notify` is called (from the runtime's threads) whenever
    /// [`status`](Self::status) changes; progress at most every 200 ms.
    pub async fn start(config: WebShareConfig, notify: Notify) -> Result<Self, StartError> {
        if crate::loopback::only() {
            return Err(StartError::NoNetwork);
        }
        // Can take seconds on Windows (#1803).
        let interfaces = tokio::task::spawn_blocking(netdev::get_interfaces).await.unwrap_or_default();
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
            sources: Arc::default(),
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
            state.ends_by = Instant::now() + MAX_LIFETIME;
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
            crate::threads::spawn("share-cleanup", move || remove_empty_staging_sub_dir(&staging_dir));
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
        if way == Way::FromBrowser {
            state.keep_for_uploads();
        }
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
        let mut state = self.lock();
        if state.activity.iter().any(|a| a.id == id && a.way == Way::FromBrowser) {
            state.keep_for_uploads();
        }
        if let Some(a) = state.activity.iter_mut().find(|a| a.id == id) {
            // A stop already marked it failed.
            if a.state == ActivityState::Running {
                a.state = if ok { ActivityState::Done } else { ActivityState::Failed };
                if ok {
                    a.done = a.total;
                }
                a.saved = saved;
            }
        }
        drop(state);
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
    let socket = std::net::UdpSocket::bind((crate::loopback::any_v4(), 0)).ok()?;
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
        // Extended meanwhile, or a file is on its way: wait for the new time.
        let over = {
            let mut state = inner.lock();
            if state.uploading() {
                state.keep_for_uploads();
            }
            Instant::now() >= state.expires_at
        };
        if !over {
            inner.changed(true);
        } else {
            inner.end(Ended::Expired);
            tracing::info!("share by QR code expired");
            return;
        }
    }
}

mod serve;

pub(crate) use serve::drop_unread;
use serve::*;

#[cfg(test)]
mod tests;
