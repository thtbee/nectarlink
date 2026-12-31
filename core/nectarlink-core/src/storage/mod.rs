// SPDX-License-Identifier: MPL-2.0
//! Phone storage in File Explorer (`docs/protocol/storage.md`).
//!
//! A phone that offers `storage.read` / `storage.write` lets a paired PC
//! (while the `storage` per-device toggle is on) list directories, read file
//! ranges on a dedicated stream, upload files with resume on a dedicated
//! stream, and create folders, rename and delete entries.

use std::{
    collections::{HashMap, HashSet, VecDeque, hash_map::Entry},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use bytes::Bytes;
use iroh::endpoint::{RecvStream, SendStream};
pub use nectarlink_protocol::messages::{
    StorageChanged, StorageDelete, StorageEntries, StorageEntry, StorageList, StorageMkdir, StorageRead,
    StorageReadMeta, StorageRename, StorageSpace, StorageThumb, StorageThumbData, StorageVersion,
    StorageWriteAccept, StorageWriteDone, StorageWriteOffer, is_valid_storage_dir_path, is_valid_storage_id,
    is_valid_storage_name, is_valid_storage_path,
    storage::{MOUNT as STORAGE_MOUNT, READ as STORAGE_READ, THUMB as STORAGE_THUMB, WRITE as STORAGE_WRITE},
};
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, MAX_FRAME_LEN,
    messages::{StreamHeader, storage, types},
    read_frame, write_frame,
};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use crate::{
    Error, NodeEvent, Result,
    node::Shared,
    session::{REQUEST_TIMEOUT, Session},
    transfer::{Direction, FileSource, Transfer, TransferFailure, TransferState},
};

/// Per-device toggle name (off by default on the phone).
pub const TOGGLE: &str = "storage";

/// Most entries read from one folder (page after page).
pub const MAX_LISTED: usize = 100_000;
/// Per-device toggle name for away-mode / relay file access (off by default).
pub const REMOTE_FILES_TOGGLE: &str = "remote_files";
/// Per-device toggle name for looking at a PC's own shared folders (off by
/// default). A PC's folders are read only, whatever this says.
pub const PC_FOLDERS_TOGGLE: &str = "pc_folders";

const STREAM_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a write the phone answers BUSY (still finishing the same file) is
/// offered again, and how often.
const BUSY_RETRY_FOR: Duration = Duration::from_secs(5);
const BUSY_RETRY_EVERY: Duration = Duration::from_millis(200);
const CHUNK_SIZE: usize = 64 * 1024;
/// The code a `storage/read` stream is reset with when it ends before the
/// length its meta promised.
const READ_BROKE_OFF: u32 = 1;
/// How much of a file is gathered before it's written: the network brings a
/// packet at a time, and each write is a trip to a blocking thread.
const WRITE_PIECE: usize = 1024 * 1024;
/// How long a save waits for the other device to come back, as a send does.
const SAVE_WAITS_FOR: Duration = Duration::from_secs(10 * 60);
/// The same for a download, which the app that asked for it waits for.
const DOWNLOAD_WAITS_FOR: Duration = Duration::from_secs(60);
const SAVE_PROGRESS_EVERY: Duration = Duration::from_millis(200);
const NOTE_MOVED_EVERY: Duration = Duration::from_secs(10);
/// How long reading a file here before it's sent counts as moving ([`still_moving`]).
const HASHES_FOR: Duration = Duration::from_secs(10 * 60);
const FINISHED_SAVES_KEPT: usize = 64;
const MAX_OPEN_FOLDERS_PER_PEER: usize = 256;
const CHANGED_DEBOUNCE: Duration = Duration::from_millis(250);
/// How long a device that can ask again waits for a folder to be read before it hears that it
/// still is: well within its [`REQUEST_TIMEOUT`].
const WORKING_AFTER: Duration = Duration::from_secs(5);
/// How many times one page is asked for: two minutes.
const MOST_ASKS: u32 = 24;
/// How long a folder's list is kept for its next page after the one before.
const LIST_KEPT_FOR: Duration = Duration::from_secs(60);
/// The most lists of one device kept, and folders read for it, at once.
const MOST_LISTS: usize = 8;
/// How long a file in the middle of its way waits for another path once the devices are only
/// connected over the internet and files may not go there ([`REMOTE_FILES_TOGGLE`]). Pulling a
/// cable at home can lead over a relay for a moment. Shorter than [`STREAM_TIMEOUT`], after which
/// the other device gives up by itself.
const OFF_RELAY_WITHIN: Duration = Duration::from_secs(15);
const OFF_RELAY_CHECK: Duration = Duration::from_millis(250);

/// Why a phone storage operation failed on the platform side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    NotFound,
    Denied,
    Invalid(String),
    NoSpace,
    Unsupported,
    Failed(String),
}

impl StorageError {
    pub fn into_code_and_msg(self) -> (ErrorCode, String) {
        match self {
            StorageError::NotFound => (ErrorCode::NotFound, "not found".into()),
            StorageError::Denied => (ErrorCode::Denied, "access denied".into()),
            StorageError::Invalid(m) => (ErrorCode::BadMessage, m),
            StorageError::NoSpace => (ErrorCode::Busy, crate::error::NO_SPACE.into()),
            StorageError::Unsupported => (ErrorCode::Unsupported, "storage not available".into()),
            StorageError::Failed(m) => (ErrorCode::Internal, m),
        }
    }
}

/// An opened file on the phone ready for ranged reading (`storage.read`).
#[derive(Debug)]
pub struct StorageReadFile {
    pub source: FileSource,
    pub size: u64,
    /// Last-modified time in Unix milliseconds.
    pub modified: i64,
}

/// A folder's entries as another device listed them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageFolder {
    pub entries: Vec<StorageEntry>,
    /// Whether that's all of them: not when it has more than [`MAX_LISTED`],
    /// or the other device stopped answering with some left.
    pub complete: bool,
    /// What tells the storage it's on from another ([`crate::Platform::storage_id`]), if the
    /// other device says so.
    pub storage: Option<String>,
    /// How much room that has ([`crate::Platform::storage_space`]), if it says so.
    pub space: Option<StorageSpace>,
}

/// A background copy of a file from or to a phone's shared storage, started by
/// [`crate::Node::storage_save`] or [`crate::Node::storage_upload`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageSaveStarted {
    pub transfer_id: String,
    pub name: String,
    pub size: u64,
}

/// A folder of this device's as it was read, for every page of it.
#[derive(Debug)]
struct ReadFolder {
    /// In the order they're sent ([`in_order`]).
    entries: Vec<StorageEntry>,
    storage: Option<String>,
    space: Option<StorageSpace>,
}

type Reading = tokio::sync::watch::Receiver<Option<std::result::Result<Arc<ReadFolder>, StorageError>>>;

/// A folder being read for a device, or read and kept for its next page.
#[derive(Debug)]
struct KeptList {
    id: u64,
    path: String,
    reading: Reading,
    /// When the device last asked for a page of it.
    asked: tokio::time::Instant,
}

/// Per-node state for the storage service: one-time prompt tracking, folders
/// each connected PC has listed, debounce timestamps for `storage.changed`,
/// and active/recent background storage saves.
#[derive(Debug, Default)]
pub(crate) struct StorageState {
    prompted: HashSet<DeviceId>,
    open_folders: HashMap<DeviceId, HashSet<String>>,
    last_changed: HashMap<(DeviceId, String), Told>,
    /// Newest last.
    lists: HashMap<DeviceId, Vec<KeptList>>,
    next_list: u64,
    /// Read/write streams running now, so taking access away stops them too.
    active: HashMap<DeviceId, HashMap<u64, ActiveStream>>,
    next_active: u64,
    /// Background `storage_save` transfers, newest first when listed.
    saves: HashMap<String, Transfer>,
    save_order: VecDeque<String>,
    finished_saves: VecDeque<String>,
    /// See [`crate::Node::storage_moved_at`].
    pub(crate) moved: Option<Instant>,
    /// See [`crate::Node::storage_as_if_relayed`].
    #[cfg(feature = "test-support")]
    pub(crate) as_if_relayed: bool,
}

/// When a PC was last told that a folder changed, and whether it did again since.
#[derive(Debug, Clone, Copy)]
struct Told {
    at: Instant,
    again: bool,
}

#[derive(Debug)]
struct ActiveStream {
    cancel: CancellationToken,
    relay: bool,
}

impl StorageState {
    pub fn mark_prompted(&mut self, peer: DeviceId) -> bool {
        self.prompted.insert(peer)
    }

    pub fn clear_prompted(&mut self, peer: &DeviceId) {
        self.prompted.remove(peer);
    }

    pub fn record_open_folder(&mut self, peer: DeviceId, path: &str) {
        let set = self.open_folders.entry(peer).or_default();
        // At the cap one folder makes room, rather than every watched one going quiet.
        if set.len() >= MAX_OPEN_FOLDERS_PER_PEER
            && !set.contains(path)
            && let Some(evicted) = set.iter().next().cloned()
        {
            set.remove(&evicted);
        }
        set.insert(path.to_owned());
    }

    pub fn open_folders_all(&self) -> Vec<String> {
        let mut out: HashSet<String> = HashSet::new();
        for set in self.open_folders.values() {
            for p in set {
                out.insert(p.clone());
            }
        }
        let mut v: Vec<String> = out.into_iter().collect();
        v.sort();
        v
    }

    /// The PCs to tell now that `path` changed: at most once every [`CHANGED_DEBOUNCE`]
    /// each. A change inside that window isn't dropped (it's often the one that wrote the
    /// file): then also how long until [`Self::changed_meanwhile`] has to be asked.
    fn peers_watching(&mut self, path: &str, now: Instant) -> (Vec<DeviceId>, Option<Duration>) {
        self.last_changed
            .retain(|_, told| told.again || now.saturating_duration_since(told.at) < CHANGED_DEBOUNCE);
        let mut peers = Vec::new();
        let mut later = None;
        for (peer, folders) in &self.open_folders {
            if !folders.contains(path) {
                continue;
            }
            match self.last_changed.entry((*peer, path.to_owned())) {
                Entry::Vacant(entry) => {
                    entry.insert(Told { at: now, again: false });
                    peers.push(*peer);
                }
                Entry::Occupied(mut entry) => {
                    let told = entry.get_mut();
                    if !told.again {
                        told.again = true;
                        later = Some(CHANGED_DEBOUNCE.saturating_sub(now.saturating_duration_since(told.at)));
                    }
                }
            }
        }
        (peers, later)
    }

    /// The PCs that `path` changed for again within the window, now that it's over.
    fn changed_meanwhile(&mut self, path: &str, now: Instant) -> Vec<DeviceId> {
        let mut peers = Vec::new();
        for ((peer, of), told) in &mut self.last_changed {
            if of == path && told.again {
                *told = Told { at: now, again: false };
                peers.push(*peer);
            }
        }
        peers
    }

    /// Keeps what `reading` brings of `path` for `peer`'s next pages, and its number. `None` with
    /// too many of its folders being read already.
    fn keep_list(&mut self, peer: DeviceId, path: &str, reading: Reading) -> Option<u64> {
        let lists = self.lists.entry(peer).or_default();
        let is_read = |list: &KeptList| list.reading.borrow().is_some();
        // This one is newer.
        lists.retain(|list| list.path != path || !is_read(list));
        if lists.len() >= MOST_LISTS {
            let oldest = lists.iter().position(is_read)?;
            lists.remove(oldest);
        }
        let id = self.next_list;
        self.next_list += 1;
        let asked = tokio::time::Instant::now();
        lists.push(KeptList { id, path: path.to_owned(), reading, asked });
        Some(id)
    }

    /// The newest list of `path` kept for `peer`, which asks for a page of it.
    fn kept_list(&mut self, peer: &DeviceId, path: &str) -> Option<(u64, Reading)> {
        let list = self.lists.get_mut(peer)?.iter_mut().rev().find(|list| list.path == path)?;
        list.asked = tokio::time::Instant::now();
        Some((list.id, list.reading.clone()))
    }

    fn drop_list(&mut self, peer: &DeviceId, id: u64) {
        if let Some(lists) = self.lists.get_mut(peer) {
            lists.retain(|list| list.id != id);
            if lists.is_empty() {
                self.lists.remove(peer);
            }
        }
    }

    /// Until when the list `id` is kept, as far as is known now; `None` once it's gone.
    fn list_kept_until(&self, peer: &DeviceId, id: u64) -> Option<tokio::time::Instant> {
        let list = self.lists.get(peer)?.iter().find(|list| list.id == id)?;
        Some(list.asked + LIST_KEPT_FOR)
    }

    fn begin_active(&mut self, peer: DeviceId, relay: bool) -> (u64, CancellationToken) {
        let id = self.next_active;
        self.next_active += 1;
        let cancel = CancellationToken::new();
        self.active.entry(peer).or_default().insert(id, ActiveStream { cancel: cancel.clone(), relay });
        (id, cancel)
    }

    fn end_active(&mut self, peer: &DeviceId, id: u64) {
        if let Some(streams) = self.active.get_mut(peer) {
            streams.remove(&id);
            if streams.is_empty() {
                self.active.remove(peer);
            }
        }
    }

    /// Removes this peer's state and stops every stream it had in progress.
    pub fn remove_peer(&mut self, peer: &DeviceId) {
        self.prompted.remove(peer);
        self.open_folders.remove(peer);
        self.last_changed.retain(|(p, _), _| p != peer);
        self.lists.remove(peer);
        if let Some(streams) = self.active.remove(peer) {
            for stream in streams.into_values() {
                stream.cancel.cancel();
            }
        }
    }

    /// Stops only streams using away mode, when remote file access is revoked.
    pub fn remove_remote_peer(&mut self, peer: &DeviceId) {
        let Some(streams) = self.active.get_mut(peer) else { return };
        let relay: Vec<u64> = streams.iter().filter_map(|(id, s)| s.relay.then_some(*id)).collect();
        for id in relay {
            if let Some(stream) = streams.remove(&id) {
                stream.cancel.cancel();
            }
        }
        if streams.is_empty() {
            self.active.remove(peer);
        }
    }

    pub fn begin_save(&mut self, transfer: Transfer) {
        let id = transfer.id.clone();
        if !self.saves.contains_key(&id) {
            self.save_order.push_front(id.clone());
        }
        self.saves.insert(id, transfer);
    }

    pub fn discard_save(&mut self, id: &str) {
        if self.saves.remove(id).is_some() {
            self.save_order.retain(|x| x != id);
            self.finished_saves.retain(|x| x != id);
        }
    }

    /// Updates a tracked save transfer. Returns `false` if the transfer was
    /// already dropped by [`Self::forget_saves`] (e.g. peer unpaired while the
    /// background save task was unwinding), preventing resurrection.
    pub fn update_save(&mut self, transfer: Transfer) -> bool {
        let id = transfer.id.clone();
        if !self.saves.contains_key(&id) {
            return false;
        }
        if transfer.state.is_finished() && !self.finished_saves.contains(&id) {
            self.finished_saves.push_back(id.clone());
            while self.finished_saves.len() > FINISHED_SAVES_KEPT {
                if let Some(old) = self.finished_saves.pop_front() {
                    self.saves.remove(&old);
                    self.save_order.retain(|x| x != &old);
                }
            }
        }
        self.saves.insert(id, transfer);
        true
    }

    pub fn saves(&self) -> Vec<Transfer> {
        self.save_order.iter().filter_map(|id| self.saves.get(id).cloned()).collect()
    }

    pub fn save(&self, id: &str) -> Option<Transfer> {
        self.saves.get(id).cloned()
    }

    pub fn forget_saves(&mut self, peer: &DeviceId) {
        self.saves.retain(|_, t| &t.device != peer);
        self.save_order.retain(|id| self.saves.contains_key(id));
        self.finished_saves.retain(|id| self.saves.contains_key(id));
    }
}

/// A storage stream's place in [`StorageState::active`]; dropping it unregisters.
struct ActiveStorage {
    shared: Arc<Shared>,
    peer: DeviceId,
    id: u64,
    cancel: CancellationToken,
}

impl Drop for ActiveStorage {
    fn drop(&mut self) {
        self.shared.storage.lock().unwrap_or_else(|e| e.into_inner()).end_active(&self.peer, self.id);
    }
}

/// Marks a stream active before its permission checks: access removed either
/// before or just after them cannot slip past both.
fn begin_active(shared: &Arc<Shared>, session: &Session) -> ActiveStorage {
    let peer = session.peer;
    let relay = session.path() == crate::ConnectionPath::Relay;
    let (id, cancel) = shared.storage.lock().unwrap_or_else(|e| e.into_inner()).begin_active(peer, relay);
    ActiveStorage { shared: shared.clone(), peer, id, cancel }
}

fn peer_offers(shared: &Shared, peer: &DeviceId, cap: &str) -> Result<bool> {
    shared.store.peer_has_cap(peer, cap)
}

/// Checks if the client user explicitly turned `remote_files` (over Relay)
/// off for `peer`. A PC's `storage` toggle isn't asked: it's "show that phone
/// in File Explorer", which the mount goes by, and the app's own Files view
/// works without it.
fn pc_allows(shared: &Shared, peer: &DeviceId) -> Result<bool> {
    let toggles = shared.store.toggles(peer)?;
    let relay = shared.session(peer).is_some_and(|s| s.path() == crate::ConnectionPath::Relay);
    Ok(!relay || toggles.get(REMOTE_FILES_TOGGLE).copied() != Some(false))
}

/// Whether files may go to or from `session`'s peer over the path it has now. Asked for each piece
/// of a file: a stream that began on the cable or on Wi-Fi goes on over a relay when that's what is
/// left, which can be the phone's mobile data.
fn path_allows(shared: &Shared, session: &Session) -> bool {
    !over_relay(shared, session) || shared.toggle_on(&session.peer, REMOTE_FILES_TOGGLE)
}

#[cfg_attr(not(feature = "test-support"), allow(unused_variables))]
fn over_relay(shared: &Shared, session: &Session) -> bool {
    let relay = session.path() == crate::ConnectionPath::Relay;
    #[cfg(feature = "test-support")]
    let relay = relay || state(shared).as_if_relayed;
    relay
}

/// Holds a file while `allowed` says no, for up to [`OFF_RELAY_WITHIN`]. Whether it may go on.
async fn path_again(allowed: impl Fn() -> bool) -> bool {
    let until = tokio::time::Instant::now() + OFF_RELAY_WITHIN;
    while !allowed() {
        if tokio::time::Instant::now() >= until {
            return false;
        }
        tokio::time::sleep(OFF_RELAY_CHECK).await;
    }
    true
}

fn check_phone_allowed(
    shared: &Shared,
    peer: &DeviceId,
    cap: &str,
) -> std::result::Result<(), (ErrorCode, String)> {
    let phone = serves_phone_storage(shared);
    if !phone && cap == STORAGE_WRITE {
        return Err((ErrorCode::Denied, "a PC's folders are read only".into()));
    }
    if !shared.we_offer(cap) {
        return Err((ErrorCode::Unsupported, format!("{cap} is not offered by this device")));
    }
    // The `storage` toggle is a phone's "let this PC browse my storage". On a
    // PC the same toggle means the opposite way (browse that phone here), so
    // the PC's own folders have a toggle of their own, on top of the app's
    // "share this PC's folders" setting (`Platform::storage_list` refuses).
    if !shared.toggle_on(peer, own_storage_toggle(shared)) {
        let first_time = shared.storage.lock().unwrap_or_else(|e| e.into_inner()).mark_prompted(*peer);
        if first_time {
            shared.emit(NodeEvent::StorageRequested { device: *peer });
        }
        return Err((ErrorCode::Denied, "storage access is turned off for this device".into()));
    }
    // "Mirroring and control only while I'm near" covers browsing (#862).
    if phone && !shared.proximity_allows_now(peer) {
        return Err((
            ErrorCode::Other(crate::proximity::PHONE_AWAY.into()),
            "this phone is away from the PC".into(),
        ));
    }
    if shared.session(peer).is_some_and(|session| !path_allows(shared, &session)) {
        return Err((
            ErrorCode::Denied,
            "remote file access over away mode is turned off for this device".into(),
        ));
    }
    Ok(())
}

/// Whether this device is a phone or tablet, sharing its own storage.
pub(crate) fn serves_phone_storage(shared: &Shared) -> bool {
    matches!(
        shared.local.read().unwrap_or_else(|e| e.into_inner()).device.kind,
        nectarlink_protocol::messages::DeviceKind::Phone | nectarlink_protocol::messages::DeviceKind::Tablet
    )
}

/// The toggle that lets a device look at this device's own files.
fn own_storage_toggle(shared: &Shared) -> &'static str {
    if serves_phone_storage(shared) { TOGGLE } else { PC_FOLDERS_TOGGLE }
}

fn parent_dir_of(path: &str) -> &str {
    match path.rfind('/') {
        Some(idx) => &path[..idx],
        None => "",
    }
}

/// Notifies connected PCs that have `path` open that its contents changed.
pub(crate) async fn notify_changed(shared: &Arc<Shared>, path: String) {
    if !is_valid_storage_dir_path(&path) {
        return;
    }
    let (peers, later) = state(shared).peers_watching(&path, Instant::now());
    if let Some(wait) = later {
        let (weak, path) = (Arc::downgrade(shared), path.clone());
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            let Some(shared) = weak.upgrade() else { return };
            let peers = state(&shared).changed_meanwhile(&path, Instant::now());
            tell_changed(&shared, peers, path).await;
        });
    }
    tell_changed(shared, peers, path).await;
}

fn state(shared: &Shared) -> std::sync::MutexGuard<'_, StorageState> {
    shared.storage.lock().unwrap_or_else(|e| e.into_inner())
}

/// Part of a file just went across, or was made ready to.
fn note_moved(shared: &Shared) {
    state(shared).moved = Some(Instant::now());
}

/// Does `work` on a copy while nothing of it goes across: reading a big file here, or the other
/// device putting one in its place. Counts as moving, for up to `limit`.
async fn still_moving<T>(shared: &Shared, limit: Duration, work: impl Future<Output = T>) -> T {
    let until = tokio::time::Instant::now() + limit;
    tokio::pin!(work);
    loop {
        tokio::select! {
            biased;
            done = &mut work => return done,
            () = tokio::time::sleep(NOTE_MOVED_EVERY), if tokio::time::Instant::now() < until => {
                note_moved(shared);
            }
        }
    }
}

async fn tell_changed(shared: &Arc<Shared>, peers: Vec<DeviceId>, path: String) {
    if peers.is_empty() {
        return;
    }
    let Ok(env) = Envelope::new(types::STORAGE_CHANGED, &StorageChanged { path }) else {
        return;
    };
    for peer in peers {
        if shared.toggle_on(&peer, own_storage_toggle(shared))
            && let Some(session) = shared.session(&peer)
        {
            if session.path() == crate::ConnectionPath::Relay && !shared.toggle_on(&peer, REMOTE_FILES_TOGGLE)
            {
                continue;
            }
            let _ = session.send(env.clone()).await;
        }
    }
}

async fn notify_parent_changed(shared: &Arc<Shared>, path: &str) {
    notify_changed(shared, parent_dir_of(path).to_owned()).await;
}

/// Borrowed view of [`StorageEntries`] with identical CBOR wire layout, used to
/// size and serialize paginated slices without cloning candidate pages.
#[derive(serde::Serialize)]
struct StorageEntriesRef<'a> {
    entries: &'a [StorageEntry],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    more: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    storage: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    space: Option<StorageSpace>,
}

/// Entries as they're sent: sanitized, folders first, then by name whatever its case.
fn in_order(raw_entries: Vec<StorageEntry>) -> Vec<StorageEntry> {
    let mut keyed: Vec<(StorageEntry, String)> = raw_entries
        .into_iter()
        .filter_map(StorageEntry::sanitized)
        .map(|e| {
            let lower = e.name.to_lowercase();
            (e, lower)
        })
        .collect();
    // Sort directories first, then case-insensitively by name with original tie-break.
    keyed.sort_by(|(a, a_lower), (b, b_lower)| {
        b.is_dir.cmp(&a.is_dir).then_with(|| a_lower.cmp(b_lower)).then_with(|| a.name.cmp(&b.name))
    });
    keyed.into_iter().map(|(e, _)| e).collect()
}

/// Has `path` read for `peer`, and kept for its next pages while it asks for them. `None` with
/// too many of its folders being read already.
fn read_folder(shared: &Arc<Shared>, peer: DeviceId, path: String) -> Option<(u64, Reading)> {
    let (done, reading) = tokio::sync::watch::channel(None);
    let id = state(shared).keep_list(peer, &path, reading.clone())?;
    let (weak, platform) = (Arc::downgrade(shared), shared.platform.clone());
    let read = move || {
        let before = platform.storage_id(&path);
        let entries = in_order(platform.storage_list(&path)?);
        // A card can be changed while it's read: then it's neither's list.
        let storage = before.filter(|id| platform.storage_id(&path).as_ref() == Some(id));
        Ok(Arc::new(ReadFolder { entries, storage, space: platform.storage_space(&path) }))
    };
    tokio::spawn(async move {
        let read = tokio::task::spawn_blocking(read)
            .await
            .unwrap_or_else(|e| Err(StorageError::Failed(e.to_string())));
        let _ = done.send(Some(read));
        // Thousands of names: not kept for a device that never asks for the rest.
        loop {
            let until = weak.upgrade().and_then(|shared| state(&shared).list_kept_until(&peer, id));
            match until {
                None => return,
                Some(until) if until > tokio::time::Instant::now() => tokio::time::sleep_until(until).await,
                Some(_) => {
                    if let Some(shared) = weak.upgrade() {
                        state(&shared).drop_list(&peer, id);
                    }
                }
            }
        }
    });
    Some((id, reading))
}

/// What `reading` brings, once it's there.
async fn when_read(mut reading: Reading) -> std::result::Result<Arc<ReadFolder>, StorageError> {
    loop {
        let read = reading.borrow_and_update().clone();
        if let Some(read) = read {
            return read;
        }
        if reading.changed().await.is_err() {
            return Err(StorageError::Failed("the folder wasn't read".into()));
        }
    }
}

/// Paginates and frames a `storage.entries` reply so it fits within `max_frame_len`; `sorted`
/// is the whole folder ([`in_order`]). Also whether another page follows.
fn build_storage_list_reply(
    sorted: &[StorageEntry],
    (storage, space): (Option<&str>, Option<StorageSpace>),
    offset: u64,
    reply_to: Option<u64>,
    max_frame_len: usize,
) -> Result<(Envelope, bool)> {
    // From `offset`, as many as fit one frame; the rest are another page (`more`).
    let offset = usize::try_from(offset).unwrap_or(usize::MAX);
    let entries = sorted.get(offset..).unwrap_or_default();
    let left = entries.len();
    let mut count = left;
    let mut frame_buf = Vec::new();
    loop {
        let more = count < left;
        let body = StorageEntriesRef { entries: &entries[..count], more, storage, space };
        let candidate = Envelope::new(types::STORAGE_ENTRIES, &body)?.reply_to(reply_to);
        frame_buf.clear();
        candidate.write_cbor(&mut frame_buf);
        if frame_buf.len() <= max_frame_len || count == 0 {
            return Ok((candidate, more));
        }
        // A quarter at a time: one at a time meant thousands of
        // 1 MiB encodings for a big folder.
        count = (count * 3 / 4).min(count.saturating_sub(1));
    }
}

/// Handles incoming `storage.*` messages on the control stream.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    match env.t.as_str() {
        types::STORAGE_LIST => {
            let req = match env.body::<StorageList>() {
                Ok(r) if r.is_valid() => r,
                _ => {
                    let reply =
                        Envelope::error(ErrorCode::BadMessage, "invalid storage.list path").reply_to(env.id);
                    session.send(reply).await?;
                    return Ok(true);
                }
            };
            // Opening a folder may ask "Allow once?" while the phone can't tell
            // if it's near; what follows goes by that answer.
            if serves_phone_storage(shared)
                && shared.toggle_on(&peer, TOGGLE)
                && let Err(refusal) =
                    crate::proximity::check(shared, session, crate::proximity::Trusted::Storage).await
            {
                session.send(refusal.reply_to(env.id)).await?;
                return Ok(true);
            }
            if let Err((code, msg)) = check_phone_allowed(shared, &peer, STORAGE_READ) {
                session.send(Envelope::error(code, msg).reply_to(env.id)).await?;
                return Ok(true);
            }
            shared.storage.lock().unwrap_or_else(|e| e.into_inner()).record_open_folder(peer, &req.path);
            // The first page is of the folder as it is now. The others, and one asked for again,
            // are of the list that's there or on its way.
            let kept =
                if req.offset > 0 || req.asks > 1 { state(shared).kept_list(&peer, &req.path) } else { None };
            let Some((id, reading)) = kept.or_else(|| read_folder(shared, peer, req.path)) else {
                let reply = Envelope::error(ErrorCode::Busy, "too many folders at once");
                session.send(reply.reply_to(env.id)).await?;
                return Ok(true);
            };
            let read = when_read(reading);
            let read = if req.asks > 0 {
                let Ok(read) = tokio::time::timeout(WORKING_AFTER, read).await else {
                    let body = StorageEntries { more: true, working: true, ..Default::default() };
                    let reply = Envelope::new(types::STORAGE_ENTRIES, &body)?.reply_to(env.id);
                    session.send(reply).await?;
                    return Ok(true);
                };
                read
            } else {
                read.await
            };
            match read {
                Ok(folder) => {
                    let space = folder.space.filter(|_| req.offset == 0);
                    let (reply, more) = build_storage_list_reply(
                        &folder.entries,
                        (folder.storage.as_deref(), space),
                        req.offset,
                        env.id,
                        MAX_FRAME_LEN,
                    )?;
                    if !more {
                        state(shared).drop_list(&peer, id);
                    }
                    session.send(reply).await?;
                }
                Err(err) => {
                    state(shared).drop_list(&peer, id);
                    let (code, msg) = err.into_code_and_msg();
                    session.send(Envelope::error(code, msg).reply_to(env.id)).await?;
                }
            }
            Ok(true)
        }
        types::STORAGE_MKDIR => {
            let req = match env.body::<StorageMkdir>() {
                Ok(r) if r.is_valid() => r,
                _ => {
                    let reply =
                        Envelope::error(ErrorCode::BadMessage, "invalid storage.mkdir path").reply_to(env.id);
                    session.send(reply).await?;
                    return Ok(true);
                }
            };
            if let Err((code, msg)) = check_phone_allowed(shared, &peer, STORAGE_WRITE) {
                session.send(Envelope::error(code, msg).reply_to(env.id)).await?;
                return Ok(true);
            }
            let platform = shared.platform.clone();
            let path = req.path.clone();
            let res = tokio::task::spawn_blocking(move || platform.storage_mkdir(&path))
                .await
                .unwrap_or_else(|e| Err(StorageError::Failed(e.to_string())));
            match res {
                Ok(()) => {
                    session.send(Envelope::empty(types::OK).reply_to(env.id)).await?;
                    notify_parent_changed(shared, &req.path).await;
                }
                Err(err) => {
                    let (code, msg) = err.into_code_and_msg();
                    session.send(Envelope::error(code, msg).reply_to(env.id)).await?;
                }
            }
            Ok(true)
        }
        types::STORAGE_RENAME => {
            let req = match env.body::<StorageRename>() {
                Ok(r) if r.is_valid() => r,
                _ => {
                    let reply = Envelope::error(ErrorCode::BadMessage, "invalid storage.rename paths")
                        .reply_to(env.id);
                    session.send(reply).await?;
                    return Ok(true);
                }
            };
            if let Err((code, msg)) = check_phone_allowed(shared, &peer, STORAGE_WRITE) {
                session.send(Envelope::error(code, msg).reply_to(env.id)).await?;
                return Ok(true);
            }
            let platform = shared.platform.clone();
            let from = req.from.clone();
            let to = req.to.clone();
            let replace = req.replace;
            let res = tokio::task::spawn_blocking(move || platform.storage_rename(&from, &to, replace))
                .await
                .unwrap_or_else(|e| Err(StorageError::Failed(e.to_string())));
            match res {
                Ok(()) => {
                    session.send(Envelope::empty(types::OK).reply_to(env.id)).await?;
                    notify_parent_changed(shared, &req.from).await;
                    if parent_dir_of(&req.from) != parent_dir_of(&req.to) {
                        notify_parent_changed(shared, &req.to).await;
                    }
                }
                Err(err) => {
                    let (code, msg) = err.into_code_and_msg();
                    session.send(Envelope::error(code, msg).reply_to(env.id)).await?;
                }
            }
            Ok(true)
        }
        types::STORAGE_DELETE => {
            let req = match env.body::<StorageDelete>() {
                Ok(r) if r.is_valid() => r,
                _ => {
                    let reply = Envelope::error(ErrorCode::BadMessage, "invalid storage.delete path")
                        .reply_to(env.id);
                    session.send(reply).await?;
                    return Ok(true);
                }
            };
            if let Err((code, msg)) = check_phone_allowed(shared, &peer, STORAGE_WRITE) {
                session.send(Envelope::error(code, msg).reply_to(env.id)).await?;
                return Ok(true);
            }
            let platform = shared.platform.clone();
            let path = req.path.clone();
            let (confirmed, only_empty) = (req.confirmed, req.only_empty);
            let remove = move || {
                if only_empty {
                    platform.storage_remove_empty_folder(&path)
                } else {
                    platform.storage_delete(&path, confirmed)
                }
            };
            let res = tokio::task::spawn_blocking(remove)
                .await
                .unwrap_or_else(|e| Err(StorageError::Failed(e.to_string())));
            match res {
                Ok(()) => {
                    session.send(Envelope::empty(types::OK).reply_to(env.id)).await?;
                    notify_parent_changed(shared, &req.path).await;
                }
                Err(err) => {
                    let (code, msg) = err.into_code_and_msg();
                    session.send(Envelope::error(code, msg).reply_to(env.id)).await?;
                }
            }
            Ok(true)
        }
        types::STORAGE_THUMB => {
            let req = match env.body::<StorageThumb>() {
                Ok(r) if r.is_valid() => r,
                _ => {
                    let reply =
                        Envelope::error(ErrorCode::BadMessage, "invalid storage.thumb path").reply_to(env.id);
                    session.send(reply).await?;
                    return Ok(true);
                }
            };
            if !shared.we_offer(STORAGE_READ) {
                session
                    .send(
                        Envelope::error(
                            ErrorCode::Unsupported,
                            format!("{STORAGE_READ} is not offered by this device"),
                        )
                        .reply_to(env.id),
                    )
                    .await?;
                return Ok(true);
            }
            if let Err((code, msg)) = check_phone_allowed(shared, &peer, STORAGE_THUMB) {
                session.send(Envelope::error(code, msg).reply_to(env.id)).await?;
                return Ok(true);
            }
            let platform = shared.platform.clone();
            let path = req.path;
            let res = tokio::task::spawn_blocking(move || platform.storage_thumb(&path))
                .await
                .unwrap_or_else(|e| Err(StorageError::Failed(e.to_string())));
            match res {
                Ok(data) if !data.is_empty() && data.len() <= storage::MAX_THUMB_BYTES => {
                    let body = StorageThumbData { data };
                    let reply = Envelope::new(types::STORAGE_THUMB_DATA, &body)?.reply_to(env.id);
                    session.send(reply).await?;
                }
                Ok(_) => {
                    session
                        .send(Envelope::error(ErrorCode::NotFound, "no thumbnail").reply_to(env.id))
                        .await?;
                }
                Err(err) => {
                    let (code, msg) = err.into_code_and_msg();
                    session.send(Envelope::error(code, msg).reply_to(env.id)).await?;
                }
            }
            Ok(true)
        }
        types::STORAGE_CHANGED => {
            if let Ok(changed) = env.body::<StorageChanged>()
                && changed.is_valid()
                && pc_allows(shared, &peer).unwrap_or(true)
            {
                shared.emit(NodeEvent::StorageChanged { device: peer, path: changed.path });
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Serves an incoming `storage/read` stream on the phone (`docs/protocol/storage.md` §4.1).
pub(crate) async fn serve_read(
    shared: Arc<Shared>,
    session: &Session,
    mut send: SendStream,
    mut recv: RecvStream,
) {
    let peer = session.peer;
    let Ok(Ok(Some(bytes))) = tokio::time::timeout(STREAM_TIMEOUT, read_frame(&mut recv)).await else {
        return;
    };
    let Ok(env) = Envelope::from_cbor(&bytes) else {
        return;
    };
    let req = match env.expect_body::<StorageRead>(types::STORAGE_READ) {
        Ok(r) if r.is_valid() => r,
        _ => {
            let reply = Envelope::error(ErrorCode::BadMessage, "invalid storage.read").reply_to(env.id);
            let _ = write_frame(&mut send, &reply.to_cbor()).await;
            let _ = send.finish();
            return;
        }
    };
    let active = begin_active(&shared, session);
    if serves_phone_storage(&shared)
        && shared.toggle_on(&peer, TOGGLE)
        && let Err(refusal) =
            crate::proximity::check(&shared, session, crate::proximity::Trusted::Storage).await
    {
        let _ = write_frame(&mut send, &refusal.reply_to(env.id).to_cbor()).await;
        let _ = send.finish();
        return;
    }
    if let Err((code, msg)) = check_phone_allowed(&shared, &peer, STORAGE_READ) {
        let reply = Envelope::error(code, msg).reply_to(env.id);
        let _ = write_frame(&mut send, &reply.to_cbor()).await;
        let _ = send.finish();
        return;
    }
    if active.cancel.is_cancelled() {
        return;
    }

    let platform = shared.platform.clone();
    let path = req.path.clone();
    let opened = tokio::task::spawn_blocking(move || platform.storage_open_read(&path))
        .await
        .unwrap_or_else(|e| Err(StorageError::Failed(e.to_string())));

    let file = match opened {
        Ok(f) => f,
        Err(err) => {
            let (code, msg) = err.into_code_and_msg();
            let reply = Envelope::error(code, msg).reply_to(env.id);
            let _ = write_frame(&mut send, &reply.to_cbor()).await;
            let _ = send.finish();
            return;
        }
    };

    let avail = file.size.saturating_sub(req.offset);
    let to_send = req.length.map_or(avail, |l| l.min(avail));
    let meta = StorageReadMeta { size: file.size, modified: file.modified.max(0), length: to_send };
    let Ok(reply) = Envelope::new(types::STORAGE_READ_META, &meta).map(|e| e.reply_to(env.id)) else {
        return;
    };
    if write_frame(&mut send, &reply.to_cbor()).await.is_err() {
        return;
    }
    if to_send == 0 {
        let _ = send.finish();
        return;
    }

    let offset = req.offset;
    let source = file.source;
    let platform = shared.platform.clone();
    let (tx, mut rx) = tokio::sync::mpsc::channel::<std::result::Result<Bytes, String>>(8);
    tokio::task::spawn_blocking(move || {
        let mut std_file: std::fs::File = match source {
            FileSource::Path(p) => match std::fs::File::open(p) {
                Ok(f) => f,
                Err(e) => {
                    let _ = tx.blocking_send(Err(e.to_string()));
                    return;
                }
            },
            FileSource::Resolved(p) => match crate::transfer::own_file::open_resolved(&p) {
                Ok(f) => f,
                Err(e) => {
                    let _ = tx.blocking_send(Err(e.to_string()));
                    return;
                }
            },
            FileSource::File(f) => f,
            FileSource::Uri(uri) => match platform.open_uri(&uri) {
                Ok(f) => f,
                Err(e) => {
                    let _ = tx.blocking_send(Err(e));
                    return;
                }
            },
        };
        if offset > 0 && std_file.seek(SeekFrom::Start(offset)).is_err() {
            let _ = tx.blocking_send(Err("seek failed".into()));
            return;
        }
        let mut remaining = to_send;
        while remaining > 0 {
            let want = (remaining as usize).min(CHUNK_SIZE);
            let mut buf = vec![0u8; want];
            match std_file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    buf.truncate(n);
                    remaining -= n as u64;
                    if tx.blocking_send(Ok(Bytes::from(buf))).is_err() {
                        return;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    let _ = tx.blocking_send(Err(e.to_string()));
                    return;
                }
            }
        }
    });

    let mut sent = 0u64;
    while sent < to_send {
        let chunk = tokio::select! {
            () = active.cancel.cancelled() => None,
            chunk = rx.recv() => chunk,
        };
        // Stopped, unreadable, or shorter than it was: dropping the stream
        // would end it like a whole file, so it's reset for the reader to see.
        let Some(Ok(bytes)) = chunk else {
            let _ = send.reset(iroh::endpoint::VarInt::from_u32(READ_BROKE_OFF));
            return;
        };
        let goes_on = tokio::select! {
            () = active.cancel.cancelled() => false,
            goes_on = path_again(|| path_allows(&shared, session)) => goes_on,
        };
        if !goes_on {
            let _ = send.reset(iroh::endpoint::VarInt::from_u32(READ_BROKE_OFF));
            return;
        }
        sent += bytes.len() as u64;
        if send.write_chunk(bytes).await.is_err() {
            return;
        }
    }
    let _ = send.finish();
}

/// Staging files a `storage/write` is using now. A second write of the same
/// file (a client retrying while its first attempt still runs) is refused
/// rather than both writing one staging file at once.
static WRITING: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// A staging file taken in [`WRITING`], given back when dropped.
struct Writing(PathBuf);

impl Writing {
    fn take(path: &Path) -> Option<Self> {
        let mut writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        if writing.iter().any(|p| p == path) {
            return None;
        }
        writing.push(path.to_path_buf());
        Some(Self(path.to_path_buf()))
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        let mut writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        writing.retain(|p| *p != self.0);
        // The staging folders go with the last file in them. Taking a file
        // comes before making its folder, so none in use is removed.
        for dir in self.0.ancestors().skip(1).take(2) {
            if writing.iter().any(|p| p.starts_with(dir)) || std::fs::remove_dir(dir).is_err() {
                break;
            }
        }
    }
}

fn staging_id(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn staging_file_path(staging: &Path, peer: &DeviceId, offer: &StorageWriteOffer) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    offer.path.hash(&mut hasher);
    offer.size.hash(&mut hasher);
    offer.modified.hash(&mut hasher);
    offer.blake3.as_deref().unwrap_or("").hash(&mut hasher);
    let path_hash = hasher.finish();
    staging.join(peer.to_string()).join(format!("{}-{path_hash:016x}.part", staging_id(&offer.id)))
}

/// Whether an upload to `path` may go there: `replaces` names the versions it
/// may replace (see [`StorageWriteOffer::replaces`]). Otherwise what to answer.
fn may_replace(
    platform: &dyn crate::Platform,
    path: &str,
    replaces: Option<&[StorageVersion]>,
) -> std::result::Result<(), (ErrorCode, String)> {
    let Some(replaces) = replaces else { return Ok(()) };
    let may = match platform.storage_open_read(path) {
        Ok(there) => {
            let there = StorageVersion { size: there.size, modified: there.modified.max(0) };
            replaces.iter().any(|v| (v.size, v.modified.max(0)) == (there.size, there.modified))
        }
        // Gone since: nothing is lost by putting this one there.
        Err(StorageError::NotFound) => true,
        // Can't tell what's there, so nothing takes its place.
        Err(e) => return Err(e.into_code_and_msg()),
    };
    if may {
        Ok(())
    } else {
        Err((ErrorCode::Other(storage::CHANGED.into()), "another version of the file is there".into()))
    }
}

/// Writes what arrived but wasn't written yet, so a retry goes on after it.
async fn keep_piece(file: &mut tokio::fs::File, piece: &[u8]) {
    let _ = file.write_all(piece).await;
    let _ = file.flush().await;
}

/// Serves an incoming `storage/write` stream on the phone (`docs/protocol/storage.md` §4.2).
pub(crate) async fn serve_write(
    shared: Arc<Shared>,
    session: &Session,
    mut send: SendStream,
    mut recv: RecvStream,
) {
    let peer = session.peer;
    let Ok(Ok(Some(bytes))) = tokio::time::timeout(STREAM_TIMEOUT, read_frame(&mut recv)).await else {
        return;
    };
    let Ok(env) = Envelope::from_cbor(&bytes) else {
        return;
    };
    let offer = match env.expect_body::<StorageWriteOffer>(types::STORAGE_WRITE) {
        Ok(o) if o.is_valid() => o,
        _ => {
            let reply = Envelope::error(ErrorCode::BadMessage, "invalid storage.write").reply_to(env.id);
            let _ = write_frame(&mut send, &reply.to_cbor()).await;
            let _ = send.finish();
            return;
        }
    };
    let active = begin_active(&shared, session);
    if serves_phone_storage(&shared)
        && shared.toggle_on(&peer, TOGGLE)
        && let Err(refusal) =
            crate::proximity::check(&shared, session, crate::proximity::Trusted::Storage).await
    {
        let _ = write_frame(&mut send, &refusal.reply_to(env.id).to_cbor()).await;
        let _ = send.finish();
        return;
    }
    if let Err((code, msg)) = check_phone_allowed(&shared, &peer, STORAGE_WRITE) {
        let reply = Envelope::error(code, msg).reply_to(env.id);
        let _ = write_frame(&mut send, &reply.to_cbor()).await;
        let _ = send.finish();
        return;
    }
    if active.cancel.is_cancelled() {
        return;
    }

    // Looked at before the upload, to spare it, and again right before the file
    // takes its place.
    if offer.replaces.is_some() {
        let (platform, path, replaces) =
            (shared.platform.clone(), offer.path.clone(), offer.replaces.clone());
        let looked = tokio::task::spawn_blocking(move || may_replace(&*platform, &path, replaces.as_deref()))
            .await
            .unwrap_or_else(|e| Err((ErrorCode::Internal, e.to_string())));
        if let Err((code, msg)) = looked {
            let reply = Envelope::error(code, msg).reply_to(env.id);
            let _ = write_frame(&mut send, &reply.to_cbor()).await;
            let _ = send.finish();
            return;
        }
    }

    // Beside where it goes when the platform knows a place there: putting the
    // file in its place is a rename then, and needs no room for a second copy.
    let platform = shared.platform.clone();
    let path = offer.path.clone();
    let staging = tokio::task::spawn_blocking(move || platform.storage_staging_dir(&path))
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| shared.incoming_dir().join("storage"));
    let part_path = staging_file_path(&staging, &peer, &offer);
    // Held to the end: resuming, writing, checking and saving are one.
    let Some(_writing) = Writing::take(&part_path) else {
        let reply = Envelope::error(ErrorCode::Busy, "this file is already being written").reply_to(env.id);
        let _ = write_frame(&mut send, &reply.to_cbor()).await;
        let _ = send.finish();
        return;
    };
    if let Some(parent) = part_path.parent()
        && tokio::fs::create_dir_all(parent).await.is_err()
    {
        let reply = Envelope::error(ErrorCode::Internal, "cannot create staging directory").reply_to(env.id);
        let _ = write_frame(&mut send, &reply.to_cbor()).await;
        let _ = send.finish();
        return;
    }

    let existing_len = tokio::fs::metadata(&part_path).await.map(|m| m.len()).unwrap_or(0);
    let have = if existing_len <= offer.size { existing_len } else { 0 };
    let to_come = offer.size.saturating_sub(have);
    if let Some(parent) = part_path.parent()
        && crate::transfer::free_space(parent)
            .is_some_and(|free| free < to_come.saturating_add(crate::transfer::SPACE_MARGIN))
    {
        let reply = Envelope::error(ErrorCode::Busy, crate::error::NO_SPACE).reply_to(env.id);
        let _ = write_frame(&mut send, &reply.to_cbor()).await;
        let _ = send.finish();
        return;
    }

    let mut file = match tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(have == 0)
        .open(&part_path)
        .await
    {
        Ok(f) => f,
        Err(_) => {
            let reply = Envelope::error(ErrorCode::Internal, "cannot open staging file").reply_to(env.id);
            let _ = write_frame(&mut send, &reply.to_cbor()).await;
            let _ = send.finish();
            return;
        }
    };
    if have > 0 && file.seek(SeekFrom::Start(have)).await.is_err() {
        let _ = tokio::fs::remove_file(&part_path).await;
        return;
    }

    let Ok(accept) =
        Envelope::new(types::STORAGE_WRITE_ACCEPT, &StorageWriteAccept { have }).map(|e| e.reply_to(env.id))
    else {
        return;
    };
    if write_frame(&mut send, &accept.to_cbor()).await.is_err() {
        return;
    }

    // The digest is worked out as the file arrives. One that goes on from an
    // earlier try is read whole at the end instead.
    let mut hasher = (have == 0 && offer.blake3.is_some()).then(blake3::Hasher::new);
    let mut piece: Vec<u8> = Vec::new();
    let mut received = have;
    while received < offer.size {
        // Not taken from the stream, the rest waits on the other device.
        let goes_on = tokio::select! {
            () = active.cancel.cancelled() => false,
            goes_on = path_again(|| path_allows(&shared, session)) => goes_on,
        };
        if !goes_on {
            keep_piece(&mut file, &piece).await;
            return;
        }
        let read = tokio::select! {
            () = active.cancel.cancelled() => {
                keep_piece(&mut file, &piece).await;
                return;
            }
            read = tokio::time::timeout(STREAM_TIMEOUT, recv.read_chunk(CHUNK_SIZE)) => read,
        };
        match read {
            Ok(Ok(Some(chunk))) => {
                if chunk.is_empty() {
                    break;
                }
                let next = received.saturating_add(chunk.len() as u64);
                if next > offer.size {
                    let _ = file.flush().await;
                    drop(file);
                    let _ = tokio::fs::remove_file(&part_path).await;
                    let reply = Envelope::error(ErrorCode::BadMessage, "too many bytes sent");
                    let _ = write_frame(&mut send, &reply.to_cbor()).await;
                    let _ = send.finish();
                    return;
                }
                piece.extend_from_slice(&chunk);
                received = next;
                if piece.len() < WRITE_PIECE && received < offer.size {
                    continue;
                }
                if let Some(hasher) = hasher.as_mut() {
                    hasher.update(&piece);
                }
                if file.write_all(&piece).await.is_err() {
                    let _ = file.flush().await;
                    let reply = Envelope::error(ErrorCode::Busy, "write failed");
                    let _ = write_frame(&mut send, &reply.to_cbor()).await;
                    let _ = send.finish();
                    return;
                }
                piece.clear();
            }
            Ok(Ok(None)) => {
                keep_piece(&mut file, &piece).await;
                break;
            }
            _ => {
                keep_piece(&mut file, &piece).await;
                return;
            }
        }
    }

    if file.flush().await.is_err() || file.sync_all().await.is_err() {
        return;
    }
    drop(file);

    if received != offer.size {
        // Keep the partial staging file so a retry with the same `id` resumes.
        return;
    }

    if let Some(expected) = offer.blake3.clone() {
        let ok = if let Some(hasher) = hasher {
            hasher.finalize().to_hex().eq_ignore_ascii_case(&expected)
        } else {
            let check_path = part_path.clone();
            tokio::task::spawn_blocking(move || {
                std::fs::File::open(&check_path)
                    .and_then(crate::transfer::hash_whole_file)
                    .map(|(_, _, actual)| actual.eq_ignore_ascii_case(&expected))
            })
            .await
            .ok()
            .and_then(std::result::Result::ok)
            .unwrap_or(false)
        };
        if !ok {
            let _ = tokio::fs::remove_file(&part_path).await;
            let reply = Envelope::error(ErrorCode::BadMessage, "blake3 integrity check failed");
            let _ = write_frame(&mut send, &reply.to_cbor()).await;
            let _ = send.finish();
            return;
        }
    }

    let platform = shared.platform.clone();
    let dest_path = offer.path.clone();
    let staged = part_path.clone();
    let (modified, replaces) = (offer.modified, offer.replaces.clone());
    let res = tokio::task::spawn_blocking(move || {
        may_replace(&*platform, &dest_path, replaces.as_deref())?;
        platform.storage_write(&dest_path, &staged, modified).map_err(StorageError::into_code_and_msg)
    })
    .await
    .unwrap_or_else(|e| Err((ErrorCode::Internal, e.to_string())));
    let _ = tokio::fs::remove_file(&part_path).await;

    match res {
        Ok(done) => {
            if let Ok(env) = Envelope::new(types::STORAGE_WRITE_DONE, &done) {
                let _ = write_frame(&mut send, &env.to_cbor()).await;
            }
            let _ = send.finish();
            // Let the confirmation reach the sender before the stream closes.
            let _ = tokio::time::timeout(Duration::from_secs(2), send.stopped()).await;
            notify_parent_changed(&shared, &offer.path).await;
        }
        Err((code, msg)) => {
            let reply = Envelope::error(code, msg);
            let _ = write_frame(&mut send, &reply.to_cbor()).await;
            let _ = send.finish();
            let _ = tokio::time::timeout(Duration::from_secs(2), send.stopped()).await;
        }
    }
}

mod client;
mod fetch;
mod folder;

pub(crate) use client::*;
pub(crate) use fetch::*;
pub use fetch::{StorageFetchOptions, StorageFetchProgress, StorageFetched};
pub use folder::*;

#[cfg(test)]
mod tests;
