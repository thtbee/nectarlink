// SPDX-License-Identifier: MPL-2.0
//! Phone storage in File Explorer (`docs/protocol/storage.md`).
//!
//! A phone that offers `storage.read` / `storage.write` lets a paired PC
//! (while the `storage` per-device toggle is on) list directories, read file
//! ranges on a dedicated stream, upload files with resume on a dedicated
//! stream, and create folders, rename and delete entries.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use bytes::Bytes;
use iroh::endpoint::{RecvStream, SendStream};
pub use nectarlink_protocol::messages::{
    StorageChanged, StorageDelete, StorageEntries, StorageEntry, StorageList, StorageMkdir, StorageRead,
    StorageReadMeta, StorageRename, StorageThumb, StorageThumbData, StorageWriteAccept, StorageWriteDone,
    StorageWriteOffer, is_valid_storage_dir_path, is_valid_storage_id, is_valid_storage_name,
    is_valid_storage_path,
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

const STREAM_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a write the phone answers BUSY (still finishing the same file) is
/// offered again, and how often.
const BUSY_RETRY_FOR: Duration = Duration::from_secs(5);
const BUSY_RETRY_EVERY: Duration = Duration::from_millis(200);
const CHUNK_SIZE: usize = 64 * 1024;
const SAVE_PROGRESS_EVERY: Duration = Duration::from_millis(200);
const FINISHED_SAVES_KEPT: usize = 64;
const MAX_OPEN_FOLDERS_PER_PEER: usize = 256;
const CHANGED_DEBOUNCE: Duration = Duration::from_millis(250);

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
            StorageError::NoSpace => (ErrorCode::Busy, "not enough space".into()),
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

/// A background copy of a phone shared-storage file started by [`crate::Node::storage_save`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageSaveStarted {
    pub transfer_id: String,
    pub name: String,
    pub size: u64,
}

/// Per-node state for the storage service: one-time prompt tracking, folders
/// each connected PC has listed, debounce timestamps for `storage.changed`,
/// and active/recent background storage saves.
#[derive(Debug, Default)]
pub(crate) struct StorageState {
    prompted: HashSet<DeviceId>,
    open_folders: HashMap<DeviceId, HashSet<String>>,
    last_changed: HashMap<(DeviceId, String), Instant>,
    /// Read/write streams running now, so taking access away stops them too.
    active: HashMap<DeviceId, HashMap<u64, ActiveStream>>,
    next_active: u64,
    /// Background `storage_save` transfers, newest first when listed.
    saves: HashMap<String, Transfer>,
    save_order: VecDeque<String>,
    finished_saves: VecDeque<String>,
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

    pub fn peers_watching(&mut self, path: &str, now: Instant) -> Vec<DeviceId> {
        let mut peers = Vec::new();
        for (peer, folders) in &self.open_folders {
            if folders.contains(path) {
                let key = (*peer, path.to_owned());
                let should_send = self
                    .last_changed
                    .get(&key)
                    .is_none_or(|prev| now.saturating_duration_since(*prev) >= CHANGED_DEBOUNCE);
                if should_send {
                    self.last_changed.insert(key, now);
                    peers.push(*peer);
                }
            }
        }
        peers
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

/// Checks if the client user explicitly turned `storage` (a PC browsing a
/// phone) or `remote_files` (over Relay) off for `peer`.
fn pc_allows(shared: &Shared, peer: &DeviceId) -> Result<bool> {
    let toggles = shared.store.toggles(peer)?;
    // A PC's `storage` toggle is "browse that phone here"; a phone's is "let
    // that PC browse me", which says nothing about browsing the PC.
    if !serves_phone_storage(shared) && toggles.get(TOGGLE).copied() == Some(false) {
        return Ok(false);
    }
    if shared.session(peer).is_some_and(|s| s.path() == crate::ConnectionPath::Relay)
        && toggles.get(REMOTE_FILES_TOGGLE).copied() == Some(false)
    {
        return Ok(false);
    }
    Ok(true)
}

fn check_phone_allowed(
    shared: &Shared,
    peer: &DeviceId,
    cap: &str,
) -> std::result::Result<(), (ErrorCode, String)> {
    if !shared.we_offer(cap) {
        return Err((ErrorCode::Unsupported, format!("{cap} is not offered by this device")));
    }
    // The `storage` toggle is a phone's "let this PC browse my storage". On a
    // PC the same toggle means the opposite way (browse that phone here), so
    // it doesn't gate the PC's own folders: the app's "share this PC's
    // folders" setting does (`Platform::storage_list` and friends refuse).
    if serves_phone_storage(shared) && !shared.toggle_on(peer, TOGGLE) {
        let first_time = shared.storage.lock().unwrap_or_else(|e| e.into_inner()).mark_prompted(*peer);
        if first_time {
            shared.emit(NodeEvent::StorageRequested { device: *peer });
        }
        return Err((ErrorCode::Denied, "storage access is turned off for this device".into()));
    }
    // "Mirroring and control only while I'm near" covers browsing (#862).
    if serves_phone_storage(shared) && !shared.proximity_allows_now(peer) {
        return Err((
            ErrorCode::Other(crate::proximity::PHONE_AWAY.into()),
            "this phone is away from the PC".into(),
        ));
    }
    if shared.session(peer).is_some_and(|s| s.path() == crate::ConnectionPath::Relay)
        && !shared.toggle_on(peer, REMOTE_FILES_TOGGLE)
    {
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
    let peers = {
        let mut st = shared.storage.lock().unwrap_or_else(|e| e.into_inner());
        st.peers_watching(&path, Instant::now())
    };
    if peers.is_empty() {
        return;
    }
    let Ok(env) = Envelope::new(types::STORAGE_CHANGED, &StorageChanged { path }) else {
        return;
    };
    for peer in peers {
        // A phone's `storage` toggle gates access to the phone. On a PC the
        // same toggle means browsing that phone here, so it must not silence
        // changes in the PC folders the phone is allowed to browse.
        if (!serves_phone_storage(shared) || shared.toggle_on(&peer, TOGGLE))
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
}

/// Sanitizes, sorts, paginates, and frames a `storage.entries` reply so it
/// fits within `max_frame_len`.
fn build_storage_list_reply(
    raw_entries: Vec<StorageEntry>,
    offset: u64,
    reply_to: Option<u64>,
    max_frame_len: usize,
) -> Result<Envelope> {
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
    // From `offset`, as many as fit one frame; the rest are another page (`more`).
    let offset = usize::try_from(offset).unwrap_or(usize::MAX);
    let entries: Vec<StorageEntry> = keyed.into_iter().skip(offset).map(|(e, _)| e).collect();
    let left = entries.len();
    let mut count = left;
    let mut frame_buf = Vec::new();
    loop {
        let more = count < left;
        let body = StorageEntriesRef { entries: &entries[..count], more };
        let candidate = Envelope::new(types::STORAGE_ENTRIES, &body)?.reply_to(reply_to);
        frame_buf.clear();
        candidate.write_cbor(&mut frame_buf);
        if frame_buf.len() <= max_frame_len || count == 0 {
            return Ok(candidate);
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
            let platform = shared.platform.clone();
            let path = req.path;
            let res = tokio::task::spawn_blocking(move || platform.storage_list(&path))
                .await
                .unwrap_or_else(|e| Err(StorageError::Failed(e.to_string())));
            match res {
                Ok(raw_entries) => {
                    let reply = build_storage_list_reply(raw_entries, req.offset, env.id, MAX_FRAME_LEN)?;
                    session.send(reply).await?;
                }
                Err(err) => {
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
            let confirmed = req.confirmed;
            let res = tokio::task::spawn_blocking(move || platform.storage_delete(&path, confirmed))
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

    while let Some(chunk) = tokio::select! {
        () = active.cancel.cancelled() => return,
        chunk = rx.recv() => chunk,
    } {
        match chunk {
            Ok(bytes) => {
                if send.write_chunk(bytes).await.is_err() {
                    return;
                }
            }
            Err(_) => return,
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
        WRITING.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| *p != self.0);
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

fn staging_file_path(shared: &Shared, peer: &DeviceId, offer: &StorageWriteOffer) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    offer.path.hash(&mut hasher);
    offer.size.hash(&mut hasher);
    offer.modified.hash(&mut hasher);
    offer.blake3.as_deref().unwrap_or("").hash(&mut hasher);
    let path_hash = hasher.finish();
    shared
        .incoming_dir()
        .join("storage")
        .join(peer.to_string())
        .join(format!("{}-{path_hash:016x}.part", staging_id(&offer.id)))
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

    let part_path = staging_file_path(&shared, &peer, &offer);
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
        let reply = Envelope::error(ErrorCode::Busy, "not enough space").reply_to(env.id);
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

    let mut received = have;
    while received < offer.size {
        let read = tokio::select! {
            () = active.cancel.cancelled() => {
                let _ = file.flush().await;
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
                if file.write_all(&chunk).await.is_err() {
                    let _ = file.flush().await;
                    let reply = Envelope::error(ErrorCode::Busy, "write failed");
                    let _ = write_frame(&mut send, &reply.to_cbor()).await;
                    let _ = send.finish();
                    return;
                }
                received = next;
            }
            Ok(Ok(None)) => break,
            _ => {
                let _ = file.flush().await;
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
        let check_path = part_path.clone();
        let ok = tokio::task::spawn_blocking(move || {
            std::fs::File::open(&check_path)
                .and_then(crate::transfer::hash_whole_file)
                .map(|(_, _, actual)| actual.eq_ignore_ascii_case(&expected))
        })
        .await
        .ok()
        .and_then(std::result::Result::ok)
        .unwrap_or(false);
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
    let modified = offer.modified;
    let res = tokio::task::spawn_blocking(move || platform.storage_write(&dest_path, &staged, modified))
        .await
        .unwrap_or_else(|e| Err(StorageError::Failed(e.to_string())));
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
        Err(err) => {
            let (code, msg) = err.into_code_and_msg();
            let reply = Envelope::error(code, msg);
            let _ = write_frame(&mut send, &reply.to_cbor()).await;
            let _ = send.finish();
            let _ = tokio::time::timeout(Duration::from_secs(2), send.stopped()).await;
        }
    }
}

// ---- PC-side client operations ----

pub(crate) fn new_upload_id() -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    (0..24).map(|_| ALPHABET[rand::random_range(0..ALPHABET.len())] as char).collect()
}

pub(crate) async fn list(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    path: String,
) -> Result<Vec<StorageEntry>> {
    if !is_valid_storage_dir_path(&path) {
        return Err(Error::Protocol("invalid storage directory path".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_READ)? {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }
    // Page by page: a folder of thousands of photos doesn't fit one answer.
    let mut all: Vec<StorageEntry> = Vec::new();
    loop {
        let offset = all.len() as u64;
        let req = Envelope::new(types::STORAGE_LIST, &StorageList { path: path.clone(), offset })?;
        let reply = session.request(req, REQUEST_TIMEOUT).await?;
        let body: StorageEntries = reply.expect_body(types::STORAGE_ENTRIES)?;
        let got = body.entries.len();
        all.extend(body.entries);
        if !body.more || got == 0 || all.len() >= MAX_LISTED {
            break;
        }
    }
    Ok(all.into_iter().filter_map(StorageEntry::sanitized).collect())
}

pub(crate) async fn mkdir(shared: &Arc<Shared>, session: &Arc<Session>, path: String) -> Result<()> {
    if !is_valid_storage_path(&path) {
        return Err(Error::Protocol("invalid storage path".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_WRITE)? {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }
    let req = Envelope::new(types::STORAGE_MKDIR, &StorageMkdir { path })?;
    session.request(req, REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

pub(crate) async fn rename(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    from: String,
    to: String,
    replace: bool,
) -> Result<()> {
    let body = StorageRename { from, to, replace };
    if !body.is_valid() {
        return Err(Error::Protocol("invalid storage rename path".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_WRITE)? {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }
    let req = Envelope::new(types::STORAGE_RENAME, &body)?;
    session.request(req, REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

pub(crate) async fn delete(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    path: String,
    confirmed: bool,
) -> Result<()> {
    let body = StorageDelete { path, confirmed };
    if !body.is_valid() {
        return Err(Error::Protocol("invalid storage delete path".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_WRITE)? {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }
    let req = Envelope::new(types::STORAGE_DELETE, &body)?;
    session.request(req, REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Fetches a small JPEG thumbnail (<= 32 KiB, ~256 px) for a photo or video at
/// `path` on `session` (`storage.thumb`).
pub(crate) async fn thumb(shared: &Arc<Shared>, session: &Arc<Session>, path: String) -> Result<Vec<u8>> {
    let body = StorageThumb { path };
    if !body.is_valid() {
        return Err(Error::Protocol("invalid storage thumb path".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_READ)?
        || !peer_offers(shared, &session.peer, STORAGE_THUMB)?
    {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }
    let req = Envelope::new(types::STORAGE_THUMB, &body)?;
    let reply = session.request(req, REQUEST_TIMEOUT).await?;
    let thumb: StorageThumbData = reply.expect_body(types::STORAGE_THUMB_DATA)?;
    if !thumb.is_valid() {
        return Err(Error::Protocol("invalid storage thumbnail".into()));
    }
    Ok(thumb.data)
}

/// Opens a ranged read stream for `path` on `session`, returning the
/// [`StorageReadMeta`] and the raw QUIC [`RecvStream`].
pub(crate) async fn open_read_stream(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    path: String,
    offset: u64,
    length: Option<u64>,
) -> Result<(StorageReadMeta, RecvStream)> {
    let req = StorageRead { path, offset, length };
    if !req.is_valid() {
        return Err(Error::Protocol("invalid storage read path".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_READ)? {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }

    let (mut send, mut recv) = session.open_bi().await?;
    let header =
        StreamHeader { svc: storage::SERVICE.into(), op: storage::OP_READ.into(), v: storage::VERSION };
    let header_env = Envelope::new(types::STREAM, &header)?;
    let req_env = Envelope::new(types::STORAGE_READ, &req)?.with_id(1);
    write_frame(&mut send, &header_env.to_cbor()).await?;
    write_frame(&mut send, &req_env.to_cbor()).await?;
    let _ = send.finish();

    let reply_bytes = match tokio::time::timeout(STREAM_TIMEOUT, read_frame(&mut recv)).await {
        Ok(Ok(Some(b))) => b,
        Ok(Ok(None)) => return Err(Error::Offline),
        Ok(Err(e)) => return Err(e.into()),
        Err(_) => return Err(Error::Timeout),
    };
    let reply = Envelope::from_cbor(&reply_bytes)?;
    let meta: StorageReadMeta = reply.expect_body(types::STORAGE_READ_META)?;
    Ok((meta, recv))
}

/// A `.nectarlink-part` file removed when dropped unless disarmed after a
/// successful save.
struct PartFile {
    path: PathBuf,
    remove_on_drop: bool,
}

impl PartFile {
    fn new(path: PathBuf) -> Self {
        Self { path, remove_on_drop: true }
    }

    fn disarm(&mut self) {
        self.remove_on_drop = false;
    }
}

impl Drop for PartFile {
    fn drop(&mut self) {
        if self.remove_on_drop {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Holds the open part file before its [`PartFile`] cleanup guard so the file
/// handle is always closed before [`std::fs::remove_file`] runs on drop
/// (required on Windows).
struct PartWriter {
    file: Option<tokio::fs::File>,
    part: PartFile,
}

impl PartWriter {
    async fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
        if let Some(file) = self.file.as_mut() {
            file.write_all(buf).await
        } else {
            Err(std::io::Error::other("part file already closed"))
        }
    }

    async fn flush_and_close(&mut self) -> std::io::Result<()> {
        if let Some(mut file) = self.file.take() {
            file.flush().await?;
        }
        Ok(())
    }
}

struct SaveTransferGuard {
    shared: Arc<Shared>,
    id: String,
}

impl Drop for SaveTransferGuard {
    fn drop(&mut self) {
        self.shared.unregister_transfer(&self.id);
    }
}

async fn wait_paused(pause_rx: &mut tokio::sync::watch::Receiver<bool>) {
    if *pause_rx.borrow_and_update() {
        return;
    }
    while pause_rx.changed().await.is_ok() {
        if *pause_rx.borrow() {
            return;
        }
    }
    std::future::pending::<()>().await;
}

fn update_save_if_paired(state: &mut StorageState, transfer: Transfer, paired: bool) -> bool {
    if !paired {
        state.forget_saves(&transfer.device);
        return false;
    }
    state.update_save(transfer)
}

fn emit_save(shared: &Shared, transfer: &Transfer) {
    let paired = shared.store.is_paired(&transfer.device).unwrap_or(false);
    let kept = update_save_if_paired(
        &mut shared.storage.lock().unwrap_or_else(|e| e.into_inner()),
        transfer.clone(),
        paired,
    );
    if kept {
        shared.emit(NodeEvent::Transfer(transfer.clone()));
    }
}

fn save_resume_matches(meta: &StorageReadMeta, total: u64, initial_modified: i64, max_size: u64) -> bool {
    meta.size <= max_size && meta.size == total && meta.modified == initial_modified
}

/// Starts copying `path` from a connected phone's shared storage into
/// `save_dir` on a node-owned background task, reporting progress and completion
/// as an incoming [`NodeEvent::Transfer`].
pub(crate) async fn start_save(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    path: String,
    save_dir: PathBuf,
    max_size: u64,
) -> Result<StorageSaveStarted> {
    if !is_valid_storage_path(&path) {
        return Err(Error::Protocol("invalid storage read path".into()));
    }
    let peer = session.peer;
    let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
    let (meta, mut recv) = open_read_stream(shared, session, path.clone(), 0, Some(max_size)).await?;
    if meta.size > max_size {
        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
        return Err(Error::TooLarge);
    }
    let total = meta.size;
    if meta.length > total {
        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
        return Err(Error::Protocol("phone sent more bytes than length".into()));
    }

    tokio::fs::create_dir_all(&save_dir).await.inspect_err(|_| {
        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
    })?;
    // A part file of its own, so two copies at once never share one, then
    // saved the way received files are.
    let partial = save_dir.join(format!(".{:016x}.nectarlink-part", rand::random::<u64>()));
    let file = tokio::fs::OpenOptions::new().write(true).create_new(true).open(&partial).await.inspect_err(
        |_| {
            let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
        },
    )?;
    let writer = PartWriter { file: Some(file), part: PartFile::new(partial.clone()) };

    let transfer_id = crate::transfer::new_id();
    let cancel = CancellationToken::new();
    let pause_rx =
        shared.register_local_transfer_control(&transfer_id, peer, Direction::Incoming, cancel.clone());
    let mut transfer = Transfer {
        id: transfer_id.clone(),
        device: peer,
        direction: Direction::Incoming,
        names: vec![name.clone()],
        files: 1,
        total,
        done: 0,
        state: TransferState::Running,
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: false,
    };
    shared.storage.lock().unwrap_or_else(|e| e.into_inner()).begin_save(transfer.clone());
    let paired = shared.store.is_paired(&peer).inspect_err(|_| {
        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
        shared.storage.lock().unwrap_or_else(|e| e.into_inner()).discard_save(&transfer_id);
        shared.unregister_transfer(&transfer_id);
    })?;
    if !paired || cancel.is_cancelled() {
        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
        shared.storage.lock().unwrap_or_else(|e| e.into_inner()).discard_save(&transfer_id);
        shared.unregister_transfer(&transfer_id);
        return Err(Error::NotPaired);
    }
    shared.emit(NodeEvent::Transfer(transfer.clone()));

    let bg_shared = shared.clone();
    let bg_id = transfer_id.clone();
    let bg_name = name.clone();
    shared.runtime.spawn(async move {
        let _guard = SaveTransferGuard { shared: bg_shared.clone(), id: bg_id };
        run_save(
            bg_shared,
            peer,
            path,
            bg_name,
            save_dir,
            partial,
            max_size,
            writer,
            meta,
            recv,
            &mut transfer,
            cancel,
            pause_rx,
        )
        .await;
    });

    Ok(StorageSaveStarted { transfer_id, name, size: total })
}

#[allow(clippy::too_many_arguments)]
async fn run_save(
    shared: Arc<Shared>,
    peer: DeviceId,
    path: String,
    name: String,
    save_dir: PathBuf,
    partial: PathBuf,
    max_size: u64,
    mut writer: PartWriter,
    initial_meta: StorageReadMeta,
    initial_recv: RecvStream,
    transfer: &mut Transfer,
    cancel: CancellationToken,
    mut pause_rx: tokio::sync::watch::Receiver<bool>,
) {
    let total = transfer.total;
    let initial_modified = initial_meta.modified;
    let mut written = 0u64;
    let mut last_progress = Instant::now();
    let mut first = Some((initial_meta, initial_recv));

    let outcome: std::result::Result<(), TransferState> = async {
        loop {
            if cancel.is_cancelled() || shared.cancel.is_cancelled() {
                if let Some((_, mut recv)) = first.take() {
                    let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                }
                return Err(TransferState::Cancelled);
            }

            if *pause_rx.borrow_and_update() {
                if let Some((_, mut recv)) = first.take() {
                    let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                }
                transfer.done = written;
                transfer.state = TransferState::Paused;
                emit_save(&shared, transfer);
                loop {
                    tokio::select! {
                        biased;
                        () = cancel.cancelled() => return Err(TransferState::Cancelled),
                        () = shared.cancel.cancelled() => return Err(TransferState::Cancelled),
                        changed = pause_rx.changed() => {
                            if changed.is_err() {
                                return Err(TransferState::Cancelled);
                            }
                            if !*pause_rx.borrow() {
                                break;
                            }
                        }
                    }
                }
                transfer.done = written;
                transfer.state = TransferState::Running;
                emit_save(&shared, transfer);
                continue;
            }

            if written == total {
                drop(first.take());
                writer.flush_and_close().await.map_err(|e| {
                    TransferState::Failed(if e.kind() == std::io::ErrorKind::StorageFull {
                        TransferFailure::NoSpace
                    } else {
                        TransferFailure::Other(format!("can't flush: {}", e.kind()))
                    })
                })?;
                return Ok(());
            }

            let (meta, mut recv) = match first.take() {
                Some(stream) => stream,
                None => {
                    let remaining = total.saturating_sub(written);
                    let Some(session) = shared.session(&peer) else {
                        return Err(TransferState::Failed(TransferFailure::Unreachable));
                    };
                    let opened = tokio::select! {
                        biased;
                        () = cancel.cancelled() => return Err(TransferState::Cancelled),
                        () = shared.cancel.cancelled() => return Err(TransferState::Cancelled),
                        () = wait_paused(&mut pause_rx) => continue,
                        res = open_read_stream(&shared, &session, path.clone(), written, Some(remaining)) => res,
                    };
                    let (meta, mut recv) = match opened {
                        Ok(pair) => pair,
                        Err(Error::Denied) => return Err(TransferState::Failed(TransferFailure::Denied)),
                        Err(Error::Offline | Error::Timeout) => {
                            return Err(TransferState::Failed(TransferFailure::Unreachable));
                        }
                        Err(e) => return Err(TransferState::Failed(TransferFailure::Other(e.to_string()))),
                    };
                    if !save_resume_matches(&meta, total, initial_modified, max_size) {
                        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                        return Err(TransferState::Failed(TransferFailure::Other(
                            "file changed while copying".into(),
                        )));
                    }
                    (meta, recv)
                }
            };

            let remaining = total.saturating_sub(written);
            if meta.length > remaining {
                let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                return Err(TransferState::Failed(TransferFailure::Other(
                    "phone sent more bytes than length".into(),
                )));
            }

            let mut stream_written = 0u64;
            let mut paused_mid_stream = false;
            loop {
                let read = tokio::select! {
                    biased;
                    () = cancel.cancelled() => {
                        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                        return Err(TransferState::Cancelled);
                    }
                    () = shared.cancel.cancelled() => {
                        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                        return Err(TransferState::Cancelled);
                    }
                    () = wait_paused(&mut pause_rx) => {
                        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                        paused_mid_stream = true;
                        break;
                    }
                    chunk = recv.read_chunk(CHUNK_SIZE) => chunk,
                };
                match read {
                    Ok(Some(chunk)) => {
                        let next = match stream_written.checked_add(chunk.len() as u64) {
                            Some(n) if n <= meta.length => n,
                            _ => {
                                let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                                return Err(TransferState::Failed(TransferFailure::Other(
                                    "phone sent more bytes than length".into(),
                                )));
                            }
                        };
                        if let Err(e) = writer.write_all(&chunk).await {
                            let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                            let failure = if e.kind() == std::io::ErrorKind::StorageFull {
                                TransferFailure::NoSpace
                            } else {
                                TransferFailure::Other(format!("can't write: {}", e.kind()))
                            };
                            return Err(TransferState::Failed(failure));
                        }
                        stream_written = next;
                        written += chunk.len() as u64;
                        if last_progress.elapsed() >= SAVE_PROGRESS_EVERY {
                            transfer.done = written;
                            transfer.state = TransferState::Running;
                            emit_save(&shared, transfer);
                            last_progress = Instant::now();
                        }
                    }
                    Ok(None) => break,
                    Err(_) => return Err(TransferState::Failed(TransferFailure::Unreachable)),
                }
            }
            if paused_mid_stream {
                continue;
            }
            if stream_written != meta.length {
                return Err(TransferState::Failed(TransferFailure::Unreachable));
            }
            if written < total && stream_written == 0 {
                return Err(TransferState::Failed(TransferFailure::Unreachable));
            }
        }
    }
    .await;

    match outcome {
        Ok(()) => {
            if cancel.is_cancelled()
                || shared.cancel.is_cancelled()
                || !shared.store.is_paired(&peer).unwrap_or(false)
            {
                drop(writer);
                transfer.done = written;
                transfer.state = TransferState::Cancelled;
                emit_save(&shared, transfer);
                return;
            }
            let saved = tokio::task::spawn_blocking(move || {
                crate::transfer::save_received(&save_dir, &name, &partial)
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r.map_err(|e| format!("can't save: {}", e.kind())));
            match saved {
                Ok(target) => {
                    writer.part.disarm();
                    drop(writer);
                    transfer.done = total;
                    transfer.state = TransferState::Done { saved: vec![target] };
                    emit_save(&shared, transfer);
                }
                Err(msg) => {
                    drop(writer);
                    transfer.done = written;
                    transfer.state = TransferState::Failed(TransferFailure::Other(msg));
                    emit_save(&shared, transfer);
                }
            }
        }
        Err(state) => {
            drop(writer);
            transfer.done = written;
            transfer.state = state;
            emit_save(&shared, transfer);
        }
    }
}

/// Uploads `source` to `path` on `session` with resumable upload ID `id`.
/// If `stop_after` is `Some(limit)`, stops sending after `limit` total bytes
/// (used by tests to simulate an interrupted upload before resuming).
pub(crate) async fn write_with_id(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    id: String,
    path: String,
    source: FileSource,
    modified: Option<i64>,
    stop_after: Option<u64>,
) -> Result<StorageWriteDone> {
    if !is_valid_storage_id(&id) || !is_valid_storage_path(&path) {
        return Err(Error::Protocol("invalid storage write offer".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_WRITE)? {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }

    let platform = shared.platform.clone();
    let (std_file, size, file_mtime, digest) =
        tokio::task::spawn_blocking(move || -> Result<(std::fs::File, u64, Option<i64>, String)> {
            let f = match source {
                FileSource::Path(p) => std::fs::File::open(&p)?,
                FileSource::File(f) => f,
                FileSource::Uri(uri) => platform
                    .open_uri(&uri)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::NotFound, e))?,
            };
            let meta = f.metadata()?;
            if !meta.is_file() {
                return Err(Error::Protocol("storage write source must be a regular file".into()));
            }
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .and_then(|d| i64::try_from(d.as_millis()).ok());
            let (f, size, digest) = crate::transfer::hash_whole_file(f)?;
            Ok((f, size, mtime, digest))
        })
        .await
        .map_err(|e| Error::Internal(e.to_string()))??;

    let offer = StorageWriteOffer { id, path, size, modified: modified.or(file_mtime), blake3: Some(digest) };
    if !offer.is_valid() {
        return Err(Error::Protocol("invalid storage write offer".into()));
    }

    let header =
        StreamHeader { svc: storage::SERVICE.into(), op: storage::OP_WRITE.into(), v: storage::VERSION };
    let header_env = Envelope::new(types::STREAM, &header)?;
    let offer_env = Envelope::new(types::STORAGE_WRITE, &offer)?.with_id(1);
    // A write resumed right after one was cut off can find the phone still
    // finishing the first with the file: it answers BUSY, and that clears in a
    // moment, so the offer is made again for a few seconds before giving up.
    let busy_until = tokio::time::Instant::now() + BUSY_RETRY_FOR;
    let (mut send, mut recv, accept) = loop {
        let (mut send, mut recv) = session.open_bi().await?;
        write_frame(&mut send, &header_env.to_cbor()).await?;
        write_frame(&mut send, &offer_env.to_cbor()).await?;

        let accept_bytes = match tokio::time::timeout(STREAM_TIMEOUT, read_frame(&mut recv)).await {
            Ok(Ok(Some(b))) => b,
            Ok(Ok(None)) => return Err(Error::Offline),
            Ok(Err(e)) => return Err(e.into()),
            Err(_) => return Err(Error::Timeout),
        };
        let accept_env = Envelope::from_cbor(&accept_bytes)?;
        match accept_env.expect_body::<StorageWriteAccept>(types::STORAGE_WRITE_ACCEPT) {
            Ok(accept) => break (send, recv, accept),
            Err(nectarlink_protocol::ProtocolError::Remote { code: ErrorCode::Busy, .. })
                if tokio::time::Instant::now() < busy_until =>
            {
                let _ = send.finish();
                tokio::time::sleep(BUSY_RETRY_EVERY).await;
            }
            Err(e) => return Err(e.into()),
        }
    };
    let start = accept.have.min(size);
    let target_end = stop_after.map_or(size, |limit| limit.min(size));

    if target_end > start {
        let to_read = target_end - start;
        let (tx, mut rx) = tokio::sync::mpsc::channel::<std::result::Result<Bytes, std::io::Error>>(8);
        tokio::task::spawn_blocking(move || {
            let mut f = std_file;
            if start > 0
                && let Err(e) = f.seek(SeekFrom::Start(start))
            {
                let _ = tx.blocking_send(Err(e));
                return;
            }
            let mut rem = to_read;
            while rem > 0 {
                let want = (rem as usize).min(CHUNK_SIZE);
                let mut buf = vec![0u8; want];
                match f.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        buf.truncate(n);
                        rem -= n as u64;
                        if tx.blocking_send(Ok(Bytes::from(buf))).is_err() {
                            return;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => {
                        let _ = tx.blocking_send(Err(e));
                        return;
                    }
                }
            }
        });

        while let Some(chunk) = rx.recv().await {
            let bytes = chunk?;
            send.write_chunk(bytes).await.map_err(|_| Error::Offline)?;
        }
    }

    if stop_after.is_some_and(|limit| limit < size) {
        let _ = send.finish();
        return Err(Error::Offline);
    }

    send.finish().map_err(|_| Error::Offline)?;
    let done_bytes = match tokio::time::timeout(STREAM_TIMEOUT, read_frame(&mut recv)).await {
        Ok(Ok(Some(b))) => b,
        Ok(Ok(None)) => return Err(Error::Offline),
        Ok(Err(e)) => return Err(e.into()),
        Err(_) => return Err(Error::Timeout),
    };
    let done_env = Envelope::from_cbor(&done_bytes)?;
    let done: StorageWriteDone = done_env.expect_body(types::STORAGE_WRITE_DONE)?;
    Ok(done)
}

// ---- FolderStorage: filesystem-backed phone storage provider ----

/// Filesystem-backed storage root that enforces relative path validation,
/// blocks `/data` and private directories, and rejects symlinks resolving
/// outside the canonical root.
#[derive(Debug, Clone)]
pub struct FolderStorage {
    root: PathBuf,
    blocked_prefixes: Vec<PathBuf>,
    trash_dir: Option<PathBuf>,
}

impl FolderStorage {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            blocked_prefixes: vec![
                PathBuf::from("/data/data"),
                PathBuf::from("/data/user"),
                PathBuf::from("/data/system"),
                PathBuf::from("/data/app"),
                PathBuf::from("/data/misc"),
            ],
            trash_dir: None,
        }
    }

    /// Configures an optional trash directory where unconfirmed deletes of
    /// media files (`.jpg`, `.jpeg`, `.png`, `.webp`, `.gif`, `.mp4`, `.mov`,
    /// `.mp3`, `.m4a`, `.wav`, `.flac`) are moved, matching Android's
    /// `MediaStore` trash behavior.
    pub fn with_trash_dir(mut self, trash: impl Into<PathBuf>) -> Self {
        self.trash_dir = Some(trash.into());
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn canonical_root(&self) -> std::result::Result<PathBuf, StorageError> {
        let canon = std::fs::canonicalize(&self.root).map_err(|_| StorageError::NotFound)?;
        if self.is_blocked(&canon) {
            return Err(StorageError::Denied);
        }
        Ok(canon)
    }

    fn is_blocked(&self, canon: &Path) -> bool {
        if canon == Path::new("/data") {
            return true;
        }
        self.blocked_prefixes.iter().any(|p| canon.starts_with(p))
    }

    fn ensure_inside(&self, canon_root: &Path, candidate: &Path) -> std::result::Result<(), StorageError> {
        if !candidate.starts_with(canon_root) || self.is_blocked(candidate) {
            return Err(StorageError::Denied);
        }
        Ok(())
    }

    /// Resolves an existing directory or file relative to `root`, rejecting
    /// `..`, absolute paths, and any symlink pointing outside `canonical_root`.
    pub fn resolve_existing(
        &self,
        rel: &str,
        allow_root: bool,
    ) -> std::result::Result<PathBuf, StorageError> {
        let valid = if allow_root { is_valid_storage_dir_path(rel) } else { is_valid_storage_path(rel) };
        if !valid {
            return Err(StorageError::Invalid("invalid storage path".into()));
        }
        let canon_root = self.canonical_root()?;
        if rel.is_empty() {
            return Ok(canon_root);
        }
        let mut cur = canon_root.clone();
        for seg in rel.split('/') {
            cur.push(seg);
            if self.is_blocked(&cur) {
                return Err(StorageError::Denied);
            }
            let meta = std::fs::symlink_metadata(&cur).map_err(|_| StorageError::NotFound)?;
            if meta.file_type().is_symlink() {
                let target = std::fs::canonicalize(&cur).map_err(|_| StorageError::Denied)?;
                self.ensure_inside(&canon_root, &target)?;
            }
        }
        let canon = std::fs::canonicalize(&cur).map_err(|_| StorageError::NotFound)?;
        self.ensure_inside(&canon_root, &canon)?;
        Ok(canon)
    }

    /// Resolves an existing entry relative to `root` without following a
    /// symlink at the final path segment. Intermediate symlinks must still
    /// resolve inside `canonical_root`, and the returned path is never
    /// `canonical_root` itself.
    fn resolve_entry(&self, rel: &str) -> std::result::Result<(PathBuf, std::fs::Metadata), StorageError> {
        if !is_valid_storage_path(rel) {
            return Err(StorageError::Invalid("invalid storage path".into()));
        }
        let canon_root = self.canonical_root()?;
        let (parent_rel, name) = match rel.rsplit_once('/') {
            Some((parent, name)) => (parent, name),
            None => ("", rel),
        };
        let parent = self.resolve_existing(parent_rel, true)?;
        let entry = parent.join(name);
        if self.is_blocked(&entry) {
            return Err(StorageError::Denied);
        }
        let meta = std::fs::symlink_metadata(&entry).map_err(|_| StorageError::NotFound)?;
        if entry == canon_root {
            return Err(StorageError::Denied);
        }
        Ok((entry, meta))
    }

    /// Resolves a destination path (whose final segment or parent directories
    /// might not exist yet) inside `root`, rejecting any symlink along the
    /// existing prefix that points outside `canonical_root`.
    pub fn resolve_target(&self, rel: &str) -> std::result::Result<PathBuf, StorageError> {
        if !is_valid_storage_path(rel) {
            return Err(StorageError::Invalid("invalid storage path".into()));
        }
        let canon_root = self.canonical_root()?;
        let mut cur = canon_root.clone();
        for seg in rel.split('/') {
            cur.push(seg);
            if self.is_blocked(&cur) {
                return Err(StorageError::Denied);
            }
            if let Ok(meta) = std::fs::symlink_metadata(&cur)
                && meta.file_type().is_symlink()
            {
                let target = std::fs::canonicalize(&cur).map_err(|_| StorageError::Denied)?;
                self.ensure_inside(&canon_root, &target)?;
            }
        }
        Ok(cur)
    }

    pub fn list(&self, path: &str) -> std::result::Result<Vec<StorageEntry>, StorageError> {
        let dir = self.resolve_existing(path, true)?;
        let canon_root = self.canonical_root()?;
        let meta = std::fs::metadata(&dir).map_err(|_| StorageError::NotFound)?;
        if !meta.is_dir() {
            return Err(StorageError::NotFound);
        }
        let read_dir = std::fs::read_dir(&dir).map_err(|_| StorageError::Denied)?;
        let mut entries = Vec::new();
        for item in read_dir.flatten() {
            let Ok(name) = item.file_name().into_string() else {
                continue;
            };
            if !is_valid_storage_name(&name)
                || name.starts_with(".nectarlink")
                || name.ends_with(".nectarlink-part")
            {
                continue;
            }
            let item_path = item.path();
            if self.is_blocked(&item_path) {
                continue;
            }
            let Ok(ft) = item.file_type() else {
                continue;
            };
            let md = if ft.is_symlink() {
                let Ok(canon) = std::fs::canonicalize(&item_path) else {
                    continue;
                };
                if self.ensure_inside(&canon_root, &canon).is_err() {
                    continue;
                }
                let Ok(md) = std::fs::metadata(&canon) else {
                    continue;
                };
                md
            } else {
                let Ok(md) = item.metadata() else {
                    continue;
                };
                md
            };
            let is_dir = md.is_dir();
            if !is_dir && !md.is_file() {
                continue;
            }
            let modified = system_time_ms(md.modified().ok());
            entries.push(StorageEntry { name, size: if is_dir { 0 } else { md.len() }, modified, is_dir });
        }
        Ok(entries)
    }

    pub fn open_read(&self, path: &str) -> std::result::Result<StorageReadFile, StorageError> {
        let resolved = self.resolve_existing(path, false)?;
        let md = std::fs::metadata(&resolved).map_err(|_| StorageError::NotFound)?;
        if !md.is_file() {
            return Err(StorageError::NotFound);
        }
        Ok(StorageReadFile {
            source: FileSource::Path(resolved),
            size: md.len(),
            modified: system_time_ms(md.modified().ok()),
        })
    }

    pub fn write(
        &self,
        path: &str,
        staged: &Path,
        modified: Option<i64>,
    ) -> std::result::Result<StorageWriteDone, StorageError> {
        let dest = self.resolve_target(path)?;
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| StorageError::Failed(e.to_string()))?;
        }
        let canon_root = self.canonical_root()?;
        if let Some(parent) = dest.parent() {
            let canon_parent = std::fs::canonicalize(parent).map_err(|_| StorageError::Denied)?;
            self.ensure_inside(&canon_root, &canon_parent)?;
        }
        if std::fs::rename(staged, &dest).is_err() {
            // Another volume: copy beside the file, then swap it in, so a
            // failed copy leaves the file that was there untouched.
            // A name of its own, so two writes to one file can't share it,
            // and on disk before it takes the file's place.
            let name = dest.file_name().unwrap_or_default().to_string_lossy();
            let temp = dest.with_file_name(format!(".nectarlink-part-{:016x}-{name}", rand::random::<u64>()));
            let swapped = std::fs::copy(staged, &temp)
                .and_then(|_| std::fs::OpenOptions::new().write(true).open(&temp)?.sync_all())
                .and_then(|()| std::fs::rename(&temp, &dest));
            if let Err(e) = swapped {
                let _ = std::fs::remove_file(&temp);
                return Err(StorageError::Failed(e.to_string()));
            }
        }
        if let Some(ms) = modified.filter(|m| *m >= 0)
            && let Some(st) = UNIX_EPOCH.checked_add(Duration::from_millis(ms as u64))
            && let Ok(f) = std::fs::OpenOptions::new().write(true).open(&dest)
        {
            let _ = f.set_modified(st);
        }
        let md = std::fs::metadata(&dest).map_err(|e| StorageError::Failed(e.to_string()))?;
        // The date the file really has, which is the one later listings show.
        Ok(StorageWriteDone { size: md.len(), modified: system_time_ms(md.modified().ok()), actual: true })
    }

    pub fn mkdir(&self, path: &str) -> std::result::Result<(), StorageError> {
        let dest = self.resolve_target(path)?;
        std::fs::create_dir_all(&dest).map_err(|e| StorageError::Failed(e.to_string()))?;
        let canon_root = self.canonical_root()?;
        let canon = std::fs::canonicalize(&dest).map_err(|_| StorageError::Denied)?;
        self.ensure_inside(&canon_root, &canon)
    }

    pub fn rename(&self, from: &str, to: &str, replace: bool) -> std::result::Result<(), StorageError> {
        let (src, src_meta) = self.resolve_entry(from)?;
        let dst = self.resolve_target(to)?;
        // A rename replaces another file only when asked to, and only a file
        // with a file, never a folder or a link (a case-only rename on a
        // case-insensitive disk finds itself, which is fine).
        if let Ok(existing) = std::fs::symlink_metadata(&dst) {
            let same_entry = !src_meta.file_type().is_symlink()
                && !existing.file_type().is_symlink()
                && matches!(
                    (std::fs::canonicalize(&src), std::fs::canonicalize(&dst)),
                    (Ok(cs), Ok(cd)) if cs == cd
                );
            if !same_entry {
                let file_over_file = existing.file_type().is_file() && src_meta.file_type().is_file();
                if !(replace && file_over_file) {
                    return Err(StorageError::Failed(
                        "a file or folder with that name already exists".into(),
                    ));
                }
            }
        }
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).map_err(|e| StorageError::Failed(e.to_string()))?;
            let canon_root = self.canonical_root()?;
            let canon_parent = std::fs::canonicalize(parent).map_err(|_| StorageError::Denied)?;
            self.ensure_inside(&canon_root, &canon_parent)?;
        }
        std::fs::rename(&src, &dst).map_err(|e| StorageError::Failed(e.to_string()))
    }

    pub fn delete(&self, path: &str, confirmed: bool) -> std::result::Result<(), StorageError> {
        let (target, meta) = self.resolve_entry(path)?;
        if meta.file_type().is_symlink() {
            if !confirmed {
                return Err(StorageError::Denied);
            }
            return remove_symlink(&target).map_err(|e| StorageError::Failed(e.to_string()));
        }
        if let Some(trash_dir) = &self.trash_dir
            && meta.is_file()
            && is_media_extension(&target)
        {
            std::fs::create_dir_all(trash_dir).map_err(|e| StorageError::Failed(e.to_string()))?;
            let name = target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "trashed".into());
            // Never over an earlier trashed file of the same name.
            let dest = crate::transfer::unique_path(trash_dir, &name);
            if std::fs::rename(&target, &dest).is_err() {
                std::fs::copy(&target, &dest).map_err(|e| StorageError::Failed(e.to_string()))?;
                std::fs::remove_file(&target).map_err(|e| StorageError::Failed(e.to_string()))?;
            }
            return Ok(());
        }
        if !confirmed {
            return Err(StorageError::Denied);
        }
        if meta.is_dir() {
            std::fs::remove_dir_all(&target).map_err(|e| StorageError::Failed(e.to_string()))
        } else {
            std::fs::remove_file(&target).map_err(|e| StorageError::Failed(e.to_string()))
        }
    }
}

fn remove_symlink(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path))
    }
    #[cfg(not(windows))]
    {
        std::fs::remove_file(path)
    }
}

fn is_media_extension(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "jpg"
                | "jpeg"
                | "png"
                | "webp"
                | "gif"
                | "heic"
                | "mp4"
                | "mov"
                | "mkv"
                | "mp3"
                | "m4a"
                | "wav"
                | "flac"
                | "ogg"
        )
    })
}

fn system_time_ms(t: Option<SystemTime>) -> i64 {
    t.and_then(|st| st.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_write_at_a_time_per_staging_file() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.part"), dir.path().join("b.part"));
        let first = Writing::take(&a).expect("free");
        assert!(Writing::take(&a).is_none(), "a second write of the same file waits");
        assert!(Writing::take(&b).is_some(), "another file is fine");
        drop(first);
        assert!(Writing::take(&a).is_some(), "free again once the first is done");
    }

    #[test]
    fn renames_never_replace_a_file_and_trash_keeps_both() {
        let root = tempfile::tempdir().unwrap();
        let trash = tempfile::tempdir().unwrap();
        let storage = FolderStorage::new(root.path()).with_trash_dir(trash.path());
        std::fs::write(root.path().join("a.txt"), "a").unwrap();
        std::fs::write(root.path().join("b.txt"), "b").unwrap();

        assert!(storage.rename("a.txt", "b.txt", false).is_err());
        assert_eq!(std::fs::read_to_string(root.path().join("b.txt")).unwrap(), "b");
        storage.rename("a.txt", "A.txt", false).unwrap();
        storage.rename("A.txt", "c.txt", false).unwrap();

        // Two photos of the same name trashed one after the other: both kept.
        std::fs::create_dir(root.path().join("x")).unwrap();
        std::fs::write(root.path().join("photo.jpg"), "1").unwrap();
        std::fs::write(root.path().join("x/photo.jpg"), "2").unwrap();
        storage.delete("photo.jpg", false).unwrap();
        storage.delete("x/photo.jpg", false).unwrap();
        let mut kept: Vec<String> = std::fs::read_dir(trash.path())
            .unwrap()
            .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
            .collect();
        kept.sort();
        assert_eq!(kept, ["1", "2"]);
    }

    // A safe save (#948): the new copy is written beside the file, then
    // renamed over it. Only a file replaces a file, and only when asked.
    #[test]
    fn a_replacing_rename_saves_over_a_file_but_never_a_folder() {
        let root = tempfile::tempdir().unwrap();
        let storage = FolderStorage::new(root.path());
        std::fs::write(root.path().join("db.kdbx"), "old").unwrap();
        std::fs::write(root.path().join("db.kdbx.tmp"), "new").unwrap();
        storage.rename("db.kdbx.tmp", "db.kdbx", true).unwrap();
        assert_eq!(std::fs::read_to_string(root.path().join("db.kdbx")).unwrap(), "new");
        assert!(!root.path().join("db.kdbx.tmp").exists());

        // Nothing at the target: a plain rename.
        storage.rename("db.kdbx", "moved.kdbx", true).unwrap();
        assert_eq!(std::fs::read_to_string(root.path().join("moved.kdbx")).unwrap(), "new");

        std::fs::create_dir(root.path().join("folder")).unwrap();
        std::fs::write(root.path().join("folder/inside.txt"), "kept").unwrap();
        assert!(storage.rename("moved.kdbx", "folder", true).is_err());
        assert_eq!(std::fs::read_to_string(root.path().join("folder/inside.txt")).unwrap(), "kept");
        std::fs::create_dir(root.path().join("other")).unwrap();
        std::fs::write(root.path().join("file.txt"), "f").unwrap();
        assert!(storage.rename("other", "file.txt", true).is_err());
        assert_eq!(std::fs::read_to_string(root.path().join("file.txt")).unwrap(), "f");
    }

    #[test]
    fn staging_ids_are_filename_safe_and_unambiguous() {
        assert_eq!(staging_id("abcXYZ09-_"), "abcXYZ09-_");
        for id in ["upload:1", "star*?", "<|>", "a%", "a%3A", "quote\""] {
            let encoded = staging_id(id);
            assert!(
                encoded.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'%')),
                "{id} became {encoded}"
            );
        }
        assert_eq!(staging_id("upload:1"), "upload%3A1");
        assert_ne!(staging_id("a:"), staging_id("a%3A"), "escaping must not collide");
    }

    #[test]
    fn folder_storage_rejects_traversal_and_symlinks_outside_root() {
        let root_dir = tempfile::tempdir().unwrap();
        let outside_dir = tempfile::tempdir().unwrap();
        std::fs::write(outside_dir.path().join("secret.txt"), b"top secret").unwrap();
        std::fs::create_dir_all(root_dir.path().join("Documents")).unwrap();
        std::fs::write(root_dir.path().join("Documents/notes.txt"), b"hello world").unwrap();

        let storage = FolderStorage::new(root_dir.path());

        // Valid operations inside root succeed.
        let root_entries = storage.list("").unwrap();
        assert_eq!(root_entries.len(), 1);
        assert_eq!(root_entries[0].name, "Documents");
        assert!(root_entries[0].is_dir);

        // Path traversal and absolute paths are rejected.
        for bad in [
            "..",
            "../secret.txt",
            "Documents/../../secret.txt",
            "/etc/passwd",
            "/data/data",
            "Documents\\notes.txt",
        ] {
            assert!(storage.list(bad).is_err(), "{bad}");
            assert!(storage.open_read(bad).is_err(), "{bad}");
            assert!(storage.mkdir(bad).is_err(), "{bad}");
            assert!(storage.delete(bad, true).is_err(), "{bad}");
        }

        // Non-media file deletion requires confirmation (`confirmed = true`);
        // media files move to trash when a trash dir is configured.
        let trash_dir = tempfile::tempdir().unwrap();
        let storage = storage.with_trash_dir(trash_dir.path());
        assert_eq!(storage.delete("Documents/notes.txt", false), Err(StorageError::Denied));
        std::fs::write(root_dir.path().join("Documents/photo.jpg"), b"jpeg").unwrap();
        storage.delete("Documents/photo.jpg", false).unwrap();
        assert!(trash_dir.path().join("photo.jpg").exists());

        // Hidden `.nectarlink-part-*` and `*.nectarlink-part` files are excluded from listings.
        std::fs::write(root_dir.path().join("Documents/.nectarlink-part-notes.txt"), b"part").unwrap();
        std::fs::write(root_dir.path().join("Documents/.notes.txt.nectarlink-part"), b"part").unwrap();
        let doc_entries = storage.list("Documents").unwrap();
        assert_eq!(doc_entries.len(), 1);
        assert_eq!(doc_entries[0].name, "notes.txt");

        // Blocked prefixes inside root are rejected before creating parent directories.
        let blocked_sub = root_dir.path().canonicalize().unwrap().join("Private");
        std::fs::create_dir_all(&blocked_sub).unwrap();
        let mut storage_with_block = FolderStorage::new(root_dir.path());
        storage_with_block.blocked_prefixes.push(blocked_sub.clone());
        assert_eq!(storage_with_block.mkdir("Private/Sub/Nested"), Err(StorageError::Denied));
        assert!(!blocked_sub.join("Sub").exists(), "must not create directories inside a blocked prefix");
    }

    #[test]
    fn removing_a_device_cancels_its_active_storage_streams() {
        let peer = DeviceId([1; 32]);
        let other = DeviceId([2; 32]);
        let mut state = StorageState::default();
        let (first_id, first) = state.begin_active(peer, false);
        let (_, second) = state.begin_active(peer, true);
        let (_, unrelated) = state.begin_active(other, false);

        state.end_active(&peer, first_id);
        state.remove_peer(&peer);

        assert!(!first.is_cancelled(), "finished streams are not marked active");
        assert!(second.is_cancelled());
        assert!(!unrelated.is_cancelled());
    }

    #[test]
    fn removing_remote_access_cancels_only_relay_storage_streams() {
        let peer = DeviceId([1; 32]);
        let mut state = StorageState::default();
        let (_, direct) = state.begin_active(peer, false);
        let (_, relay) = state.begin_active(peer, true);

        state.remove_remote_peer(&peer);

        assert!(!direct.is_cancelled());
        assert!(relay.is_cancelled());
    }

    #[cfg(unix)]
    #[test]
    fn delete_and_rename_operate_on_symlinks_not_their_targets() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().unwrap();
        let trash = tempfile::tempdir().unwrap();
        let storage = FolderStorage::new(root.path()).with_trash_dir(trash.path());

        std::fs::write(root.path().join("real.jpg"), "photo").unwrap();
        std::fs::create_dir(root.path().join("real_dir")).unwrap();
        std::fs::write(root.path().join("real_dir/keep.txt"), "safe").unwrap();

        symlink(root.path().join("real.jpg"), root.path().join("link.jpg")).unwrap();
        symlink(root.path().join("real_dir"), root.path().join("link_dir")).unwrap();
        symlink(".", root.path().join("link_root")).unwrap();

        // Media-named symlink must require confirmation and never trash its target.
        assert_eq!(storage.delete("link.jpg", false), Err(StorageError::Denied));
        storage.delete("link.jpg", true).unwrap();
        assert!(std::fs::symlink_metadata(root.path().join("link.jpg")).is_err());
        assert_eq!(std::fs::read_to_string(root.path().join("real.jpg")).unwrap(), "photo");
        assert!(std::fs::read_dir(trash.path()).unwrap().next().is_none());

        // Renaming a symlink moves the link, leaving the target untouched.
        storage.rename("link_dir", "moved_link", false).unwrap();
        assert!(std::fs::symlink_metadata(root.path().join("link_dir")).is_err());
        assert!(std::fs::symlink_metadata(root.path().join("moved_link")).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(root.path().join("real_dir/keep.txt")).unwrap(), "safe");

        // Deleting a directory symlink removes only the link, never the target directory.
        storage.delete("moved_link", true).unwrap();
        assert!(std::fs::symlink_metadata(root.path().join("moved_link")).is_err());
        assert_eq!(std::fs::read_to_string(root.path().join("real_dir/keep.txt")).unwrap(), "safe");

        // Deleting a symlink to `.` removes only the link, never the storage root.
        storage.delete("link_root", true).unwrap();
        assert!(std::fs::symlink_metadata(root.path().join("link_root")).is_err());
        assert!(root.path().exists());
        assert_eq!(std::fs::read_to_string(root.path().join("real.jpg")).unwrap(), "photo");
        assert_eq!(std::fs::read_to_string(root.path().join("real_dir/keep.txt")).unwrap(), "safe");
    }

    #[test]
    fn storage_list_reply_sorts_dirs_first_case_insensitively_with_tiebreak() {
        let entry = |name: &str, is_dir: bool| StorageEntry {
            name: name.into(),
            size: if is_dir { 42 } else { 10 },
            modified: 1_700_000_000_000,
            is_dir,
        };
        let raw = vec![
            entry("zeta.txt", false),
            entry("beta.txt", false),
            entry("Beta.txt", false),
            entry("alpha.txt", false),
            entry("photos", true),
            entry("Docs", true),
            entry("docs", true),
            entry("../bad", false),
        ];
        let env = build_storage_list_reply(raw, 0, Some(7), MAX_FRAME_LEN).unwrap();
        assert_eq!(env.re, Some(7));
        let body: StorageEntries = env.expect_body(types::STORAGE_ENTRIES).unwrap();
        assert!(!body.more);
        let names: Vec<(&str, bool)> = body.entries.iter().map(|e| (e.name.as_str(), e.is_dir)).collect();
        assert_eq!(
            names,
            vec![
                ("Docs", true),
                ("docs", true),
                ("photos", true),
                ("alpha.txt", false),
                ("Beta.txt", false),
                ("beta.txt", false),
                ("zeta.txt", false),
            ]
        );
        assert_eq!(body.entries[0].size, 0, "sanitized directories report zero size");
    }

    #[test]
    fn storage_list_reply_pages_within_frame_limit_and_matches_wire_format() {
        let raw: Vec<StorageEntry> = (0..25)
            .map(|i| StorageEntry {
                name: format!("file-{i:02}.txt"),
                size: i as u64 * 100,
                modified: 1_700_000_000_000 + i as i64,
                is_dir: false,
            })
            .collect();

        // Borrowed serialization matches owned `StorageEntries` byte for byte.
        for more in [false, true] {
            let owned =
                Envelope::new(types::STORAGE_ENTRIES, &StorageEntries { entries: raw[..3].to_vec(), more })
                    .unwrap()
                    .reply_to(Some(9));
            let borrowed =
                Envelope::new(types::STORAGE_ENTRIES, &StorageEntriesRef { entries: &raw[..3], more })
                    .unwrap()
                    .reply_to(Some(9));
            assert_eq!(borrowed.to_cbor(), owned.to_cbor());
        }

        // Paginating under a tight frame budget preserves offset, more, and order.
        let limit = 256;
        let mut collected = Vec::new();
        let mut pages = 0usize;
        loop {
            let env = build_storage_list_reply(raw.clone(), collected.len() as u64, Some(1), limit).unwrap();
            assert!(env.to_cbor().len() <= limit);
            let body: StorageEntries = env.expect_body(types::STORAGE_ENTRIES).unwrap();
            assert!(!body.entries.is_empty());
            pages += 1;
            collected.extend(body.entries);
            if !body.more {
                break;
            }
        }
        assert!(pages > 1, "must split across multiple pages under a tight limit");
        assert_eq!(collected, raw);

        // Offset past the end returns an empty page with `more = false`.
        let tail = build_storage_list_reply(raw, 100, Some(2), limit).unwrap();
        let tail_body: StorageEntries = tail.expect_body(types::STORAGE_ENTRIES).unwrap();
        assert!(tail_body.entries.is_empty());
        assert!(!tail_body.more);
    }

    #[tokio::test]
    async fn part_writer_removes_open_file_on_drop_and_keeps_when_disarmed() {
        let dir = tempfile::tempdir().unwrap();
        let cancelled = dir.path().join(".0011223344556677.nectarlink-part");
        {
            let file =
                tokio::fs::OpenOptions::new().write(true).create_new(true).open(&cancelled).await.unwrap();
            let mut writer = PartWriter { file: Some(file), part: PartFile::new(cancelled.clone()) };
            writer.write_all(b"half a file").await.unwrap();
            assert!(cancelled.exists());
            // Dropped while the file handle is still open (Windows requires handle drop before unlink).
        }
        assert!(!cancelled.exists(), "part file is removed on cancel/failure even while open");

        let finished = dir.path().join(".8899aabbccddeeff.nectarlink-part");
        {
            let file =
                tokio::fs::OpenOptions::new().write(true).create_new(true).open(&finished).await.unwrap();
            let mut writer = PartWriter { file: Some(file), part: PartFile::new(finished.clone()) };
            writer.write_all(b"complete").await.unwrap();
            writer.flush_and_close().await.unwrap();
            writer.part.disarm();
        }
        assert!(finished.exists(), "disarmed part file is left alone");
    }

    #[test]
    fn save_resume_rejects_modified_same_size_file() {
        let same = StorageReadMeta { size: 4096, modified: 1_700_000_000_000, length: 2048 };
        assert!(save_resume_matches(&same, 4096, 1_700_000_000_000, 10_000));

        // Same size but newer mtime (in-place overwrite) must fail instead of stitching bytes.
        let edited_same_size = StorageReadMeta { size: 4096, modified: 1_700_000_005_000, length: 2048 };
        assert!(!save_resume_matches(&edited_same_size, 4096, 1_700_000_000_000, 10_000));

        // Size mismatch or exceeding max_size must fail.
        let grown = StorageReadMeta { size: 4097, modified: 1_700_000_000_000, length: 2049 };
        assert!(!save_resume_matches(&grown, 4096, 1_700_000_000_000, 10_000));
        assert!(!save_resume_matches(&same, 4096, 1_700_000_000_000, 2048));

        // Platforms reporting 0 for modified still resume when unchanged.
        let zero_mtime = StorageReadMeta { size: 512, modified: 0, length: 256 };
        assert!(save_resume_matches(&zero_mtime, 512, 0, 1024));
    }

    #[test]
    fn forgotten_save_is_not_resurrected_by_late_updates() {
        let peer_a = DeviceId([1; 32]);
        let peer_b = DeviceId([2; 32]);
        let make = |id: &str, device: DeviceId, state: TransferState| Transfer {
            id: id.into(),
            device,
            direction: Direction::Incoming,
            names: vec!["report.pdf".into()],
            files: 1,
            total: 1024,
            done: 0,
            state,
            recording: false,
            markers: Vec::new(),
            open_on_arrival: false,
            share_on_arrival: false,
        };

        let mut state = StorageState::default();
        state.begin_save(make("save-a", peer_a, TransferState::Running));
        state.begin_save(make("save-b", peer_b, TransferState::Running));

        let mut progress_a = make("save-a", peer_a, TransferState::Running);
        progress_a.done = 512;
        assert!(state.update_save(progress_a));
        assert_eq!(state.save("save-a").unwrap().done, 512);

        // Unpairing peer A removes its save; late Cancelled/Done updates from the
        // unwinding run_save task must not resurrect it or emit further events.
        state.forget_saves(&peer_a);
        assert!(state.save("save-a").is_none());
        assert!(!update_save_if_paired(&mut state, make("save-a", peer_a, TransferState::Cancelled), true));
        assert!(!update_save_if_paired(
            &mut state,
            make("save-a", peer_a, TransferState::Done { saved: vec![] }),
            false,
        ));
        assert!(state.save("save-a").is_none());
        assert_eq!(state.saves().len(), 1);
        assert_eq!(state.saves()[0].id, "save-b");

        // Even before forget_saves runs, an update for a peer already removed from
        // the store clears its saves and suppresses further transfer events.
        let peer_c = DeviceId([3; 32]);
        state.begin_save(make("save-c", peer_c, TransferState::Running));
        assert!(!update_save_if_paired(&mut state, make("save-c", peer_c, TransferState::Cancelled), false));
        assert!(state.save("save-c").is_none());

        // Discarding an aborted start_save removes only that transfer.
        state.begin_save(make("save-b-aborted", peer_b, TransferState::Running));
        state.discard_save("save-b-aborted");
        assert!(state.save("save-b-aborted").is_none());

        // Peer B's active save continues updating normally.
        assert!(update_save_if_paired(
            &mut state,
            make("save-b", peer_b, TransferState::Done { saved: vec![] }),
            true,
        ));
        assert!(matches!(state.save("save-b").unwrap().state, TransferState::Done { .. }));
    }
}
