// SPDX-License-Identifier: GPL-3.0-or-later
//! Dragging files out of a mirror window onto the PC (D845).
//!
//! Android shows no other device a drag inside the phone's apps: a mirror
//! window sees a picture and sends touches, so a long-press in the phone's
//! gallery can't be carried past the window's edge. What a window can do,
//! with every app and every phone, is offer the phone's files itself:
//!
//! - **Just shared**: files the mirrored phone sends to this PC (from any
//!   app's share sheet, "NectarLink") while one of its windows is showing.
//!   They're on this PC already: a chip in the window drags them at once.
//! - **Photos**: the phone's latest photos and videos (`photos.get`), and
//!   **Downloads**: the newest files in its Download folder
//!   (`storage.read`). Each section shows only when the phone offers it and
//!   both sides allow it (`files.recent_photos` with `files.send`,
//!   `files.browse_phone`), so nothing new goes over the wire.
//!
//! A photo or file comes over when the pointer rests on it (small ones) or
//! presses it, into `<data_dir>/cache/mirror-drag/<device>/<token>/<name>`,
//! and the system drag starts once it's here (`start_external_drag`, the
//! file under its own name). The window never waits on the phone: the tile
//! shows how far along it is, and closing the tray cancels what's on its
//! way. Staged files go after an hour, beyond 2 GB, when the phone is
//! unpaired, and at each start and quit.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use nectarlink_core::{
    ConnectionPath, DeviceId, Direction, Error, FeatureState, LinkState, Node, NodeEvent, PhotoItem,
    StorageEntry, Transfer, TransferState,
};
use serde_json::{Map, Value, json};
use tokio::sync::Notify;

use crate::{
    core_host,
    i18n::tr,
    messages::Status,
    mirror::{self, Phase, Window},
    photos,
};

/// Photos and videos listed, newest first.
const PHOTOS_LISTED: u32 = 30;
/// Files of the Download folder listed, newest first.
const FILES_LISTED: usize = 30;
/// The phone's Download folder, relative to its storage.
const DOWNLOADS: &str = "Download";
/// Thumbnails asked for at a time (the protocol's limit).
const THUMB_BATCH: usize = 24;
/// Files shared lately kept per phone.
const SHARED_KEPT: usize = 12;
/// How long a file just shared offers itself in the window's chip.
const ARRIVAL_FRESH: Duration = Duration::from_secs(60);
/// The largest file brought over just because the pointer rests on it.
const PREFETCH_MAX: u64 = 24 << 20;
/// Files brought over that way at once.
const PREFETCH_AT_ONCE: usize = 2;
/// How long a staged file stays for the app it was dropped on to read.
const KEEP_STAGED: Duration = Duration::from_secs(60 * 60);
/// The most staged files may take; the oldest go first.
const STAGED_BUDGET: u64 = 2 << 30;
/// How often QML hears how far along a file is.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
const STREAM_CHUNK: usize = 64 * 1024;
/// A phone that sends nothing for this long has stopped.
const STREAM_TIMEOUT: Duration = Duration::from_secs(30);
/// Transfers that failed lately: a photo's transfer can fail before the
/// phone's answer says which it was.
const ENDED_KEPT: usize = 32;

/// What a tray item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// One of the phone's photos or videos, by its ID.
    Photo,
    /// A file in the phone's storage, by its path there.
    File,
    /// A file the phone sent to this PC, by its path here.
    Shared,
}

impl Kind {
    fn prefix(self) -> &'static str {
        match self {
            Kind::Photo => "photo:",
            Kind::File => "file:",
            Kind::Shared => "shared:",
        }
    }
}

/// An item's key for QML (`photo:<id>`, `file:<path>`, `shared:<path>`).
fn key_of(kind: Kind, id: &str) -> String {
    format!("{}{id}", kind.prefix())
}

/// What a key names, and its ID.
fn parse_key(key: &str) -> Option<(Kind, &str)> {
    [Kind::Photo, Kind::File, Kind::Shared]
        .into_iter()
        .find_map(|kind| key.strip_prefix(kind.prefix()).map(|id| (kind, id)))
        .filter(|(_, id)| !id.is_empty())
}

/// One thing the tray offers.
#[derive(Debug, Clone, PartialEq)]
struct Item {
    key: String,
    name: String,
    /// Bytes, 0 when not known.
    size: u64,
    video: bool,
}

#[derive(Debug, Default)]
struct Listing {
    status: Status,
    items: Vec<Item>,
}

/// The tray, open in one mirror window at a time.
#[derive(Debug)]
struct Tray {
    window: Window,
    /// Bumped each time it opens, so a late answer isn't shown.
    generation: u64,
    photos: Listing,
    files: Listing,
    /// Photo IDs whose thumbnail is on disk.
    thumbs: HashSet<String>,
}

/// A photo or file on its way.
#[derive(Debug)]
struct Job {
    device: DeviceId,
    key: String,
    name: String,
    done: u64,
    total: u64,
    /// Asked for because the pointer rested on it, not pressed.
    prefetch: bool,
    /// For a photo: the transfer bringing it, once the phone says.
    transfer: Option<String>,
    cancel: Arc<Notify>,
}

/// How far along an item is.
#[derive(Debug, Clone, PartialEq)]
enum ItemState {
    Idle,
    /// Bytes done of the total (0 when not known yet).
    Getting {
        done: u64,
        total: u64,
    },
    Ready,
    Failed(String),
}

#[derive(Debug, Default)]
struct State {
    tray: Option<Tray>,
    generation: u64,
    /// On their way, by token.
    jobs: HashMap<u64, Job>,
    last_token: u64,
    /// Staged and ready to drag, by phone and key.
    ready: HashMap<(DeviceId, String), PathBuf>,
    /// Why one didn't come.
    failed: HashMap<(DeviceId, String), String>,
    /// Files each phone sent while mirrored, newest first.
    shared: HashMap<DeviceId, Vec<PathBuf>>,
    /// Each phone's latest one, for the window's chip: a number telling it
    /// from the one before, the file, and when it came.
    arrivals: HashMap<DeviceId, (u64, PathBuf, Instant)>,
    last_arrival: u64,
    ended: VecDeque<String>,
    /// Why the last item the user asked for didn't come ("" when it did).
    problem: String,
    progress_told: Option<Instant>,
}

impl State {
    fn job_of(&self, device: DeviceId, key: &str) -> Option<(u64, &Job)> {
        self.jobs.iter().find(|(_, j)| j.device == device && j.key == key).map(|(t, j)| (*t, j))
    }

    /// Starts bringing `key` over: its token and how to cancel it, or `None`
    /// when it's here already, on its way, or too many are being brought
    /// over on spec.
    fn begin(
        &mut self,
        device: DeviceId,
        item: &Item,
        prefetch: bool,
        exists: impl Fn(&Path) -> bool,
    ) -> Option<(u64, Arc<Notify>)> {
        if !prefetch {
            self.problem.clear();
        }
        if let Some(job) = self.jobs.values_mut().find(|j| j.device == device && j.key == item.key) {
            // Pressed while it was coming on spec: now it's wanted.
            job.prefetch &= prefetch;
            return None;
        }
        let at = (device, item.key.clone());
        if self.ready.get(&at).is_some_and(|p| exists(p.as_path())) {
            return None;
        }
        if prefetch && self.jobs.values().filter(|j| j.prefetch).count() >= PREFETCH_AT_ONCE {
            return None;
        }
        self.ready.remove(&at);
        self.failed.remove(&at);
        self.last_token += 1;
        let cancel = Arc::new(Notify::new());
        self.jobs.insert(
            self.last_token,
            Job {
                device,
                key: item.key.clone(),
                name: item.name.clone(),
                done: 0,
                total: item.size,
                prefetch,
                transfer: None,
                cancel: cancel.clone(),
            },
        );
        Some((self.last_token, cancel))
    }

    /// Job `token` ended: whether it was still wanted.
    fn finish(&mut self, token: u64, result: Result<PathBuf, String>) -> bool {
        let Some(job) = self.jobs.remove(&token) else { return false };
        let at = (job.device, job.key);
        match result {
            Ok(path) => {
                self.failed.remove(&at);
                self.ready.insert(at, path);
            }
            Err(why) => {
                // Only what the user pressed says why it didn't come.
                if !job.prefetch {
                    self.problem.clone_from(&why);
                }
                self.failed.insert(at, why);
            }
        }
        true
    }

    /// Takes the jobs of `device` (or all) off the list, for cancelling.
    fn stop(&mut self, device: Option<DeviceId>) -> Vec<Job> {
        let tokens: Vec<u64> =
            self.jobs.iter().filter(|(_, j)| device.is_none_or(|d| j.device == d)).map(|(t, _)| *t).collect();
        tokens.into_iter().filter_map(|t| self.jobs.remove(&t)).collect()
    }

    /// Job `token` has `done` of `total` bytes: whether QML should hear of
    /// it now (at most every [`PROGRESS_EVERY`]).
    fn progress(&mut self, token: u64, done: u64, total: u64, now: Instant) -> bool {
        let Some(job) = self.jobs.get_mut(&token) else { return false };
        job.done = done;
        if total > 0 {
            job.total = total;
        }
        if self.progress_told.is_some_and(|at| now.duration_since(at) < PROGRESS_EVERY) {
            return false;
        }
        self.progress_told = Some(now);
        true
    }

    fn state_of(&self, device: DeviceId, key: &str, exists: impl Fn(&Path) -> bool) -> ItemState {
        if let Some((_, job)) = self.job_of(device, key) {
            return ItemState::Getting { done: job.done, total: job.total };
        }
        let at = (device, key.to_owned());
        if self.ready.get(&at).is_some_and(|p| exists(p.as_path())) {
            return ItemState::Ready;
        }
        match self.failed.get(&at) {
            Some(why) => ItemState::Failed(why.clone()),
            None => ItemState::Idle,
        }
    }

    /// Files `device` just sent: listed first, and offered in its window's
    /// chip. Whether anything changed.
    fn remember_shared(&mut self, device: DeviceId, paths: &[PathBuf], now: Instant) -> bool {
        let Some(newest) = paths.first() else { return false };
        let list = self.shared.entry(device).or_default();
        list.retain(|p| !paths.contains(p));
        for path in paths.iter().rev() {
            list.insert(0, path.clone());
        }
        list.truncate(SHARED_KEPT);
        self.last_arrival += 1;
        self.arrivals.insert(device, (self.last_arrival, newest.clone(), now));
        true
    }

    /// Whether `path` is one of the files a phone just shared, compared as
    /// [`path_key`] does.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn is_shared(&self, path: &Path) -> bool {
        let wanted = path_key(path);
        !wanted.is_empty() && self.shared.values().flatten().any(|p| path_key(p) == wanted)
    }

    fn remember_ended(&mut self, transfer: &str) {
        if !self.ended.iter().any(|t| t == transfer) {
            self.ended.push_back(transfer.to_owned());
            while self.ended.len() > ENDED_KEPT {
                self.ended.pop_front();
            }
        }
    }

    /// `device` was unpaired: everything of it goes, its jobs returned for cancelling.
    fn forget(&mut self, device: DeviceId) -> Vec<Job> {
        self.ready.retain(|(d, _), _| *d != device);
        self.failed.retain(|(d, _), _| *d != device);
        self.shared.remove(&device);
        self.arrivals.remove(&device);
        if self.tray.as_ref().is_some_and(|t| t.window.device == device) {
            self.tray = None;
            self.generation = self.generation.wrapping_add(1);
        }
        self.stop(Some(device))
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

// ---- Telling QML ----

type Notifier = Box<dyn Fn() + Send>;
static NOTIFIER: Mutex<Option<Notifier>> = Mutex::new(None);
/// A system drag is under way (its own event loop runs): QML hears of
/// changes when it ends, not during it.
static DRAGGING: AtomicBool = AtomicBool::new(false);
static MISSED: AtomicBool = AtomicBool::new(false);

/// Sets what tells the `MirrorDrag` object to show the state again.
pub fn set_notifier(notify: impl Fn() + Send + 'static) {
    *NOTIFIER.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(notify));
}

fn changed() {
    if DRAGGING.load(Ordering::Acquire) {
        MISSED.store(true, Ordering::Release);
        return;
    }
    if let Some(notify) = NOTIFIER.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        notify();
    }
}

/// A system drag started (`true`) or ended.
pub fn set_dragging(on: bool) {
    DRAGGING.store(on, Ordering::Release);
    if !on && MISSED.swap(false, Ordering::AcqRel) {
        changed();
    }
}

// ---- What QML shows ----

/// What the tray and the windows' chips show.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    /// The window the tray is open in, or "".
    pub window: String,
    pub photos_status: Status,
    pub files_status: Status,
    /// `[{ key, name, size, video }]`, newest first.
    pub photos: Value,
    pub files: Value,
    /// Files the tray's phone sent lately, as `photos`.
    pub shared: Value,
    /// `{ key: file URL }`: the thumbnails here.
    pub thumbs: Value,
    /// `{ key: { state, progress, why } }` for items not idle: state
    /// "getting", "ready" or "failed"; progress 0 to 1, or -1 when not known.
    pub states: Value,
    /// `{ device: { key, name, thumb, serial } }`: each phone's file just
    /// shared, for its windows' chip.
    pub arrivals: Value,
    pub problem: String,
}

/// What blocks a section, from what the phone offers and both sides allow
/// (`None`: nothing).
fn blocked(feature: Option<FeatureState>) -> Option<Status> {
    match feature {
        Some(FeatureState::Available | FeatureState::Partial { .. }) => None,
        Some(FeatureState::Locked { .. }) => Some(Status::Off),
        Some(FeatureState::Unsupported { .. }) | None => Some(Status::Unsupported),
    }
}

/// The tray's phone: whether it's connected, and what blocks its photos and
/// its files.
fn gates(device: DeviceId) -> (bool, Option<Status>, Option<Status>) {
    core_host::host().hub.read(|s| {
        let online = s.device(&device).is_some_and(|d| matches!(d.link, LinkState::Online { .. }));
        let feature = |id: &str| s.matrices.get(&device).and_then(|m| m.state(id));
        // Photos come as an ordinary transfer, so files must be allowed too.
        let photos = blocked(feature("files.recent_photos")).or_else(|| blocked(feature("files.send")));
        (online, photos, blocked(feature("files.browse_phone")))
    })
}

/// A section's status: the phone's link and what it allows first, then how
/// its listing went.
fn section_status(online: bool, gate: Option<Status>, listing: Status) -> Status {
    if !online {
        Status::Offline
    } else if let Some(gate) = gate {
        gate
    } else {
        listing
    }
}

fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if bytes == 0 {
        String::new()
    } else if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn rows(items: &[Item]) -> Value {
    Value::Array(
        items
            .iter()
            .map(|i| json!({ "key": i.key, "name": i.name, "size": size_text(i.size), "video": i.video }))
            .collect(),
    )
}

/// Pictures a QML `Image` shows as their own thumbnail.
fn is_picture(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp")
    })
}

fn shared_item(path: &Path) -> Item {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let size = std::fs::metadata(path).map(|m| if m.is_file() { m.len() } else { 0 }).unwrap_or(0);
    Item { key: key_of(Kind::Shared, &path.to_string_lossy()), name, size, video: false }
}

fn state_json(item: &ItemState) -> Option<Value> {
    Some(match item {
        ItemState::Idle => return None,
        ItemState::Getting { done, total } => {
            let progress = if *total > 0 { (*done as f64 / *total as f64).clamp(0.0, 1.0) } else { -1.0 };
            json!({ "state": "getting", "progress": progress, "why": "" })
        }
        ItemState::Ready => json!({ "state": "ready", "progress": 1.0, "why": "" }),
        ItemState::Failed(why) => json!({ "state": "failed", "progress": 0.0, "why": why }),
    })
}

pub fn view() -> View {
    let device = state(|s| s.tray.as_ref().map(|t| t.window.device));
    let gated = device.map(gates);
    let exists = |p: &Path| p.exists();
    state(|s| {
        let now = Instant::now();
        let mut arrivals = Map::new();
        for (device, (serial, path, at)) in &s.arrivals {
            if now.duration_since(*at) > ARRIVAL_FRESH || !path.exists() {
                continue;
            }
            let item = shared_item(path);
            let thumb = if is_picture(path) { crate::icons::file_url(path) } else { String::new() };
            arrivals.insert(
                device.to_string(),
                json!({ "key": item.key, "name": item.name, "thumb": thumb, "serial": serial }),
            );
        }
        let Some((tray, (online, photos_gate, files_gate))) = s.tray.as_ref().zip(gated) else {
            return View {
                window: String::new(),
                photos_status: Status::Idle,
                files_status: Status::Idle,
                photos: Value::Array(Vec::new()),
                files: Value::Array(Vec::new()),
                shared: Value::Array(Vec::new()),
                thumbs: Value::Object(Map::new()),
                states: Value::Object(Map::new()),
                arrivals: Value::Object(arrivals),
                problem: String::new(),
            };
        };
        let device = tray.window.device;
        let shared: Vec<Item> = s
            .shared
            .get(&device)
            .map(|paths| paths.iter().filter(|p| p.exists()).map(|p| shared_item(p)).collect())
            .unwrap_or_default();
        let mut thumbs = Map::new();
        for item in &tray.photos.items {
            if let Some((_, id)) = parse_key(&item.key)
                && tray.thumbs.contains(id)
            {
                thumbs
                    .insert(item.key.clone(), crate::icons::file_url(&photos::thumb_path(device, id)).into());
            }
        }
        for item in &shared {
            if let Some((_, path)) = parse_key(&item.key)
                && is_picture(Path::new(path))
            {
                thumbs.insert(item.key.clone(), crate::icons::file_url(Path::new(path)).into());
            }
        }
        let mut states = Map::new();
        for item in tray.photos.items.iter().chain(&tray.files.items) {
            if let Some(json) = state_json(&s.state_of(device, &item.key, exists)) {
                states.insert(item.key.clone(), json);
            }
        }
        View {
            window: tray.window.key(),
            photos_status: section_status(online, photos_gate, tray.photos.status),
            files_status: section_status(online, files_gate, tray.files.status),
            photos: rows(&tray.photos.items),
            files: rows(&tray.files.items),
            shared: rows(&shared),
            thumbs: Value::Object(thumbs),
            states: Value::Object(states),
            arrivals: Value::Object(arrivals),
            problem: s.problem.clone(),
        }
    })
}

fn why(error: &Error) -> String {
    match error {
        Error::Denied => tr!(
            "MirrorDrag",
            "The phone doesn't share that with this PC. Allow it in NectarLink on the phone."
        ),
        Error::PhoneAway => tr!("MirrorDrag", "The phone is away from this PC."),
        Error::Offline | Error::NotPaired | Error::Timeout => tr!("MirrorDrag", "The phone isn't connected."),
        Error::NotFound => tr!("MirrorDrag", "That file is gone from the phone."),
        Error::Io(_) => not_kept(),
        _ => tr!("MirrorDrag", "The phone couldn't send that file."),
    }
}

fn not_kept() -> String {
    tr!("MirrorDrag", "That file couldn't be kept on this PC.")
}

// ---- The tray ----

/// Opens the tray in mirror window `key`: its phone's latest photos and
/// files are listed (the ones it allows), and what's on its way for
/// another window is cancelled.
pub fn open(key: &str) {
    let Some(window) = Window::parse(key) else { return };
    let stopped = state(|s| {
        let stopped =
            if s.tray.as_ref().is_some_and(|t| t.window != window) { s.stop(None) } else { Vec::new() };
        s.generation = s.generation.wrapping_add(1);
        s.tray = Some(Tray {
            window,
            generation: s.generation,
            photos: Listing::default(),
            files: Listing::default(),
            thumbs: HashSet::new(),
        });
        s.problem.clear();
        stopped
    });
    cancel(stopped);
    prune_soon();
    load();
    changed();
}

/// The tray in window `key` closed (or its window did): what's on its way
/// is cancelled; what's here stays for a while, ready for the next drag.
pub fn close(key: &str) {
    let stopped = state(|s| {
        if s.tray.as_ref().is_none_or(|t| t.window.key() != key) {
            return None;
        }
        s.tray = None;
        s.generation = s.generation.wrapping_add(1);
        s.problem.clear();
        Some(s.stop(None))
    });
    if let Some(stopped) = stopped {
        cancel(stopped);
        changed();
    }
}

/// Lists what isn't listed yet (or failed to), as the phone allows.
pub fn load() {
    let Some(device) = state(|s| s.tray.as_ref().map(|t| t.window.device)) else { return };
    let (online, photos_gate, files_gate) = gates(device);
    if !online {
        return;
    }
    if photos_gate.is_none() {
        load_photos();
    }
    if files_gate.is_none() {
        load_files();
    }
}

fn photos_of(tray: &mut Tray) -> &mut Listing {
    &mut tray.photos
}

fn files_of(tray: &mut Tray) -> &mut Listing {
    &mut tray.files
}

/// The tray's phone and generation, if `listing` should be (re)loaded; it's
/// marked loading.
fn begin_listing(pick: fn(&mut Tray) -> &mut Listing) -> Option<(DeviceId, u64)> {
    state(|s| {
        let tray = s.tray.as_mut()?;
        let (device, generation) = (tray.window.device, tray.generation);
        let listing = pick(tray);
        if matches!(listing.status, Status::Loading | Status::Ready) {
            return None;
        }
        listing.status = Status::Loading;
        Some((device, generation))
    })
}

fn load_photos() {
    let Some((device, generation)) = begin_listing(photos_of) else { return };
    let Some(node) = core_host::node() else {
        listed(generation, photos_of, Err(Error::Offline));
        return;
    };
    core_host::spawn(async move {
        let result = node.photo_list(device, None, None, PHOTOS_LISTED).await;
        let ids: Vec<String> =
            result.as_ref().map(|page| page.iter().map(|p| p.id.clone()).collect()).unwrap_or_default();
        if !listed(generation, photos_of, result.map(|page| photo_items(&page))) {
            return;
        }
        fetch_thumbs(&node, device, generation, ids).await;
    });
}

fn photo_items(page: &[PhotoItem]) -> Vec<Item> {
    page.iter()
        .map(|p| Item {
            key: key_of(Kind::Photo, &p.id),
            name: p.name.clone(),
            size: p.size,
            video: p.duration.is_some(),
        })
        .collect()
}

fn load_files() {
    let Some((device, generation)) = begin_listing(files_of) else { return };
    let Some(node) = core_host::node() else {
        listed(generation, files_of, Err(Error::Offline));
        return;
    };
    core_host::spawn(async move {
        let result = match node.storage_list(device, DOWNLOADS).await {
            // A phone without a Download folder has nothing in it.
            Err(Error::NotFound) => Ok(Vec::new()),
            other => other,
        };
        listed(generation, files_of, result.map(|entries| file_items(DOWNLOADS, entries)));
    });
}

/// The newest files of `folder` (not its folders, nor hidden or unfinished
/// ones), newest first.
fn file_items(folder: &str, mut entries: Vec<StorageEntry>) -> Vec<Item> {
    entries.retain(|e| !e.is_dir && !e.name.starts_with('.'));
    entries.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
    entries
        .into_iter()
        .take(FILES_LISTED)
        .map(|e| Item {
            key: key_of(Kind::File, &format!("{folder}/{}", e.name)),
            name: e.name,
            size: e.size,
            video: false,
        })
        .collect()
}

/// A listing came: whether it's still the tray's.
fn listed(generation: u64, pick: fn(&mut Tray) -> &mut Listing, result: Result<Vec<Item>, Error>) -> bool {
    let applied = state(|s| {
        let Some(tray) = s.tray.as_mut().filter(|t| t.generation == generation) else { return false };
        let listing = pick(tray);
        match result {
            Ok(items) => {
                listing.items = items;
                listing.status = Status::Ready;
            }
            Err(e) => {
                tracing::debug!(error = %e, "can't list the phone's files for the mirror tray");
                listing.status = Status::of(&e);
            }
        }
        true
    });
    if applied {
        changed();
    }
    applied
}

/// Brings the thumbnails not on disk yet, a batch at a time.
async fn fetch_thumbs(node: &Node, device: DeviceId, generation: u64, ids: Vec<String>) {
    let (here, missing): (Vec<String>, Vec<String>) =
        ids.into_iter().partition(|id| photos::thumb_path(device, id).exists());
    let current = state(|s| match s.tray.as_mut().filter(|t| t.generation == generation) {
        Some(tray) => {
            tray.thumbs.extend(here);
            true
        }
        None => false,
    });
    if !current {
        return;
    }
    changed();
    for batch in missing.chunks(THUMB_BATCH) {
        if state(|s| s.tray.as_ref().is_none_or(|t| t.generation != generation)) {
            return;
        }
        let thumbs = match node.photo_thumbs(device, batch.to_vec()).await {
            Ok(thumbs) => thumbs,
            Err(e) => {
                tracing::debug!(error = %e, "can't fetch thumbnails for the mirror tray");
                return;
            }
        };
        let saved: Vec<String> = thumbs
            .into_iter()
            .filter(|t| photos::write_thumb(device, &t.id, &t.data).is_some())
            .map(|t| t.id)
            .collect();
        state(|s| {
            if let Some(tray) = s.tray.as_mut().filter(|t| t.generation == generation) {
                tray.thumbs.extend(saved);
            }
        });
        changed();
    }
}

// ---- Bringing an item over ----

fn relayed(device: DeviceId) -> bool {
    core_host::host().hub.read(|s| {
        s.device(&device)
            .is_some_and(|d| matches!(d.link, LinkState::Online { path: ConnectionPath::Relay, .. }))
    })
}

/// Starts bringing tray item `key` over, so it can be dragged: when it's
/// pressed, or (`prefetch`) when the pointer rests on it, which brings only
/// small files, and none over Away mode.
pub fn prepare(key: &str, prefetch: bool) {
    let Some((device, item)) = state(|s| {
        let tray = s.tray.as_ref()?;
        let item = tray.photos.items.iter().chain(&tray.files.items).find(|i| i.key == key)?.clone();
        Some((tray.window.device, item))
    }) else {
        return;
    };
    if prefetch && (item.size == 0 || item.size > PREFETCH_MAX || relayed(device)) {
        return;
    }
    let Some((kind, id)) = parse_key(&item.key).map(|(k, id)| (k, id.to_owned())) else { return };
    let begun = state(|s| s.begin(device, &item, prefetch, Path::exists));
    changed();
    let Some((token, cancel)) = begun else { return };
    let Some(node) = core_host::node() else {
        finished(token, Err(why(&Error::Offline)));
        return;
    };
    match kind {
        Kind::Photo => fetch_photo(node, device, token, id, item.name),
        Kind::File => fetch_file(node, device, token, id, item.name, cancel),
        Kind::Shared => {}
    }
}

/// Stops bringing tray item `key` over.
pub fn cancel_item(key: &str) {
    let stopped = state(|s| {
        let device = s.tray.as_ref()?.window.device;
        let (token, _) = s.job_of(device, key)?;
        s.jobs.remove(&token)
    });
    if let Some(job) = stopped {
        cancel(vec![job]);
        changed();
    }
}

/// Cancels jobs taken off the list: a file's read stops, a photo's transfer
/// is cancelled (what arrives anyway is deleted, see [`photo_arrived`]).
fn cancel(jobs: Vec<Job>) {
    let node = core_host::node();
    for job in jobs {
        job.cancel.notify_one();
        if let (Some(node), Some(transfer)) = (node.as_ref(), job.transfer.as_deref()) {
            node.cancel_transfer(transfer);
        }
    }
}

/// An item's own folder in the staging area: `<root>/<device>/<token>`.
fn staging_dir(root: &Path, device: DeviceId, token: u64) -> PathBuf {
    root.join(device.to_string()).join(token.to_string())
}

fn staging_root() -> PathBuf {
    staging_root_at(&core_host::host().data_dir)
}

fn staging_root_at(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("mirror-drag")
}

/// Whether `path` is a file a mirror window offers to drag onto the PC: one
/// staged here for the drag, or one a phone just shared (its **Just shared**
/// tiles and chip), or one the phone's Files view brought over to drag
/// (#1389). The screen-edge drop (#754) leaves these alone, so a file
/// dragged out of a mirror window and let go over its pill isn't sent
/// straight back to the phone it came from.
#[cfg(windows)]
pub fn is_offered(path: &Path) -> bool {
    core_host::try_host().is_some_and(|host| {
        is_staged_under(&staging_root_at(&host.data_dir), path)
            || is_staged_under(&crate::phone_files::drag_root_at(&host.data_dir), path)
    }) || state(|s| s.is_shared(path))
}

/// `p` as paths are compared here. On Windows, without case and with either
/// slash, and a `\\?\` prefix is ignored, since a dropped path can come in any
/// of those spellings.
#[cfg_attr(not(windows), allow(dead_code))]
fn path_key(p: &Path) -> String {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let s = if cfg!(windows) { s.replace('/', "\\").to_lowercase() } else { s.to_owned() };
    s.trim_end_matches(std::path::MAIN_SEPARATOR).to_owned()
}

/// Whether `path` is inside `root` (not `root` itself), compared as
/// [`path_key`] does.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_staged_under(root: &Path, path: &Path) -> bool {
    let (root, path) = (path_key(root), path_key(path));
    !root.is_empty()
        && path.len() > root.len() + 1
        && path.starts_with(&root)
        && path[root.len()..].starts_with(std::path::MAIN_SEPARATOR)
}

/// The name a staged file takes: the phone's, made safe for this PC, with
/// `ext` (the file's, as it came) when the phone's name has none.
fn staged_name(name: &str, ext: Option<&str>) -> String {
    let safe = photos::safe_file_name(name);
    let safe = if safe.is_empty() { "file".to_owned() } else { safe };
    match ext.filter(|e| !e.is_empty()) {
        Some(ext) if Path::new(&safe).extension().is_none() => format!("{safe}.{ext}"),
        _ => safe,
    }
}

/// Puts `src` (a file the gallery or a transfer brought) in the item's
/// staging folder under its own name: moved when `take`, else linked or copied.
fn stage(src: &Path, dir: &Path, name: &str, take: bool) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let dst = dir.join(staged_name(name, src.extension().and_then(|e| e.to_str())));
    let _ = std::fs::remove_file(&dst);
    if take {
        photos::move_or_copy(src, &dst)?;
    } else if std::fs::hard_link(src, &dst).is_err() {
        std::fs::copy(src, &dst)?;
    }
    Ok(dst)
}

/// Deletes a staged file and its folder, when it is one.
fn remove_staged(root: &Path, path: &Path) {
    if let Some(dir) = path.parent().filter(|d| d.starts_with(root) && *d != root) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Job `token` ended; what came for a job no longer wanted is deleted.
fn finished(token: u64, result: Result<PathBuf, String>) {
    let staged = result.as_ref().ok().cloned();
    let wanted = state(|s| s.finish(token, result));
    if !wanted && let Some(path) = staged {
        remove_staged(&staging_root(), &path);
    }
    changed();
}

fn fetch_photo(node: Node, device: DeviceId, token: u64, id: String, name: String) {
    core_host::spawn(async move {
        // The gallery brought it over already: no need to ask again.
        let cached = {
            let id = id.clone();
            tokio::task::spawn_blocking(move || photos::cached_full(device, &id)).await.ok().flatten()
        };
        if let Some(src) = cached {
            let dir = staging_dir(&staging_root(), device, token);
            let staged = tokio::task::spawn_blocking(move || stage(&src, &dir, &name, false)).await;
            let result = match staged {
                Ok(Ok(path)) => Ok(path),
                _ => Err(not_kept()),
            };
            finished(token, result);
            return;
        }
        match node.fetch_photo(device, id).await {
            Ok(transfer) => {
                let (wanted, ended) = state(|s| {
                    let ended = s.ended.iter().any(|t| *t == transfer);
                    match s.jobs.get_mut(&token) {
                        Some(job) => {
                            job.transfer = Some(transfer.clone());
                            (true, ended)
                        }
                        None => (false, ended),
                    }
                });
                if ended {
                    finished(token, Err(why(&Error::Internal(String::new()))));
                    return;
                }
                // Cancelled while the phone answered.
                if !wanted {
                    node.cancel_transfer(&transfer);
                }
                // The transfer's end comes back as `photo_arrived` or `photo_failed`.
                photos::drag_requested(transfer, token);
            }
            Err(e) => {
                tracing::debug!(error = %e, "can't fetch the photo to drag out");
                finished(token, Err(why(&e)));
            }
        }
    });
}

/// The photo job `token` asked for came (to `received`, in the folder for
/// received files): it moves to its staging folder, or goes when it's no
/// longer wanted.
pub(crate) fn photo_arrived(token: u64, received: PathBuf) {
    let job = state(|s| s.jobs.get(&token).map(|j| (j.device, j.name.clone())));
    core_host::spawn(async move {
        let Some((device, name)) = job else {
            let _ = tokio::fs::remove_file(&received).await;
            return;
        };
        let dir = staging_dir(&staging_root(), device, token);
        let staged = tokio::task::spawn_blocking(move || {
            let staged = stage(&received, &dir, &name, true);
            if staged.is_err() {
                let _ = std::fs::remove_file(&received);
            }
            staged
        })
        .await;
        match staged {
            Ok(Ok(path)) => finished(token, Ok(path)),
            _ => finished(token, Err(not_kept())),
        }
    });
}

/// The photo job `token` asked for didn't come.
pub(crate) fn photo_failed(token: u64) {
    finished(token, Err(why(&Error::Internal(String::new()))));
}

fn fetch_file(node: Node, device: DeviceId, token: u64, path: String, name: String, cancel: Arc<Notify>) {
    core_host::spawn(async move {
        let dir = staging_dir(&staging_root(), device, token);
        let dest = dir.join(staged_name(&name, None));
        match read_to_file(&node, device, path, &dir, &dest, token, &cancel).await {
            Ok(true) => finished(token, Ok(dest)),
            Ok(false) => {
                let _ = tokio::fs::remove_dir_all(&dir).await;
            }
            Err(e) => {
                tracing::debug!(error = %e, "can't read the file to drag out");
                let _ = tokio::fs::remove_dir_all(&dir).await;
                finished(token, Err(why(&e)));
            }
        }
    });
}

/// Writes the phone's file `remote` to `dest` (through a partial file in
/// `dir`, so nothing reads it half-written): `false` when it was cancelled.
async fn read_to_file(
    node: &Node,
    device: DeviceId,
    remote: String,
    dir: &Path,
    dest: &Path,
    token: u64,
    cancel: &Notify,
) -> Result<bool, Error> {
    use tokio::io::AsyncWriteExt;

    let (meta, mut recv) = tokio::select! {
        opened = node.storage_read_stream(device, remote, 0, None) => opened?,
        _ = cancel.notified() => return Ok(false),
    };
    tokio::fs::create_dir_all(dir).await?;
    let partial = dir.join(".partial");
    let mut file = tokio::fs::File::create(&partial).await?;
    let mut written = 0u64;
    progress(token, 0, meta.length);
    loop {
        let read = tokio::select! {
            read = tokio::time::timeout(STREAM_TIMEOUT, recv.read_chunk(STREAM_CHUNK)) => read,
            _ = cancel.notified() => return Ok(false),
        };
        let chunk = match read {
            Ok(chunk) => chunk.map_err(|e| Error::Network(e.to_string()))?,
            Err(_) => return Err(Error::Timeout),
        };
        let Some(chunk) = chunk else { break };
        written += chunk.len() as u64;
        if written > meta.length {
            return Err(Error::Protocol("more bytes than announced".into()));
        }
        file.write_all(&chunk).await?;
        progress(token, written, meta.length);
    }
    if written != meta.length {
        return Err(Error::Network("the file came in part".into()));
    }
    file.flush().await?;
    drop(file);
    tokio::fs::rename(&partial, dest).await?;
    Ok(true)
}

fn progress(token: u64, done: u64, total: u64) {
    if state(|s| s.progress(token, done, total, Instant::now())) {
        changed();
    }
}

// ---- Dragging ----

/// The file to drag for `key`: a tray item that's here, or a file the phone
/// just shared.
pub fn drag_path(key: &str) -> Option<PathBuf> {
    let (kind, id) = parse_key(key)?;
    state(|s| -> Option<PathBuf> {
        match kind {
            Kind::Shared => {
                let path = PathBuf::from(id);
                s.shared.values().any(|paths| paths.contains(&path)).then_some(path)
            }
            Kind::Photo | Kind::File => {
                let device = s.tray.as_ref()?.window.device;
                s.ready.get(&(device, key.to_owned())).cloned()
            }
        }
    })
    .filter(|p| p.exists())
}

/// The chip for `device`'s file just shared was dragged or closed.
pub fn dismiss_arrival(device: DeviceId) {
    if state(|s| s.arrivals.remove(&device).is_some()) {
        changed();
    }
}

// ---- Events ----

pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::Transfer(t) => on_transfer(t),
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } => {
            let stopped = state(|s| s.stop(Some(*device)));
            cancel(stopped);
            changed();
        }
        NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } => {
            let retry = state(|s| {
                let tray = s.tray.as_mut().filter(|t| t.window.device == *device)?;
                for listing in [&mut tray.photos, &mut tray.files] {
                    if listing.status != Status::Ready {
                        listing.status = Status::Idle;
                    }
                }
                Some(())
            });
            if retry.is_some() {
                load();
                changed();
            }
        }
        NodeEvent::Capabilities(matrix) => {
            if state(|s| s.tray.as_ref().is_some_and(|t| t.window.device == matrix.device)) {
                load();
                changed();
            }
        }
        NodeEvent::DeviceRemoved(device) => {
            let stopped = state(|s| s.forget(*device));
            cancel(stopped);
            let dir = staging_root().join(device.to_string());
            let _ = std::thread::Builder::new().name("mirror-drag-forget".into()).spawn(move || {
                let _ = std::fs::remove_dir_all(dir);
            });
            changed();
        }
        _ => {}
    }
}

fn on_transfer(t: &Transfer) {
    if t.direction != Direction::Incoming {
        return;
    }
    // A photo on its way for a drag: how far along.
    let token =
        state(|s| s.jobs.iter().find(|(_, j)| j.transfer.as_deref() == Some(t.id.as_str())).map(|(k, _)| *k));
    if let Some(token) = token
        && matches!(t.state, TransferState::Running | TransferState::Waiting)
    {
        progress(token, t.done, t.total);
        return;
    }
    match &t.state {
        TransferState::Failed(_) | TransferState::Cancelled => state(|s| s.remember_ended(&t.id)),
        TransferState::Done { saved } => shared(t, saved),
        _ => {}
    }
}

/// Files a phone sent while one of its windows is showing: offered for
/// dragging. Not the ones the PC asked for (photos, backups, recordings).
fn shared(t: &Transfer, saved: &[PathBuf]) {
    if t.recording || photos::handles(&t.id) || crate::photo_backup::claims(t) {
        return;
    }
    // A photo asked for here whose transfer the phone hasn't named yet.
    let ours = state(|s| {
        s.jobs
            .values()
            .any(|j| j.device == t.device && j.transfer.is_none() && t.names.first() == Some(&j.name))
    });
    if ours {
        return;
    }
    let mirrored =
        mirror::windows().iter().any(|(w, shown)| w.device == t.device && shown.phase == Phase::Showing);
    if !mirrored {
        return;
    }
    let paths: Vec<PathBuf> = saved.iter().filter(|p| p.exists()).cloned().collect();
    if state(|s| s.remember_shared(t.device, &paths, Instant::now())) {
        changed();
    }
}

// ---- Staging area upkeep ----

/// Deletes staged files older than `keep`, then the oldest beyond `budget`
/// bytes, except the item folders in `busy` (on their way).
fn prune(root: &Path, now: SystemTime, keep: Duration, budget: u64, busy: &HashSet<PathBuf>) {
    let mut staged: Vec<(PathBuf, SystemTime, u64)> = Vec::new();
    for device_dir in std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()) {
        for item_dir in std::fs::read_dir(&device_dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if busy.contains(&item_dir) {
                continue;
            }
            let files: Vec<std::fs::Metadata> = std::fs::read_dir(&item_dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.metadata().ok())
                .collect();
            let modified = files
                .iter()
                .filter_map(|m| m.modified().ok())
                .max()
                .or_else(|| std::fs::metadata(&item_dir).and_then(|m| m.modified()).ok())
                .unwrap_or(now);
            let size = files.iter().map(std::fs::Metadata::len).sum();
            staged.push((item_dir, modified, size));
        }
    }
    staged.sort_by_key(|&(_, modified, _)| std::cmp::Reverse(modified));
    let busy_size: u64 = busy.iter().map(|d| dir_size(d)).sum();
    let mut total = busy_size;
    for (dir, modified, size) in staged {
        let old = now.duration_since(modified).unwrap_or_default() > keep;
        if old || total + size > budget {
            let _ = std::fs::remove_dir_all(&dir);
        } else {
            total += size;
        }
    }
    for device_dir in std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()) {
        // Only an empty one goes.
        let _ = std::fs::remove_dir(device_dir);
    }
}

fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// Tidies the staging area off the Qt thread, sparing what's on its way.
fn prune_soon() {
    let root = staging_root();
    let busy: HashSet<PathBuf> =
        state(|s| s.jobs.iter().map(|(t, j)| staging_dir(&root, j.device, *t)).collect());
    let _ = std::thread::Builder::new().name("mirror-drag-prune".into()).spawn(move || {
        prune(&root, SystemTime::now(), KEEP_STAGED, STAGED_BUDGET, &busy);
    });
}

/// Removes what drags left in `data_dir` (at start, before the core runs).
pub fn clean_up_at(data_dir: &Path) {
    let _ = std::fs::remove_dir_all(staging_root_at(data_dir));
}

/// Removes what drags left (at quit).
pub fn clean_up() {
    clean_up_at(&core_host::host().data_dir);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(n: u8) -> DeviceId {
        DeviceId([n; 32])
    }

    fn item(key: &str, size: u64) -> Item {
        Item { key: key.into(), name: "IMG_1.jpg".into(), size, video: false }
    }

    fn entry(name: &str, modified: i64, is_dir: bool) -> StorageEntry {
        StorageEntry { name: name.into(), size: 10, modified, is_dir }
    }

    #[test]
    fn keys_say_what_they_name() {
        assert_eq!(key_of(Kind::Photo, "media:7"), "photo:media:7");
        assert_eq!(parse_key("photo:media:7"), Some((Kind::Photo, "media:7")));
        assert_eq!(parse_key("file:Download/a b.pdf"), Some((Kind::File, "Download/a b.pdf")));
        assert_eq!(
            parse_key("shared:C:/Users/me/Downloads/x.zip"),
            Some((Kind::Shared, "C:/Users/me/Downloads/x.zip"))
        );
        assert_eq!(parse_key("photo:"), None, "an empty ID names nothing");
        assert_eq!(parse_key("other:1"), None);
    }

    #[test]
    fn a_pressed_item_comes_once_and_a_late_answer_is_dropped() {
        let mut s = State::default();
        let d = device(1);
        let photo = item("photo:1", 100);
        let (token, _) = s.begin(d, &photo, false, |_| true).expect("begun");
        assert!(s.begin(d, &photo, false, |_| true).is_none(), "it's on its way already");
        assert_eq!(s.state_of(d, "photo:1", |_| true), ItemState::Getting { done: 0, total: 100 });

        let path = PathBuf::from("staged/IMG_1.jpg");
        assert!(s.finish(token, Ok(path.clone())));
        assert!(!s.finish(token, Ok(path.clone())), "an answer counts once");
        assert_eq!(s.state_of(d, "photo:1", |_| true), ItemState::Ready);
        assert_eq!(s.ready[&(d, "photo:1".to_owned())], path);
        assert!(s.begin(d, &photo, false, |_| true).is_none(), "here already: dragged as it is");

        // The staged file went (an hour on): it comes again.
        assert_eq!(s.state_of(d, "photo:1", |_| false), ItemState::Idle);
        assert!(s.begin(d, &photo, false, |_| false).is_some());
    }

    #[test]
    fn a_cancelled_item_leaves_nothing_and_its_answer_is_ignored() {
        let mut s = State::default();
        let d = device(1);
        let (token, _) = s.begin(d, &item("file:Download/a.pdf", 10), false, |_| true).unwrap();
        let stopped = s.stop(None);
        assert_eq!(stopped.len(), 1);
        assert_eq!(stopped[0].key, "file:Download/a.pdf");
        assert!(!s.finish(token, Ok(PathBuf::from("x"))), "what comes after is deleted");
        assert_eq!(s.state_of(d, "file:Download/a.pdf", |_| true), ItemState::Idle);
        assert!(s.problem.is_empty());
    }

    #[test]
    fn stopping_one_phone_leaves_the_other_ones_jobs() {
        let mut s = State::default();
        s.begin(device(1), &item("photo:1", 1), false, |_| true).unwrap();
        s.begin(device(2), &item("photo:1", 1), false, |_| true).unwrap();
        let stopped = s.stop(Some(device(1)));
        assert_eq!(stopped.len(), 1);
        assert_eq!(stopped[0].device, device(1));
        assert!(s.job_of(device(2), "photo:1").is_some());
    }

    #[test]
    fn only_a_pressed_item_says_why_it_failed() {
        let mut s = State::default();
        let d = device(1);
        let (spec, _) = s.begin(d, &item("photo:1", 1), true, |_| true).unwrap();
        s.finish(spec, Err("no".into()));
        assert!(s.problem.is_empty(), "resting the pointer on it asked for nothing");
        assert_eq!(s.state_of(d, "photo:1", |_| true), ItemState::Failed("no".into()));

        let (pressed, _) = s.begin(d, &item("photo:1", 1), false, |_| true).unwrap();
        assert_eq!(
            s.state_of(d, "photo:1", |_| true),
            ItemState::Getting { done: 0, total: 1 },
            "it tries again"
        );
        s.finish(pressed, Err("no".into()));
        assert_eq!(s.problem, "no");
        s.begin(d, &item("photo:2", 1), false, |_| true).unwrap();
        assert!(s.problem.is_empty(), "the next press starts afresh");
    }

    #[test]
    fn pressing_an_item_coming_on_spec_makes_it_wanted() {
        let mut s = State::default();
        let d = device(1);
        let (token, _) = s.begin(d, &item("photo:1", 1), true, |_| true).unwrap();
        assert!(s.begin(d, &item("photo:1", 1), false, |_| true).is_none());
        s.finish(token, Err("no".into()));
        assert_eq!(s.problem, "no", "pressed, so it says why");
    }

    #[test]
    fn few_items_come_on_spec_at_once() {
        let mut s = State::default();
        let d = device(1);
        for i in 0..PREFETCH_AT_ONCE {
            assert!(s.begin(d, &item(&format!("photo:{i}"), 1), true, |_| true).is_some());
        }
        assert!(
            s.begin(d, &item("photo:x", 1), true, |_| true).is_none(),
            "sweeping across the tray brings no more"
        );
        assert!(s.begin(d, &item("photo:x", 1), false, |_| true).is_some(), "a press always does");
    }

    #[test]
    fn progress_reaches_qml_at_a_steady_pace() {
        let mut s = State::default();
        let (token, _) = s.begin(device(1), &item("file:Download/a", 0), false, |_| true).unwrap();
        let start = Instant::now();
        assert!(s.progress(token, 10, 100, start));
        assert!(!s.progress(token, 20, 100, start + Duration::from_millis(10)), "too soon");
        assert_eq!(
            s.state_of(device(1), "file:Download/a", |_| true),
            ItemState::Getting { done: 20, total: 100 }
        );
        assert!(s.progress(token, 30, 100, start + PROGRESS_EVERY + Duration::from_millis(1)));
        assert!(!s.progress(token + 1, 1, 1, start + Duration::from_secs(5)), "no such job");
    }

    #[test]
    fn states_say_how_far_along_an_item_is() {
        let getting = state_json(&ItemState::Getting { done: 25, total: 100 }).unwrap();
        assert_eq!(getting["state"], "getting");
        assert_eq!(getting["progress"], 0.25);
        assert_eq!(state_json(&ItemState::Getting { done: 5, total: 0 }).unwrap()["progress"], -1.0);
        assert_eq!(state_json(&ItemState::Ready).unwrap()["state"], "ready");
        let failed = state_json(&ItemState::Failed("gone".into())).unwrap();
        assert_eq!((failed["state"].as_str(), failed["why"].as_str()), (Some("failed"), Some("gone")));
        assert_eq!(state_json(&ItemState::Idle), None, "idle items aren't listed");
    }

    #[test]
    fn shared_files_come_first_and_the_newest_shows_in_the_chip() {
        let mut s = State::default();
        let d = device(1);
        let now = Instant::now();
        assert!(!s.remember_shared(d, &[], now), "nothing shared");
        let (a, b, c) = (PathBuf::from("a.jpg"), PathBuf::from("b.pdf"), PathBuf::from("c.zip"));
        assert!(s.remember_shared(d, std::slice::from_ref(&a), now));
        let first = s.arrivals[&d].0;
        assert!(s.remember_shared(d, &[b.clone(), c.clone()], now));
        assert_eq!(s.shared[&d], [b.clone(), c.clone(), a.clone()]);
        assert_eq!(s.arrivals[&d].1, b, "the chip offers the first of the newest");
        assert!(s.arrivals[&d].0 > first, "a new chip each time");
        // Sent again: moved to the front, not listed twice.
        s.remember_shared(d, std::slice::from_ref(&a), now);
        assert_eq!(s.shared[&d], [a, b, c]);
        for i in 0..SHARED_KEPT + 3 {
            s.remember_shared(d, &[PathBuf::from(format!("{i}"))], now);
        }
        assert_eq!(s.shared[&d].len(), SHARED_KEPT);
    }

    #[test]
    fn unpairing_a_phone_forgets_it() {
        let mut s = State::default();
        let (d, other) = (device(1), device(2));
        s.remember_shared(d, &[PathBuf::from("a")], Instant::now());
        s.remember_shared(other, &[PathBuf::from("b")], Instant::now());
        s.ready.insert((d, "photo:1".into()), PathBuf::from("x"));
        s.failed.insert((d, "photo:2".into()), "no".into());
        s.begin(d, &item("photo:3", 1), false, |_| true).unwrap();
        s.tray = Some(Tray {
            window: Window::screen(d),
            generation: 1,
            photos: Listing::default(),
            files: Listing::default(),
            thumbs: HashSet::new(),
        });
        let stopped = s.forget(d);
        assert_eq!(stopped.len(), 1);
        assert!(s.tray.is_none(), "its tray closes");
        assert!(s.ready.is_empty() && s.failed.is_empty() && !s.shared.contains_key(&d));
        assert!(!s.arrivals.contains_key(&d));
        assert!(s.shared.contains_key(&other), "the other phone's stay");
    }

    #[test]
    fn ended_transfers_are_remembered_a_while() {
        let mut s = State::default();
        s.remember_ended("t1");
        s.remember_ended("t1");
        assert_eq!(s.ended.len(), 1);
        for i in 0..ENDED_KEPT + 5 {
            s.remember_ended(&format!("x{i}"));
        }
        assert_eq!(s.ended.len(), ENDED_KEPT);
        assert!(!s.ended.contains(&"t1".to_owned()), "the oldest go");
    }

    #[test]
    fn downloads_lists_the_newest_files_only() {
        let items = file_items(
            "Download",
            vec![
                entry("old.pdf", 1, false),
                entry("Nectarlink", 9, true),
                entry(".pending-123-video.mp4", 8, false),
                entry("new.zip", 5, false),
            ],
        );
        let keys: Vec<&str> = items.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, ["file:Download/new.zip", "file:Download/old.pdf"]);
        assert_eq!(items[0].name, "new.zip");
        let many: Vec<StorageEntry> =
            (0..FILES_LISTED as i64 + 5).map(|i| entry(&format!("{i}.txt"), i, false)).collect();
        let items = file_items("Download", many);
        assert_eq!(items.len(), FILES_LISTED);
        assert_eq!(items[0].name, format!("{}.txt", FILES_LISTED + 4));
    }

    #[test]
    fn photos_say_which_are_videos() {
        let page = vec![
            PhotoItem {
                id: "1".into(),
                name: "IMG.jpg".into(),
                date: 2,
                size: 5,
                width: 1,
                height: 1,
                duration: None,
                album: None,
            },
            PhotoItem {
                id: "2".into(),
                name: "VID.mp4".into(),
                date: 1,
                size: 9,
                width: 1,
                height: 1,
                duration: Some(3000),
                album: None,
            },
        ];
        let items = photo_items(&page);
        assert_eq!(items[0], Item { key: "photo:1".into(), name: "IMG.jpg".into(), size: 5, video: false });
        assert!(items[1].video);
    }

    #[test]
    fn a_section_says_first_what_the_phone_allows() {
        assert_eq!(section_status(false, None, Status::Ready), Status::Offline);
        assert_eq!(section_status(true, Some(Status::Off), Status::Idle), Status::Off);
        assert_eq!(section_status(true, None, Status::Loading), Status::Loading);
        assert_eq!(blocked(Some(FeatureState::Available)), None);
        assert_eq!(blocked(None), Some(Status::Unsupported), "an older phone that doesn't offer it");
    }

    #[test]
    fn sizes_read_plainly() {
        assert_eq!(size_text(0), "");
        assert_eq!(size_text(512), "512 B");
        assert_eq!(size_text(2048), "2 KB");
        assert_eq!(size_text(5 * 1024 * 1024 + 300_000), "5.3 MB");
        assert_eq!(size_text(3 << 30), "3.0 GB");
    }

    #[test]
    fn staged_files_keep_the_phones_name() {
        assert_eq!(staged_name("IMG_1.HEIC", Some("heic")), "IMG_1.HEIC");
        assert_eq!(staged_name("Screenshot", Some("png")), "Screenshot.png", "the extension it came with");
        assert_eq!(staged_name("README", None), "README", "no extension made up");
        assert_eq!(staged_name("a:b?.pdf", None), "a_b_.pdf");
        assert_eq!(staged_name("CON.txt", None), "_CON.txt");
        assert_eq!(staged_name("  ", None), "file");
    }

    #[test]
    fn staging_links_or_moves_into_the_items_own_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("mirror-drag");
        let src = tmp.path().join("full-1.jpg");
        std::fs::write(&src, b"photo").unwrap();

        let dir = staging_dir(&root, device(1), 7);
        let staged = stage(&src, &dir, "IMG_1", false).unwrap();
        assert_eq!(staged, dir.join("IMG_1.jpg"));
        assert_eq!(std::fs::read(&staged).unwrap(), b"photo");
        assert!(src.exists(), "the gallery's copy stays");

        let received = tmp.path().join("IMG_2.jpg");
        std::fs::write(&received, b"two").unwrap();
        let dir2 = staging_dir(&root, device(1), 8);
        let moved = stage(&received, &dir2, "IMG_2.jpg", true).unwrap();
        assert!(!received.exists(), "nothing is left in the received files folder");
        assert_eq!(std::fs::read(&moved).unwrap(), b"two");

        remove_staged(&root, &moved);
        assert!(!dir2.exists(), "its folder goes with it");
        assert!(dir.exists());
        // Never anything outside the staging area.
        remove_staged(&root, &src);
        assert!(src.exists());
    }

    #[test]
    fn pruning_spares_what_is_on_its_way_and_keeps_within_budget() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("mirror-drag");
        let write = |token: u64, bytes: usize| {
            let dir = staging_dir(&root, device(1), token);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("f.bin"), vec![0u8; bytes]).unwrap();
            dir
        };
        let (a, b, busy) = (write(1, 10), write(2, 10), write(3, 10));
        let busy_set: HashSet<PathBuf> = [busy.clone()].into();

        // Young and within budget: all stay.
        prune(&root, SystemTime::now(), KEEP_STAGED, 1000, &busy_set);
        assert!(a.exists() && b.exists() && busy.exists());

        // Over budget: the busy one counts, and one of the others goes.
        prune(&root, SystemTime::now(), KEEP_STAGED, 25, &busy_set);
        assert!(busy.exists());
        assert_eq!([a.exists(), b.exists()].iter().filter(|e| **e).count(), 1);

        // An hour on, all but the busy one go.
        prune(&root, SystemTime::now() + KEEP_STAGED + Duration::from_secs(60), KEEP_STAGED, 1000, &busy_set);
        assert!(!a.exists() && !b.exists());
        assert!(busy.exists());

        // Nothing busy: the phone's folder goes once empty.
        prune(&root, SystemTime::now() + KEEP_STAGED * 2, KEEP_STAGED, 1000, &HashSet::new());
        assert!(!root.join(device(1).to_string()).exists());
        assert!(root.exists(), "the staging folder itself stays");
    }

    #[test]
    fn clean_up_removes_the_staging_area() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = staging_dir(&staging_root_at(tmp.path()), device(1), 1);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.jpg"), b"x").unwrap();
        clean_up_at(tmp.path());
        assert!(!staging_root_at(tmp.path()).exists());
        assert!(tmp.path().exists());
    }

    #[test]
    fn staged_files_are_told_apart_from_others() {
        let tmp = tempfile::tempdir().unwrap();
        let root = staging_root_at(tmp.path());
        let staged = staging_dir(&root, device(1), 7).join("IMG_1.jpg");
        assert!(is_staged_under(&root, &staged));
        assert!(!is_staged_under(&root, &root), "the folder itself isn't a staged file");
        assert!(!is_staged_under(&root, &tmp.path().join("cache").join("photos").join("IMG_1.jpg")));
        // A sibling whose name only starts the same isn't inside it.
        assert!(!is_staged_under(&root, &tmp.path().join("cache").join("mirror-drag-old").join("a.jpg")));
        assert!(!is_staged_under(Path::new(""), &staged));
    }

    #[test]
    fn files_a_phone_just_shared_are_told_apart_from_others() {
        let tmp = tempfile::tempdir().unwrap();
        let received = tmp.path().join("Downloads").join("NectarLink").join("b.zip");
        let mut s = State::default();
        assert!(!s.is_shared(&received), "nothing shared yet");
        s.remember_shared(device(1), std::slice::from_ref(&received), Instant::now());
        assert!(s.is_shared(&received));
        assert!(
            !s.is_shared(&tmp.path().join("Downloads").join("b.zip")),
            "a file of the same name elsewhere"
        );
        assert!(!s.is_shared(&tmp.path().join("Downloads").join("NectarLink")), "its folder");
        assert!(!s.is_shared(Path::new("")));
        // Unpairing the phone forgets what it shared.
        assert!(s.forget(device(1)).is_empty(), "nothing was on its way");
        assert!(!s.is_shared(&received));
    }

    #[cfg(windows)]
    #[test]
    fn shared_files_match_in_any_windows_spelling() {
        let mut s = State::default();
        let received = PathBuf::from(r"C:\Users\Me\Downloads\NectarLink\b.zip");
        s.remember_shared(device(2), &[received], Instant::now());
        for path in [
            r"c:\users\me\downloads\nectarlink\B.ZIP",
            r"\\?\C:\Users\Me\Downloads\NectarLink\b.zip",
            "C:/Users/Me/Downloads/NectarLink/b.zip",
        ] {
            assert!(s.is_shared(Path::new(path)), "{path}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn staged_files_match_in_any_windows_spelling() {
        let root = Path::new(r"C:\Users\Me\AppData\Local\NectarLink\cache\mirror-drag");
        let inside = [
            r"c:\users\me\appdata\local\nectarlink\CACHE\Mirror-Drag\1\2\a.jpg",
            r"\\?\C:\Users\Me\AppData\Local\NectarLink\cache\mirror-drag\1\2\a.jpg",
            "C:/Users/Me/AppData/Local/NectarLink/cache/mirror-drag/1/2/a.jpg",
        ];
        for path in inside {
            assert!(is_staged_under(root, Path::new(path)), "{path}");
        }
        assert!(!is_staged_under(root, Path::new(r"C:\Users\Me\Downloads\a.jpg")));
    }

    #[test]
    fn pictures_show_as_their_own_thumbnail() {
        assert!(is_picture(Path::new("C:/x/IMG.JPG")));
        assert!(is_picture(Path::new("a.webp")));
        assert!(!is_picture(Path::new("a.heic")), "Qt doesn't read HEIC");
        assert!(!is_picture(Path::new("a.pdf")));
        assert!(!is_picture(Path::new("noext")));
    }
}
