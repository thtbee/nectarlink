// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Disk cache and request scheduler for phone storage thumbnails
//! (`storage.thumb`, `docs/protocol/storage.md` §3.6, #1333).
//!
//! Thumbnails live under `<data_dir>/cache/storage-thumbs/<device>/<hash>.jpg`,
//! keyed by `(device, path, size, mtime)`, with a byte cap and least-recently-used
//! eviction. Duplicate requests coalesce, at most [`MAX_IN_FLIGHT_PER_PHONE`]
//! RPCs run at once per phone, requests for rows leaving the view cancel
//! cleanly, and nothing is fetched over a relayed or away link.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use nectarlink_core::{ConnectionPath, DeviceId, LinkState, ProximityState, ProximityView};
use tokio::sync::oneshot;

use crate::core_host;

/// Maximum concurrent `storage.thumb` RPCs per phone.
pub const MAX_IN_FLIGHT_PER_PHONE: usize = 4;
const MAX_QUEUED_PER_PHONE: usize = 256;

/// Default disk cache cap across all cached storage thumbnails (64 MiB).
pub const DEFAULT_CACHE_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Callback invoked when a scheduled thumbnail request completes (`Some(path)` on
/// success, `None` when the phone has no thumbnail or the request failed).
pub type ThumbCallback = Arc<dyn Fn(ThumbKey, Fetched) + Send + Sync>;

/// How fetching a thumbnail from the phone ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetched {
    /// Its place on disk.
    Saved(PathBuf),
    /// The phone has none for that file: asking again won't change it.
    NoneThere,
    /// It didn't come this time.
    Failed,
}

/// Normalizes a Unix millisecond modification time for [`ThumbKey`].
///
/// Windows Cloud Files placeholders clamp pre-1970 timestamps to 1970-01-01
/// (`unix_ms_to_filetime_ticks`), so both the in-app Files view and File
/// Explorer clamp negative timestamps to `0` to share the same cache key.
pub fn normalize_mtime(mtime: i64) -> i64 {
    mtime.max(0)
}

/// Cache key for a storage thumbnail: changes whenever the file moves, resizes,
/// or is modified on the phone.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ThumbKey {
    pub device: DeviceId,
    pub path: String,
    pub size: u64,
    pub mtime: i64,
}

impl ThumbKey {
    /// Builds a [`ThumbKey`] with `mtime` normalized via [`normalize_mtime`].
    pub fn new(device: DeviceId, path: String, size: u64, mtime: i64) -> Self {
        Self { device, path, size, mtime: normalize_mtime(mtime) }
    }

    /// Collision-resistant filename stem derived from `(device, path, size, mtime)`.
    pub fn digest(&self) -> String {
        let mut hasher = blake3::Hasher::new();
        hasher.update(self.device.as_bytes());
        hasher.update(&(self.path.len() as u64).to_le_bytes());
        hasher.update(self.path.as_bytes());
        hasher.update(&self.size.to_le_bytes());
        hasher.update(&self.mtime.to_le_bytes());
        hasher.finalize().to_hex()[..32].to_owned()
    }

    /// Location of this key's JPEG file inside `root`.
    pub fn file_path(&self, root: &Path) -> PathBuf {
        root.join(self.device.to_string()).join(format!("{}.jpg", self.digest()))
    }
}

/// Whether fetching storage thumbnails over `link` (with optional `proximity`) is
/// allowed: direct local connections (LAN or USB) only, never over relay or
/// Bluetooth, and never while the phone reports itself away.
pub fn link_allows_fetch(link: &LinkState, proximity: Option<&ProximityView>) -> bool {
    let direct = matches!(
        link,
        LinkState::Online {
            path: ConnectionPath::Lan | ConnectionPath::Usb | ConnectionPath::UsbNetwork,
            ..
        }
    );
    if !direct {
        return false;
    }
    !proximity.is_some_and(|p| p.state == ProximityState::Away)
}

// ---- Disk LRU cache ----

/// On-disk JPEG thumbnail cache with a total byte cap and LRU eviction.
#[derive(Debug)]
pub struct DiskThumbCache {
    root: PathBuf,
    max_bytes: u64,
    /// Cached file path -> `(last_use_seq, byte_len)`.
    entries: HashMap<PathBuf, (u64, u64)>,
    total_bytes: u64,
    seq: u64,
}

impl DiskThumbCache {
    /// Opens (or initializes) a cache under `root`, scanning existing `.jpg`
    /// files ordered by their modification time and trimming to `max_bytes`.
    pub fn open(root: PathBuf, max_bytes: u64) -> Self {
        let mut found: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
        collect_jpg_files(&root, &mut found);
        found.sort_by_key(|(modified, _, _)| *modified);

        let mut cache = Self { root, max_bytes, entries: HashMap::new(), total_bytes: 0, seq: 0 };
        for (_, len, path) in found {
            cache.seq += 1;
            cache.entries.insert(path, (cache.seq, len));
            cache.total_bytes = cache.total_bytes.saturating_add(len);
        }
        cache.evict_lru(None);
        cache
    }

    /// Looks up `key` on disk. On hit, promotes it to most-recently-used and
    /// returns its file path.
    pub fn get(&mut self, key: &ThumbKey) -> Option<PathBuf> {
        let path = key.file_path(&self.root);
        let Ok(meta) = std::fs::metadata(&path) else {
            if let Some((_, old_len)) = self.entries.remove(&path) {
                self.total_bytes = self.total_bytes.saturating_sub(old_len);
            }
            return None;
        };
        if !meta.is_file() {
            return None;
        }
        let len = meta.len();
        self.seq += 1;
        if let Some((slot_seq, slot_len)) = self.entries.get_mut(&path) {
            *slot_seq = self.seq;
            if *slot_len != len {
                self.total_bytes = self.total_bytes.saturating_sub(*slot_len).saturating_add(len);
                *slot_len = len;
            }
        } else {
            self.entries.insert(path.clone(), (self.seq, len));
            self.total_bytes = self.total_bytes.saturating_add(len);
        }
        // Persist LRU recency across restarts best-effort.
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        Some(path)
    }

    /// Writes `bytes` for `key` atomically and evicts least-recently-used entries
    /// until total size is at most `max_bytes`.
    pub fn put(&mut self, key: &ThumbKey, bytes: &[u8]) -> std::io::Result<PathBuf> {
        let dest = key.file_path(&self.root);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = dest.with_extension(format!("tmp-{:016x}", rand::random::<u64>()));
        if let Err(e) = std::fs::write(&tmp, bytes) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        if let Err(e) = std::fs::rename(&tmp, &dest) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }

        let len = bytes.len() as u64;
        self.seq += 1;
        if let Some((_, old_len)) = self.entries.insert(dest.clone(), (self.seq, len)) {
            self.total_bytes = self.total_bytes.saturating_sub(old_len);
        }
        self.total_bytes = self.total_bytes.saturating_add(len);
        self.evict_lru(Some(&dest));
        Ok(dest)
    }

    /// Removes all cached thumbnails for `device`.
    pub fn remove_device(&mut self, device: DeviceId) {
        let dir = self.root.join(device.to_string());
        let _ = std::fs::remove_dir_all(&dir);
        self.entries.retain(|path, (_, len)| {
            if path.starts_with(&dir) {
                self.total_bytes = self.total_bytes.saturating_sub(*len);
                false
            } else {
                true
            }
        });
    }

    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    fn evict_lru(&mut self, keep: Option<&Path>) {
        while self.total_bytes > self.max_bytes {
            let victim = self
                .entries
                .iter()
                .filter(|(path, _)| keep != Some(path.as_path()))
                .min_by_key(|(_, (seq, _))| *seq)
                .map(|(path, _)| path.clone());
            let Some(victim) = victim else { break };
            let _ = std::fs::remove_file(&victim);
            if let Some((_, len)) = self.entries.remove(&victim) {
                self.total_bytes = self.total_bytes.saturating_sub(len);
            }
        }
    }
}

fn collect_jpg_files(dir: &Path, out: &mut Vec<(SystemTime, u64, PathBuf)>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            collect_jpg_files(&path, out);
        } else if meta.is_file() && path.extension().and_then(|e| e.to_str()) == Some("jpg") {
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            out.push((modified, meta.len(), path));
        }
    }
}

// ---- Per-phone request scheduler ----

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestOutcome {
    Full,
    /// Already queued or in flight; caller coalesced onto the existing request.
    Coalesced,
    /// Slot acquired immediately; caller should start the RPC now.
    StartNow,
    /// All [`MAX_IN_FLIGHT_PER_PHONE`] slots for this phone are busy; queued FIFO.
    Queued,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CancelOutcome {
    /// Another coalesced waiter still wants this key.
    StillWanted,
    /// Removed from the waiting queue before starting.
    RemovedFromQueue,
    /// Cancelled an in-flight RPC; `next` (if `Some`) was promoted to fill its slot.
    CancelledInFlight { next: Option<ThumbKey> },
    /// Key was not queued or in flight.
    Unknown,
}

/// Coalesces duplicate thumbnail requests and enforces [`MAX_IN_FLIGHT_PER_PHONE`]
/// concurrent fetches per phone.
#[derive(Debug, Default)]
pub struct FetchScheduler {
    waiters: HashMap<ThumbKey, usize>,
    queued: HashMap<DeviceId, VecDeque<ThumbKey>>,
    in_flight: HashMap<DeviceId, HashSet<ThumbKey>>,
}

impl FetchScheduler {
    pub fn request(&mut self, key: ThumbKey) -> RequestOutcome {
        if !self.waiters.contains_key(&key)
            && self.queued.get(&key.device).is_some_and(|q| q.len() >= MAX_QUEUED_PER_PHONE)
        {
            return RequestOutcome::Full;
        }
        let count = self.waiters.entry(key.clone()).or_insert(0);
        *count += 1;
        if *count > 1 {
            return RequestOutcome::Coalesced;
        }
        let active = self.in_flight.entry(key.device).or_default();
        if active.len() < MAX_IN_FLIGHT_PER_PHONE {
            active.insert(key);
            RequestOutcome::StartNow
        } else {
            self.queued.entry(key.device).or_default().push_back(key);
            RequestOutcome::Queued
        }
    }

    pub fn cancel(&mut self, key: &ThumbKey) -> CancelOutcome {
        let Some(count) = self.waiters.get_mut(key) else {
            return CancelOutcome::Unknown;
        };
        if *count > 1 {
            *count -= 1;
            return CancelOutcome::StillWanted;
        }
        self.waiters.remove(key);

        if let Some(q) = self.queued.get_mut(&key.device)
            && let Some(pos) = q.iter().position(|k| k == key)
        {
            q.remove(pos);
            if q.is_empty() {
                self.queued.remove(&key.device);
            }
            return CancelOutcome::RemovedFromQueue;
        }

        if let Some(active) = self.in_flight.get_mut(&key.device)
            && active.remove(key)
        {
            let next = self.promote(key.device);
            return CancelOutcome::CancelledInFlight { next };
        }
        CancelOutcome::Unknown
    }

    pub fn complete(&mut self, key: &ThumbKey) -> Option<ThumbKey> {
        self.waiters.remove(key);
        if let Some(active) = self.in_flight.get_mut(&key.device) {
            active.remove(key);
        }
        self.promote(key.device)
    }

    pub fn cancel_device(&mut self, device: DeviceId) -> Vec<ThumbKey> {
        if let Some(q) = self.queued.remove(&device) {
            for k in q {
                self.waiters.remove(&k);
            }
        }
        let cancelled: Vec<ThumbKey> =
            self.in_flight.remove(&device).map(|set| set.into_iter().collect()).unwrap_or_default();
        for k in &cancelled {
            self.waiters.remove(k);
        }
        cancelled
    }

    fn promote(&mut self, device: DeviceId) -> Option<ThumbKey> {
        let next = self.queued.get_mut(&device).and_then(VecDeque::pop_front);
        if self.queued.get(&device).is_some_and(VecDeque::is_empty) {
            self.queued.remove(&device);
        }
        if let Some(ref key) = next {
            self.in_flight.entry(device).or_default().insert(key.clone());
        } else if self.in_flight.get(&device).is_some_and(HashSet::is_empty) {
            self.in_flight.remove(&device);
        }
        next
    }
}

// ---- Process-wide coordinator ----

struct Manager {
    cache: Option<DiskThumbCache>,
    scheduler: FetchScheduler,
    callbacks: HashMap<ThumbKey, Vec<ThumbCallback>>,
    cancels: HashMap<ThumbKey, oneshot::Sender<()>>,
}

impl Manager {
    fn expire_waiter(&mut self, key: &ThumbKey, waiter: &ThumbCallback) {
        let Some(callbacks) = self.callbacks.get_mut(key) else { return };
        let Some(index) = callbacks.iter().position(|cb| Arc::ptr_eq(cb, waiter)) else { return };
        // A running fetch still fills the cache. Only abandon work that hasn't started.
        if self.scheduler.waiters.get(key) == Some(&1) && self.cancels.contains_key(key) {
            return;
        }
        callbacks.remove(index);
        if self.scheduler.cancel(key) == CancelOutcome::RemovedFromQueue {
            self.callbacks.remove(key);
        }
    }

    fn clear_all(&mut self, data_dir: &Path) {
        // Dropping the senders cancels outstanding requests. Reopen lazily
        // so the next count also reflects any files the OS kept open.
        *self = Self::new();
        clear_cache_at(data_dir);
    }

    fn new() -> Self {
        Self {
            cache: None,
            scheduler: FetchScheduler::default(),
            callbacks: HashMap::new(),
            cancels: HashMap::new(),
        }
    }

    fn cache_mut(&mut self) -> Option<&mut DiskThumbCache> {
        if self.cache.is_none() {
            let root = cache_root_at(&core_host::try_host()?.data_dir);
            self.cache = Some(DiskThumbCache::open(root, DEFAULT_CACHE_MAX_BYTES));
        }
        self.cache.as_mut()
    }
}

static MANAGER: Mutex<Option<Manager>> = Mutex::new(None);

fn manager<T>(f: impl FnOnce(&mut Manager) -> T) -> T {
    f(MANAGER.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Manager::new))
}

fn cache_root_at(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("storage-thumbs")
}

/// Deletes the entire storage thumbnail cache under `data_dir` (called on startup
/// when "Clear photo thumbnails on disconnect" is enabled).
pub fn clear_cache_at(data_dir: &Path) {
    let _ = std::fs::remove_dir_all(cache_root_at(data_dir));
}

pub fn clear_all() {
    manager(|m| m.clear_all(&core_host::host().data_dir));
}

pub fn cache_stats() -> (usize, u64) {
    manager(|m| m.cache_mut().map_or((0, 0), |c| (c.len(), c.total_bytes())))
}

/// Cancels in-flight requests and removes cached thumbnails for `device`.
pub fn clear_device_cache(device: DeviceId) {
    cancel_device(device);
    manager(|m| {
        if let Some(cache) = m.cache_mut() {
            cache.remove_device(device);
        } else if let Some(host) = core_host::try_host() {
            let _ = std::fs::remove_dir_all(cache_root_at(&host.data_dir).join(device.to_string()));
        }
    });
}

/// Checks whether the PC should fetch storage thumbnails from `device` right now.
pub fn can_fetch_from(device: DeviceId) -> bool {
    let Some(node) = core_host::node() else { return false };
    if !node.peer_offers(device, nectarlink_core::STORAGE_READ)
        || !node.peer_offers(device, nectarlink_core::STORAGE_THUMB)
    {
        return false;
    }
    let Some(host) = core_host::try_host() else { return false };
    host.hub.read(|s| {
        s.devices
            .iter()
            .find(|d| d.id == device)
            .is_some_and(|d| link_allows_fetch(&d.link, d.proximity.as_ref()))
    })
}

/// Synchronous disk cache lookup (updates LRU recency on hit).
pub fn lookup_cached(key: &ThumbKey) -> Option<PathBuf> {
    manager(|m| m.cache_mut()?.get(key))
}

/// Outcome of [`request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestResult {
    /// Already present in the disk cache.
    Hit(PathBuf),
    /// Queued or started over `storage.thumb`; `on_done` will fire on completion.
    Scheduled,
    /// Skipped because the phone doesn't offer `storage.thumb` or the link is
    /// relayed, Bluetooth, offline, or away.
    Skipped,
}

/// Outcome of a synchronous [`fetch_blocking_stoppable`] call (used by the Windows File
/// Explorer thumbnail provider pipe).
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchOutcome {
    /// Cached or freshly fetched JPEG path on disk.
    Hit(PathBuf),
    /// Phone is offline, away, on a relayed/Bluetooth link, or doesn't offer `storage.thumb`.
    Unavailable,
    /// Phone returned no thumbnail for the path (missing, unsupported, or unreadable).
    NotFound,
    /// Did not finish within the caller's deadline; the fetch continues in the
    /// background so the next request hits the disk cache.
    Timeout,
}

impl From<Fetched> for FetchOutcome {
    fn from(fetched: Fetched) -> Self {
        match fetched {
            Fetched::Saved(path) => FetchOutcome::Hit(path),
            Fetched::NoneThere => FetchOutcome::NotFound,
            Fetched::Failed => FetchOutcome::Unavailable,
        }
    }
}

/// Returns a cached thumbnail immediately or blocks up to `timeout` for the
/// coalesced `storage.thumb` fetch to complete. On timeout, leaves a started fetch
/// running so slow thumbnails still land in the disk cache for the next request.
/// Returns [`FetchOutcome::Unavailable`] promptly if `stop` becomes `true`
/// (e.g. during app shutdown).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn fetch_blocking_stoppable(key: ThumbKey, timeout: Duration, stop: &AtomicBool) -> FetchOutcome {
    fetch_blocking_with(key, timeout, Some(stop), request)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn fetch_blocking_with<F>(
    key: ThumbKey,
    timeout: Duration,
    stop: Option<&AtomicBool>,
    start_req: F,
) -> FetchOutcome
where
    F: FnOnce(ThumbKey, ThumbCallback) -> RequestResult,
{
    if stop.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
        return FetchOutcome::Unavailable;
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let cb: ThumbCallback = Arc::new(move |_k, fetched| {
        let _ = tx.try_send(fetched);
    });
    let waiter = Arc::downgrade(&cb);
    match start_req(key.clone(), cb) {
        RequestResult::Hit(path) => FetchOutcome::Hit(path),
        RequestResult::Skipped => FetchOutcome::Unavailable,
        RequestResult::Scheduled => {
            let result = wait_for_fetch(rx, timeout, stop);
            if matches!(result, FetchOutcome::Timeout | FetchOutcome::Unavailable)
                && let Some(waiter) = waiter.upgrade()
            {
                manager(|m| m.expire_waiter(&key, &waiter));
            }
            result
        }
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn wait_for_fetch(
    rx: std::sync::mpsc::Receiver<Fetched>,
    timeout: Duration,
    stop: Option<&AtomicBool>,
) -> FetchOutcome {
    let Some(stop) = stop else {
        return match rx.recv_timeout(timeout) {
            Ok(fetched) => fetched.into(),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => FetchOutcome::Timeout,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => FetchOutcome::Unavailable,
        };
    };
    let deadline = Instant::now() + timeout;
    loop {
        if stop.load(Ordering::SeqCst) {
            return FetchOutcome::Unavailable;
        }
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            return FetchOutcome::Timeout;
        };
        let slice = left.min(Duration::from_millis(50));
        match rx.recv_timeout(slice) {
            Ok(fetched) => return fetched.into(),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return FetchOutcome::Unavailable,
        }
    }
}

/// Returns the cached thumbnail path immediately if present on disk; otherwise
/// schedules a coalesced `storage.thumb` fetch (when the phone supports it and
/// the link is direct and near) and invokes `on_done` upon completion.
pub fn request(key: ThumbKey, on_done: ThumbCallback) -> RequestResult {
    if let Some(path) = lookup_cached(&key) {
        return RequestResult::Hit(path);
    }
    if !can_fetch_from(key.device) {
        return RequestResult::Skipped;
    }
    let start = manager(|m| {
        let outcome = m.scheduler.request(key.clone());
        let start = match outcome {
            RequestOutcome::StartNow => {
                let (tx, rx) = oneshot::channel();
                m.cancels.insert(key.clone(), tx);
                Some((key.clone(), rx))
            }
            RequestOutcome::Full => return Err(()),
            RequestOutcome::Coalesced | RequestOutcome::Queued => None,
        };
        m.callbacks.entry(key).or_default().push(on_done);
        Ok(start)
    });
    let Ok(start) = start else { return RequestResult::Skipped };
    if let Some((key, rx)) = start {
        spawn_fetch(key, rx);
    }
    RequestResult::Scheduled
}

/// Cancels one waiter's interest in `key`. If no other waiters remain, removes it
/// from the queue or aborts its in-flight RPC and starts the next queued item.
pub fn cancel(key: &ThumbKey) {
    let (to_cancel, to_start) = manager(|m| match m.scheduler.cancel(key) {
        CancelOutcome::StillWanted | CancelOutcome::Unknown => (None, None),
        CancelOutcome::RemovedFromQueue => {
            m.callbacks.remove(key);
            (None, None)
        }
        CancelOutcome::CancelledInFlight { next } => {
            m.callbacks.remove(key);
            let tx = m.cancels.remove(key);
            let next_start = next.map(|next_key| {
                let (ntx, nrx) = oneshot::channel();
                m.cancels.insert(next_key.clone(), ntx);
                (next_key, nrx)
            });
            (tx, next_start)
        }
    });
    if let Some(tx) = to_cancel {
        let _ = tx.send(());
    }
    if let Some((next_key, rx)) = to_start {
        spawn_fetch(next_key, rx);
    }
}

/// Cancels all queued and in-flight thumbnail requests for `device`.
pub fn cancel_device(device: DeviceId) {
    let cancels: Vec<oneshot::Sender<()>> = manager(|m| {
        let keys = m.scheduler.cancel_device(device);
        m.callbacks.retain(|k, _| k.device != device);
        keys.into_iter().filter_map(|k| m.cancels.remove(&k)).collect()
    });
    for tx in cancels {
        let _ = tx.send(());
    }
}

fn spawn_fetch(key: ThumbKey, mut cancel_rx: oneshot::Receiver<()>) {
    let Some(node) = core_host::node() else {
        finish_fetch(key, Fetched::Failed);
        return;
    };
    core_host::spawn(async move {
        if !can_fetch_from(key.device) {
            finish_fetch(key, Fetched::Failed);
            return;
        }
        let fetched = tokio::select! {
            _ = &mut cancel_rx => return,
            res = node.storage_thumb(key.device, key.path.clone()) => res,
        };
        let saved = match fetched {
            // Not one the app shows.
            Ok(bytes) if !crate::icons::is_picture(&bytes) => Fetched::NoneThere,
            Ok(bytes) => {
                let skip_write = crate::settings::clear_photo_thumbnails_on_disconnect()
                    && core_host::try_host().is_some_and(|host| {
                        host.hub.read(|s| {
                            s.devices
                                .iter()
                                .find(|d| d.id == key.device)
                                .is_none_or(|d| matches!(d.link, LinkState::Offline { .. }))
                        })
                    });
                if skip_write {
                    Fetched::Failed
                } else {
                    let key_for_put = key.clone();
                    let result = tokio::task::spawn_blocking(move || {
                        manager(|m| {
                            // A clear can arrive after the RPC but before the disk write.
                            if !matches!(cancel_rx.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
                                return None;
                            }
                            Some(m.cache_mut().and_then(|c| c.put(&key_for_put, &bytes).ok()))
                        })
                    })
                    .await
                    .unwrap_or(Some(None));
                    let Some(path) = result else { return };
                    path.map_or(Fetched::Failed, Fetched::Saved)
                }
            }
            Err(e) => {
                tracing::debug!(error = %e, "storage thumbnail request failed");
                failed_fetch(&e)
            }
        };
        finish_fetch(key, saved);
    });
}

/// What a failed request says about the file: only the phone's own "there's
/// none" is about the file, the rest is about now.
fn failed_fetch(error: &nectarlink_core::Error) -> Fetched {
    match error {
        nectarlink_core::Error::NotFound | nectarlink_core::Error::Unsupported => Fetched::NoneThere,
        _ => Fetched::Failed,
    }
}

fn finish_fetch(key: ThumbKey, fetched: Fetched) {
    let (callbacks, next_start) = manager(|m| {
        // If cancelled while finishing, the key was already removed from `cancels`.
        if m.cancels.remove(&key).is_none() {
            return (Vec::new(), None);
        }
        let callbacks = m.callbacks.remove(&key).unwrap_or_default();
        let next_start = m.scheduler.complete(&key).map(|next_key| {
            let (ntx, nrx) = oneshot::channel();
            m.cancels.insert(next_key.clone(), ntx);
            (next_key, nrx)
        });
        (callbacks, next_start)
    });
    if let Some((next_key, rx)) = next_start {
        spawn_fetch(next_key, rx);
    }
    for cb in callbacks {
        cb(key.clone(), fetched.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nectarlink_core::{ProximityGates, ProximityLevel};

    fn dev(n: u8) -> DeviceId {
        DeviceId([n; 32])
    }

    fn key(device: u8, path: &str, size: u64, mtime: i64) -> ThumbKey {
        ThumbKey { device: dev(device), path: path.into(), size, mtime }
    }

    #[test]
    fn cache_key_changes_with_device_path_size_or_mtime() {
        let base = key(1, "DCIM/IMG_1.jpg", 1000, 1700000000);
        assert_ne!(base.digest(), key(2, "DCIM/IMG_1.jpg", 1000, 1700000000).digest());
        assert_ne!(base.digest(), key(1, "DCIM/IMG_2.jpg", 1000, 1700000000).digest());
        assert_ne!(base.digest(), key(1, "DCIM/IMG_1.jpg", 1001, 1700000000).digest());
        assert_ne!(base.digest(), key(1, "DCIM/IMG_1.jpg", 1000, 1700000001).digest());
        assert_eq!(base.digest(), key(1, "DCIM/IMG_1.jpg", 1000, 1700000000).digest());
    }

    #[test]
    fn only_the_phones_no_is_kept_as_no_thumbnail() {
        use nectarlink_core::Error;
        assert_eq!(failed_fetch(&Error::NotFound), Fetched::NoneThere);
        assert_eq!(failed_fetch(&Error::Unsupported), Fetched::NoneThere);
        assert_eq!(failed_fetch(&Error::Timeout), Fetched::Failed);
        assert_eq!(failed_fetch(&Error::Offline), Fetched::Failed);
        assert_eq!(failed_fetch(&Error::Denied), Fetched::Failed);
    }

    #[test]
    fn putting_a_thumbnail_again_replaces_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut cache = DiskThumbCache::open(dir.path().to_path_buf(), 1000);
        let k = key(1, "DCIM/a.jpg", 1, 1);
        let first = cache.put(&k, b"old").unwrap();
        let second = cache.put(&k, b"newer").unwrap();
        assert_eq!(first, second);
        assert_eq!(std::fs::read(second).unwrap(), b"newer");
        assert_eq!((cache.len(), cache.total_bytes()), (1, 5));
    }

    #[test]
    fn clearing_storage_thumbnails_resets_disk_and_accounting() {
        let dir = tempfile::tempdir().unwrap();
        let root = cache_root_at(dir.path());
        let mut m = Manager::new();
        let cache = m.cache.insert(DiskThumbCache::open(root.clone(), 100));
        let a = key(1, "a.jpg", 1, 1);
        let b = key(2, "b.jpg", 1, 1);
        let first = cache.put(&a, &[1; 10]).unwrap();
        let second = cache.put(&b, &[2; 20]).unwrap();
        cache.remove_device(a.device);
        assert!(!first.exists() && second.exists());
        assert_eq!((cache.len(), cache.total_bytes()), (1, 20));
        m.clear_all(dir.path());
        assert!(m.cache.is_none() && !second.exists());
        let reopened = DiskThumbCache::open(root, 100);
        assert_eq!((reopened.len(), reopened.total_bytes()), (0, 0));
    }

    #[test]
    fn disk_cache_enforces_size_cap_with_lru_eviction() {
        let dir = tempfile::tempdir().unwrap();
        // Cap fits at most 2 entries of 100 bytes each.
        let mut cache = DiskThumbCache::open(dir.path().to_path_buf(), 200);
        let a = key(1, "DCIM/a.jpg", 10, 1);
        let b = key(1, "DCIM/b.jpg", 10, 2);
        let c = key(1, "DCIM/c.jpg", 10, 3);

        let pa = cache.put(&a, &[1u8; 100]).unwrap();
        let pb = cache.put(&b, &[2u8; 100]).unwrap();
        assert_eq!(cache.total_bytes(), 200);
        assert_eq!(cache.len(), 2);

        // Touch `a` so `b` becomes least-recently-used.
        assert_eq!(cache.get(&a), Some(pa.clone()));

        // Inserting `c` must evict `b`, keeping `a` and `c`.
        let pc = cache.put(&c, &[3u8; 100]).unwrap();
        assert_eq!(cache.total_bytes(), 200);
        assert_eq!(cache.len(), 2);
        assert!(pa.exists());
        assert!(!pb.exists(), "least-recently-used entry was evicted");
        assert!(pc.exists());
        assert_eq!(cache.get(&b), None);
        assert_eq!(cache.get(&a), Some(pa));
        assert_eq!(cache.get(&c), Some(pc));

        // Removing device clears its directory and resets accounting.
        cache.remove_device(dev(1));
        assert_eq!(cache.total_bytes(), 0);
        assert_eq!(cache.len(), 0);
        assert_eq!(cache.get(&a), None);
    }

    #[test]
    fn scheduler_coalesces_duplicates_caps_at_four_per_phone_and_cancels() {
        let mut s = FetchScheduler::default();
        let k1 = key(1, "DCIM/1.jpg", 1, 1);
        let k2 = key(1, "DCIM/2.jpg", 1, 2);
        let k3 = key(1, "DCIM/3.jpg", 1, 3);
        let k4 = key(1, "DCIM/4.jpg", 1, 4);
        let k5 = key(1, "DCIM/5.jpg", 1, 5);
        let k6 = key(1, "DCIM/6.jpg", 1, 6);
        let other_phone = key(2, "DCIM/1.jpg", 1, 1);

        assert_eq!(s.request(k1.clone()), RequestOutcome::StartNow);
        // Duplicate of an in-flight key coalesces instead of taking another slot.
        assert_eq!(s.request(k1.clone()), RequestOutcome::Coalesced);
        assert_eq!(s.request(k2.clone()), RequestOutcome::StartNow);
        assert_eq!(s.request(k3.clone()), RequestOutcome::StartNow);
        assert_eq!(s.request(k4.clone()), RequestOutcome::StartNow);
        // Fifth distinct key for phone 1 is queued; phone 2 has its own 4-slot cap.
        assert_eq!(s.request(k5.clone()), RequestOutcome::Queued);
        assert_eq!(s.request(k5.clone()), RequestOutcome::Coalesced);
        assert_eq!(s.request(k6.clone()), RequestOutcome::Queued);
        assert_eq!(s.request(other_phone.clone()), RequestOutcome::StartNow);

        // Cancelling one waiter on k1 keeps it in flight while the second waiter remains.
        assert_eq!(s.cancel(&k1), CancelOutcome::StillWanted);
        // Cancelling the second waiter cancels k1 and promotes k5 into its slot.
        assert_eq!(s.cancel(&k1), CancelOutcome::CancelledInFlight { next: Some(k5.clone()) });

        // Cancelling k6 removes it from the waiting queue directly.
        assert_eq!(s.cancel(&k6), CancelOutcome::RemovedFromQueue);
        assert_eq!(s.cancel(&k6), CancelOutcome::Unknown);

        // Completing k2 leaves no queued item left.
        assert_eq!(s.complete(&k2), None);

        // Cancelling phone 1 clears its remaining in-flight keys without touching phone 2.
        let cancelled = s.cancel_device(dev(1));
        assert_eq!(cancelled.len(), 3);
        assert_eq!(s.cancel(&other_phone), CancelOutcome::CancelledInFlight { next: None });
    }

    #[test]
    fn link_allows_fetch_skips_relay_bluetooth_offline_and_away() {
        let near = ProximityView {
            state: ProximityState::Near,
            reason: None,
            level: ProximityLevel::Room,
            gates: ProximityGates { notify: false, control: false, clipboard: false },
            override_until_ms: None,
            rssi_dbm: None,
            pc_beacon: None,
            scanning: false,
        };
        let away = ProximityView { state: ProximityState::Away, ..near.clone() };

        assert!(link_allows_fetch(&LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 5 }, None));
        assert!(link_allows_fetch(&LinkState::Online { path: ConnectionPath::Usb, rtt_ms: 1 }, Some(&near)));
        assert!(link_allows_fetch(&LinkState::Online { path: ConnectionPath::UsbNetwork, rtt_ms: 2 }, None));

        assert!(!link_allows_fetch(&LinkState::Online { path: ConnectionPath::Relay, rtt_ms: 80 }, None));
        assert!(!link_allows_fetch(&LinkState::Online { path: ConnectionPath::Bluetooth, rtt_ms: 40 }, None));
        assert!(!link_allows_fetch(&LinkState::Offline { last_seen: None }, None));
        assert!(!link_allows_fetch(&LinkState::Connecting, None));
        assert!(!link_allows_fetch(&LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 5 }, Some(&away)));
    }

    #[test]
    fn fetch_blocking_returns_unavailable_without_a_running_node() {
        let k = key(9, "DCIM/offline.jpg", 42, 1700000000);
        let stop = AtomicBool::new(false);
        assert_eq!(
            fetch_blocking_stoppable(k, std::time::Duration::from_millis(50), &stop),
            FetchOutcome::Unavailable
        );
    }

    #[test]
    fn thumb_key_normalizes_pre_1970_mtime_to_zero() {
        let neg = ThumbKey::new(dev(1), "DCIM/old.jpg".into(), 123, -500);
        let epoch = ThumbKey::new(dev(1), "DCIM/old.jpg".into(), 123, 0);
        assert_eq!(neg, epoch);
        assert_eq!(neg.digest(), epoch.digest());
        assert_eq!(normalize_mtime(1_700_000_000_000), 1_700_000_000_000);
    }

    #[test]
    fn expired_explorer_waiters_leave_only_running_fetches() {
        let mut m = Manager::new();
        for n in 0..MAX_IN_FLIGHT_PER_PHONE {
            assert_eq!(m.scheduler.request(key(1, "busy", n as u64, 0)), RequestOutcome::StartNow);
        }
        for n in 0..MAX_QUEUED_PER_PHONE {
            let k = key(1, "queued", n as u64, 0);
            assert_eq!(m.scheduler.request(k.clone()), RequestOutcome::Queued);
            m.callbacks.insert(k, vec![Arc::new(|_, _| {})]);
        }
        assert_eq!(m.scheduler.request(key(1, "extra", 0, 0)), RequestOutcome::Full);
        for n in 0..MAX_QUEUED_PER_PHONE {
            let k = key(1, "queued", n as u64, 0);
            let waiter = m.callbacks[&k][0].clone();
            m.expire_waiter(&k, &waiter);
        }
        assert!(m.callbacks.is_empty());
        assert!(m.scheduler.queued.is_empty());
        assert_eq!(m.scheduler.waiters.len(), MAX_IN_FLIGHT_PER_PHONE);
    }

    #[test]
    fn fetch_blocking_timeout_leaves_fetch_running_to_populate_cache() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Arc::new(Mutex::new(DiskThumbCache::open(dir.path().to_path_buf(), 1024)));
        let scheduler = Arc::new(Mutex::new(FetchScheduler::default()));
        let saved_cb: Arc<Mutex<Option<ThumbCallback>>> = Arc::new(Mutex::new(None));
        let k = key(3, "DCIM/slow.jpg", 500, 1700000000);

        let first = fetch_blocking_with(k.clone(), Duration::from_millis(15), None, |req_key, cb| {
            assert_eq!(scheduler.lock().unwrap().request(req_key), RequestOutcome::StartNow);
            *saved_cb.lock().unwrap() = Some(cb);
            RequestResult::Scheduled
        });
        assert_eq!(first, FetchOutcome::Timeout);

        // Fetch must still be active in the scheduler (not cancelled on timeout).
        assert_eq!(scheduler.lock().unwrap().request(k.clone()), RequestOutcome::Coalesced);

        // When the slow fetch finishes, it writes into the cache and fires the callback safely.
        let cached_path = cache.lock().unwrap().put(&k, b"fake-jpeg").unwrap();
        assert_eq!(scheduler.lock().unwrap().complete(&k), None);
        let cb = saved_cb.lock().unwrap().take().unwrap();
        cb(k.clone(), Fetched::Saved(cached_path.clone()));

        // A follow-up request hits the disk cache immediately.
        let second = fetch_blocking_with(k.clone(), Duration::from_millis(15), None, |req_key, _cb| {
            cache.lock().unwrap().get(&req_key).map_or(RequestResult::Skipped, RequestResult::Hit)
        });
        assert_eq!(second, FetchOutcome::Hit(cached_path));
    }

    #[test]
    fn fetch_blocking_stoppable_wakes_promptly_on_stop() {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let k = key(4, "DCIM/stop.jpg", 10, 1700000000);
        let _keep_cb: Arc<Mutex<Option<ThumbCallback>>> = Arc::new(Mutex::new(None));
        let keep_cb = _keep_cb.clone();
        let trigger = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            stop_bg.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let outcome = fetch_blocking_with(k, Duration::from_secs(5), Some(&stop), |_k, cb| {
            *keep_cb.lock().unwrap() = Some(cb);
            RequestResult::Scheduled
        });
        trigger.join().unwrap();
        assert_eq!(outcome, FetchOutcome::Unavailable);
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
