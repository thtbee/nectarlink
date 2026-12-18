// SPDX-License-Identifier: MPL-2.0
//! The files service (docs/protocol/files.md): sending files to a paired
//! device on a stream of their own, receiving them, progress, cancelling,
//! and resuming after a dropped connection.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use bytes::Bytes;
use iroh::endpoint::{ReadError, RecvStream, SendStream, VarInt, WriteError};
pub use nectarlink_protocol::messages::{RecordingMarker, files::RECORDER};
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode,
    messages::{
        ErrorBody, FileEntry, FilesAccept, FilesControl, FilesOffer, StreamHeader, clip, files,
        is_valid_file_name, is_valid_folder, mirror, types,
    },
    read_frame, write_frame,
};
use tokio_util::sync::CancellationToken;

use crate::{Error, Result, events::NodeEvent, node::Shared, session::Session};

/// The device toggle that allows files for a device.
pub(crate) const TOGGLE: &str = "files";
/// The device toggle that allows voice recordings for a device.
pub(crate) const RECORDINGS_TOGGLE: &str = "recordings";

/// How long a sender keeps trying to reach the device before giving up.
const RETRY_FOR: Duration = Duration::from_secs(10 * 60);
/// Waiting for the other side's answer or confirmation.
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);
/// Progress events, at most this often per transfer.
const PROGRESS_EVERY: Duration = Duration::from_millis(200);
/// Queue progress updates and `QueueChanged` events, at most this often per transfer.
const QUEUE_PROGRESS_EVERY: Duration = Duration::from_millis(1000);
/// Partly received files are kept this long for resuming.
const KEEP_PARTIAL: Duration = Duration::from_secs(60 * 60);
/// The sender reads ahead in blocks of this size, this many at a time, so
/// the disk is read while the network sends.
const BLOCK: usize = 1024 * 1024;
const READ_AHEAD: usize = 8;
/// The receiver writes the disk in pieces this large (QUIC delivers a few
/// kilobytes at a time).
const WRITE_BUFFER: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Outgoing,
    Incoming,
}

/// Why a transfer didn't complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferFailure {
    /// The other device has files turned off for this one.
    Denied,
    /// The other device couldn't be reached for a while.
    Unreachable,
    /// The receiving device ran out of space.
    NoSpace,
    /// Stopped by this device shutting down; partly received files are kept,
    /// so it can still resume.
    Interrupted,
    /// Received bytes did not match the sender's BLAKE3 digest.
    Integrity,
    /// Anything else; for logs, never holds file names.
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferState {
    /// An incoming transfer waiting for the user to accept or decline
    /// (e.g. from a nearby LocalSend device).
    Requested,
    /// Waiting for the other device: to connect (sending), or to continue
    /// after the connection dropped (receiving; the sender resumes it).
    Waiting,
    Running,
    /// Manually paused by either side; partial files are kept on the receiver
    /// until resumed or cancelled.
    Paused,
    /// Received files are where `saved` says: one path per item, each
    /// file and each sent folder (as [`Transfer::names`] lists them).
    Done {
        saved: Vec<PathBuf>,
    },
    Failed(TransferFailure),
    Cancelled,
}

impl TransferState {
    pub fn is_finished(&self) -> bool {
        matches!(self, TransferState::Done { .. } | TransferState::Failed(_) | TransferState::Cancelled)
    }
}

/// A transfer as the UI shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct Transfer {
    pub id: String,
    pub device: DeviceId,
    pub direction: Direction,
    /// What was sent, as the user picked it: file and folder names, in order.
    pub names: Vec<String>,
    /// How many files that is (a folder's files included).
    pub files: usize,
    /// Bytes in total and done so far.
    pub total: u64,
    pub done: u64,
    pub state: TransferState,
    /// True when this transfer is a voice recording (`docs/protocol/recorder.md`).
    pub recording: bool,
    /// Timestamped markers placed during the recording.
    pub markers: Vec<RecordingMarker>,
    /// True when the sender handed off a single document that should open with
    /// the default app once it arrives (`docs/protocol/files.md`).
    pub open_on_arrival: bool,
    /// Whether the recipient was asked to show its share chooser.
    pub share_on_arrival: bool,
}

/// Never prints file names (protocol v0 §11).
impl std::fmt::Debug for Transfer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Transfer")
            .field("id", &self.id)
            .field("direction", &self.direction)
            .field("items", &self.names.len())
            .field("files", &self.files)
            .field("done", &self.done)
            .field("total", &self.total)
            .field("state", &self.state)
            .field("recording", &self.recording)
            .field("markers", &self.markers.len())
            .field("open_on_arrival", &self.open_on_arrival)
            .field("share_on_arrival", &self.share_on_arrival)
            .finish()
    }
}

/// A file to send.
#[derive(Debug)]
pub struct OutgoingFile {
    /// The name the other device sees (no path).
    pub name: String,
    /// The folder it's in, when sending a folder: `/`-separated names,
    /// starting with the sent folder's own.
    pub folder: Option<String>,
    pub source: FileSource,
}

/// The files to send for paths the user picked: files as they are, and
/// folders with everything in them (empty folders and links aside).
pub fn outgoing_paths(paths: &[PathBuf]) -> Result<Vec<OutgoingFile>> {
    let mut out = Vec::new();
    for path in paths {
        let meta = std::fs::symlink_metadata(path)?;
        if meta.is_dir() {
            let name =
                path.file_name().map_or_else(|| "Folder".into(), |n| safe_file_name(&n.to_string_lossy()));
            add_folder(path, &name, 1, &mut out)?;
        } else if meta.is_file() {
            let name =
                path.file_name().map_or_else(|| "file".into(), |n| safe_file_name(&n.to_string_lossy()));
            out.push(OutgoingFile { name, folder: None, source: FileSource::Path(path.clone()) });
        }
        if out.len() > files::MAX_FILES {
            return Err(Error::TooLarge);
        }
    }
    Ok(out)
}

fn add_folder(dir: &Path, folder: &str, depth: usize, out: &mut Vec<OutgoingFile>) -> Result<()> {
    if depth > files::MAX_FOLDER_DEPTH || folder.len() > files::MAX_FOLDER_BYTES {
        return Err(Error::TooLarge);
    }
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<std::io::Result<_>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        // Not followed: links (and junctions) could lead anywhere.
        let kind = entry.file_type()?;
        let name = safe_file_name(&entry.file_name().to_string_lossy());
        if kind.is_dir() {
            add_folder(&entry.path(), &format!("{folder}/{name}"), depth + 1, out)?;
        } else if kind.is_file() {
            out.push(OutgoingFile {
                name,
                folder: Some(folder.to_owned()),
                source: FileSource::Path(entry.path()),
            });
            if out.len() > files::MAX_FILES {
                return Err(Error::TooLarge);
            }
        }
    }
    Ok(())
}

/// What a transfer's files are, as the user picked them: each file outside
/// a folder, and each folder once.
fn items(entries: &[FileEntry]) -> Vec<String> {
    let mut items: Vec<String> = Vec::new();
    let mut last_folder: Option<&str> = None;
    for entry in entries {
        match entry.folder.as_deref().map(|f| f.split('/').next().unwrap_or(f)) {
            Some(top) if last_folder == Some(top) => {}
            Some(top) => {
                items.push(top.to_owned());
                last_folder = Some(top);
            }
            None => {
                items.push(entry.name.clone());
                last_folder = None;
            }
        }
    }
    items
}

/// A name Windows can store: no reserved device names (`CON`, `COM1`…),
/// characters it rejects (including `:`, which would make the name a drive
/// prefix or an alternate data stream), or trailing dots and spaces.
pub fn storable_name(name: &str) -> String {
    let mut clean: String = name
        .chars()
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    while clean.ends_with(['.', ' ']) {
        clean.pop();
    }
    let stem = clean.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        clean.insert(0, '_');
    }
    if clean.is_empty() { "file".into() } else { clean }
}

#[derive(Debug)]
pub enum FileSource {
    Path(PathBuf),
    /// An open file (e.g. a descriptor the Android app got for a shared
    /// item). Must be seekable for resuming.
    File(std::fs::File),
    /// A platform content reference (e.g. an Android `content://` URI with a
    /// persisted read permission), opened on demand via [`crate::Platform::open_uri`]
    /// at send time without copying into `queue_staging`.
    Uri(String),
}

/// A file name the spec allows, from whatever the sender has.
pub fn safe_file_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let mut clean: String =
        base.chars().map(|c| if c.is_control() { '_' } else { c }).collect::<String>().trim().to_owned();
    while clean.len() > files::MAX_NAME_BYTES {
        clean.pop();
    }
    if is_valid_file_name(&clean) { clean } else { "file".into() }
}

/// Taken by everything that saves into the user's folders (transfers,
/// LocalSend, Continuity Camera, agents' copies) while it picks a free name
/// and puts its file there. One at a time: two saving `photo.jpg` together
/// would both find the same name free, and the second would replace the first.
pub(crate) fn saving() -> std::sync::MutexGuard<'static, ()> {
    static SAVING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    SAVING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Moves the finished file `from` into `dir` as `name`, or `name (2)` and so
/// on when that's taken, the way received files are saved: under a name any
/// system can store, one save at a time, and marked as from elsewhere.
/// Returns where it went.
pub fn save_received(dir: &Path, name: &str, from: &Path) -> std::io::Result<PathBuf> {
    let _saving = saving();
    std::fs::create_dir_all(dir)?;
    let to = unique_path(dir, &storable_name(&safe_file_name(name)));
    move_file(from, &to)?;
    mark_from_elsewhere(&to);
    Ok(to)
}

enum EntryState {
    Free,
    Occupied,
    /// Non-`NotFound` I/O error (e.g. `PermissionDenied`, `ENOTDIR`,
    /// `ENAMETOOLONG`): stop probing instead of treating the path as free or
    /// spinning through thousands of failing syscalls.
    Error,
}

fn probe_entry(path: &Path) -> EntryState {
    match std::fs::symlink_metadata(path) {
        Ok(_) => EntryState::Occupied,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => EntryState::Free,
        Err(_) => EntryState::Error,
    }
}

/// `dir/name`, or `dir/name (2).ext` and so on if that's taken (including by a
/// dangling symlink).
pub(crate) fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if matches!(probe_entry(&first), EntryState::Free) {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    };
    for n in 2..=10_000 {
        let candidate = dir.join(format!("{stem} ({n}){ext}"));
        match probe_entry(&candidate) {
            EntryState::Free => return candidate,
            EntryState::Occupied => continue,
            EntryState::Error => break,
        }
    }
    dir.join(format!("{stem} ({}){ext}", new_id()))
}

pub(crate) fn new_id() -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    (0..24).map(|_| ALPHABET[rand::random_range(0..ALPHABET.len())] as char).collect()
}

pub(crate) fn cleanup_staging_id(shared: &Shared, id: &str) {
    let dir = shared.queue_staging_dir().join(id);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Publishes a transfer's progress, at most every [`PROGRESS_EVERY`].
struct Reporter {
    shared: Arc<Shared>,
    transfer: Transfer,
    last: Instant,
    last_queue: Instant,
    cumulative_sizes: Vec<u64>,
    update_queue: bool,
}

impl Reporter {
    fn new(shared: Arc<Shared>, transfer: Transfer) -> Reporter {
        let now = Instant::now();
        Reporter {
            shared,
            transfer,
            last: now,
            last_queue: now,
            cumulative_sizes: Vec::new(),
            update_queue: false,
        }
    }

    fn with_queue(shared: Arc<Shared>, transfer: Transfer, file_sizes: &[u64]) -> Reporter {
        let cumulative_sizes = file_sizes
            .iter()
            .scan(0u64, |acc, &s| {
                *acc = acc.saturating_add(s);
                Some(*acc)
            })
            .collect();
        let now = Instant::now();
        Reporter { shared, transfer, last: now, last_queue: now, cumulative_sizes, update_queue: true }
    }

    fn files_completed(&self, done: u64) -> u32 {
        u32::try_from(self.cumulative_sizes.iter().filter(|&&end| done >= end).count()).unwrap_or(u32::MAX)
    }

    fn set(&mut self, state: TransferState) {
        self.transfer.state = state;
        self.shared.emit(NodeEvent::Transfer(self.transfer.clone()));
        self.last = Instant::now();
    }

    fn progress(&mut self, done: u64) {
        let advanced = done > self.transfer.done;
        self.transfer.done = done;
        if advanced && self.last.elapsed() >= PROGRESS_EVERY {
            if self.update_queue && self.last_queue.elapsed() >= QUEUE_PROGRESS_EVERY {
                let files_done = self.files_completed(done);
                let _ = self.shared.store.update_queue_progress(&self.transfer.id, done, files_done);
                self.shared.emit(NodeEvent::QueueChanged);
                self.last_queue = Instant::now();
            }
            self.shared.emit(NodeEvent::Transfer(self.transfer.clone()));
            self.last = Instant::now();
        }
    }
}

static PHOTO_TRANSFERS: std::sync::Mutex<Option<std::collections::HashMap<(DeviceId, String), Instant>>> =
    std::sync::Mutex::new(None);

/// Marks an incoming transfer `(peer, transfer_id)` as a requested photo
/// transfer (`photos.get`). An entry already recorded for it (the transfer
/// finished before this) becomes a photo. The mark goes in first, as
/// [`mark_quiet_transfer`]'s does, so a transfer finishing meanwhile sees one
/// or the other.
pub(crate) fn mark_photo_transfer(shared: &Shared, peer: DeviceId, transfer_id: &str) {
    let now = Instant::now();
    {
        let mut guard = PHOTO_TRANSFERS.lock().unwrap_or_else(|e| e.into_inner());
        let map = guard.get_or_insert_with(std::collections::HashMap::new);
        map.retain(|_, t| now.duration_since(*t) < RETRY_FOR);
        map.insert((peer, transfer_id.to_owned()), now);
    }
    if shared.store.update_timeline_kind_by_ref(transfer_id, crate::TimelineKind::Photo).unwrap_or(false) {
        // It had finished already, so nothing will take the mark.
        take_photo_transfer(peer, transfer_id);
        shared.emit(NodeEvent::TimelineChanged);
    }
}

/// After a finished transfer was recorded as a file: makes it a photo if its
/// `photos.get` mark came in after the kind was chosen but before the entry
/// was there for [`mark_photo_transfer`] to change.
pub(crate) fn catch_late_photo_mark(shared: &Shared, peer: DeviceId, transfer_id: &str) {
    if take_photo_transfer(peer, transfer_id)
        && shared.store.update_timeline_kind_by_ref(transfer_id, crate::TimelineKind::Photo).unwrap_or(false)
    {
        shared.emit(NodeEvent::TimelineChanged);
    }
}

static QUIET_TRANSFERS: std::sync::Mutex<Option<std::collections::HashMap<(DeviceId, String), Instant>>> =
    std::sync::Mutex::new(None);

/// Marks an incoming transfer `(peer, transfer_id)` as quiet: it's saved like
/// any other, but leaves nothing in the Timeline (a photo backup's downloads).
/// An entry already recorded for it (the transfer finished before this) is removed.
pub(crate) fn mark_quiet_transfer(shared: &Shared, peer: DeviceId, transfer_id: &str) {
    let now = Instant::now();
    {
        let mut guard = QUIET_TRANSFERS.lock().unwrap_or_else(|e| e.into_inner());
        let map = guard.get_or_insert_with(std::collections::HashMap::new);
        map.retain(|_, t| now.duration_since(*t) < RETRY_FOR);
        map.insert((peer, transfer_id.to_owned()), now);
    }
    if shared.store.delete_timeline_by_ref(transfer_id).unwrap_or(false) {
        // It had finished already, so nothing will take the mark.
        take_quiet_transfer(peer, transfer_id);
        shared.emit(NodeEvent::TimelineChanged);
    }
}

/// Whether a transfer that just finished was quiet, forgetting it. A failed
/// one stays marked: it resumes under the same ID.
pub(crate) fn take_quiet_transfer(peer: DeviceId, transfer_id: &str) -> bool {
    let now = Instant::now();
    QUIET_TRANSFERS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().is_some_and(|map| {
        map.retain(|_, t| now.duration_since(*t) < RETRY_FOR);
        map.remove(&(peer, transfer_id.to_owned())).is_some()
    })
}

pub(crate) fn take_photo_transfer(peer: DeviceId, transfer_id: &str) -> bool {
    let now = Instant::now();
    PHOTO_TRANSFERS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().is_some_and(|map| {
        map.retain(|_, t| now.duration_since(*t) < RETRY_FOR);
        map.remove(&(peer, transfer_id.to_owned())).is_some()
    })
}

pub(crate) fn transfer_timeline_title(names: &[String]) -> String {
    match names.len() {
        0 => "Files".into(),
        1 => names[0].clone(),
        n => format!("{} (+{} more)", names[0], n - 1),
    }
}

fn transfer_timeline_detail(entries: &[FileEntry], recording: bool, markers: &[RecordingMarker]) -> String {
    if recording {
        return match markers.len() {
            0 => "Voice recording".into(),
            1 => "Voice recording · 1 marker".into(),
            n => format!("Voice recording · {n} markers"),
        };
    }
    let has_folder = entries.iter().any(|e| e.folder.is_some());
    if has_folder {
        match entries.len() {
            1 => "Folder · 1 file".into(),
            n => format!("Folder · {n} files"),
        }
    } else {
        match entries.len() {
            1 => "File".into(),
            n => format!("{n} files"),
        }
    }
}

// ---- Sending ----

/// Starts sending files; progress and the outcome arrive as
/// [`NodeEvent::Transfer`]. Returns the transfer's ID.
pub(crate) async fn send(shared: &Arc<Shared>, peer: DeviceId, files: Vec<OutgoingFile>) -> Result<String> {
    enqueue_outgoing(shared, peer, files, false, Vec::new(), Arrival::Save).await
}

/// Starts sending a handed-off document that should open with the default app
/// on the receiving device once it arrives (`docs/protocol/files.md`).
pub(crate) async fn send_handoff(
    shared: &Arc<Shared>,
    peer: DeviceId,
    files: Vec<OutgoingFile>,
) -> Result<String> {
    let arrival = if files.len() == 1
        && files[0].folder.is_none()
        && crate::handoff::is_safe_handoff_document(&files[0].name)
    {
        Arrival::Open
    } else {
        Arrival::Save
    };
    enqueue_outgoing(shared, peer, files, false, Vec::new(), arrival).await
}

/// Starts sending files for the receiving device's share chooser.
pub(crate) async fn send_share(
    shared: &Arc<Shared>,
    peer: DeviceId,
    files: Vec<OutgoingFile>,
) -> Result<String> {
    enqueue_outgoing(shared, peer, files, false, Vec::new(), Arrival::Share).await
}

/// Starts sending photos requested via `photos.get`. Returns the transfer ID
/// and a one-shot gate that the caller fires once `photos.sending` has been
/// sent on the control stream, so `FILES_OFFER` doesn't overtake it.
pub(crate) async fn send_photos_files(
    shared: &Arc<Shared>,
    peer: DeviceId,
    files: Vec<OutgoingFile>,
) -> Result<(String, tokio::sync::oneshot::Sender<()>)> {
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    let id = send_inner(shared, peer, files, false, true, Vec::new(), false, Some(ready_rx)).await?;
    Ok((id, ready_tx))
}

/// Starts sending a voice recording and its markers (`docs/protocol/recorder.md`);
/// progress and the outcome arrive as [`NodeEvent::Transfer`]. Returns the transfer's ID.
pub(crate) async fn send_recording(
    shared: &Arc<Shared>,
    peer: DeviceId,
    mut file: OutgoingFile,
    markers: Vec<RecordingMarker>,
) -> Result<String> {
    file.folder = None;
    let clean_markers = sanitize_markers(markers);
    enqueue_outgoing(shared, peer, vec![file], true, clean_markers, Arrival::Save).await
}

fn sanitize_markers(markers: Vec<RecordingMarker>) -> Vec<RecordingMarker> {
    markers
        .into_iter()
        .take(files::MAX_MARKERS)
        .map(|m| {
            let label = m.label.and_then(|raw| {
                let mut clean: String = raw
                    .chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect::<String>()
                    .trim()
                    .to_owned();
                while clean.len() > files::MAX_MARKER_LABEL_BYTES {
                    clean.pop();
                }
                let trimmed = clean.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            });
            RecordingMarker { at_ms: m.at_ms, label }
        })
        .collect()
}

pub(crate) fn outgoing_target_path(path: &Path, folder: Option<&str>) -> String {
    if let Some(f) = folder {
        let depth = f.split('/').filter(|s| !s.is_empty()).count();
        let mut p = path;
        for _ in 0..depth {
            if let Some(parent) = p.parent() {
                p = parent;
            }
        }
        p.to_string_lossy().into_owned()
    } else {
        path.to_string_lossy().into_owned()
    }
}

/// Reads the size and time of each file to queue, and copies open files
/// (which can't be reopened later) into `stage_dir`, hashing them on the way.
/// Blocking: run it off the async workers. On an error, what was staged so far
/// stays in `stage_dir` for the caller to remove.
fn prepare_outgoing(
    files: Vec<OutgoingFile>,
    stage_dir: &Path,
    platform: &dyn crate::Platform,
    max_staged_bytes: Option<u64>,
) -> Result<(Vec<crate::QueuedFileSpec>, Vec<FileEntry>)> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let mut specs = Vec::with_capacity(files.len());
    let mut entries = Vec::with_capacity(files.len());
    // One copy buffer for every open file in the list.
    let mut buf: Vec<u8> = Vec::new();
    let mut staged_so_far: u64 = 0;
    for (idx, file) in files.into_iter().enumerate() {
        let clean_name = safe_file_name(&file.name);
        let spec = match file.source {
            FileSource::Path(path) => {
                let meta = std::fs::File::open(&path)?.metadata()?;
                crate::QueuedFileSpec {
                    path,
                    uri: None,
                    name: clean_name.clone(),
                    folder: file.folder.clone(),
                    size: meta.len(),
                    mtime_ms: crate::file_mtime_ms(&meta),
                    staged: false,
                    blake3: None,
                }
            }
            FileSource::Uri(uri) => {
                let opened = platform
                    .open_uri(&uri)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::NotFound, e))?;
                let meta = opened.metadata()?;
                crate::QueuedFileSpec {
                    path: PathBuf::new(),
                    uri: Some(uri),
                    name: clean_name.clone(),
                    folder: file.folder.clone(),
                    size: meta.len(),
                    mtime_ms: crate::file_mtime_ms(&meta),
                    staged: false,
                    blake3: None,
                }
            }
            FileSource::File(mut src) => {
                std::fs::create_dir_all(stage_dir)?;
                let stage_path = stage_dir.join(format!("{idx}_{}", storable_name(&clean_name)));
                let _ = src.seek(SeekFrom::Start(0));
                let mut dst = std::fs::File::create(&stage_path)?;
                // Hashed while it's copied, in large pieces: hashing the copy
                // before sending read the whole file a second time.
                let mut hasher = blake3::Hasher::new();
                if buf.is_empty() {
                    buf = vec![0u8; HASH_READ];
                }
                loop {
                    let n = match src.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(e) => return Err(e.into()),
                    };
                    staged_so_far = staged_so_far.saturating_add(n as u64);
                    if let Some(budget) = max_staged_bytes
                        && staged_so_far > budget
                    {
                        return Err(Error::QueueFull(crate::QueueFullError {
                            kind: crate::QueueFullKind::BytesLimit,
                            requested: staged_so_far,
                            used: crate::MAX_QUEUE_ACTIVE_BYTES.saturating_sub(budget),
                            limit: crate::MAX_QUEUE_ACTIVE_BYTES,
                        }));
                    }
                    hasher.update(&buf[..n]);
                    dst.write_all(&buf[..n])?;
                }
                dst.flush()?;
                let meta = dst.metadata()?;
                crate::QueuedFileSpec {
                    path: stage_path,
                    uri: None,
                    name: clean_name.clone(),
                    folder: file.folder.clone(),
                    size: meta.len(),
                    mtime_ms: crate::file_mtime_ms(&meta),
                    staged: true,
                    blake3: Some(hasher.finalize().to_hex().to_string()),
                }
            }
        };
        entries.push(FileEntry {
            name: clean_name,
            size: spec.size,
            folder: file.folder,
            blake3: Some("0".repeat(64)),
        });
        specs.push(spec);
    }
    Ok((specs, entries))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Arrival {
    Save,
    Open,
    Share,
}

async fn enqueue_outgoing(
    shared: &Arc<Shared>,
    peer: DeviceId,
    files: Vec<OutgoingFile>,
    recording: bool,
    markers: Vec<RecordingMarker>,
    arrival: Arrival,
) -> Result<String> {
    if files.is_empty() || files.len() > files::MAX_FILES || (recording && files.len() != 1) {
        return Err(Error::Protocol("send between 1 and 5000 files".into()));
    }
    if !shared.store.is_paired(&peer)? {
        if !recording && arrival != Arrival::Share && shared.localsend.has_peer(&peer) {
            return crate::localsend::send_files(shared, peer, files).await;
        }
        return Err(Error::NotPaired);
    }
    let toggle = if recording { RECORDINGS_TOGGLE } else { TOGGLE };
    if !shared.toggle_on(&peer, toggle) {
        return Err(Error::Denied);
    }

    let id = new_id();
    if files.iter().any(|file| file.folder.as_deref().is_some_and(|f| !is_valid_folder(f))) {
        return Err(Error::Protocol("invalid folder name".into()));
    }
    let queue_kind = if recording {
        crate::QueueKind::Recording
    } else if arrival == Arrival::Open
        && files.len() == 1
        && files[0].folder.is_none()
        && crate::handoff::is_safe_handoff_document(&safe_file_name(&files[0].name))
    {
        crate::QueueKind::HandoffDocument
    } else if files.iter().any(|f| f.folder.is_some()) {
        crate::QueueKind::Folder
    } else {
        crate::QueueKind::Files
    };
    // Check queue capacity BEFORE copying any FileSource::File bytes to disk,
    // so an over-cap selection fails immediately without wasting phone storage.
    let estimated_staged_bytes: u64 = files
        .iter()
        .filter_map(|f| match &f.source {
            FileSource::File(file) => file.metadata().ok().map(|m| m.len()),
            FileSource::Path(_) | FileSource::Uri(_) => None,
        })
        .fold(0u64, u64::saturating_add);
    let remaining_budget = shared.store.check_queue_capacity(queue_kind, estimated_staged_bytes)?;
    // One blocking task for the whole list: a hop per file added up for a
    // folder of thousands.
    let stage_dir = shared.queue_staging_dir().join(&id);
    let platform = shared.platform.clone();
    let prepared = tokio::task::spawn_blocking(move || {
        prepare_outgoing(files, &stage_dir, platform.as_ref(), Some(remaining_budget))
    })
    .await;
    let (specs, entries) = match prepared {
        Ok(Ok(prepared)) => prepared,
        Ok(Err(Error::QueueFull(err))) => {
            cleanup_staging_id(shared, &id);
            return Err(crate::store::record_queue_full(queue_kind, err));
        }
        Ok(Err(e)) => {
            cleanup_staging_id(shared, &id);
            return Err(e);
        }
        Err(e) => {
            cleanup_staging_id(shared, &id);
            return Err(Error::Internal(e.to_string()));
        }
    };

    let open_on_arrival = arrival == Arrival::Open
        && !recording
        && entries.len() == 1
        && entries[0].folder.is_none()
        && crate::handoff::is_safe_handoff_document(&entries[0].name);

    let share_on_arrival = arrival == Arrival::Share;
    let offer = Envelope::new(
        files::OFFER,
        &FilesOffer {
            id: id.clone(),
            files: entries.clone(),
            recording,
            markers: markers.clone(),
            open_on_arrival,
            share_on_arrival,
        },
    )
    .map_err(|e| {
        cleanup_staging_id(shared, &id);
        Error::Protocol(e.to_string())
    })?;
    if offer.to_cbor().len() > nectarlink_protocol::MAX_FRAME_LEN {
        cleanup_staging_id(shared, &id);
        return Err(Error::TooLarge);
    }

    let payload = if recording {
        let spec =
            specs.into_iter().next().ok_or_else(|| Error::Protocol("missing recording file".into()))?;
        crate::QueuePayload::Recording { file: spec, markers: markers.clone() }
    } else if open_on_arrival {
        let spec = specs.into_iter().next().ok_or_else(|| Error::Protocol("missing handoff file".into()))?;
        crate::QueuePayload::HandoffDocument { file: spec, position_json: None }
    } else if specs.iter().any(|s| s.folder.is_some()) {
        let root_name = specs
            .iter()
            .find_map(|s| s.folder.as_deref().map(|f| f.split('/').next().unwrap_or(f).to_owned()))
            .unwrap_or_else(|| "Folder".into());
        crate::QueuePayload::Folder { root_name, files: specs, share_on_arrival }
    } else {
        crate::QueuePayload::Files { files: specs, share_on_arrival }
    };

    let (queued_item, inserted) =
        match shared.store.enqueue_send_item_or_existing(&id, &peer, &payload, None, crate::now_unix_ms()) {
            Ok(res) => res,
            Err(e) => {
                cleanup_staging_id(shared, &id);
                return Err(e);
            }
        };
    if !inserted {
        cleanup_staging_id(shared, &id);
        tracing::debug!(existing_id = %queued_item.id, "ignoring duplicate active outgoing file send");
        return Ok(queued_item.id);
    }

    let cancel = CancellationToken::new();
    let _ = shared.register_transfer_control(&id, peer, Direction::Outgoing, cancel);

    let transfer = Transfer {
        id: id.clone(),
        device: peer,
        direction: Direction::Outgoing,
        names: items(&entries),
        files: entries.len(),
        total: entries.iter().map(|e| e.size).fold(0, u64::saturating_add),
        done: 0,
        state: TransferState::Waiting,
        recording,
        markers,
        open_on_arrival,
        share_on_arrival,
    };
    shared.emit(NodeEvent::QueueChanged);
    shared.emit(NodeEvent::Transfer(transfer));
    shared.queue_notify.notify_waiters();
    Ok(id)
}

fn failure_reason_string(failure: &TransferFailure) -> String {
    match failure {
        TransferFailure::Denied => "Refused by receiving device".into(),
        TransferFailure::Unreachable => "Device unreachable".into(),
        TransferFailure::NoSpace => "Not enough storage space on receiving device".into(),
        TransferFailure::Interrupted => "Interrupted by shutdown".into(),
        TransferFailure::Integrity => "BLAKE3 integrity check failed".into(),
        TransferFailure::Other(msg) => msg.clone(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BluetoothWait {
    NetworkReady,
    Disconnected,
    Cancelled,
    Shutdown,
    Expired,
    Paused,
}

#[derive(Debug, Clone, Copy)]
struct BluetoothWaitConfig {
    poll_every: Duration,
    expires_at_ms: i64,
}

async fn token_cancelled(token: Option<&CancellationToken>) {
    match token {
        Some(t) => t.cancelled().await,
        None => std::future::pending().await,
    }
}

async fn pause_changed(pause_rx: Option<&mut tokio::sync::watch::Receiver<bool>>) -> bool {
    match pause_rx {
        Some(rx) => rx.changed().await.is_ok(),
        None => std::future::pending().await,
    }
}

/// Waits while a peer's active session is on Bluetooth (which carries no file
/// streams), waking immediately on disconnect, cancel, pause, shutdown, or
/// queue notifications, and polling at `cfg.poll_every` (capped by
/// `cfg.expires_at_ms`) for an in-place migration off Bluetooth (#1220).
///
/// When the session is already off Bluetooth, returns `NetworkReady` right away
/// without invoking `stop_early`, so the caller's normal cancel/error cleanup
/// path always runs on Wi-Fi/cable links.
async fn wait_for_network_path<F, S>(
    mut session_state: F,
    cfg: BluetoothWaitConfig,
    cancel: Option<&CancellationToken>,
    shutdown: &CancellationToken,
    notify: &tokio::sync::Notify,
    mut pause_rx: Option<&mut tokio::sync::watch::Receiver<bool>>,
    mut stop_early: S,
) -> BluetoothWait
where
    F: FnMut() -> Option<(bool, CancellationToken)>,
    S: FnMut() -> Option<BluetoothWait>,
{
    loop {
        // Register before inspecting the session so a reconnect, cancel, or
        // session replacement in between still wakes this task.
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let Some((on_bluetooth, session_cancel)) = session_state() else {
            return BluetoothWait::Disconnected;
        };
        if !on_bluetooth {
            return BluetoothWait::NetworkReady;
        }
        if shutdown.is_cancelled() {
            return BluetoothWait::Shutdown;
        }
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return BluetoothWait::Cancelled;
        }
        if let Some(early) = stop_early() {
            return early;
        }
        let sleep_for = if cfg.expires_at_ms > 0 {
            let now = crate::now_unix_ms();
            if now >= cfg.expires_at_ms {
                return BluetoothWait::Expired;
            }
            cfg.poll_every.min(Duration::from_millis((cfg.expires_at_ms - now) as u64))
        } else {
            cfg.poll_every
        };
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => return BluetoothWait::Shutdown,
            _ = token_cancelled(cancel) => return BluetoothWait::Cancelled,
            changed = pause_changed(pause_rx.as_deref_mut()) => {
                return if changed { BluetoothWait::Paused } else { BluetoothWait::Cancelled };
            }
            _ = session_cancel.cancelled() => {}
            _ = &mut notified => {}
            _ = tokio::time::sleep(sleep_for) => {}
        }
    }
}

pub(crate) async fn deliver_queued_files(
    shared: &Arc<Shared>,
    item: &crate::QueueItem,
    payload: &crate::QueuePayload,
) {
    let (specs, recording, markers, open_on_arrival) = match payload {
        crate::QueuePayload::Files { files, .. } | crate::QueuePayload::Folder { files, .. } => {
            (files.clone(), false, Vec::new(), false)
        }
        crate::QueuePayload::HandoffDocument { file, .. } => (vec![file.clone()], false, Vec::new(), true),
        crate::QueuePayload::Recording { file, markers } => {
            (vec![file.clone()], true, markers.clone(), false)
        }
        _ => return,
    };
    let share_on_arrival = payload.share_on_arrival();

    let peer = item.peer;
    let prelim_entries: Vec<FileEntry> = specs
        .iter()
        .map(|s| FileEntry {
            name: safe_file_name(&s.name),
            size: s.size,
            folder: s.folder.clone(),
            blake3: None,
        })
        .collect();
    let file_sizes: Vec<u64> = specs.iter().map(|s| s.size).collect();
    let transfer = Transfer {
        id: item.id.clone(),
        device: peer,
        direction: Direction::Outgoing,
        names: items(&prelim_entries),
        files: prelim_entries.len(),
        total: file_sizes.iter().copied().fold(0, u64::saturating_add),
        done: item.bytes_done,
        state: TransferState::Waiting,
        recording,
        markers: markers.clone(),
        open_on_arrival,
        share_on_arrival,
    };

    let (cancel, mut pause_rx) = shared.ensure_transfer_control(&item.id, peer, Direction::Outgoing);
    // Keep the pause receiver alive before waiting on Bluetooth so Pause
    // clicked while waiting is retained and honored once Wi-Fi or a cable
    // returns (#1220).
    let mut pre_wait_paused = false;
    loop {
        if cancel.is_cancelled()
            || shared.is_transfer_cancelled(peer, &item.id)
            || !shared.store.has_queue_item(&item.id)
        {
            let _ = crate::node::persist_queue_state(&shared.cancel, &item.id, "cancel_file", || {
                shared.store.remove_queue_item(&item.id)
            })
            .await;
            cleanup_staging_id(shared, &item.id);
            shared.emit(NodeEvent::QueueChanged);
            let mut t = transfer;
            t.state = TransferState::Cancelled;
            shared.emit(NodeEvent::Transfer(t));
            shared.unregister_transfer(&item.id);
            return;
        }
        let mut pause_closed = false;
        while *pause_rx.borrow_and_update() {
            if !pre_wait_paused {
                pre_wait_paused = true;
                let mut t = transfer.clone();
                t.state = TransferState::Paused;
                shared.emit(NodeEvent::Transfer(t));
            }
            tokio::select! {
                biased;
                _ = cancel.cancelled() => break,
                _ = shared.cancel.cancelled() => {
                    shared.mark_transfer_idle(&item.id);
                    return;
                }
                res = pause_rx.changed() => {
                    if res.is_err() {
                        pause_closed = true;
                        break;
                    }
                }
            }
        }
        if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
            continue;
        }
        if pause_closed {
            shared.unregister_transfer(&item.id);
            return;
        }
        if pre_wait_paused {
            pre_wait_paused = false;
            shared.emit(NodeEvent::Transfer(transfer.clone()));
        }
        // A Bluetooth link carries no streams: leave the item `Waiting` in the
        // queue (without hashing or marking `Sending`) until Wi-Fi or a cable
        // returns (#1220).
        let pre_wait = wait_for_network_path(
            || shared.session(&peer).map(|s| (s.on_bluetooth(), s.cancel.clone())),
            BluetoothWaitConfig {
                poll_every: crate::bluetooth::LOOK_FOR_A_NETWORK_EVERY,
                expires_at_ms: item.expires_at,
            },
            Some(&cancel),
            &shared.cancel,
            &shared.queue_notify,
            Some(&mut pause_rx),
            || {
                if shared.is_transfer_cancelled(peer, &item.id) {
                    return Some(BluetoothWait::Cancelled);
                }
                match shared.store.get_queue_item(&item.id) {
                    Ok(None) => Some(BluetoothWait::Cancelled),
                    Ok(Some((q, ..)))
                        if matches!(
                            q.status,
                            crate::QueueStatus::Failed { .. } | crate::QueueStatus::Expired { .. }
                        ) =>
                    {
                        Some(BluetoothWait::Expired)
                    }
                    _ => None,
                }
            },
        )
        .await;
        match pre_wait {
            BluetoothWait::NetworkReady => break,
            BluetoothWait::Paused | BluetoothWait::Cancelled => continue,
            BluetoothWait::Shutdown => {
                shared.mark_transfer_idle(&item.id);
                return;
            }
            BluetoothWait::Disconnected => {
                if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
                    continue;
                }
                shared.mark_transfer_idle(&item.id);
                return;
            }
            BluetoothWait::Expired => {
                let _ = shared.store.expire_stale_queue_items(crate::now_unix_ms());
                shared.emit(NodeEvent::QueueChanged);
                let reason = match shared.store.get_queue_item(&item.id) {
                    Ok(Some((q, ..))) => match q.status {
                        crate::QueueStatus::Failed { error } | crate::QueueStatus::Expired { error } => error,
                        _ => "Expired before delivery".into(),
                    },
                    _ => "Expired before delivery".into(),
                };
                let mut t = transfer;
                t.state = TransferState::Failed(TransferFailure::Other(reason));
                shared.emit(NodeEvent::Transfer(t));
                shared.unregister_transfer(&item.id);
                return;
            }
        }
    }

    let specs_to_verify = specs.clone();
    let platform_for_verify = shared.platform.clone();
    let verify_err = tokio::task::spawn_blocking(move || {
        for spec in &specs_to_verify {
            if let Err(reason) = spec.verify_integrity_with(platform_for_verify.as_ref()) {
                return Some(reason);
            }
        }
        None
    })
    .await
    .unwrap_or_else(|e| Some(e.to_string()));
    if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
        let _ = crate::node::persist_queue_state(&shared.cancel, &item.id, "cancel_file", || {
            shared.store.remove_queue_item(&item.id)
        })
        .await;
        cleanup_staging_id(shared, &item.id);
        shared.emit(NodeEvent::QueueChanged);
        let mut t = transfer;
        t.state = TransferState::Cancelled;
        shared.emit(NodeEvent::Transfer(t));
        shared.unregister_transfer(&item.id);
        return;
    }
    if let Some(reason) = verify_err {
        let _ = shared.store.mark_queue_failed(&item.id, &reason);
        shared.emit(NodeEvent::QueueChanged);
        let mut t = transfer;
        t.state = TransferState::Failed(TransferFailure::Other(reason));
        shared.emit(NodeEvent::Transfer(t));
        shared.unregister_transfer(&item.id);
        return;
    }

    let toggle = if recording { RECORDINGS_TOGGLE } else { TOGGLE };
    if !shared.toggle_on(&peer, toggle) {
        let reason = "File sharing is disabled for this device".to_owned();
        let _ = shared.store.mark_queue_failed(&item.id, &reason);
        shared.emit(NodeEvent::QueueChanged);
        let mut t = transfer;
        t.state = TransferState::Failed(TransferFailure::Denied);
        shared.emit(NodeEvent::Transfer(t));
        shared.unregister_transfer(&item.id);
        return;
    }

    if !matches!(shared.store.mark_queue_sending(&item.id), Ok(true)) {
        if cancel.is_cancelled()
            || shared.is_transfer_cancelled(peer, &item.id)
            || !shared.store.has_queue_item(&item.id)
        {
            let _ = crate::node::persist_queue_state(&shared.cancel, &item.id, "cancel_file", || {
                shared.store.remove_queue_item(&item.id)
            })
            .await;
            cleanup_staging_id(shared, &item.id);
            shared.emit(NodeEvent::QueueChanged);
            let mut t = transfer;
            t.state = TransferState::Cancelled;
            shared.emit(NodeEvent::Transfer(t));
        }
        shared.unregister_transfer(&item.id);
        return;
    }
    shared.emit(NodeEvent::QueueChanged);
    // Surface the transfer immediately (including after a restart or reconnect)
    // instead of staying silent while hashing a large file.
    shared.emit(NodeEvent::Transfer(transfer.clone()));

    let mut source_targets: Vec<String> = Vec::new();
    for spec in specs.iter().filter(|spec| !spec.staged) {
        let target = if let Some(ref uri) = spec.uri {
            if spec.folder.is_none() { uri.clone() } else { String::new() }
        } else {
            outgoing_target_path(&spec.path, spec.folder.as_deref())
        };
        if !target.is_empty() && !source_targets.contains(&target) {
            source_targets.push(target);
        }
    }
    // Every digest goes in the offer, so it's all read before the first byte
    // moves: several files at once, and a large one on several threads.
    let shutdown = shared.cancel.clone();
    let to_hash = specs.clone();
    let platform_for_hash = shared.platform.clone();
    let hash_stop = HashStop { cancel: cancel.clone(), shutdown: shutdown.clone() };
    let hashed = tokio::task::spawn_blocking(move || {
        hash_queued_cancellable(&to_hash, platform_for_hash.as_ref(), Some(&hash_stop))
    })
    .await
    .unwrap_or_else(|_| Err("Cannot read source files".into()));
    if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
        let _ = crate::node::persist_queue_state(&shared.cancel, &item.id, "cancel_file", || {
            shared.store.remove_queue_item(&item.id)
        })
        .await;
        cleanup_staging_id(shared, &item.id);
        shared.notify_transfer_cancelled(peer, item.id.clone());
        shared.emit(NodeEvent::QueueChanged);
        let mut t = transfer;
        t.state = TransferState::Cancelled;
        shared.emit(NodeEvent::Transfer(t));
        shared.unregister_transfer(&item.id);
        return;
    }
    if shutdown.is_cancelled() {
        let mut t = transfer;
        t.state = TransferState::Failed(TransferFailure::Interrupted);
        shared.emit(NodeEvent::Transfer(t));
        shared.unregister_transfer(&item.id);
        return;
    }
    let digests = match hashed {
        Ok(digests) => digests,
        Err(reason) => {
            let _ = shared.store.mark_queue_failed(&item.id, &reason);
            shared.emit(NodeEvent::QueueChanged);
            let mut t = transfer;
            t.state = TransferState::Failed(TransferFailure::Other(reason));
            shared.emit(NodeEvent::Transfer(t));
            shared.unregister_transfer(&item.id);
            return;
        }
    };
    let mut opened: Vec<(FileEntry, OutgoingDataSource)> = specs
        .iter()
        .zip(digests)
        .map(|(spec, (size, digest))| {
            let entry = FileEntry {
                name: safe_file_name(&spec.name),
                size,
                folder: spec.folder.clone(),
                blake3: Some(digest),
            };
            let source = match &spec.uri {
                Some(uri) => OutgoingDataSource::Uri(uri.clone()),
                None => OutgoingDataSource::Path(spec.path.clone()),
            };
            (entry, source)
        })
        .collect();

    let entries: Vec<FileEntry> = opened.iter().map(|(e, _)| e.clone()).collect();
    let tl_detail = if open_on_arrival {
        "Handoff document".into()
    } else {
        transfer_timeline_detail(&entries, recording, &markers)
    };
    let tl_target = source_targets.join("\n");
    let tl_kind = if recording { crate::TimelineKind::Recording } else { crate::TimelineKind::File };

    let mut reporter = Reporter::with_queue(shared.clone(), transfer, &file_sizes);
    let mut attempts = item.attempts;
    let mut furthest = 0;
    const RETRY_BACKOFF_MS: [i64; 5] = [1_000, 2_000, 4_000, 8_000, 15_000];

    let mut store_errors = 0u32;
    let mut bt_waiting = false;
    let state = loop {
        if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
            break TransferState::Cancelled;
        }
        if shutdown.is_cancelled() {
            break TransferState::Failed(TransferFailure::Interrupted);
        }
        let current = match shared.store.get_queue_item(&item.id) {
            Ok(Some((current, _, _, _))) => current,
            // Removed from the queue: the user cancelled it.
            Ok(None) => break TransferState::Cancelled,
            // The database was busy for a moment; that's not a cancel.
            Err(e) if store_errors < 20 => {
                store_errors += 1;
                tracing::debug!(error = %e, "can't read the queue item yet");
                tokio::time::sleep(Duration::from_millis(250)).await;
                continue;
            }
            Err(e) => {
                break TransferState::Failed(TransferFailure::Other(format!(
                    "can't read the send queue: {e}"
                )));
            }
        };
        store_errors = 0;
        if let crate::QueueStatus::Failed { error } | crate::QueueStatus::Expired { error } = current.status {
            break TransferState::Failed(TransferFailure::Other(error));
        }

        while *pause_rx.borrow_and_update() {
            if reporter.transfer.state != TransferState::Paused {
                reporter.set(TransferState::Paused);
            }
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = shutdown.cancelled() => break,
                res = pause_rx.changed() => {
                    if res.is_err() {
                        break;
                    }
                }
            }
        }
        if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
            break TransferState::Cancelled;
        }
        if shutdown.is_cancelled() {
            break TransferState::Failed(TransferFailure::Interrupted);
        }

        let Some(session) = shared.session(&peer) else {
            if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
                break TransferState::Cancelled;
            }
            let _ = shared.store.mark_queue_retry_or_wait(&item.id, 0, 0, None);
            let _ = shared.store.clear_send_queue_retry_delays(&peer);
            shared.emit(NodeEvent::QueueChanged);
            if reporter.transfer.state != TransferState::Waiting {
                reporter.set(TransferState::Waiting);
            }
            shared.mark_transfer_idle(&item.id);
            return;
        };

        if session.on_bluetooth() {
            drop(session);
            if !bt_waiting || current.status != crate::QueueStatus::Waiting || attempts != 0 {
                attempts = 0;
                bt_waiting = true;
                let _ = shared.store.mark_queue_retry_or_wait(&item.id, 0, 0, None);
                let _ = shared.store.clear_send_queue_retry_delays(&peer);
                shared.emit(NodeEvent::QueueChanged);
            }
            if reporter.transfer.state != TransferState::Waiting {
                reporter.set(TransferState::Waiting);
            }
            match wait_for_network_path(
                || shared.session(&peer).map(|s| (s.on_bluetooth(), s.cancel.clone())),
                BluetoothWaitConfig {
                    poll_every: crate::bluetooth::LOOK_FOR_A_NETWORK_EVERY,
                    expires_at_ms: current.expires_at,
                },
                Some(&cancel),
                &shutdown,
                &shared.queue_notify,
                Some(&mut pause_rx),
                || {
                    if shared.is_transfer_cancelled(peer, &item.id) {
                        return Some(BluetoothWait::Cancelled);
                    }
                    match shared.store.get_queue_item(&item.id) {
                        Ok(None) => Some(BluetoothWait::Cancelled),
                        Ok(Some((q, ..)))
                            if matches!(
                                q.status,
                                crate::QueueStatus::Failed { .. } | crate::QueueStatus::Expired { .. }
                            ) =>
                        {
                            Some(BluetoothWait::Expired)
                        }
                        _ => None,
                    }
                },
            )
            .await
            {
                BluetoothWait::NetworkReady => {
                    bt_waiting = false;
                    continue;
                }
                BluetoothWait::Paused => continue,
                BluetoothWait::Expired => {
                    let _ = shared.store.expire_stale_queue_items(crate::now_unix_ms());
                    shared.emit(NodeEvent::QueueChanged);
                    continue;
                }
                BluetoothWait::Cancelled => break TransferState::Cancelled,
                BluetoothWait::Shutdown => break TransferState::Failed(TransferFailure::Interrupted),
                BluetoothWait::Disconnected => {
                    if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
                        break TransferState::Cancelled;
                    }
                    shared.mark_transfer_idle(&item.id);
                    return;
                }
            }
        }
        bt_waiting = false;

        // Resumed: show it now, not once the receiver answers, so a pause
        // from the receiver before then still reads as a change.
        if reporter.transfer.state == TransferState::Paused {
            reporter.set(TransferState::Running);
        }

        if current.status != crate::QueueStatus::Sending {
            let _ = shared.store.mark_queue_sending(&item.id);
            shared.emit(NodeEvent::QueueChanged);
        }

        match attempt(&mut reporter, &session, &mut opened, &cancel, &mut pause_rx).await {
            Attempt::Done => break TransferState::Done { saved: Vec::new() },
            Attempt::Cancelled => break TransferState::Cancelled,
            Attempt::Paused => {
                if shared.transfer_paused_by_attempt(&item.id)
                    && reporter.transfer.state != TransferState::Paused
                {
                    reporter.set(TransferState::Paused);
                }
            }
            Attempt::Fatal(failure) => break TransferState::Failed(failure),
            Attempt::Retry => {
                if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
                    break TransferState::Cancelled;
                }
                if session.is_alive() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
                    break TransferState::Cancelled;
                }
                let latest_session = shared.session(&peer);
                let peer_disconnected = !session.is_alive() || latest_session.is_none();
                if peer_disconnected {
                    let _ = shared.store.mark_queue_retry_or_wait(&item.id, 0, 0, None);
                    let _ = shared.store.clear_send_queue_retry_delays(&peer);
                    shared.emit(NodeEvent::QueueChanged);
                    if reporter.transfer.state != TransferState::Waiting {
                        reporter.set(TransferState::Waiting);
                    }
                    shared.mark_transfer_idle(&item.id);
                    return;
                } else if latest_session.as_ref().is_some_and(|s| s.on_bluetooth()) {
                    // The link fell back to Bluetooth mid-transfer: don't burn
                    // retry attempts; let the top of the loop wait for Wi-Fi/cable.
                    continue;
                } else {
                    // Only attempts that get nowhere count: on a poor link a big file
                    // can take many, each getting further.
                    if reporter.transfer.done > furthest {
                        furthest = reporter.transfer.done;
                        attempts = 0;
                    }
                    attempts += 1;
                    if attempts >= 5 {
                        break TransferState::Failed(TransferFailure::Other(
                            "Transfer failed after 5 attempts".into(),
                        ));
                    }
                    let delay_ms = RETRY_BACKOFF_MS[(attempts as usize - 1).min(RETRY_BACKOFF_MS.len() - 1)];
                    let next_retry = crate::now_unix_ms() + delay_ms;
                    let _ = shared.store.mark_queue_retry_or_wait(
                        &item.id,
                        attempts,
                        next_retry,
                        Some("Connection interrupted; retrying"),
                    );
                    shared.emit(NodeEvent::QueueChanged);
                    reporter.set(TransferState::Waiting);
                    let session_cancel = session.cancel.clone();
                    tokio::select! {
                        _ = cancel.cancelled() => break TransferState::Cancelled,
                        _ = shutdown.cancelled() => break TransferState::Failed(TransferFailure::Interrupted),
                        _ = session_cancel.cancelled() => {}
                        Ok(()) = pause_rx.changed() => {}
                        _ = tokio::time::sleep(Duration::from_millis(delay_ms as u64)) => {}
                    }
                }
            }
        }
    };

    match &state {
        TransferState::Done { .. } => {
            let _ = shared.record_timeline(crate::timeline::NewTimelineEntry {
                kind: tl_kind,
                device_id: peer,
                device_name: shared.peer_name(&peer),
                incoming: false,
                timestamp: crate::now_unix(),
                title: transfer_timeline_title(&reporter.transfer.names),
                detail: tl_detail,
                target: tl_target,
                size_bytes: reporter.transfer.total,
                duration_secs: 0,
                ref_id: Some(item.id.clone()),
            });
            let _ = crate::node::persist_queue_state(&shared.cancel, &item.id, "complete_file", || {
                shared.store.complete_queue_item(&item.id)
            })
            .await;
            cleanup_staging_id(shared, &item.id);
            shared.emit(NodeEvent::QueueChanged);
            reporter.set(state);
        }
        TransferState::Cancelled => {
            if !shared.is_transfer_cancelled(peer, &item.id) {
                shared.record_transfer_cancelled(peer, &item.id, false);
            }
            let _ = crate::node::persist_queue_state(&shared.cancel, &item.id, "cancel_file", || {
                shared.store.remove_queue_item(&item.id)
            })
            .await;
            cleanup_staging_id(shared, &item.id);
            shared.notify_transfer_cancelled(peer, item.id.clone());
            shared.emit(NodeEvent::QueueChanged);
            reporter.set(state);
        }
        TransferState::Failed(TransferFailure::Interrupted) => {
            // Keep in SQLite so next Node::start recovers it.
            reporter.set(state);
        }
        TransferState::Failed(failure) => {
            let reason = failure_reason_string(failure);
            let _ = shared.store.mark_queue_failed(&item.id, &reason);
            shared.emit(NodeEvent::QueueChanged);
            reporter.set(state);
        }
        _ => {
            reporter.set(state);
        }
    }
    shared.unregister_transfer(&item.id);
}

#[allow(clippy::too_many_arguments)]
async fn send_inner(
    shared: &Arc<Shared>,
    peer: DeviceId,
    files: Vec<OutgoingFile>,
    recording: bool,
    is_photo: bool,
    markers: Vec<RecordingMarker>,
    open_on_arrival: bool,
    start_after: Option<tokio::sync::oneshot::Receiver<()>>,
) -> Result<String> {
    if files.is_empty() || files.len() > files::MAX_FILES || (recording && files.len() != 1) {
        return Err(Error::Protocol("send between 1 and 5000 files".into()));
    }
    if !shared.store.is_paired(&peer)? {
        if !recording && !is_photo && shared.localsend.has_peer(&peer) {
            return crate::localsend::send_files(shared, peer, files).await;
        }
        return Err(Error::NotPaired);
    }
    let toggle = if recording { RECORDINGS_TOGGLE } else { TOGGLE };
    if !shared.toggle_on(&peer, toggle) {
        return Err(Error::Denied);
    }
    let mut opened = Vec::with_capacity(files.len());
    let mut source_targets: Vec<String> = Vec::new();
    for file in files {
        if file.folder.as_deref().is_some_and(|f| !is_valid_folder(f)) {
            return Err(Error::Protocol("invalid folder name".into()));
        }
        let (size, digest, data_source) = match file.source {
            FileSource::Path(path) => {
                let target = outgoing_target_path(&path, file.folder.as_deref());
                if !source_targets.contains(&target) {
                    source_targets.push(target);
                }
                let path_to_hash = path.clone();
                let (size, digest) =
                    tokio::task::spawn_blocking(move || -> std::io::Result<(u64, String)> {
                        let handle = std::fs::File::open(&path_to_hash)?;
                        let (_handle, size, digest) = hash_whole_file(handle)?;
                        Ok((size, digest))
                    })
                    .await
                    .map_err(|e| Error::Internal(e.to_string()))??;
                (size, digest, OutgoingDataSource::Path(path))
            }
            FileSource::File(handle) => {
                let (handle, size, digest) = tokio::task::spawn_blocking(move || hash_whole_file(handle))
                    .await
                    .map_err(|e| Error::Internal(e.to_string()))??;
                (size, digest, OutgoingDataSource::File(tokio::fs::File::from_std(handle)))
            }
            FileSource::Uri(uri) => {
                if file.folder.is_none() && !source_targets.contains(&uri) {
                    source_targets.push(uri.clone());
                }
                let platform = shared.platform.clone();
                let uri_to_hash = uri.clone();
                let (size, digest) =
                    tokio::task::spawn_blocking(move || -> std::io::Result<(u64, String)> {
                        let handle = platform
                            .open_uri(&uri_to_hash)
                            .map_err(|e| std::io::Error::new(std::io::ErrorKind::NotFound, e))?;
                        let (_handle, size, digest) = hash_whole_file(handle)?;
                        Ok((size, digest))
                    })
                    .await
                    .map_err(|e| Error::Internal(e.to_string()))??;
                (size, digest, OutgoingDataSource::Uri(uri))
            }
        };
        let entry =
            FileEntry { name: safe_file_name(&file.name), size, folder: file.folder, blake3: Some(digest) };
        opened.push((entry, data_source));
    }
    let entries: Vec<FileEntry> = opened.iter().map(|(entry, _)| entry.clone()).collect();
    let id = new_id();
    let open_on_arrival = open_on_arrival
        && !recording
        && entries.len() == 1
        && entries[0].folder.is_none()
        && crate::handoff::is_safe_handoff_document(&entries[0].name);
    // The whole offer has to fit in one frame.
    let offer = Envelope::new(
        files::OFFER,
        &FilesOffer {
            id: id.clone(),
            files: entries.clone(),
            recording,
            markers: markers.clone(),
            open_on_arrival,
            share_on_arrival: false,
        },
    )
    .map_err(|e| Error::Protocol(e.to_string()))?;
    if offer.to_cbor().len() > nectarlink_protocol::MAX_FRAME_LEN {
        return Err(Error::TooLarge);
    }
    let transfer = Transfer {
        id,
        device: peer,
        direction: Direction::Outgoing,
        names: items(&entries),
        files: entries.len(),
        total: entries.iter().map(|e| e.size).fold(0, u64::saturating_add),
        done: 0,
        state: TransferState::Waiting,
        recording,
        markers,
        open_on_arrival,
        share_on_arrival: false,
    };
    let id = transfer.id.clone();
    let tl_detail = if open_on_arrival {
        "Handoff document".into()
    } else {
        transfer_timeline_detail(&entries, recording, &transfer.markers)
    };
    let tl_target = source_targets.join("\n");
    let tl_kind = if recording {
        crate::TimelineKind::Recording
    } else if is_photo {
        crate::TimelineKind::Photo
    } else {
        crate::TimelineKind::File
    };
    // The user's cancel only: shutting down interrupts a transfer (so it
    // can resume later), it doesn't cancel it.
    let cancel = CancellationToken::new();
    let mut pause_rx = shared.register_transfer_control(&id, peer, Direction::Outgoing, cancel.clone());
    let mut reporter = Reporter::new(shared.clone(), transfer);
    reporter.set(TransferState::Waiting);
    tokio::spawn(async move {
        if let Some(ready) = start_after {
            // Wait until `photos.sending` has gone out on the control stream
            // before opening the QUIC file stream (`FILES_OFFER`).
            if ready.await.is_err() {
                reporter.shared.unregister_transfer(&reporter.transfer.id);
                return;
            }
        }
        let state = send_until_done(&mut reporter, opened, &cancel, &mut pause_rx).await;
        if matches!(state, TransferState::Done { .. }) {
            let _ = reporter.shared.record_timeline(crate::timeline::NewTimelineEntry {
                kind: tl_kind,
                device_id: peer,
                device_name: reporter.shared.peer_name(&peer),
                incoming: false,
                timestamp: crate::now_unix(),
                title: transfer_timeline_title(&reporter.transfer.names),
                detail: tl_detail,
                target: tl_target,
                size_bytes: reporter.transfer.total,
                duration_secs: 0,
                ref_id: Some(reporter.transfer.id.clone()),
            });
        }
        reporter.set(state);
        reporter.shared.unregister_transfer(&reporter.transfer.id);
    });
    Ok(id)
}

enum OutgoingDataSource {
    Path(PathBuf),
    File(tokio::fs::File),
    Uri(String),
}

enum ReadSource {
    Path(PathBuf),
    File(std::fs::File),
    Uri(String, Arc<dyn crate::Platform>),
}

enum Attempt {
    Done,
    Cancelled,
    Paused,
    Fatal(TransferFailure),
    /// The connection failed; try again once it's back.
    Retry,
}

async fn send_until_done(
    reporter: &mut Reporter,
    mut files: Vec<(FileEntry, OutgoingDataSource)>,
    cancel: &CancellationToken,
    pause_rx: &mut tokio::sync::watch::Receiver<bool>,
) -> TransferState {
    let peer = reporter.transfer.device;
    let shutdown = reporter.shared.cancel.clone();
    let mut give_up_at = Instant::now() + RETRY_FOR;
    loop {
        if cancel.is_cancelled() {
            return TransferState::Cancelled;
        }
        if shutdown.is_cancelled() {
            return TransferState::Failed(TransferFailure::Interrupted);
        }
        while *pause_rx.borrow_and_update() {
            if reporter.transfer.state != TransferState::Paused {
                reporter.set(TransferState::Paused);
            }
            tokio::select! {
                _ = cancel.cancelled() => return TransferState::Cancelled,
                _ = shutdown.cancelled() => return TransferState::Failed(TransferFailure::Interrupted),
                res = pause_rx.changed() => {
                    if res.is_err() {
                        return TransferState::Cancelled;
                    }
                }
            }
            give_up_at = Instant::now() + RETRY_FOR;
        }
        // Resumed: as in the queue's loop above.
        if reporter.transfer.state == TransferState::Paused {
            reporter.set(TransferState::Running);
        }
        // Woken when a session starts or ends instead of looking every second;
        // registered before the look, so a session that comes up in between
        // still wakes it.
        let sessions = reporter.shared.queue_notify.clone();
        let session_changed = sessions.notified();
        tokio::pin!(session_changed);
        session_changed.as_mut().enable();
        // A Bluetooth link carries no streams: files wait for a network path
        // as they do for a device that's offline (#1220). Moving off Bluetooth
        // starts no new session, so that's looked at again now and then.
        let session = reporter.shared.session(&peer);
        let on_bluetooth = session.as_ref().is_some_and(|s| s.on_bluetooth());
        let Some(session) = session.filter(|_| !on_bluetooth) else {
            if Instant::now() >= give_up_at {
                return TransferState::Failed(TransferFailure::Unreachable);
            }
            if reporter.transfer.state != TransferState::Waiting {
                reporter.set(TransferState::Waiting);
            }
            tokio::select! {
                _ = cancel.cancelled() => return TransferState::Cancelled,
                _ = shutdown.cancelled() => return TransferState::Failed(TransferFailure::Interrupted),
                Ok(()) = pause_rx.changed() => continue,
                () = &mut session_changed => continue,
                () = tokio::time::sleep(crate::bluetooth::LOOK_FOR_A_NETWORK_EVERY), if on_bluetooth => continue,
                () = tokio::time::sleep_until(give_up_at.into()) => continue,
            }
        };
        let sent_before = reporter.transfer.done;
        match attempt(reporter, &session, &mut files, cancel, pause_rx).await {
            Attempt::Done => return TransferState::Done { saved: Vec::new() },
            Attempt::Cancelled => return TransferState::Cancelled,
            Attempt::Paused => {
                give_up_at = Instant::now() + RETRY_FOR;
                if reporter.shared.transfer_paused_by_attempt(&reporter.transfer.id)
                    && reporter.transfer.state != TransferState::Paused
                {
                    reporter.set(TransferState::Paused);
                }
            }
            Attempt::Fatal(failure) => return TransferState::Failed(failure),
            Attempt::Retry => {
                // Got further: give the device a fresh window to come back. A
                // device that keeps reconnecting without taking any bytes
                // doesn't keep the transfer going forever.
                if reporter.transfer.done > sent_before {
                    give_up_at = Instant::now() + RETRY_FOR;
                } else if Instant::now() >= give_up_at {
                    return TransferState::Failed(TransferFailure::Unreachable);
                }
                tracing::debug!(id = %reporter.transfer.id, "transfer interrupted; will resume");
                reporter.set(TransferState::Waiting);
                tokio::select! {
                    _ = cancel.cancelled() => return TransferState::Cancelled,
                    _ = shutdown.cancelled() => return TransferState::Failed(TransferFailure::Interrupted),
                    Ok(()) = pause_rx.changed() => {}
                    _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                }
            }
        }
    }
}

async fn wait_paused(rx: &mut tokio::sync::watch::Receiver<bool>) {
    while !*rx.borrow_and_update() {
        if rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

async fn attempt(
    reporter: &mut Reporter,
    session: &Session,
    files: &mut [(FileEntry, OutgoingDataSource)],
    cancel: &CancellationToken,
    pause_rx: &mut tokio::sync::watch::Receiver<bool>,
) -> Attempt {
    let Ok((mut send, mut recv)) = session.open_bi().await else { return Attempt::Retry };
    let header = StreamHeader { svc: files::SERVICE.into(), op: files::OP_SEND.into(), v: files::VERSION };
    let offer = FilesOffer {
        id: reporter.transfer.id.clone(),
        files: files.iter().map(|(entry, _)| entry.clone()).collect(),
        recording: reporter.transfer.recording,
        markers: reporter.transfer.markers.clone(),
        open_on_arrival: reporter.transfer.open_on_arrival,
        share_on_arrival: reporter.transfer.share_on_arrival,
    };
    let (Ok(header), Ok(offer)) =
        (Envelope::new(types::STREAM, &header), Envelope::new(files::OFFER, &offer))
    else {
        return Attempt::Fatal(TransferFailure::Other("can't encode the offer".into()));
    };
    if let Err(e) = write_frame(&mut send, &header.to_cbor()).await {
        return write_stopped_code(&e).map_or(Attempt::Retry, stopped);
    }
    if let Err(e) = write_frame(&mut send, &offer.to_cbor()).await {
        return write_stopped_code(&e).map_or(Attempt::Retry, stopped);
    }
    let have = match read_reply(&mut recv, cancel, pause_rx).await {
        Reply::Envelope(env) if env.t == files::ACCEPT => match env.body::<FilesAccept>() {
            Ok(accept) if accept.have.len() == files.len() => accept.have,
            _ => return Attempt::Fatal(TransferFailure::Other("bad answer to the offer".into())),
        },
        Reply::Envelope(env) => return Attempt::Fatal(refusal(&env)),
        Reply::Cancelled => {
            let _ = send.reset(VarInt::from_u32(files::CANCELLED));
            return Attempt::Cancelled;
        }
        Reply::Paused => {
            let _ = send.reset(VarInt::from_u32(files::PAUSED));
            let _ = recv.stop(VarInt::from_u32(files::PAUSED));
            return Attempt::Paused;
        }
        Reply::Failed => return Attempt::Retry,
    };

    let mut done: u64 = files.iter().zip(&have).map(|((entry, _), have)| (*have).min(entry.size)).sum();
    reporter.transfer.done = done;
    if reporter.update_queue && done > 0 {
        let files_done = reporter.files_completed(done);
        let _ = reporter.shared.store.update_queue_progress(&reporter.transfer.id, done, files_done);
        reporter.shared.emit(NodeEvent::QueueChanged);
    }
    reporter.set(TransferState::Running);
    // What's left of each file, read on a thread of its own that keeps a
    // few blocks ready; it stops when this attempt ends and drops them.
    let mut plan = Vec::with_capacity(files.len());
    for ((entry, source), have) in files.iter().zip(&have) {
        let start = (*have).min(entry.size);
        let read_source = match source {
            OutgoingDataSource::Path(path) => ReadSource::Path(path.clone()),
            OutgoingDataSource::File(file) => {
                let Ok(clone) = file.try_clone().await else {
                    return Attempt::Fatal(TransferFailure::Other("can't read a file".into()));
                };
                ReadSource::File(clone.into_std().await)
            }
            OutgoingDataSource::Uri(uri) => ReadSource::Uri(uri.clone(), reporter.shared.platform.clone()),
        };
        plan.push((read_source, start, entry.size - start));
    }
    let (blocks, mut ready) = tokio::sync::mpsc::channel(READ_AHEAD);
    tokio::task::spawn_blocking(move || read_ahead(plan, &blocks));
    loop {
        if *pause_rx.borrow_and_update() {
            let _ = send.reset(VarInt::from_u32(files::PAUSED));
            let _ = recv.stop(VarInt::from_u32(files::PAUSED));
            return Attempt::Paused;
        }
        let block = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = send.reset(VarInt::from_u32(files::CANCELLED));
                return Attempt::Cancelled;
            }
            _ = wait_paused(pause_rx) => {
                let _ = send.reset(VarInt::from_u32(files::PAUSED));
                let _ = recv.stop(VarInt::from_u32(files::PAUSED));
                return Attempt::Paused;
            }
            block = ready.recv() => block,
        };
        let block = match block {
            None => break,
            Some(Ok(block)) => block,
            Some(Err(failure)) => return Attempt::Fatal(failure),
        };
        let n = block.len() as u64;
        let written = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = send.reset(VarInt::from_u32(files::CANCELLED));
                return Attempt::Cancelled;
            }
            _ = wait_paused(pause_rx) => {
                let _ = send.reset(VarInt::from_u32(files::PAUSED));
                let _ = recv.stop(VarInt::from_u32(files::PAUSED));
                return Attempt::Paused;
            }
            written = send.write_chunk(block) => written,
        };
        if let Err(e) = written {
            return match e {
                WriteError::Stopped(code) => stopped(code),
                _ => Attempt::Retry,
            };
        }
        done += n;
        reporter.progress(done);
    }
    if *pause_rx.borrow_and_update() {
        let _ = send.reset(VarInt::from_u32(files::PAUSED));
        let _ = recv.stop(VarInt::from_u32(files::PAUSED));
        return Attempt::Paused;
    }
    if send.finish().is_err() {
        return Attempt::Retry;
    }
    // Written isn't sent: QUIC holds megabytes, which take minutes on a slow link.
    // The receiver's answer can only be due once it has them. A connection
    // that dies ends this wait, as does the receiver stopping the stream.
    let stopped_res = tokio::select! {
        _ = cancel.cancelled() => {
            let _ = send.reset(VarInt::from_u32(files::CANCELLED));
            return Attempt::Cancelled;
        }
        _ = wait_paused(pause_rx) => {
            let _ = send.reset(VarInt::from_u32(files::PAUSED));
            let _ = recv.stop(VarInt::from_u32(files::PAUSED));
            return Attempt::Paused;
        }
        res = send.stopped() => res,
    };
    if let Ok(Some(code)) = stopped_res {
        let outcome = stopped(code);
        if !matches!(outcome, Attempt::Retry) {
            return outcome;
        }
    }
    match read_reply(&mut recv, cancel, pause_rx).await {
        Reply::Envelope(env) if env.t == files::DONE => Attempt::Done,
        Reply::Envelope(env) => Attempt::Fatal(refusal(&env)),
        Reply::Cancelled => Attempt::Cancelled,
        Reply::Paused => {
            let _ = send.reset(VarInt::from_u32(files::PAUSED));
            let _ = recv.stop(VarInt::from_u32(files::PAUSED));
            Attempt::Paused
        }
        Reply::Failed => Attempt::Retry,
    }
}

/// What a stream reset with `code` by the receiver means.
fn stopped(code: VarInt) -> Attempt {
    match u32::try_from(code.into_inner()).unwrap_or(u32::MAX) {
        files::CANCELLED => Attempt::Cancelled,
        files::PAUSED => Attempt::Paused,
        c if c == ErrorCode::Busy.close_code() => Attempt::Fatal(TransferFailure::NoSpace),
        c if c == ErrorCode::Denied.close_code() => Attempt::Fatal(TransferFailure::Denied),
        _ => Attempt::Retry,
    }
}

fn write_stopped_code(e: &nectarlink_protocol::ProtocolError) -> Option<VarInt> {
    let nectarlink_protocol::ProtocolError::Io(io_err) = e else { return None };
    match io_err.get_ref().and_then(|inner| inner.downcast_ref::<WriteError>()) {
        Some(WriteError::Stopped(code)) => Some(*code),
        _ => None,
    }
}

fn refusal(env: &Envelope) -> TransferFailure {
    match env.body::<ErrorBody>() {
        Ok(ErrorBody { code: ErrorCode::Denied, .. }) => TransferFailure::Denied,
        Ok(ErrorBody { code: ErrorCode::Busy, .. }) => TransferFailure::NoSpace,
        Ok(ErrorBody { code: ErrorCode::BadMessage, msg: Some(m) })
            if m.to_ascii_lowercase().contains("integrity") =>
        {
            TransferFailure::Integrity
        }
        Ok(ErrorBody { code, .. }) => TransferFailure::Other(format!("refused: {code}")),
        Err(_) => TransferFailure::Other(format!("unexpected {}", env.t)),
    }
}

enum Reply {
    Envelope(Envelope),
    Cancelled,
    Paused,
    Failed,
}

async fn read_reply(
    recv: &mut RecvStream,
    cancel: &CancellationToken,
    pause_rx: &mut tokio::sync::watch::Receiver<bool>,
) -> Reply {
    if *pause_rx.borrow_and_update() {
        return Reply::Paused;
    }
    let frame = tokio::select! {
        _ = cancel.cancelled() => return Reply::Cancelled,
        _ = wait_paused(pause_rx) => return Reply::Paused,
        frame = tokio::time::timeout(REPLY_TIMEOUT, read_frame(recv)) => frame,
    };
    match frame {
        Ok(Ok(Some(bytes))) => Envelope::from_cbor(&bytes).map_or(Reply::Failed, Reply::Envelope),
        Ok(Err(nectarlink_protocol::ProtocolError::Io(e))) if is_cancel(&e) => Reply::Cancelled,
        Ok(Err(nectarlink_protocol::ProtocolError::Io(e))) if is_pause(&e) => Reply::Paused,
        _ => Reply::Failed,
    }
}

/// Whether an I/O error from a stream is the other side cancelling.
fn is_cancel(e: &std::io::Error) -> bool {
    e.get_ref().and_then(|inner| inner.downcast_ref::<ReadError>()).is_some_and(
        |r| matches!(r, ReadError::Reset(code) if code.into_inner() == u64::from(files::CANCELLED)),
    )
}

/// Whether an I/O error from a stream is the other side pausing.
fn is_pause(e: &std::io::Error) -> bool {
    e.get_ref()
        .and_then(|inner| inner.downcast_ref::<ReadError>())
        .is_some_and(|r| matches!(r, ReadError::Reset(code) if code.into_inner() == u64::from(files::PAUSED)))
}

/// Handles `files.resume` and `files.cancel` control messages.
pub(crate) async fn handle_control(shared: &Arc<Shared>, peer: DeviceId, env: &Envelope) -> Result<bool> {
    match env.t.as_str() {
        types::FILES_RESUME => {
            let ctrl: FilesControl = env.body()?;
            if !ctrl.is_valid() {
                return Err(Error::Protocol("invalid files.resume".into()));
            }
            shared.resume_transfer_from_peer(&ctrl.id, peer);
            Ok(true)
        }
        types::FILES_CANCEL => {
            let ctrl: FilesControl = env.body()?;
            if !ctrl.is_valid() {
                return Err(Error::Protocol("invalid files.cancel".into()));
            }
            shared.cancel_transfer_from_peer(&ctrl.id, peer).await;
            Ok(true)
        }
        _ => Ok(false),
    }
}

// ---- Receiving ----

/// Handles a stream the other device opened (its header not yet read).
pub(crate) async fn accept_stream(
    shared: Arc<Shared>,
    session: Arc<Session>,
    mut send: SendStream,
    mut recv: RecvStream,
) {
    let header = match tokio::time::timeout(REPLY_TIMEOUT, read_frame(&mut recv)).await {
        Ok(Ok(Some(bytes))) => {
            Envelope::from_cbor(&bytes).ok().and_then(|e| e.expect_body::<StreamHeader>(types::STREAM).ok())
        }
        _ => None,
    };
    match header {
        Some(h) if h.svc == files::SERVICE && h.op == files::OP_SEND && h.v == files::VERSION => {
            receive(shared, session.peer, send, recv).await;
        }
        Some(h) if h.svc == clip::SERVICE && h.op == clip::OP_IMAGE && h.v == clip::VERSION => {
            crate::clipboard::receive_image(shared, session.peer, send, recv).await;
        }
        Some(h) if h.svc == mirror::SERVICE && h.op == mirror::OP_VIDEO && h.v == mirror::VERSION => {
            crate::mirror::receive(shared, session.peer, send, recv).await;
        }
        Some(h) if h.svc == mirror::SERVICE && h.op == mirror::OP_AUDIO && h.v == mirror::VERSION => {
            crate::mirror::receive_audio(shared, session.peer, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::media_watch::SERVICE
                && h.op == nectarlink_protocol::messages::media_watch::OP_FILE
                && h.v == nectarlink_protocol::messages::media_watch::VERSION =>
        {
            crate::media::serve_file(shared, session.peer, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::mic::SERVICE
                && h.op == nectarlink_protocol::messages::mic::OP_PCM
                && h.v == nectarlink_protocol::messages::mic::VERSION =>
        {
            crate::mic::receive(shared, session.peer, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::calls::AUDIO_SERVICE
                && h.v == nectarlink_protocol::messages::calls::AUDIO_VERSION
                && matches!(
                    h.op.as_str(),
                    nectarlink_protocol::messages::calls::OP_DOWNLINK
                        | nectarlink_protocol::messages::calls::OP_UPLINK
                        | nectarlink_protocol::messages::calls::OP_TEST_DOWNLINK
                        | nectarlink_protocol::messages::calls::OP_TEST_UPLINK
                ) =>
        {
            use nectarlink_protocol::messages::calls;
            match h.op.as_str() {
                calls::OP_DOWNLINK => {
                    crate::call_audio::receive_downlink(shared, session.peer, send, recv).await
                }
                calls::OP_UPLINK => crate::call_audio::receive_uplink(shared, session.peer, send, recv).await,
                calls::OP_TEST_DOWNLINK => {
                    crate::call_audio::receive_test_downlink(shared, session.peer, send, recv).await
                }
                _ => crate::call_audio::receive_test_uplink(shared, session.peer, send, recv).await,
            }
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::webcam::SERVICE
                && h.op == nectarlink_protocol::messages::webcam::OP_VIDEO
                && h.v == nectarlink_protocol::messages::webcam::VERSION =>
        {
            crate::webcam::receive(shared, session.peer, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::continuity_camera::SERVICE
                && h.op == nectarlink_protocol::messages::continuity_camera::OP_RESULT
                && h.v == nectarlink_protocol::messages::continuity_camera::VERSION =>
        {
            crate::continuity_camera::receive_result(shared, session.peer, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::remote::SERVICE
                && h.op == nectarlink_protocol::messages::remote::OP_MOTION
                && h.v == 1 =>
        {
            crate::remote::receive_motion(shared, session.peer, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::storage::SERVICE
                && h.op == nectarlink_protocol::messages::storage::OP_READ
                && h.v == nectarlink_protocol::messages::storage::VERSION =>
        {
            crate::storage::serve_read(shared, &session, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::storage::SERVICE
                && h.op == nectarlink_protocol::messages::storage::OP_WRITE
                && h.v == nectarlink_protocol::messages::storage::VERSION =>
        {
            crate::storage::serve_write(shared, &session, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::diag::SERVICE
                && h.v == nectarlink_protocol::messages::diag::VERSION
                && (h.op == nectarlink_protocol::messages::diag::OP_SINK
                    || h.op == nectarlink_protocol::messages::diag::OP_SOURCE) =>
        {
            let sink = h.op == nectarlink_protocol::messages::diag::OP_SINK;
            crate::link_test::receive(shared, session.peer, sink, send, recv).await;
        }
        _ => {
            let reply = Envelope::error(ErrorCode::Unsupported, "unknown stream");
            let _ = write_frame(&mut send, &reply.to_cbor()).await;
            let _ = send.finish();
        }
    }
}

async fn refuse(send: &mut SendStream, code: ErrorCode, msg: &str) {
    let _ = write_frame(send, &Envelope::error(code, msg).to_cbor()).await;
    let _ = send.finish();
}

/// A file's size and BLAKE3 digest (hex), read from the start; the file is
/// handed back rewound, ready to send.
pub(crate) fn hash_whole_file(mut f: std::fs::File) -> std::io::Result<(std::fs::File, u64, String)> {
    use std::io::{Seek, SeekFrom};
    let (size, digest) = hash_file(&f, None, hash_threads())?;
    f.seek(SeekFrom::Start(0))?;
    Ok((f, size, digest))
}

/// Files at least this big are hashed on several threads ([`hash_file`]).
const PARALLEL_HASH_MIN: u64 = 32 << 20;
/// Most threads hashing works on at once.
const MAX_HASH_THREADS: usize = 4;
/// How much hashing reads at a time.
const HASH_READ: usize = 1024 * 1024;

fn hash_threads() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get).clamp(1, MAX_HASH_THREADS)
}

/// [`hash_file`] of the file at `path`.
fn hash_path(path: &Path, threads: usize) -> std::io::Result<(u64, String)> {
    hash_file(&std::fs::File::open(path)?, Some(path), threads)
}

#[derive(Clone)]
struct HashStop {
    cancel: CancellationToken,
    shutdown: CancellationToken,
}

impl HashStop {
    fn is_stopped(&self) -> bool {
        self.cancel.is_cancelled() || self.shutdown.is_cancelled()
    }
}

/// The size and BLAKE3 digest (hex) of the file's first `metadata().len()`
/// bytes: exactly what's then sent, even if the file grows meanwhile. A large
/// file is hashed in parts of BLAKE3's own tree on up to `threads` threads,
/// which gives the digest hashing it in one go does. Each part reads through
/// a handle of its own when the file has a `path`: Windows reads through one
/// handle one at a time.
fn hash_file(file: &std::fs::File, path: Option<&Path>, threads: usize) -> std::io::Result<(u64, String)> {
    hash_file_with_stop(file, path, threads, None)
}

fn hash_file_with_stop(
    file: &std::fs::File,
    path: Option<&Path>,
    threads: usize,
    stop: Option<&HashStop>,
) -> std::io::Result<(u64, String)> {
    use blake3::hazmat::{Mode, left_subtree_len, merge_subtrees_root};
    if stop.is_some_and(HashStop::is_stopped) {
        return Err(std::io::Error::other("hashing cancelled"));
    }
    let size = file.metadata()?.len();
    let hash = if size < PARALLEL_HASH_MIN || threads < 2 {
        let mut hasher = blake3::Hasher::new();
        hash_range(file, &mut hasher, 0, size, stop)?;
        hasher.finalize()
    } else {
        // Two halves at the top, each split again until there's a part per thread.
        let depth = threads.ilog2() - 1;
        let left = left_subtree_len(size);
        let (l, r) = std::thread::scope(|s| {
            let l = s.spawn(|| subtree_cv(file, path, 0, left, depth, stop));
            // This half here while the other is hashed on its thread, then the join.
            let r = subtree_cv(file, path, left, size - left, depth, stop);
            (l.join(), r)
        });
        let l = l.map_err(|_| std::io::Error::other("hashing failed"))??;
        merge_subtrees_root(&l, &r?, Mode::Hash)
    };
    Ok((size, hash.to_hex().to_string()))
}

/// The chaining value of the subtree of `len` bytes at `offset`, split in two
/// on a thread each, `depth` more times.
fn subtree_cv(
    file: &std::fs::File,
    path: Option<&Path>,
    offset: u64,
    len: u64,
    depth: u32,
    stop: Option<&HashStop>,
) -> std::io::Result<blake3::hazmat::ChainingValue> {
    use blake3::hazmat::{HasherExt, Mode, left_subtree_len, merge_subtrees_non_root};
    if stop.is_some_and(HashStop::is_stopped) {
        return Err(std::io::Error::other("hashing cancelled"));
    }
    if depth == 0 || len < PARALLEL_HASH_MIN / 2 {
        let mut hasher = blake3::Hasher::new();
        hasher.set_input_offset(offset);
        let own = path.map(std::fs::File::open).transpose()?;
        hash_range(own.as_ref().unwrap_or(file), &mut hasher, offset, len, stop)?;
        return Ok(hasher.finalize_non_root());
    }
    let left = left_subtree_len(len);
    let (l, r) = std::thread::scope(|s| {
        let l = s.spawn(|| subtree_cv(file, path, offset, left, depth - 1, stop));
        let r = subtree_cv(file, path, offset + left, len - left, depth - 1, stop);
        (l.join(), r)
    });
    let l = l.map_err(|_| std::io::Error::other("hashing failed"))??;
    Ok(merge_subtrees_non_root(&l, &r?, Mode::Hash))
}

/// Feeds `len` bytes of `file` from `offset` to `hasher`, by position.
fn hash_range(
    file: &std::fs::File,
    hasher: &mut blake3::Hasher,
    mut offset: u64,
    mut len: u64,
    stop: Option<&HashStop>,
) -> std::io::Result<()> {
    let mut buf = vec![0u8; HASH_READ.min(usize::try_from(len).unwrap_or(usize::MAX))];
    while len > 0 {
        if stop.is_some_and(HashStop::is_stopped) {
            return Err(std::io::Error::other("hashing cancelled"));
        }
        let n = buf.len().min(usize::try_from(len).unwrap_or(usize::MAX));
        read_exact_at(file, &mut buf[..n], offset)?;
        hasher.update(&buf[..n]);
        offset += n as u64;
        len -= n as u64;
    }
    Ok(())
}

/// Each queued file's size and digest, in order, several files at once; the
/// first that can't be read says why. A staged copy's digest is the one taken
/// while it was made (its size and time were checked before this).
#[cfg_attr(not(test), allow(dead_code))]
fn hash_queued(
    specs: &[crate::QueuedFileSpec],
    platform: &dyn crate::Platform,
) -> std::result::Result<Vec<(u64, String)>, String> {
    hash_queued_cancellable(specs, platform, None)
}

fn hash_queued_cancellable(
    specs: &[crate::QueuedFileSpec],
    platform: &dyn crate::Platform,
    stop: Option<&HashStop>,
) -> std::result::Result<Vec<(u64, String)>, String> {
    let one = |spec: &crate::QueuedFileSpec, threads: usize| -> std::result::Result<(u64, String), String> {
        if stop.is_some_and(HashStop::is_stopped) {
            return Err("Transfer cancelled".into());
        }
        if spec.staged
            && let Some(digest) = &spec.blake3
        {
            return Ok((spec.size, digest.clone()));
        }
        if let Some(uri) = spec.uri.as_deref() {
            let file = platform
                .open_uri(uri)
                .map_err(|_| format!("File was deleted before sending: {}", spec.name))?;
            return hash_file_with_stop(&file, None, threads, stop)
                .map_err(|_| format!("Cannot read source file: {}", spec.name));
        }
        let file = std::fs::File::open(&spec.path)
            .map_err(|_| format!("File was deleted before sending: {}", spec.name))?;
        hash_file_with_stop(&file, Some(&spec.path), threads, stop)
            .map_err(|_| format!("Cannot read source file: {}", spec.name))
    };
    let threads = hash_threads();
    if specs.len() <= 1 || threads < 2 {
        return specs.iter().map(|spec| one(spec, threads)).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    type Hashed = std::result::Result<(u64, String), String>;
    let results: Vec<std::sync::Mutex<Option<Hashed>>> =
        specs.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..threads.min(specs.len()) {
            s.spawn(|| {
                loop {
                    if stop.is_some_and(HashStop::is_stopped) {
                        break;
                    }
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(spec) = specs.get(i) else { break };
                    *results[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(one(spec, 1));
                }
            });
        }
    });
    results
        .into_iter()
        .zip(specs)
        .map(|(result, spec)| {
            result
                .into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .unwrap_or_else(|| Err(format!("Cannot read source file: {}", spec.name)))
        })
        .collect()
}

fn hash_file_prefix(path: &Path, mut left: u64) -> std::io::Result<blake3::Hasher> {
    use std::io::Read;
    let mut hasher = blake3::Hasher::new();
    if left == 0 {
        return Ok(hasher);
    }
    let mut f = std::fs::File::open(path)?;
    let mut buf = vec![0u8; 64 * 1024];
    while left > 0 {
        let to_read = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        let n = f.read(&mut buf[..to_read])?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "part file shorter than expected",
            ));
        }
        hasher.update(&buf[..n]);
        left -= n as u64;
    }
    Ok(hasher)
}

/// How much of each offered file is already here and can be kept: a part
/// file's length, or nothing for a complete one whose digest doesn't match.
fn received_lengths(dir: &Path, files: &[FileEntry]) -> Vec<u64> {
    files
        .iter()
        .enumerate()
        .map(|(i, file)| {
            let path = dir.join(format!("{i}.part"));
            let len = std::fs::symlink_metadata(&path)
                .ok()
                .filter(|m| m.is_file() && !is_symlink_or_redirect_path(&path, m))
                .map(|m| m.len())
                .unwrap_or(0);
            match &file.blake3 {
                Some(expected) if len == file.size && file.size > 0 => {
                    let matches = hash_path(&path, hash_threads())
                        .is_ok_and(|(_, actual)| actual.eq_ignore_ascii_case(expected));
                    if matches { file.size } else { 0 }
                }
                _ => len.min(file.size),
            }
        })
        .collect()
}

/// Holds an incoming transfer's turn on its part files (`Shared::incoming_turn`).
pub(crate) struct IncomingTurn {
    pub(crate) shared: Arc<Shared>,
    pub(crate) key: (DeviceId, String),
    /// Fires when a newer attempt at this transfer arrives.
    pub(crate) stop: CancellationToken,
    pub(crate) held: Option<tokio::sync::OwnedMutexGuard<()>>,
}

impl Drop for IncomingTurn {
    fn drop(&mut self) {
        let mut turns = self.shared.incoming_turns.lock().unwrap_or_else(|e| e.into_inner());
        self.held = None;
        // Nobody else holds or waits for it: the entry can go.
        if turns.get(&self.key).is_some_and(|(lock, _)| Arc::strong_count(lock) == 1) {
            turns.remove(&self.key);
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AcceptIncomingError {
    /// Another peer already owns `offer_id` before `ACCEPT` is sent.
    IdInUseBeforeAccept,
    /// Another peer registered `offer_id` while `ACCEPT` was in flight.
    IdInUseAfterAccept,
    /// This transfer was already cancelled by either side.
    Cancelled,
    /// Writing `ACCEPT` failed; any prior `Paused`/`Waiting` control entry and
    /// existing partials are left intact.
    WriteFailed,
}

async fn cleanup_empty_incoming_staging(
    shared: &Shared,
    peer: DeviceId,
    offer_id: &str,
    dir: &Path,
    have: &[u64],
) {
    if have.iter().all(|&n| n == 0) {
        let dir = dir.to_path_buf();
        let _ = tokio::task::spawn_blocking(move || remove_incoming_staging(&dir)).await;
        shared.clear_incoming_target(peer, offer_id);
    }
}

/// Checks other-peer ownership, sends `FILES_ACCEPT`, and registers the
/// incoming transfer only after `ACCEPT` is written. Leaving registration
/// until after `write_accept` ensures a failed resume write never clobbers or
/// deletes a prior `Paused` / `Waiting` `TransferControl`, and a concurrent
/// local cancel during `write_accept` emits `Cancelled` cleanly.
pub(crate) async fn accept_and_register_incoming<F, E>(
    shared: &Shared,
    peer: DeviceId,
    offer_id: &str,
    dir: &Path,
    have: &[u64],
    write_accept: F,
) -> std::result::Result<(CancellationToken, tokio::sync::watch::Receiver<bool>), AcceptIncomingError>
where
    F: std::future::Future<Output = std::result::Result<(), E>>,
{
    if shared.is_transfer_owned_by_other_peer(offer_id, peer) {
        cleanup_empty_incoming_staging(shared, peer, offer_id, dir, have).await;
        return Err(AcceptIncomingError::IdInUseBeforeAccept);
    }
    if shared.is_transfer_cancelled(peer, offer_id) {
        shared.remove_incoming_staging_for(peer, offer_id).await;
        return Err(AcceptIncomingError::Cancelled);
    }
    if write_accept.await.is_err() {
        cleanup_empty_incoming_staging(shared, peer, offer_id, dir, have).await;
        return Err(AcceptIncomingError::WriteFailed);
    }
    let cancel = CancellationToken::new();
    match shared.try_register_incoming_transfer(offer_id, peer, cancel.clone()) {
        Ok(pause_rx) => Ok((cancel, pause_rx)),
        Err(crate::node::IncomingRegisterError::IdInUse) => {
            cleanup_empty_incoming_staging(shared, peer, offer_id, dir, have).await;
            Err(AcceptIncomingError::IdInUseAfterAccept)
        }
        Err(crate::node::IncomingRegisterError::Cancelled) => {
            shared.remove_incoming_staging_for(peer, offer_id).await;
            Err(AcceptIncomingError::Cancelled)
        }
    }
}

async fn receive(shared: Arc<Shared>, peer: DeviceId, mut send: SendStream, mut recv: RecvStream) {
    let offer = match tokio::time::timeout(REPLY_TIMEOUT, read_frame(&mut recv)).await {
        Ok(Ok(Some(bytes))) => {
            Envelope::from_cbor(&bytes).ok().and_then(|e| e.expect_body::<FilesOffer>(files::OFFER).ok())
        }
        _ => None,
    };
    let Some(offer) = offer.filter(FilesOffer::is_valid) else {
        return refuse(&mut send, ErrorCode::BadMessage, "invalid offer").await;
    };
    if offer.recording {
        if !shared.we_offer(RECORDER) {
            return refuse(&mut send, ErrorCode::Unsupported, "recordings aren't supported").await;
        }
        if !shared.toggle_on(&peer, RECORDINGS_TOGGLE) {
            return refuse(&mut send, ErrorCode::Denied, "recordings are off for this device").await;
        }
    } else if !shared.toggle_on(&peer, TOGGLE) {
        return refuse(&mut send, ErrorCode::Denied, "files are off for this device").await;
    }
    if shared.is_transfer_owned_by_other_peer(&offer.id, peer) {
        return refuse(&mut send, ErrorCode::BadMessage, "transfer id already in use").await;
    }
    if shared.is_transfer_cancelled(peer, &offer.id) {
        tracing::debug!(peer = %peer.short(), id = %offer.id, "refusing offer for cancelled transfer");
        let _ = recv.stop(VarInt::from_u32(files::CANCELLED));
        let _ = send.reset(VarInt::from_u32(files::CANCELLED));
        shared.remove_incoming_staging_for(peer, &offer.id).await;
        shared.notify_transfer_cancelled(peer, offer.id.clone());
        return;
    }
    let turn = shared.incoming_turn(peer, &offer.id).await;
    shared.wait_for_pending_photo_target(peer, &offer.id).await;
    let (save_to, staging) = match shared.prepare_incoming_staging_async(peer, &offer.id).await {
        Ok(pair) => pair,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            tracing::warn!(error = %e, "destination folder is unavailable for incoming files");
            return refuse(&mut send, ErrorCode::Internal, "destination folder is unavailable").await;
        }
        Err(e) => {
            tracing::warn!(error = %e, "can't store incoming files");
            return refuse(&mut send, ErrorCode::Internal, "can't store files").await;
        }
    };
    let dir = staging.dir.clone();
    let part = |i: usize| dir.join(format!("{i}.part"));
    let have = {
        let (dir, files) = (dir.clone(), offer.files.clone());
        tokio::task::spawn_blocking(move || received_lengths(&dir, &files))
            .await
            .unwrap_or_else(|_| vec![0; offer.files.len()])
    };
    // What's still to come has to fit on the drive actually holding it (and the
    // destination drive as well when staging fell back to `data_dir/incoming`).
    // The sender reads Busy as "not enough space" (TransferFailure::NoSpace).
    let to_come = offer.total_size().saturating_sub(have.iter().sum());
    let (staging_free, dest_free) = {
        let dir = dir.clone();
        let save = save_to.clone();
        let on_dest = staging.on_destination;
        tokio::task::spawn_blocking(move || {
            let s_free = free_space(&dir);
            let d_free = if on_dest { s_free } else { free_space(&save) };
            (s_free, d_free)
        })
        .await
        .unwrap_or((None, None))
    };
    if !has_space_for_incoming(staging_free, dest_free, staging.on_destination, to_come) {
        cleanup_empty_incoming_staging(&shared, peer, &offer.id, &dir, &have).await;
        tracing::warn!(
            bytes = to_come,
            on_destination = staging.on_destination,
            "not enough space for incoming files"
        );
        return refuse(&mut send, ErrorCode::Busy, "not enough space").await;
    }
    let Ok(accept) = Envelope::new(files::ACCEPT, &FilesAccept { have: have.clone() }) else {
        cleanup_empty_incoming_staging(&shared, peer, &offer.id, &dir, &have).await;
        return;
    };
    let accept_bytes = accept.to_cbor();
    let accept_result = accept_and_register_incoming(
        &shared,
        peer,
        &offer.id,
        &dir,
        &have,
        write_frame(&mut send, &accept_bytes),
    )
    .await;
    let (cancel, mut pause_rx) = match accept_result {
        Ok(pair) => pair,
        Err(AcceptIncomingError::IdInUseBeforeAccept) => {
            return refuse(&mut send, ErrorCode::BadMessage, "transfer id already in use").await;
        }
        Err(AcceptIncomingError::IdInUseAfterAccept) | Err(AcceptIncomingError::Cancelled) => {
            let _ = send.reset(VarInt::from_u32(files::CANCELLED));
            let _ = recv.stop(VarInt::from_u32(files::CANCELLED));
            return;
        }
        Err(AcceptIncomingError::WriteFailed) => return,
    };
    let open_on_arrival = offer.open_on_arrival
        && !offer.recording
        && offer.files.len() == 1
        && offer.files[0].folder.is_none()
        && crate::handoff::is_safe_handoff_document(&offer.files[0].name);
    let transfer = Transfer {
        id: offer.id.clone(),
        device: peer,
        direction: Direction::Incoming,
        names: items(&offer.files),
        files: offer.files.len(),
        total: offer.total_size(),
        done: have.iter().sum(),
        state: TransferState::Running,
        recording: offer.recording,
        markers: offer.markers.clone(),
        open_on_arrival,
        share_on_arrival: offer.share_on_arrival && !offer.recording && !offer.open_on_arrival,
    };
    let mut reporter = Reporter::new(shared.clone(), transfer);
    reporter.set(TransferState::Running);
    let state = match receive_bytes(
        &mut reporter,
        &offer,
        &have,
        &part,
        &mut send,
        &mut recv,
        &cancel,
        &mut pause_rx,
        &turn.stop,
    )
    .await
    {
        // Paused just as the last bytes came in: tell the sender, which is
        // waiting for the confirmation, as any other pause does.
        Ok(()) if *pause_rx.borrow() => {
            let _ = recv.stop(VarInt::from_u32(files::PAUSED));
            let _ = send.reset(VarInt::from_u32(files::PAUSED));
            TransferState::Paused
        }
        Ok(()) => match store(save_to.clone(), &offer, &part, &dir).await {
            Ok(saved) => {
                shared.clear_incoming_target(peer, &offer.id);
                let _ = write_frame(&mut send, &Envelope::empty(files::DONE).to_cbor()).await;
                let _ = send.finish();
                // Let the confirmation reach the sender before the stream goes.
                let _ = tokio::time::timeout(Duration::from_secs(2), send.stopped()).await;
                let kind = if offer.recording {
                    crate::TimelineKind::Recording
                } else if take_photo_transfer(peer, &offer.id) {
                    crate::TimelineKind::Photo
                } else {
                    crate::TimelineKind::File
                };
                let detail = if kind == crate::TimelineKind::Photo {
                    match offer.files.len() {
                        1 => "Photo".into(),
                        n => format!("{n} photos"),
                    }
                } else if open_on_arrival {
                    "Handoff document".into()
                } else {
                    transfer_timeline_detail(&offer.files, offer.recording, &offer.markers)
                };
                let target =
                    saved.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n");
                if !take_quiet_transfer(peer, &offer.id) {
                    let _ = shared.record_timeline(crate::timeline::NewTimelineEntry {
                        kind,
                        device_id: peer,
                        device_name: shared.peer_name(&peer),
                        incoming: true,
                        timestamp: crate::now_unix(),
                        title: transfer_timeline_title(&reporter.transfer.names),
                        detail,
                        target,
                        size_bytes: reporter.transfer.total,
                        duration_secs: 0,
                        ref_id: Some(offer.id.clone()),
                    });
                    if kind == crate::TimelineKind::File {
                        catch_late_photo_mark(&shared, peer, &offer.id);
                    }
                }
                TransferState::Done { saved }
            }
            Err(e) => {
                tracing::warn!(error = %e, "can't save received files");
                if is_missing_volume_error(&save_to, &e) {
                    shared.clear_incoming_target(peer, &offer.id);
                    let dir = dir.clone();
                    let _ = tokio::task::spawn_blocking(move || remove_incoming_staging(&dir)).await;
                    refuse(&mut send, ErrorCode::Internal, "destination folder is unavailable").await;
                    TransferState::Failed(TransferFailure::Other("destination folder is unavailable".into()))
                } else {
                    refuse(&mut send, ErrorCode::Internal, "can't save files").await;
                    TransferState::Failed(TransferFailure::Other(format!("can't save: {}", e.kind())))
                }
            }
        },
        Err(state) => {
            if state == TransferState::Cancelled {
                if !shared.is_transfer_cancelled(peer, &offer.id) {
                    shared.record_transfer_cancelled(peer, &offer.id, false);
                }
                let _ = take_photo_transfer(peer, &offer.id);
                let _ = take_quiet_transfer(peer, &offer.id);
                shared.clear_incoming_target(peer, &offer.id);
                let dir = dir.clone();
                let _ = tokio::task::spawn_blocking(move || remove_incoming_staging(&dir)).await;
            }
            state
        }
    };
    if matches!(state, TransferState::Paused | TransferState::Waiting) {
        // Shown first: a cancel from here on is reported after it, below or
        // by the cancel itself.
        reporter.set(state);
        if shared.incoming_attempt_ended(&offer.id, peer, &reporter.transfer, &cancel) {
            return;
        }
        // Cancelled while this attempt was stopping: the cancel left it to
        // this attempt to report, and to remove what arrived.
        if !shared.is_transfer_cancelled(peer, &offer.id) {
            shared.record_transfer_cancelled(peer, &offer.id, false);
        }
        let _ = take_photo_transfer(peer, &offer.id);
        let _ = take_quiet_transfer(peer, &offer.id);
        shared.clear_incoming_target(peer, &offer.id);
        let dir = dir.clone();
        let _ = tokio::task::spawn_blocking(move || remove_incoming_staging(&dir)).await;
        reporter.set(TransferState::Cancelled);
        return;
    }
    reporter.set(state);
    shared.unregister_incoming_transfer(&offer.id, peer);
}

#[allow(clippy::too_many_arguments)]
/// Reads each file's remaining bytes, from where the receiver is, in
/// blocks; stops early when the sending side is gone.
fn read_ahead(
    plan: Vec<(ReadSource, u64, u64)>,
    blocks: &tokio::sync::mpsc::Sender<std::result::Result<Bytes, TransferFailure>>,
) {
    for (source, mut at, mut left) in plan {
        // Read by position (never through a shared cursor): an older attempt's
        // reader may still hold the same open file.
        let file = match source {
            ReadSource::Path(path) => match std::fs::File::open(&path) {
                Ok(f) => f,
                Err(e) => {
                    let failure = TransferFailure::Other(format!("can't read a file: {}", e.kind()));
                    let _ = blocks.blocking_send(Err(failure));
                    return;
                }
            },
            ReadSource::File(f) => f,
            ReadSource::Uri(uri, platform) => match platform.open_uri(&uri) {
                Ok(f) => f,
                Err(_) => {
                    let failure = TransferFailure::Other("can't read a file".into());
                    let _ = blocks.blocking_send(Err(failure));
                    return;
                }
            },
        };
        while left > 0 {
            let mut block = vec![0u8; BLOCK.min(usize::try_from(left).unwrap_or(usize::MAX))];
            if let Err(e) = read_exact_at(&file, &mut block, at) {
                let failure = if e.kind() == std::io::ErrorKind::UnexpectedEof {
                    TransferFailure::Other("a file got shorter while sending".into())
                } else {
                    TransferFailure::Other(format!("can't read a file: {}", e.kind()))
                };
                let _ = blocks.blocking_send(Err(failure));
                return;
            }
            at += block.len() as u64;
            left -= block.len() as u64;
            if blocks.blocking_send(Ok(Bytes::from(block))).is_err() {
                return;
            }
        }
    }
}

/// Fills `block` from `at`, whatever the file's position is. Handles from
/// `try_clone` share one position, and a reader from an attempt that just ended
/// can still be going: moving it under the next one would send the wrong bytes.
fn read_exact_at(file: &std::fs::File, block: &mut [u8], at: u64) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::read_exact_at(file, block, at)
    }
    #[cfg(windows)]
    {
        let mut filled = 0;
        while filled < block.len() {
            let offset = at + filled as u64;
            match std::os::windows::fs::FileExt::seek_read(file, &mut block[filled..], offset) {
                Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

/// A part file written on a blocking thread, a piece at a time, while the
/// next piece arrives; the file's digest is worked out there too, over whole
/// pieces. At most one piece is being written at a time, in order.
struct PartWriter {
    /// The file and its hasher, while no piece is being written.
    idle: Option<(std::fs::File, Option<blake3::Hasher>)>,
    writing: Option<tokio::task::JoinHandle<PieceWritten>>,
    /// A buffer the piece being written gives back, for the one after next,
    /// and passed on to the next file's writer when this file is done.
    spare: Option<Vec<u8>>,
}

type PieceWritten = (std::fs::File, Option<blake3::Hasher>, Vec<u8>, std::io::Result<u64>);

impl PartWriter {
    /// Opens a part file to go on from `have` bytes (a longer one, which
    /// changed or failed a check, is cut back to it). `spare` is a buffer to
    /// fill again (the one the previous file's writer finished with).
    async fn open(
        path: PathBuf,
        have: u64,
        hasher: Option<blake3::Hasher>,
        spare: Option<Vec<u8>>,
    ) -> std::io::Result<PartWriter> {
        let file = tokio::task::spawn_blocking(move || {
            use std::io::{Seek, SeekFrom};
            let mut file = open_safe_part_file(&path, false)?;
            if have < file.metadata()?.len() {
                file.set_len(have)?;
            }
            file.seek(SeekFrom::Start(have))?;
            Ok::<_, std::io::Error>(file)
        })
        .await
        .map_err(std::io::Error::other)??;
        Ok(PartWriter { idle: Some((file, hasher)), writing: None, spare })
    }

    /// Waits for the piece being written; returns how many bytes it put on disk.
    async fn settle(&mut self) -> std::io::Result<u64> {
        let Some(writing) = self.writing.take() else { return Ok(0) };
        let (file, hasher, buf, written) = writing.await.map_err(std::io::Error::other)?;
        self.idle = Some((file, hasher));
        self.spare = Some(buf);
        written
    }

    /// Starts writing `piece` once the one before it is done; returns what the
    /// one before put on disk.
    async fn write(&mut self, piece: Vec<u8>) -> std::io::Result<u64> {
        let before = self.settle().await?;
        let Some((mut file, mut hasher)) = self.idle.take() else {
            return Err(std::io::Error::other("part file closed"));
        };
        self.writing = Some(tokio::task::spawn_blocking(move || {
            use std::io::Write;
            if let Some(h) = hasher.as_mut() {
                h.update(&piece);
            }
            let written = file.write_all(&piece).map(|()| piece.len() as u64);
            (file, hasher, piece, written)
        }));
        Ok(before)
    }

    /// A buffer of `len` bytes to fill next: the spare one when it has the
    /// room, so a transfer of many files doesn't allocate a buffer per file.
    fn buffer(&mut self, len: usize) -> Vec<u8> {
        match self.spare.take() {
            Some(mut buf) if buf.capacity() >= len => {
                buf.resize(len, 0);
                buf
            }
            _ => vec![0u8; len],
        }
    }
}

/// What a failed write means for the transfer; it stops the stream.
fn write_failed(e: &std::io::Error, recv: &mut RecvStream) -> TransferState {
    let no_space = e.kind() == std::io::ErrorKind::StorageFull;
    let code = if no_space { ErrorCode::Busy } else { ErrorCode::Internal };
    let _ = recv.stop(VarInt::from_u32(code.close_code()));
    TransferState::Failed(if no_space {
        TransferFailure::NoSpace
    } else {
        TransferFailure::Other(format!("can't write: {}", e.kind()))
    })
}

#[allow(clippy::too_many_arguments)]
/// Reads each file's remaining bytes, from where the receiver is, in large
/// pieces written while the next arrive; stops early when the sending side is gone.
async fn receive_bytes(
    reporter: &mut Reporter,
    offer: &FilesOffer,
    have: &[u64],
    part: &impl Fn(usize) -> PathBuf,
    send: &mut SendStream,
    recv: &mut RecvStream,
    cancel: &CancellationToken,
    pause_rx: &mut tokio::sync::watch::Receiver<bool>,
    superseded: &CancellationToken,
) -> std::result::Result<(), TransferState> {
    // Progress counts what's on disk, which is also where a resumed transfer continues.
    let mut on_disk: u64 = have.iter().sum();
    // The last file's buffer, filled again for the next one.
    let mut spare: Option<Vec<u8>> = None;
    for (i, (file, have)) in offer.files.iter().zip(have).enumerate() {
        let part_path = part(i);
        let hasher = if file.blake3.is_some() && *have == 0 {
            Some(blake3::Hasher::new())
        } else if file.blake3.is_some() {
            let have_bytes = *have;
            let p = part_path.clone();
            let seeded = tokio::task::spawn_blocking(move || hash_file_prefix(&p, have_bytes))
                .await
                .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?
                .map_err(|e| {
                    TransferState::Failed(TransferFailure::Other(format!("can't read part: {}", e.kind())))
                })?;
            Some(seeded)
        } else {
            None
        };
        let mut out =
            PartWriter::open(part_path.clone(), *have, hasher, spare.take()).await.map_err(|e| {
                TransferState::Failed(TransferFailure::Other(format!("can't write: {}", e.kind())))
            })?;
        let mut left = file.size - have;
        let piece_len = |left: u64| WRITE_BUFFER.min(usize::try_from(left).unwrap_or(usize::MAX));
        let mut piece = out.buffer(piece_len(left));
        let mut filled = 0usize;
        // Writes what's gathered and waits for it: before stopping, the bytes
        // that arrived are kept, and nothing is still writing to the part file.
        macro_rules! keep_what_arrived {
            () => {{
                let mut kept = out.settle().await;
                if kept.is_ok() && filled > 0 {
                    piece.truncate(filled);
                    kept = match out.write(std::mem::take(&mut piece)).await {
                        Ok(before) => out.settle().await.map(|last| before + last),
                        Err(e) => Err(e),
                    };
                }
                if let Ok(n) = kept {
                    on_disk += n;
                    reporter.progress(on_disk);
                }
            }};
        }
        while left > 0 {
            if *pause_rx.borrow_and_update() {
                keep_what_arrived!();
                let _ = recv.stop(VarInt::from_u32(files::PAUSED));
                let _ = send.reset(VarInt::from_u32(files::PAUSED));
                return Err(TransferState::Paused);
            }
            let room = (piece.len() - filled).min(usize::try_from(left).unwrap_or(usize::MAX));
            let read = tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = out.settle().await;
                    let _ = recv.stop(VarInt::from_u32(files::CANCELLED));
                    let _ = send.reset(VarInt::from_u32(files::CANCELLED));
                    return Err(TransferState::Cancelled);
                }
                // A newer attempt at this transfer is waiting for the part file.
                _ = superseded.cancelled() => {
                    keep_what_arrived!();
                    return Err(TransferState::Waiting);
                }
                _ = wait_paused(pause_rx) => {
                    keep_what_arrived!();
                    let _ = recv.stop(VarInt::from_u32(files::PAUSED));
                    let _ = send.reset(VarInt::from_u32(files::PAUSED));
                    return Err(TransferState::Paused);
                }
                // Everything that has arrived, up to the room left: many packets at once.
                read = recv.read(&mut piece[filled..filled + room]) => read,
            };
            let n = match read {
                Ok(Some(n)) => n,
                Err(ReadError::Reset(code)) if code.into_inner() == u64::from(files::CANCELLED) => {
                    let _ = out.settle().await;
                    return Err(TransferState::Cancelled);
                }
                Err(ReadError::Reset(code)) if code.into_inner() == u64::from(files::PAUSED) => {
                    keep_what_arrived!();
                    return Err(TransferState::Paused);
                }
                // The stream or connection ended early: keep what arrived;
                // the sender resumes from there when it's back.
                Ok(None) | Err(_) => {
                    keep_what_arrived!();
                    return Err(TransferState::Waiting);
                }
            };
            filled += n;
            left -= n as u64;
            if filled == piece.len() {
                let full = std::mem::take(&mut piece);
                let before = out.write(full).await.map_err(|e| write_failed(&e, recv))?;
                on_disk += before;
                reporter.progress(on_disk);
                filled = 0;
                if left > 0 {
                    piece = out.buffer(piece_len(left));
                }
            }
        }
        let last = out.settle().await.map_err(|e| write_failed(&e, recv))?;
        on_disk += last;
        reporter.progress(on_disk);
        // What the last write gave back, or the unused buffer of an empty file.
        spare = out.spare.take().or(Some(piece)).filter(|buf| buf.capacity() > 0);
        let hasher = out.idle.take().and_then(|(_, hasher)| hasher);
        if let (Some(expected), Some(h)) = (file.blake3.as_deref(), hasher) {
            let actual = h.finalize().to_hex();
            if !actual.as_str().eq_ignore_ascii_case(expected) {
                refuse(send, ErrorCode::BadMessage, "blake3 integrity check failed").await;
                return Err(TransferState::Failed(TransferFailure::Integrity));
            }
            // A resumed file was hashed partly from disk and partly as it
            // arrived: check what's actually there before it's saved.
            if *have > 0 {
                let (p, size, want) = (part_path.clone(), file.size, expected.to_owned());
                let on_disk = tokio::task::spawn_blocking(move || {
                    hash_file_prefix(&p, size).map(|h| h.finalize().to_hex().to_string())
                })
                .await
                .ok()
                .and_then(std::result::Result::ok)
                .is_some_and(|actual| actual.eq_ignore_ascii_case(&want));
                if !on_disk {
                    refuse(send, ErrorCode::BadMessage, "blake3 integrity check failed").await;
                    return Err(TransferState::Failed(TransferFailure::Integrity));
                }
            }
        }
    }
    Ok(())
}

/// Moves complete files where the user finds them; returns their paths.
async fn store(
    target: PathBuf,
    offer: &FilesOffer,
    part: &impl Fn(usize) -> PathBuf,
    dir: &Path,
) -> std::io::Result<Vec<PathBuf>> {
    let entries = offer.files.clone();
    let parts: Vec<PathBuf> = (0..entries.len()).map(part).collect();
    let dir = dir.to_owned();
    tokio::task::spawn_blocking(move || {
        let saved = save_files(&target, &entries, parts)?;
        remove_incoming_staging(&dir);
        Ok(saved)
    })
    .await
    .map_err(std::io::Error::other)?
}

/// Creates the directory `folder` (the sender's `/`-joined names) under
/// `target`, and remembers it by its original path. Names that the receiving
/// system can't store are made storable one folder at a time, so two distinct
/// sent folders that clean up to the same name get distinct directories
/// instead of being merged.
fn place_folder(
    target: &Path,
    folder: &str,
    placed: &mut HashMap<String, PathBuf>,
) -> std::io::Result<PathBuf> {
    if let Some(path) = placed.get(folder) {
        return Ok(path.clone());
    }
    let (parent_folder, leaf) = match folder.rsplit_once('/') {
        Some((parent, leaf)) => (Some(parent), leaf),
        None => (None, folder),
    };
    let parent = match parent_folder {
        Some(parent) => place_folder(target, parent, placed)?,
        None => target.to_path_buf(),
    };
    let path = unique_path(&parent, &storable_name(leaf));
    std::fs::create_dir(&path)?;
    placed.insert(folder.to_owned(), path.clone());
    Ok(path)
}

/// Moves the received part files into `target`, under their own names.
/// When one can't be saved, the ones already moved go back to their part
/// files: the sender hears it failed, and a retry resumes instead of leaving
/// a second copy of each.
fn save_files(target: &Path, entries: &[FileEntry], parts: Vec<PathBuf>) -> std::io::Result<Vec<PathBuf>> {
    let _saving = saving();
    std::fs::create_dir_all(target)?;
    // A sent folder lands under a name of its own: `Trip`, or
    // `Trip (2)` when there already is one.
    let mut folders: HashMap<String, PathBuf> = HashMap::new();
    let mut saved_tops: HashSet<String> = HashSet::new();
    let mut saved = Vec::with_capacity(entries.len());
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let result = (|| {
        for (entry, part) in entries.iter().zip(parts) {
            let at = match entry.folder.as_deref() {
                None => target.to_path_buf(),
                Some(folder) => {
                    let at = place_folder(target, folder, &mut folders)?;
                    let top = folder.split('/').next().unwrap_or(folder);
                    if saved_tops.insert(top.to_owned())
                        && let Some(path) = folders.get(top)
                    {
                        saved.push(path.clone());
                    }
                    at
                }
            };
            let to = unique_path(&at, &storable_name(&entry.name));
            move_file(&part, &to)?;
            mark_from_elsewhere(&to);
            moved.push((to.clone(), part));
            if entry.folder.is_none() {
                saved.push(to);
            }
        }
        Ok(())
    })();
    if let Err(e) = result {
        for (to, part) in moved.iter().rev() {
            if let Err(e) = move_file(to, part) {
                tracing::warn!(error = %e, "can't put a received file back");
            }
        }
        // Folders made here hold nothing of anyone else's.
        for folder in folders.values() {
            let _ = std::fs::remove_dir_all(folder);
        }
        return Err(e);
    }
    Ok(saved)
}

#[cfg(any(target_os = "macos", test))]
fn quarantine_value(unix_secs: u64) -> String {
    format!("0081;{unix_secs:08x};NectarLink;")
}

/// Marks a received file as coming from another device, the way a browser
/// marks a download: on Windows that's the Internet zone (Mark of the Web),
/// and on macOS that's the `com.apple.quarantine` extended attribute, so the
/// OS checks a program before it runs and Office opens a document in Protected
/// View. Best effort: a volume without alternate data streams or extended
/// attributes (FAT32, say) takes no mark.
#[cfg_attr(target_os = "macos", allow(unsafe_code))]
pub fn mark_from_elsewhere(path: &Path) {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        if let Err(e) = std::fs::write(&stream, "[ZoneTransfer]\r\nZoneId=3\r\n") {
            tracing::debug!(error = %e, "can't mark a received file as from elsewhere");
        }
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(c_path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
            return;
        };
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let value = quarantine_value(secs);
        // SAFETY: `c_path` and the attribute name are NUL-terminated, and `value` is valid for `value.len()` bytes.
        let rc = unsafe {
            libc::setxattr(
                c_path.as_ptr(),
                c"com.apple.quarantine".as_ptr(),
                value.as_ptr().cast(),
                value.len(),
                0,
                libc::XATTR_NOFOLLOW,
            )
        };
        if rc != 0 {
            let e = std::io::Error::last_os_error();
            tracing::debug!(error = %e, "can't mark a received file as from elsewhere");
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = path;
}

/// Hidden folder inside the save directory where incoming partial transfers are
/// staged on the same volume as the destination.
pub const INCOMING_STAGING_DIR: &str = ".nectarlink-incoming";

/// Chosen staging location for an incoming transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IncomingStaging {
    /// Directory holding this transfer's `.part` files (`<root>/<bucket>/<id>`).
    pub dir: PathBuf,
    /// `true` when `dir` lives inside the destination directory (same volume),
    /// so only the destination drive's free space is checked and saving is a rename.
    pub on_destination: bool,
}

/// Marks a staging directory hidden on Windows (on Unix the leading `.` hides it).
#[cfg_attr(windows, allow(unsafe_code))]
pub(crate) fn mark_hidden_dir(path: &Path) {
    #[cfg(windows)]
    {
        use windows::{
            Win32::Storage::FileSystem::{
                FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_FLAGS_AND_ATTRIBUTES,
                SetFileAttributesW,
            },
            core::HSTRING,
        };
        // SAFETY: valid wide path string and Windows attribute bitmask.
        let _ = unsafe {
            SetFileAttributesW(
                &HSTRING::from(path.as_os_str()),
                FILE_FLAGS_AND_ATTRIBUTES(FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_DIRECTORY.0),
            )
        };
    }
    #[cfg(not(windows))]
    let _ = path;
}

/// `FILE_ATTRIBUTE_REPARSE_POINT` (`winnt.h`).
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

/// Bit 29 of a Windows reparse tag (`IsReparseTagNameSurrogate`): set on
/// symlinks (`0xA000_000C`), NTFS junctions/mount points (`0xA000_0003`), and
/// other name-surrogate redirects; clear on filter-driver metadata tags like
/// OneDrive / Cloud Files (`IO_REPARSE_TAG_CLOUD_*`, `0x9000_xxxx`) and DEDUP.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
const REPARSE_TAG_NAME_SURROGATE_BIT: u32 = 0x2000_0000;
/// WSL symlink (`IO_REPARSE_TAG_LX_SYMLINK`).
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
const IO_REPARSE_TAG_LX_SYMLINK: u32 = 0xA000_001D;
/// UWP / MSIX app execution alias (`IO_REPARSE_TAG_APPEXECLINK`).
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
const IO_REPARSE_TAG_APPEXECLINK: u32 = 0x8000_001B;

/// Returns `true` for Windows reparse tags that redirect path resolution
/// (symlinks, NTFS directory junctions, volume mount points, WSL symlinks, and
/// AppExecLinks), while permitting benign filter-driver metadata tags such as
/// OneDrive / Cloud Files (`IO_REPARSE_TAG_CLOUD_*`) and `IO_REPARSE_TAG_DEDUP`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) fn is_redirecting_reparse_tag(tag: u32) -> bool {
    (tag & REPARSE_TAG_NAME_SURROGATE_BIT) != 0
        || tag == IO_REPARSE_TAG_LX_SYMLINK
        || tag == IO_REPARSE_TAG_APPEXECLINK
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn path_reparse_tag(path: &Path) -> Option<u32> {
    use windows::{
        Win32::{
            Foundation::INVALID_HANDLE_VALUE,
            Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW},
        },
        core::HSTRING,
    };
    let mut find_data = WIN32_FIND_DATAW::default();
    // SAFETY: `HSTRING` is NUL-terminated UTF-16 and `find_data` is a valid output struct.
    let handle = unsafe { FindFirstFileW(&HSTRING::from(path.as_os_str()), &mut find_data) }.ok()?;
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    // SAFETY: `handle` was returned by `FindFirstFileW`.
    let _ = unsafe { FindClose(handle) };
    Some(find_data.dwReserved0)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn file_reparse_tag(file: &std::fs::File) -> Option<u32> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{FILE_ATTRIBUTE_TAG_INFO, FileAttributeTagInfo, GetFileInformationByHandleEx},
    };
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: `file` owns a live HANDLE and `info` is a properly sized, aligned output struct.
    let res = unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileAttributeTagInfo,
            std::ptr::from_mut(&mut info).cast(),
            std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    res.ok().map(|()| info.ReparseTag)
}

/// Returns `true` when `path`/`meta` is a symlink or (on Windows) a
/// path-redirecting reparse point (junction, mount point, WSL symlink,
/// AppExecLink), while allowing benign OneDrive / Cloud Files placeholders.
pub(crate) fn is_symlink_or_redirect_path(path: &Path, meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return path_reparse_tag(path).is_none_or(is_redirecting_reparse_tag);
        }
    }
    #[cfg(not(windows))]
    let _ = path;
    false
}

/// Returns `true` when an already-opened `file` handle is a symlink or (on
/// Windows) a path-redirecting reparse point, failing closed if the tag cannot
/// be queried.
fn is_symlink_or_redirect_file(file: &std::fs::File, meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return file_reparse_tag(file).is_none_or(is_redirecting_reparse_tag);
        }
    }
    #[cfg(not(windows))]
    let _ = file;
    false
}

/// Opens a `.part` file safely without following symlinks or Windows
/// redirecting reparse points, verifying that the parent staging directory
/// chain and the opened handle itself are real (non-redirecting).
pub(crate) fn open_safe_part_file(path: &Path, create_new: bool) -> std::io::Result<std::fs::File> {
    if !path.parent().is_some_and(is_safe_staging_dir) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "staging directory is not a real directory",
        ));
    }
    if !create_new {
        match std::fs::symlink_metadata(path) {
            Ok(meta) if is_symlink_or_redirect_path(path, &meta) || !meta.is_file() => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "part path is a symlink, redirecting reparse point, or not a regular file",
                ));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    let mut opts = std::fs::OpenOptions::new();
    if create_new {
        opts.write(true).create_new(true);
    } else {
        opts.write(true).create(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
    }
    let file = opts.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || is_symlink_or_redirect_file(&file, &meta) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "part file is a symlink, redirecting reparse point, or not a regular file",
        ));
    }
    Ok(file)
}

/// Returns `true` only when `path` exists as a real directory (never a symlink
/// or Windows redirecting reparse point).
pub(crate) fn is_real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !is_symlink_or_redirect_path(path, &m))
}

/// Returns `true` only when every staging component under `base` exists as a
/// real directory (no symlinks or Windows redirecting reparse points).
pub(crate) fn is_real_staging_chain(base: &Path, components: &[&str]) -> bool {
    let mut cur = base.to_path_buf();
    for comp in components {
        cur.push(comp);
        if !is_real_dir(&cur) {
            return false;
        }
    }
    true
}

/// Verifies that an existing staging directory and its `.nectarlink-incoming`
/// staging parent components (if any) are real directories, never symlinks or
/// Windows redirecting reparse points.
pub(crate) fn is_safe_staging_dir(dir: &Path) -> bool {
    if !is_real_dir(dir) {
        return false;
    }
    if let Some(parent) = dir.parent() {
        if parent.file_name().is_some_and(|n| n == INCOMING_STAGING_DIR) {
            return is_real_dir(parent);
        }
        if let Some(grandparent) = parent.parent()
            && grandparent.file_name().is_some_and(|n| n == INCOMING_STAGING_DIR)
        {
            return is_real_dir(parent) && is_real_dir(grandparent);
        }
    }
    true
}

/// Serializes directory creation, ancestor pruning, and stale sweeps for a
/// single staging root (`<save_to>/.nectarlink-incoming` or `data_dir/incoming`)
/// so concurrent transfers never remove a parent dir being set up by another,
/// while an unresponsive drive never blocks transfers targeting another drive.
fn staging_lock_for(root: &Path) -> Arc<std::sync::Mutex<()>> {
    static LOCKS: std::sync::OnceLock<std::sync::Mutex<HashMap<PathBuf, Arc<std::sync::Mutex<()>>>>> =
        std::sync::OnceLock::new();
    let table = LOCKS.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    let mut map = table.lock().unwrap_or_else(|e| e.into_inner());
    if map.len() > 128 {
        map.retain(|_, v| Arc::strong_count(v) > 1);
    }
    map.entry(root.to_path_buf()).or_insert_with(|| Arc::new(std::sync::Mutex::new(()))).clone()
}

/// Derives the staging root for a `<root>/<bucket>/<id>` directory.
fn staging_root_of_transfer_dir(dir: &Path) -> PathBuf {
    dir.parent().and_then(Path::parent).map(Path::to_path_buf).unwrap_or_else(|| dir.to_path_buf())
}

/// Derives the staging root for a `<root>/<bucket>` directory (e.g. `web-share`).
fn staging_root_of_sub_dir(dir: &Path) -> PathBuf {
    dir.parent().map(Path::to_path_buf).unwrap_or_else(|| dir.to_path_buf())
}

/// Creates a single directory component if absent and rejects any existing
/// non-directory, symlink, or Windows redirecting reparse point.
fn ensure_real_dir(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.is_dir() && !is_symlink_or_redirect_path(path, &meta) {
                return Ok(());
            }
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "staging path is a symlink, redirecting reparse point, or not a directory",
            ));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    match std::fs::create_dir(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() && !is_symlink_or_redirect_path(path, &meta) {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "staging path is a symlink, redirecting reparse point, or not a directory",
        ))
    }
}

/// Creates each component in `components` under `base`, rejecting symlinks and
/// Windows redirecting reparse points at every step.
fn ensure_real_staging_chain(base: &Path, components: &[&str]) -> std::io::Result<PathBuf> {
    let mut cur = base.to_path_buf();
    for comp in components {
        cur.push(comp);
        ensure_real_dir(&cur)?;
    }
    Ok(cur)
}

/// Atomically creates the Web Share staging directory and opens a fresh `.part`
/// file inside it under `staging_lock_for`, preventing concurrent `Partial::drop`
/// or `WebShare::stop` pruning from deleting the directory before the file is created.
pub(crate) fn create_web_share_part(
    staging_dir: &Path,
    file_name: &str,
) -> std::io::Result<(PathBuf, std::fs::File)> {
    let lock_root = staging_root_of_sub_dir(staging_dir);
    let root_lock = staging_lock_for(&lock_root);
    let _guard = root_lock.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = staging_dir.parent() {
        if parent.file_name().is_some_and(|n| n == INCOMING_STAGING_DIR) {
            ensure_real_dir(parent)?;
            mark_hidden_dir(parent);
        } else {
            std::fs::create_dir_all(parent)?;
        }
    }
    ensure_real_dir(staging_dir)?;
    let part_path = staging_dir.join(file_name);
    let file = open_safe_part_file(&part_path, true)?;
    Ok((part_path, file))
}

/// Pure helper for Linux removable-mount detection so all mount layouts
/// (`/run/media/<user>/<label>`, `/media/<user>/<label>`, `/media/<label>`,
/// `/mnt/<label>`) can be unit tested deterministically without touching system
/// mount directories.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn is_missing_linux_mount_with(
    save_to: &Path,
    exists: impl Fn(&Path) -> bool,
    dev_of: impl Fn(&Path) -> Option<u64>,
) -> bool {
    for prefix_str in ["/run/media", "/media"] {
        let prefix = Path::new(prefix_str);
        if let Ok(rel) = save_to.strip_prefix(prefix) {
            let mut comps = rel.components().filter_map(|c| match c {
                std::path::Component::Normal(s) => Some(s),
                _ => None,
            });
            let Some(first_name) = comps.next() else { return false };
            let first = prefix.join(first_name);
            if !exists(&first) {
                return true;
            }
            if let Some(second_name) = comps.next() {
                // When `first` shares the same device ID as `prefix`, `first` is
                // the udisks2 per-user container (`/media/$USER` or `/run/media/$USER`)
                // and `second` is the actual removable-drive mount point.
                let first_is_container = match (dev_of(prefix), dev_of(&first)) {
                    (Some(p_dev), Some(f_dev)) => p_dev == f_dev,
                    _ => prefix_str == "/run/media",
                };
                if first_is_container {
                    let second = first.join(second_name);
                    if !exists(&second) {
                        return true;
                    }
                }
            }
            return false;
        }
    }
    let mnt = Path::new("/mnt");
    if let Ok(rel) = save_to.strip_prefix(mnt)
        && let Some(std::path::Component::Normal(first_name)) = rel.components().next()
        && !exists(&mnt.join(first_name))
    {
        return true;
    }
    false
}

/// Checks whether `save_to` points under a removable-media mount point that is
/// currently not mounted, *before* calling `create_dir_all` (so Unix never
/// creates a fake directory shadowing an unmounted volume on `/`).
pub(crate) fn missing_mount_point(save_to: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        let mut comps = save_to.components();
        if comps.next() == Some(std::path::Component::RootDir)
            && comps.next() == Some(std::path::Component::Normal(std::ffi::OsStr::new("Volumes")))
            && let Some(std::path::Component::Normal(vol)) = comps.next()
            && !Path::new("/Volumes").join(vol).exists()
        {
            return true;
        }
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        is_missing_linux_mount_with(save_to, Path::exists, |p| std::fs::metadata(p).ok().map(|m| m.dev()))
    }
    #[cfg(not(target_os = "linux"))]
    {
        #[cfg(not(target_os = "macos"))]
        let _ = save_to;
        false
    }
}

/// Whether `err` indicates that `save_to`'s volume, drive, or mount point is
/// missing or unreachable (e.g. an unplugged removable drive or offline share).
pub(crate) fn is_missing_volume_error(save_to: &Path, err: &std::io::Error) -> bool {
    if err.kind() == std::io::ErrorKind::NotFound || missing_mount_point(save_to) {
        return true;
    }
    #[cfg(windows)]
    {
        // ERROR_PATH_NOT_FOUND (3), ERROR_INVALID_DRIVE (15), ERROR_NOT_READY (21),
        // ERROR_BAD_NETPATH (53), ERROR_DEV_NOT_EXIST (55), ERROR_NETNAME_DELETED (64),
        // ERROR_BAD_NET_NAME (67), ERROR_NETWORK_UNREACHABLE (1231).
        if matches!(err.raw_os_error(), Some(3 | 15 | 21 | 53 | 55 | 64 | 67 | 1231)) {
            return true;
        }
    }
    false
}

/// Verifies that `dir` is a real directory that accepts new files without
/// leaving anything behind.
fn dir_is_writable(dir: &Path) -> bool {
    if !is_real_dir(dir) {
        return false;
    }
    let probe = dir.join(format!(".nl-probe-{}", new_id()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
    }
    let created = opts.open(&probe);
    if created.is_ok() {
        drop(created);
        let _ = std::fs::remove_file(&probe);
        true
    } else {
        false
    }
}

/// Chooses and creates a staging directory for an incoming transfer targeting
/// `save_to`, preferring `<save_to>/.nectarlink-incoming/<bucket>/<id>` so only
/// the destination drive needs free space and the final save is a rename. Falls
/// back to `<fallback_incoming>/<bucket>/<id>` when `save_to` isn't writable or
/// a staging component is a symlink/junction. Fails immediately with `NotFound`
/// when `save_to`'s volume or mount point is missing.
pub(crate) fn choose_incoming_staging(
    save_to: &Path,
    fallback_incoming: &Path,
    bucket: &str,
    id: &str,
) -> std::io::Result<IncomingStaging> {
    if missing_mount_point(save_to) {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "destination folder is unavailable"));
    }
    match std::fs::metadata(save_to) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Err(create_err) = std::fs::create_dir_all(save_to)
                && is_missing_volume_error(save_to, &create_err)
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("destination folder is unavailable: {create_err}"),
                ));
            }
        }
        Err(e) if is_missing_volume_error(save_to, &e) => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("destination folder is unavailable: {e}"),
            ));
        }
        Err(_) => {}
    }

    let preferred_root = save_to.join(INCOMING_STAGING_DIR);
    {
        let root_lock = staging_lock_for(&preferred_root);
        let _guard = root_lock.lock().unwrap_or_else(|e| e.into_inner());
        let preferred_dir = preferred_root.join(bucket).join(id);
        if ensure_real_staging_chain(save_to, &[INCOMING_STAGING_DIR, bucket, id]).is_ok()
            && dir_is_writable(&preferred_dir)
        {
            mark_hidden_dir(&preferred_root);
            return Ok(IncomingStaging { dir: preferred_dir, on_destination: true });
        }
        remove_empty_staging_ancestors_locked(&preferred_dir);
    }

    let fallback_lock = staging_lock_for(fallback_incoming);
    let _guard = fallback_lock.lock().unwrap_or_else(|e| e.into_inner());
    std::fs::create_dir_all(fallback_incoming)?;
    let fallback_dir = ensure_real_staging_chain(fallback_incoming, &[bucket, id])?;
    Ok(IncomingStaging { dir: fallback_dir, on_destination: false })
}

/// Returns a writable staging subfolder `<save_to>/.nectarlink-incoming/<bucket>`
/// on the same volume as `save_to`, falling back to `<fallback_incoming>/<bucket>`
/// when `save_to` isn't writable or a staging component is a symlink/junction
/// (used by QR-code Web Share). Empty probe folders are removed right away so
/// starting Web Share without receiving uploads leaves no hidden folder behind.
pub fn incoming_staging_sub_dir(save_to: &Path, fallback_incoming: &Path, bucket: &str) -> PathBuf {
    if missing_mount_point(save_to) {
        return fallback_incoming.join(bucket);
    }
    if let Err(e) = std::fs::metadata(save_to)
        && e.kind() == std::io::ErrorKind::NotFound
        && std::fs::create_dir_all(save_to).is_err()
    {
        return fallback_incoming.join(bucket);
    }
    let preferred_root = save_to.join(INCOMING_STAGING_DIR);
    let root_lock = staging_lock_for(&preferred_root);
    let _guard = root_lock.lock().unwrap_or_else(|e| e.into_inner());
    let preferred = preferred_root.join(bucket);
    let ok = ensure_real_staging_chain(save_to, &[INCOMING_STAGING_DIR, bucket]).is_ok()
        && dir_is_writable(&preferred);
    remove_empty_staging_sub_dir_locked(&preferred);
    if ok { preferred } else { fallback_incoming.join(bucket) }
}

/// Removes an incoming transfer's staging directory and any empty `<bucket>` /
/// `.nectarlink-incoming` parents left behind, aborting if any component is a
/// symlink or Windows reparse point.
pub(crate) fn remove_incoming_staging(dir: &Path) {
    let root = staging_root_of_transfer_dir(dir);
    let root_lock = staging_lock_for(&root);
    let _guard = root_lock.lock().unwrap_or_else(|e| e.into_inner());
    if !is_safe_staging_dir(dir) {
        return;
    }
    let _ = std::fs::remove_dir_all(dir);
    remove_empty_staging_ancestors_locked(dir);
}

/// Removes an empty `<root>/<bucket>` staging folder (such as `web-share`) and
/// its empty `.nectarlink-incoming` parent, never following symlinks/junctions.
pub(crate) fn remove_empty_staging_sub_dir(dir: &Path) {
    let root = staging_root_of_sub_dir(dir);
    let root_lock = staging_lock_for(&root);
    let _guard = root_lock.lock().unwrap_or_else(|e| e.into_inner());
    remove_empty_staging_sub_dir_locked(dir);
}

fn remove_empty_staging_sub_dir_locked(dir: &Path) {
    let Some(parent) = dir.parent() else { return };
    if !parent.file_name().is_some_and(|n| n == INCOMING_STAGING_DIR) || !is_real_dir(parent) {
        return;
    }
    if is_real_dir(dir) {
        let _ = std::fs::remove_dir(dir);
    }
    let _ = std::fs::remove_dir(parent);
}

fn remove_empty_staging_ancestors_locked(dir: &Path) {
    let Some(parent) = dir.parent() else { return };
    let root = parent.parent().filter(|r| r.file_name().is_some_and(|n| n == INCOMING_STAGING_DIR));
    if let Some(root) = root
        && !is_real_dir(root)
    {
        return;
    }
    if is_real_dir(parent) {
        if is_real_dir(dir) {
            let _ = std::fs::remove_dir(dir);
        }
        let _ = std::fs::remove_dir(parent);
    }
    if let Some(root) = root {
        let _ = std::fs::remove_dir(root);
    }
}

/// Whether the drive(s) actually holding an incoming transfer have enough room
/// for `to_come` bytes plus [`SPACE_MARGIN`]. When `on_destination` is `true`,
/// staging and saving share one volume so only `staging_free` matters.
pub(crate) fn has_space_for_incoming(
    staging_free: Option<u64>,
    dest_free: Option<u64>,
    on_destination: bool,
    to_come: u64,
) -> bool {
    let need = to_come.saturating_add(SPACE_MARGIN);
    let fits = |free: Option<u64>| free.is_none_or(|f| f >= need);
    if on_destination { fits(staging_free) } else { fits(staging_free) && fits(dest_free) }
}

/// Room kept free beyond an incoming transfer's size.
pub(crate) const SPACE_MARGIN: u64 = 64 * 1024 * 1024;

/// Nearest existing ancestor of `path` (or `path` itself), so volume space
/// checks still work when a destination subfolder hasn't been created yet.
fn existing_ancestor(path: &Path) -> &Path {
    path.ancestors().find(|p| !p.as_os_str().is_empty() && p.exists()).unwrap_or(path)
}

/// Bytes free for this user on the drive holding `path` (`None` when it
/// can't tell, which never blocks a transfer).
#[allow(unsafe_code)]
pub(crate) fn free_space(path: &Path) -> Option<u64> {
    let probe = existing_ancestor(path);
    #[cfg(windows)]
    {
        use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};
        let mut free = 0u64;
        // SAFETY: a valid path string and an out pointer to a local.
        unsafe { GetDiskFreeSpaceExW(&HSTRING::from(probe.as_os_str()), Some(&mut free), None, None) }
            .ok()
            .map(|()| free)
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let c_path = std::ffi::CString::new(probe.as_os_str().as_bytes()).ok()?;
        // SAFETY: statvfs is plain data; zeroed is a valid value for it.
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: `c_path` is NUL-terminated and `stat` is writable.
        if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
            return None;
        }
        let block = if stat.f_frsize > 0 { stat.f_frsize as u64 } else { stat.f_bsize as u64 };
        Some((stat.f_bavail as u64).saturating_mul(block))
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = probe;
        None
    }
}

/// Moves `from` to `to`, copying when they're on different volumes. A copy
/// is on disk before the original goes, and leaves nothing if it fails.
pub(crate) fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_err() {
        let copied = std::fs::copy(from, to)
            .and_then(|_| std::fs::OpenOptions::new().write(true).open(to)?.sync_all());
        if let Err(e) = copied {
            let _ = std::fs::remove_file(to);
            return Err(e);
        }
        std::fs::remove_file(from)?;
    }
    Ok(())
}

/// Whether a staged entry, or for a folder everything directly in it, is
/// older than [`KEEP_PARTIAL`]. Never follows symlinks or Windows reparse points.
fn is_stale_incoming(entry: &std::fs::DirEntry) -> bool {
    let is_stale_path = |path: &Path| {
        std::fs::symlink_metadata(path)
            .ok()
            .filter(|m| !is_symlink_or_redirect_path(path, m))
            .and_then(|m| m.modified().ok())
            .is_some_and(|t| t.elapsed().unwrap_or_default() > KEEP_PARTIAL)
    };
    let path = entry.path();
    let Ok(meta) = std::fs::symlink_metadata(&path) else { return false };
    if is_symlink_or_redirect_path(&path, &meta) {
        return false;
    }
    if !meta.modified().is_ok_and(|t| t.elapsed().unwrap_or_default() > KEEP_PARTIAL) {
        return false;
    }
    if !meta.is_dir() {
        return true;
    }
    // Writing more bytes to a `.part` file does not change its folder's
    // modification time. A resumed transfer is recent when its parts are.
    std::fs::read_dir(&path).is_ok_and(|entries| entries.flatten().all(|e| is_stale_path(&e.path())))
}

/// Removes a stale staged file or directory without ever following symlinks or
/// Windows redirecting reparse points.
fn remove_stale_entry(path: &Path) {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return };
    if is_symlink_or_redirect_path(path, &meta) {
        return;
    }
    if meta.is_dir() {
        let _ = std::fs::remove_dir_all(path);
    } else {
        let _ = std::fs::remove_file(path);
    }
}

/// Deletes partly received files nobody resumed in time. Serializes against
/// concurrent staging operations on the same root and refuses to follow
/// symlinks or Windows redirecting reparse points.
pub(crate) fn clean_incoming(dir: &Path) {
    clean_incoming_then(dir, || {});
}

/// Like [`clean_incoming`], and runs `after` while still holding
/// `staging_lock_for(dir)` so callers can atomically re-check `!dir.exists()`
/// before forgetting a remembered staging root.
pub(crate) fn clean_incoming_then(dir: &Path, after: impl FnOnce()) {
    let root_lock = staging_lock_for(dir);
    let _guard = root_lock.lock().unwrap_or_else(|e| e.into_inner());
    clean_incoming_locked(dir);
    after();
}

fn clean_incoming_locked(dir: &Path) {
    if !is_real_dir(dir) {
        return;
    }
    let Ok(peers) = std::fs::read_dir(dir) else { return };
    for peer in peers.flatten() {
        let path = peer.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if is_symlink_or_redirect_path(&path, &meta) {
            continue;
        }
        // Writes to the phone's storage from a PC: `incoming/storage/<peer>/<id>.part`,
        // each resumable on its own (the folder's own age says nothing about them).
        if peer.file_name() == "storage" {
            if !meta.is_dir() {
                continue;
            }
            for sub_peer in std::fs::read_dir(&path).into_iter().flatten().flatten() {
                let sp = sub_peer.path();
                if !is_real_dir(&sp) {
                    continue;
                }
                for part in std::fs::read_dir(&sp).into_iter().flatten().flatten() {
                    if is_stale_incoming(&part) {
                        remove_stale_entry(&part.path());
                    }
                }
                let _ = std::fs::remove_dir(&sp);
            }
            let _ = std::fs::remove_dir(&path);
            continue;
        }
        if peer.file_name() == "localsend" || peer.file_name() == "web-share" {
            if !meta.is_dir() {
                continue;
            }
            for session in std::fs::read_dir(&path).into_iter().flatten().flatten() {
                if is_stale_incoming(&session) {
                    remove_stale_entry(&session.path());
                }
            }
            let _ = std::fs::remove_dir(&path);
            continue;
        }
        // Transfers from before they were kept per peer: `incoming/<offer>`.
        if peer.file_name().to_str().and_then(|n| n.parse::<DeviceId>().ok()).is_none() {
            if is_stale_incoming(&peer) {
                remove_stale_entry(&path);
            }
            continue;
        }
        if !meta.is_dir() {
            continue;
        }
        if let Ok(offers) = std::fs::read_dir(&path) {
            for offer in offers.flatten() {
                if is_stale_incoming(&offer) {
                    remove_stale_entry(&offer.path());
                }
            }
        }
        let _ = std::fs::remove_dir(&path);
    }
    if dir.file_name().is_some_and(|n| n == INCOMING_STAGING_DIR) && is_real_dir(dir) {
        let _ = std::fs::remove_dir(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queueing_files_reads_paths_and_stages_open_files_in_one_go() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let on_disk = dir.path().join("report.pdf");
        std::fs::write(&on_disk, b"twelve bytes").unwrap();
        let shared_item = dir.path().join("shared");
        let mut handle = std::fs::File::options()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(&shared_item)
            .unwrap();
        handle.write_all(b"from a content uri").unwrap();
        let stage = dir.path().join("stage");
        let files = vec![
            OutgoingFile {
                name: "report.pdf".into(),
                folder: None,
                source: FileSource::Path(on_disk.clone()),
            },
            OutgoingFile {
                name: "photo.jpg".into(),
                folder: Some("Trip".into()),
                source: FileSource::File(handle),
            },
        ];

        let (specs, entries) = prepare_outgoing(files, &stage, &crate::NoopPlatform, None).unwrap();

        assert_eq!(specs.len(), 2);
        assert_eq!((specs[0].path.as_path(), specs[0].size, specs[0].staged), (on_disk.as_path(), 12, false));
        assert!(specs[0].blake3.is_none());
        // The open file was copied (from the start, though it was written to the end) and hashed.
        assert!(specs[1].staged);
        assert!(specs[1].path.starts_with(&stage));
        assert_eq!(std::fs::read(&specs[1].path).unwrap(), b"from a content uri");
        let digest = blake3::hash(b"from a content uri").to_hex().to_string();
        assert_eq!(specs[1].blake3.as_deref(), Some(digest.as_str()));
        assert_eq!(specs[1].folder.as_deref(), Some("Trip"));
        let names: Vec<(&str, u64)> = entries.iter().map(|e| (e.name.as_str(), e.size)).collect();
        assert_eq!(names, [("report.pdf", 12), ("photo.jpg", 18)]);
    }

    #[test]
    fn queueing_a_missing_file_fails_and_leaves_what_was_staged_for_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let shared_item = dir.path().join("shared");
        std::fs::write(&shared_item, b"x").unwrap();
        let stage = dir.path().join("stage");
        let files = vec![
            OutgoingFile {
                name: "a".into(),
                folder: None,
                source: FileSource::File(std::fs::File::open(&shared_item).unwrap()),
            },
            OutgoingFile {
                name: "b".into(),
                folder: None,
                source: FileSource::Path(dir.path().join("gone")),
            },
        ];
        let err = prepare_outgoing(files, &stage, &crate::NoopPlatform, None).unwrap_err();
        assert!(matches!(err, Error::Io(ref e) if e.kind() == std::io::ErrorKind::NotFound));
        assert!(stage.exists(), "the caller removes the staging folder");
    }

    #[tokio::test]
    async fn a_part_writer_fills_the_buffer_it_was_handed_and_gives_it_back() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("0.part");
        let given: Vec<u8> = Vec::with_capacity(64);
        let at = given.as_ptr();
        let mut out = PartWriter::open(first.clone(), 0, None, Some(given)).await.unwrap();
        let mut piece = out.buffer(48);
        assert_eq!((piece.len(), piece.as_ptr()), (48, at), "no new buffer while the given one has room");
        piece.copy_from_slice(&[7u8; 48]);
        assert_eq!(out.write(piece).await.unwrap(), 0);
        assert_eq!(out.settle().await.unwrap(), 48);
        assert_eq!(std::fs::read(&first).unwrap(), vec![7u8; 48]);

        // Handed on to the next file's writer, and a bigger piece than it holds gets a new one.
        let back = out.spare.take().unwrap();
        assert_eq!(back.as_ptr(), at);
        let mut next = PartWriter::open(dir.path().join("1.part"), 0, None, Some(back)).await.unwrap();
        let reused = next.buffer(16);
        assert_eq!(reused.as_ptr(), at);
        assert_eq!(next.buffer(128).len(), 128);
    }

    #[test]
    fn reading_ahead_ignores_where_another_handle_moved_the_file() {
        use std::io::{Seek, SeekFrom, Write};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f");
        let data: Vec<u8> = (0..BLOCK * 3).map(|i| (i % 251) as u8).collect();
        std::fs::File::create(&path).unwrap().write_all(&data).unwrap();
        let mut other = std::fs::File::open(&path).unwrap();
        let clone = other.try_clone().unwrap();
        let start = 100u64;
        let want = data.len() as u64 - start;

        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let reader =
            std::thread::spawn(move || read_ahead(vec![(ReadSource::File(clone), start, want)], &tx));
        let mut got = Vec::new();
        while let Some(block) = rx.blocking_recv() {
            got.extend_from_slice(&block.expect("reads to the end"));
            // The reader of an attempt that just ended, sharing this position.
            other.seek(SeekFrom::End(0)).unwrap();
        }
        reader.join().unwrap();
        assert!(got == data[100..], "the bytes came from where they should");
    }

    #[test]
    fn a_saved_file_gets_a_storable_free_name() {
        let dir = tempfile::tempdir().unwrap();
        let part = |data: &[u8]| {
            let p = dir.path().join(format!(".{}.part", new_id()));
            std::fs::write(&p, data).unwrap();
            p
        };
        let first = save_received(dir.path(), "notes.txt", &part(b"one")).unwrap();
        let second = save_received(dir.path(), "notes.txt", &part(b"two")).unwrap();
        assert_eq!(first, dir.path().join("notes.txt"));
        assert_eq!(second, dir.path().join("notes (2).txt"));
        assert_eq!(std::fs::read(&first).unwrap(), b"one", "not replaced");
        let device = save_received(dir.path(), "CON.txt", &part(b"x")).unwrap();
        assert_eq!(device, dir.path().join("_CON.txt"));
        let dots = save_received(dir.path(), "report.pdf. ", &part(b"x")).unwrap();
        assert_eq!(dots, dir.path().join("report.pdf"));
        let path = save_received(dir.path(), "../up.txt", &part(b"x")).unwrap();
        assert_eq!(path, dir.path().join("up.txt"));
        #[cfg(windows)]
        {
            let mut stream = first.into_os_string();
            stream.push(":Zone.Identifier");
            assert!(std::fs::read_to_string(stream).unwrap().contains("ZoneId=3"));
        }
    }

    #[cfg(windows)]
    #[test]
    fn received_files_are_marked_as_from_the_internet_zone() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("setup.exe");
        std::fs::write(&file, b"MZ").unwrap();
        mark_from_elsewhere(&file);
        let mut stream = file.into_os_string();
        stream.push(":Zone.Identifier");
        assert_eq!(std::fs::read_to_string(stream).unwrap(), "[ZoneTransfer]\r\nZoneId=3\r\n");
    }

    #[test]
    fn macos_quarantine_value_matches_os_format() {
        assert_eq!(quarantine_value(0x6543_2100), "0081;65432100;NectarLink;");
        assert_eq!(quarantine_value(0), "0081;00000000;NectarLink;");
    }

    #[cfg(target_os = "macos")]
    #[allow(unsafe_code)]
    #[test]
    fn received_files_are_marked_with_quarantine_attribute() {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("app.dmg");
        std::fs::write(&file, b"test").unwrap();
        mark_from_elsewhere(&file);
        let c_path = std::ffi::CString::new(file.as_os_str().as_bytes()).unwrap();
        let mut buf = [0u8; 128];
        // SAFETY: `c_path` and attribute name are NUL-terminated and `buf` is writable.
        let n = unsafe {
            libc::getxattr(
                c_path.as_ptr(),
                c"com.apple.quarantine".as_ptr(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                0,
                libc::XATTR_NOFOLLOW,
            )
        };
        assert!(n > 0, "expected com.apple.quarantine xattr");
        let text = std::str::from_utf8(&buf[..n as usize]).unwrap();
        assert!(text.starts_with("0081;"), "got {text:?}");
        assert!(text.ends_with(";NectarLink;"), "got {text:?}");
    }

    #[test]
    fn free_space_is_read_for_a_real_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert!(free_space(dir.path()).is_some_and(|free| free > 0));
        // A destination not made yet reads the drive it will be made on.
        assert!(free_space(&dir.path().join("not-there").join("deeper")).is_some_and(|free| free > 0));
    }

    #[test]
    fn files_go_back_to_their_part_files_when_one_cant_be_saved() {
        let dir = tempfile::tempdir().unwrap();
        let (incoming, target) = (dir.path().join("incoming"), dir.path().join("Downloads"));
        std::fs::create_dir_all(&incoming).unwrap();
        let entry = |name: &str, folder: Option<&str>| FileEntry {
            name: name.into(),
            size: 1,
            folder: folder.map(Into::into),
            blake3: None,
        };
        let entries = [entry("a.txt", None), entry("b.txt", Some("Trip")), entry("c.txt", None)];
        let parts: Vec<PathBuf> = (0..3).map(|i| incoming.join(format!("{i}.part"))).collect();
        std::fs::write(&parts[0], b"a").unwrap();
        std::fs::write(&parts[1], b"b").unwrap();
        // The third never arrived, so saving fails on it.

        assert!(save_files(&target, &entries, parts.clone()).is_err());
        assert_eq!(std::fs::read(&parts[0]).unwrap(), b"a", "back where a retry resumes");
        assert_eq!(std::fs::read(&parts[1]).unwrap(), b"b");
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0, "nothing half-delivered");

        std::fs::write(&parts[2], b"c").unwrap();
        let saved = save_files(&target, &entries, parts).unwrap();
        assert_eq!(saved, [target.join("a.txt"), target.join("Trip"), target.join("c.txt")]);
        assert_eq!(std::fs::read(target.join("Trip").join("b.txt")).unwrap(), b"b");
    }

    #[test]
    fn folders_whose_storable_names_collide_stay_separate() {
        let dir = tempfile::tempdir().unwrap();
        let (incoming, target) = (dir.path().join("incoming"), dir.path().join("Downloads"));
        std::fs::create_dir_all(&incoming).unwrap();
        let entry = |name: &str, folder: &str| FileEntry {
            name: name.into(),
            size: 1,
            folder: Some(folder.into()),
            blake3: None,
        };
        let entries = [
            entry("a.txt", "One<Two"),
            entry("b.txt", "One>Two"),
            entry("c.txt", "One<Two/Sub<"),
            entry("d.txt", "One<Two/Sub>"),
        ];
        let parts: Vec<PathBuf> = (0..entries.len()).map(|i| incoming.join(format!("{i}.part"))).collect();
        for (part, bytes) in parts.iter().zip([b"a", b"b", b"c", b"d"]) {
            std::fs::write(part, bytes).unwrap();
        }

        let saved = save_files(&target, &entries, parts).unwrap();
        let first = target.join("One_Two");
        let second = target.join("One_Two (2)");
        assert_eq!(saved, [first.clone(), second.clone()]);
        assert_eq!(std::fs::read(first.join("a.txt")).unwrap(), b"a");
        assert_eq!(std::fs::read(second.join("b.txt")).unwrap(), b"b");
        assert_eq!(std::fs::read(first.join("Sub_").join("c.txt")).unwrap(), b"c");
        assert_eq!(std::fs::read(first.join("Sub_ (2)").join("d.txt")).unwrap(), b"d");
    }

    #[test]
    fn recently_written_parts_keep_an_old_offer_folder_resumable() {
        let dir = tempfile::tempdir().unwrap();
        let peer = DeviceId([7; 32]).to_string();
        let offer = dir.path().join(peer).join("offer");
        std::fs::create_dir_all(&offer).unwrap();
        let part = offer.join("0.part");
        std::fs::write(&part, b"resume me").unwrap();
        let old = std::time::SystemTime::now() - KEEP_PARTIAL - Duration::from_secs(60);
        filetime_backdate_dir(&offer, old).unwrap();

        clean_incoming(dir.path());
        assert_eq!(std::fs::read(&part).unwrap(), b"resume me", "the recent part keeps the offer");

        std::fs::File::options().write(true).open(&part).unwrap().set_modified(old).unwrap();
        clean_incoming(dir.path());
        assert!(!offer.exists(), "once the part is stale too, the offer goes");
    }

    #[test]
    fn storage_writes_are_swept_one_part_file_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let peer = dir.path().join("storage").join("peer");
        std::fs::create_dir_all(&peer).unwrap();
        let fresh = peer.join("fresh.part");
        let stale = peer.join("stale.part");
        std::fs::write(&fresh, b"resume me").unwrap();
        std::fs::write(&stale, b"old").unwrap();
        let old = std::time::SystemTime::now() - KEEP_PARTIAL - Duration::from_secs(60);
        std::fs::File::options().write(true).open(&stale).unwrap().set_modified(old).unwrap();

        clean_incoming(dir.path());
        assert!(fresh.exists(), "a recent write stays resumable");
        assert!(!stale.exists());

        std::fs::remove_file(&fresh).unwrap();
        clean_incoming(dir.path());
        assert!(!dir.path().join("storage").exists(), "emptied folders go");

        let ls = dir.path().join("localsend");
        let ls_fresh = ls.join("lss_fresh");
        let ls_stale = ls.join("lss_stale");
        std::fs::create_dir_all(&ls_fresh).unwrap();
        std::fs::create_dir_all(&ls_stale).unwrap();
        std::fs::File::options().write(true).open(&ls_stale).ok();
        let _ = filetime_backdate_dir(&ls_stale, old);
        clean_incoming(dir.path());
        assert!(ls_fresh.exists(), "a recent LocalSend session stays intact");
        std::fs::remove_dir_all(&ls_fresh).unwrap();
        std::fs::remove_dir_all(&ls_stale).ok();
        clean_incoming(dir.path());
        assert!(!ls.exists(), "emptied localsend folder goes");
    }

    fn filetime_backdate_dir(path: &Path, time: std::time::SystemTime) -> std::io::Result<()> {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
            let f = std::fs::OpenOptions::new()
                .write(true)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(path)?;
            f.set_modified(time)
        }
        #[cfg(not(windows))]
        {
            let f = std::fs::File::open(path)?;
            f.set_modified(time)
        }
    }

    #[test]
    fn files_hashed_in_parts_have_the_digest_of_one_go() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let data: Vec<u8> = (0..(PARALLEL_HASH_MIN as usize) * 3 + 12_345)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u8
            })
            .collect();
        let chunk = blake3::CHUNK_LEN as u64;
        let min = PARALLEL_HASH_MIN;
        for len in
            [0, 1, chunk, min - 1, min, min + 1, min + chunk, 2 * min - 1, 2 * min + 7, 3 * min + 12_345]
        {
            let path = dir.path().join("f");
            std::fs::write(&path, &data[..len as usize]).unwrap();
            let file = std::fs::File::open(&path).unwrap();
            let want = blake3::hash(&data[..len as usize]).to_hex().to_string();
            for threads in [1, 2, 3, 4, 8] {
                assert_eq!(
                    hash_file(&file, None, threads).unwrap(),
                    (len, want.clone()),
                    "{len} bytes, {threads} threads"
                );
                assert_eq!(
                    hash_path(&path, threads).unwrap(),
                    (len, want.clone()),
                    "{len} bytes, {threads} threads"
                );
            }
        }
    }

    #[test]
    fn queued_files_are_hashed_in_order_and_a_missing_one_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let spec = |name: &str, staged: bool, blake3: Option<String>| crate::QueuedFileSpec {
            path: dir.path().join(name),
            uri: None,
            name: name.into(),
            folder: None,
            size: 3,
            mtime_ms: 0,
            staged,
            blake3,
        };
        let mut specs = Vec::new();
        for i in 0..9 {
            let name = format!("{i}.txt");
            std::fs::write(dir.path().join(&name), format!("{i}{i}{i}")).unwrap();
            specs.push(spec(&name, false, None));
        }
        // A staged copy's digest is the one taken while copying.
        specs.push(spec("staged", true, Some("ab".repeat(32))));
        let hashed = hash_queued(&specs, &crate::NoopPlatform).unwrap();
        for (i, (size, digest)) in hashed.iter().take(9).enumerate() {
            assert_eq!(*size, 3);
            assert_eq!(*digest, blake3::hash(format!("{i}{i}{i}").as_bytes()).to_hex().to_string());
        }
        assert_eq!(hashed[9], (3, "ab".repeat(32)));

        specs.insert(4, spec("gone.txt", false, None));
        specs.insert(7, spec("also gone.txt", false, None));
        assert_eq!(
            hash_queued(&specs, &crate::NoopPlatform),
            Err("File was deleted before sending: gone.txt".to_owned())
        );
    }

    #[test]
    fn names_are_made_safe() {
        assert_eq!(safe_file_name("photo.jpg"), "photo.jpg");
        assert_eq!(safe_file_name(r"C:\Users\x\report.pdf"), "report.pdf");
        assert_eq!(safe_file_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_file_name("a\nb"), "a_b");
        assert_eq!(safe_file_name(".."), "file");
        assert_eq!(safe_file_name(""), "file");
        assert!(safe_file_name(&"é".repeat(300)).len() <= files::MAX_NAME_BYTES);
    }

    #[test]
    fn taken_names_get_a_number() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(unique_path(dir.path(), "a.txt"), dir.path().join("a.txt"));
        std::fs::write(dir.path().join("a.txt"), "x").unwrap();
        std::fs::write(dir.path().join("a (2).txt"), "x").unwrap();
        assert_eq!(unique_path(dir.path(), "a.txt"), dir.path().join("a (3).txt"));
        std::fs::write(dir.path().join("README"), "x").unwrap();
        assert_eq!(unique_path(dir.path(), "README"), dir.path().join("README (2)"));
        std::fs::write(dir.path().join(".env"), "x").unwrap();
        assert_eq!(unique_path(dir.path(), ".env"), dir.path().join(".env (2)"));
    }

    #[test]
    fn names_windows_can_store() {
        assert_eq!(storable_name("photo.jpg"), "photo.jpg");
        assert_eq!(storable_name("CON"), "_CON");
        assert_eq!(storable_name("nul.txt"), "_nul.txt");
        assert_eq!(storable_name("com1"), "_com1");
        assert_eq!(storable_name("COMPUTER"), "COMPUTER");
        assert_eq!(storable_name("what?: \"x\"."), "what__ _x_");
        assert_eq!(storable_name(". "), "file");
    }

    #[test]
    fn items_are_files_and_folders() {
        let entry = |name: &str, folder: Option<&str>| FileEntry {
            name: name.into(),
            size: 1,
            folder: folder.map(Into::into),
            blake3: None,
        };
        let entries = [
            entry("a.txt", None),
            entry("1.jpg", Some("Trip")),
            entry("2.jpg", Some("Trip/Day 2")),
            entry("b.txt", None),
            entry("x", Some("Other")),
        ];
        assert_eq!(items(&entries), ["a.txt", "Trip", "b.txt", "Other"]);
    }

    #[test]
    fn folders_are_walked() {
        let dir = tempfile::tempdir().unwrap();
        let trip = dir.path().join("Trip");
        std::fs::create_dir_all(trip.join("Day 1")).unwrap();
        std::fs::create_dir_all(trip.join("empty")).unwrap();
        std::fs::write(trip.join("Day 1").join("b.jpg"), "b").unwrap();
        std::fs::write(trip.join("a.jpg"), "a").unwrap();
        std::fs::write(dir.path().join("note.txt"), "n").unwrap();
        let files = outgoing_paths(&[dir.path().join("note.txt"), trip]).unwrap();
        let listed: Vec<(&str, Option<&str>)> =
            files.iter().map(|f| (f.name.as_str(), f.folder.as_deref())).collect();
        assert_eq!(listed, [("note.txt", None), ("b.jpg", Some("Trip/Day 1")), ("a.jpg", Some("Trip"))]);
    }

    #[test]
    fn ids_are_valid() {
        assert!(nectarlink_protocol::messages::is_valid_transfer_id(&new_id()));
        assert_ne!(new_id(), new_id());
    }

    #[test]
    fn read_ahead_opens_paths_on_demand() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.bin");
        let b = dir.path().join("b.bin");
        std::fs::write(&a, b"hello ").unwrap();
        std::fs::write(&b, b"world").unwrap();
        let plan = vec![(ReadSource::Path(a), 0, 6), (ReadSource::Path(b), 0, 5)];
        let (tx, mut rx) = tokio::sync::mpsc::channel(4);
        read_ahead(plan, &tx);
        drop(tx);
        let mut out = Vec::new();
        while let Some(block) = rx.blocking_recv() {
            out.extend_from_slice(&block.unwrap());
        }
        assert_eq!(out, b"hello world");
    }

    #[cfg(unix)]
    #[test]
    fn unique_path_skips_dangling_symlinks() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("never-create.txt");
        let dangling = dir.path().join("report.txt");
        symlink(&target, &dangling).unwrap();
        assert!(!dangling.exists(), "symlink target does not exist yet");

        assert_eq!(unique_path(dir.path(), "report.txt"), dir.path().join("report (2).txt"));

        let staged = tempfile::tempdir().unwrap();
        let src = staged.path().join("staged.bin");
        std::fs::write(&src, b"incoming").unwrap();
        let saved = save_received(dir.path(), "report.txt", &src).unwrap();
        assert_eq!(saved, dir.path().join("report (2).txt"));
        assert_eq!(std::fs::read(&saved).unwrap(), b"incoming");
        assert!(!target.exists(), "must not follow dangling symlink outside dir");
        assert!(
            std::fs::symlink_metadata(&dangling).unwrap().file_type().is_symlink(),
            "dangling symlink itself must remain untouched"
        );
    }

    #[cfg(unix)]
    #[test]
    fn unique_path_stops_probing_on_non_not_found_io_error() {
        let dir = tempfile::tempdir().unwrap();
        let not_a_dir = dir.path().join("regular_file");
        std::fs::write(&not_a_dir, b"x").unwrap();

        // Probing `regular_file/a.txt` returns ENOTDIR (not NotFound):
        // unique_path must neither return `regular_file/a.txt` as free nor spin.
        let picked = unique_path(&not_a_dir, "a.txt");
        assert_ne!(picked, not_a_dir.join("a.txt"));
        assert_ne!(picked, not_a_dir.join("a (2).txt"));
    }

    #[test]
    fn choose_incoming_staging_prefers_destination_and_falls_back_when_unwritable() {
        let dest = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let fallback = data.path().join("incoming");

        let chosen = choose_incoming_staging(dest.path(), &fallback, "peer1", "offer1").unwrap();
        assert!(chosen.on_destination);
        assert_eq!(chosen.dir, dest.path().join(INCOMING_STAGING_DIR).join("peer1").join("offer1"));
        assert!(chosen.dir.is_dir());

        // Removing the staging folder also cleans up empty peer and `.nectarlink-incoming` parents.
        remove_incoming_staging(&chosen.dir);
        assert!(!chosen.dir.exists());
        assert!(!dest.path().join(INCOMING_STAGING_DIR).exists());

        // When the destination path cannot host a directory (blocked by a regular file),
        // staging falls back to `data_dir/incoming`.
        let blocked = dest.path().join("not-a-dir");
        std::fs::write(&blocked, b"file").unwrap();
        let fallen_back = choose_incoming_staging(&blocked, &fallback, "peer1", "offer2").unwrap();
        assert!(!fallen_back.on_destination);
        assert_eq!(fallen_back.dir, fallback.join("peer1").join("offer2"));
        assert!(fallen_back.dir.is_dir());
    }

    #[test]
    fn has_space_for_incoming_checks_only_destination_volume_when_staged_there() {
        let need = 10 * 1024 * 1024 * 1024u64; // 10 GiB
        let plenty = 50 * 1024 * 1024 * 1024u64;
        let tiny = 1024 * 1024u64;

        // Staged on the destination drive (D: has 50 GiB, C: irrelevant): fits.
        assert!(has_space_for_incoming(Some(plenty), Some(tiny), true, need));
        // Destination drive lacks SPACE_MARGIN: refused.
        assert!(!has_space_for_incoming(Some(need), Some(plenty), true, need));
        assert!(has_space_for_incoming(Some(need + SPACE_MARGIN), Some(tiny), true, need));

        // Fallback staging on C: requires room on BOTH C: and D:.
        assert!(!has_space_for_incoming(Some(tiny), Some(plenty), false, need));
        assert!(!has_space_for_incoming(Some(plenty), Some(tiny), false, need));
        assert!(has_space_for_incoming(Some(plenty), Some(plenty), false, need));
        // Unknown free space never blocks.
        assert!(has_space_for_incoming(None, None, true, need));

        // `existing_ancestor` walks up from a not-yet-created subfolder so volume
        // checks query the real drive before creating anything.
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("new-sub").join("deep");
        assert_eq!(existing_ancestor(&nested), dir.path());
    }

    #[test]
    fn resume_with_destination_staging_folder_preserves_received_lengths_and_cleans_empty_root() {
        let dest = tempfile::tempdir().unwrap();
        let fallback = tempfile::tempdir().unwrap();
        let peer = DeviceId([0x21; 32]).to_string();
        let staging = choose_incoming_staging(dest.path(), fallback.path(), &peer, "offer-resume").unwrap();
        assert!(staging.on_destination);

        // Partial 0.part (first 5 of 10 bytes) and complete 1.part with matching digest.
        std::fs::write(staging.dir.join("0.part"), b"hello").unwrap();
        let second = b"complete";
        std::fs::write(staging.dir.join("1.part"), second).unwrap();
        let files = vec![
            FileEntry {
                name: "a.bin".into(),
                size: 10,
                folder: None,
                blake3: Some(blake3::hash(b"hello12345").to_hex().to_string()),
            },
            FileEntry {
                name: "b.bin".into(),
                size: second.len() as u64,
                folder: None,
                blake3: Some(blake3::hash(second).to_hex().to_string()),
            },
        ];
        assert_eq!(received_lengths(&staging.dir, &files), vec![5, second.len() as u64]);

        // Removing the transfer cleans up `.nectarlink-incoming`, and `clean_incoming`
        // leaves recent partial files intact.
        let root = dest.path().join(INCOMING_STAGING_DIR);
        clean_incoming(&root);
        assert!(staging.dir.join("0.part").exists(), "recent partial file is kept");
        remove_incoming_staging(&staging.dir);
        assert!(!root.exists(), "empty .nectarlink-incoming root is removed");
    }

    #[test]
    fn prepare_outgoing_queues_uri_by_reference_and_enforces_copy_budget() {
        struct MapPlatform(std::collections::HashMap<String, PathBuf>);
        impl crate::Platform for MapPlatform {
            fn open_uri(&self, uri: &str) -> std::result::Result<std::fs::File, String> {
                let p = self.0.get(uri).ok_or_else(|| "missing".to_owned())?;
                std::fs::File::open(p).map_err(|e| e.to_string())
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("clip.mp4");
        std::fs::write(&video, b"0123456789abcdef").unwrap();
        let uri = "content://com.android.providers.media.documents/document/video%3A42".to_owned();
        let mut map = std::collections::HashMap::new();
        map.insert(uri.clone(), video.clone());
        let platform = Arc::new(MapPlatform(map));

        let stage = dir.path().join("stage");
        let files = vec![OutgoingFile {
            name: "clip.mp4".into(),
            folder: None,
            source: FileSource::Uri(uri.clone()),
        }];
        // Even with a 0-byte staging budget, a by-reference URI queues without copying.
        let (specs, entries) = prepare_outgoing(files, &stage, platform.as_ref(), Some(0)).unwrap();
        assert_eq!(specs.len(), 1);
        assert!(!specs[0].staged);
        assert_eq!(specs[0].uri.as_deref(), Some(uri.as_str()));
        assert_eq!(specs[0].size, 16);
        assert!(!stage.exists(), "by-reference URI must not create queue_staging files");
        assert_eq!(entries[0].size, 16);

        // Integrity verification, hashing, and resumed `read_ahead` all read via `open_uri`.
        assert!(specs[0].verify_integrity_with(platform.as_ref()).is_ok());
        let hashed = hash_queued(&specs, platform.as_ref()).unwrap();
        assert_eq!(hashed[0], (16, blake3::hash(b"0123456789abcdef").to_hex().to_string()));

        let plan = vec![(ReadSource::Uri(uri.clone(), platform.clone()), 6, 10)];
        let (tx, mut rx) = tokio::sync::mpsc::channel(4);
        read_ahead(plan, &tx);
        drop(tx);
        let mut resumed = Vec::new();
        while let Some(block) = rx.blocking_recv() {
            resumed.extend_from_slice(&block.unwrap());
        }
        assert_eq!(resumed, b"6789abcdef");

        // An ephemeral FileSource::File exceeding the remaining staging budget fails with QueueFull.
        let copy_src = dir.path().join("share.bin");
        std::fs::write(&copy_src, vec![9u8; 64]).unwrap();
        let copy_files = vec![OutgoingFile {
            name: "share.bin".into(),
            folder: None,
            source: FileSource::File(std::fs::File::open(&copy_src).unwrap()),
        }];
        let err = prepare_outgoing(copy_files, &stage, platform.as_ref(), Some(32)).unwrap_err();
        match err {
            Error::QueueFull(q) => {
                assert_eq!(q.kind, crate::QueueFullKind::BytesLimit);
                assert_eq!(q.limit, crate::MAX_QUEUE_ACTIVE_BYTES);
                assert!(q.requested > 32);
            }
            other => panic!("expected QueueFull(BytesLimit), got {other:?}"),
        }
    }

    #[test]
    fn clean_incoming_removes_stale_web_share_part_files_and_empty_dirs() {
        let dest = tempfile::tempdir().unwrap();
        let fallback = tempfile::tempdir().unwrap();

        // Probing `incoming_staging_sub_dir` must not leave an empty `.nectarlink-incoming` behind.
        let sub = incoming_staging_sub_dir(dest.path(), fallback.path(), "web-share");
        assert_eq!(sub, dest.path().join(INCOMING_STAGING_DIR).join("web-share"));
        assert!(!dest.path().join(INCOMING_STAGING_DIR).exists());

        // Create a stale flat `.part` file inside `<dest>/.nectarlink-incoming/web-share/`.
        let (part, mut file) = create_web_share_part(&sub, "0123456789abcdef.part").unwrap();
        use std::io::Write;
        file.write_all(b"partial upload").unwrap();
        drop(file);
        let old = std::time::SystemTime::now() - KEEP_PARTIAL - Duration::from_secs(60);
        std::fs::OpenOptions::new().write(true).open(&part).unwrap().set_modified(old).unwrap();

        clean_incoming(&dest.path().join(INCOMING_STAGING_DIR));
        assert!(!part.exists(), "stale flat .part file must be deleted");
        assert!(!sub.exists(), "empty web-share dir must be removed");
        assert!(
            !dest.path().join(INCOMING_STAGING_DIR).exists(),
            "empty .nectarlink-incoming root must be removed"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn incoming_staging_and_part_writer_refuse_symlinks() {
        use std::os::unix::fs::symlink;

        let dest = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let fallback = tempfile::tempdir().unwrap();

        // Seed an "old" folder inside `outside` to prove `clean_incoming` never follows the symlink.
        let victim_dir = outside.path().join("victim");
        std::fs::create_dir_all(&victim_dir).unwrap();
        let victim_file = victim_dir.join("keep.txt");
        std::fs::write(&victim_file, b"precious").unwrap();
        let old = std::time::SystemTime::now() - KEEP_PARTIAL - Duration::from_secs(60);
        let _ = std::fs::OpenOptions::new().write(true).open(&victim_file).unwrap().set_modified(old);

        let link = dest.path().join(INCOMING_STAGING_DIR);
        symlink(outside.path(), &link).unwrap();

        // 1. `choose_incoming_staging` refuses the symlink and falls back safely.
        let chosen = choose_incoming_staging(dest.path(), fallback.path(), "peer1", "offer1").unwrap();
        assert!(!chosen.on_destination);
        assert_eq!(chosen.dir, fallback.path().join("peer1").join("offer1"));
        assert!(!outside.path().join("peer1").exists());

        // 2. `clean_incoming` aborts on the symlink and leaves `outside` untouched.
        clean_incoming(&link);
        assert!(victim_file.exists());

        // 3. `remove_incoming_staging` refuses a symlinked staging dir.
        let linked_offer = fallback.path().join("peer1").join("linked-offer");
        symlink(outside.path(), &linked_offer).unwrap();
        remove_incoming_staging(&linked_offer);
        assert!(victim_file.exists());

        // 4. `PartWriter::open` refuses a symlinked `.part` file without modifying its target.
        let part_link = chosen.dir.join("0.part");
        symlink(&victim_file, &part_link).unwrap();
        let open_err = PartWriter::open(part_link, 0, None, None).await;
        assert!(open_err.is_err(), "PartWriter::open must reject symlinked .part");
        assert_eq!(std::fs::read(&victim_file).unwrap(), b"precious");
    }

    #[cfg(windows)]
    #[test]
    fn incoming_staging_refuses_windows_ntfs_junction() {
        let dest = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let fallback = tempfile::tempdir().unwrap();

        let victim_dir = outside.path().join("victim");
        std::fs::create_dir_all(&victim_dir).unwrap();
        let victim_file = victim_dir.join("keep.txt");
        std::fs::write(&victim_file, b"precious").unwrap();

        let junction = dest.path().join(INCOMING_STAGING_DIR);
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(outside.path())
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J failed");

        let chosen = choose_incoming_staging(dest.path(), fallback.path(), "peer1", "offer1").unwrap();
        assert!(!chosen.on_destination);
        assert_eq!(chosen.dir, fallback.path().join("peer1").join("offer1"));
        assert!(!outside.path().join("peer1").exists());

        clean_incoming(&junction);
        assert!(victim_file.exists());

        remove_incoming_staging(&junction.join("peer1").join("offer1"));
        assert!(victim_file.exists());
    }

    #[test]
    fn missing_volume_error_detected_early() {
        let missing = std::io::Error::new(std::io::ErrorKind::NotFound, "drive gone");
        assert!(is_missing_volume_error(Path::new("E:\\Downloads"), &missing));
        let denied = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "read only");
        assert!(!is_missing_volume_error(Path::new("C:\\Downloads"), &denied));

        #[cfg(windows)]
        {
            if let Some(drive) = ('D'..='Z').find(|d| !Path::new(&format!("{d}:\\")).exists()) {
                let fallback = tempfile::tempdir().unwrap();
                let missing_dest = PathBuf::from(format!("{drive}:\\NectarlinkMissing\\Downloads"));
                let err =
                    choose_incoming_staging(&missing_dest, fallback.path(), "peer1", "offer1").unwrap_err();
                assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
                assert!(!fallback.path().join("peer1").exists());
            }
        }
    }

    #[test]
    fn windows_reparse_tag_classification_allows_cloud_files_and_rejects_redirects() {
        // Redirecting tags: symlinks, junctions/mount points, global reparse, WSL symlinks, AppExecLinks.
        assert!(is_redirecting_reparse_tag(0xA000_000C)); // IO_REPARSE_TAG_SYMLINK
        assert!(is_redirecting_reparse_tag(0xA000_0003)); // IO_REPARSE_TAG_MOUNT_POINT (NTFS junction)
        assert!(is_redirecting_reparse_tag(0xA000_0019)); // IO_REPARSE_TAG_GLOBAL_REPARSE
        assert!(is_redirecting_reparse_tag(0xA000_001D)); // IO_REPARSE_TAG_LX_SYMLINK
        assert!(is_redirecting_reparse_tag(0x8000_001B)); // IO_REPARSE_TAG_APPEXECLINK

        // Benign filter-driver tags: OneDrive / Cloud Files placeholders and NTFS dedup.
        assert!(!is_redirecting_reparse_tag(0x9000_001A)); // IO_REPARSE_TAG_CLOUD
        assert!(!is_redirecting_reparse_tag(0x9000_101A)); // IO_REPARSE_TAG_CLOUD_1
        assert!(!is_redirecting_reparse_tag(0x9000_601A)); // IO_REPARSE_TAG_CLOUD_6
        assert!(!is_redirecting_reparse_tag(0x9000_F01A)); // IO_REPARSE_TAG_CLOUD_F
        assert!(!is_redirecting_reparse_tag(0x8000_0013)); // IO_REPARSE_TAG_DEDUP
        assert!(!is_redirecting_reparse_tag(0x8000_0018)); // IO_REPARSE_TAG_WCI
        assert!(!is_redirecting_reparse_tag(0));
    }

    #[test]
    fn open_safe_part_file_enforces_create_new_and_rejects_symlinks() {
        let dest = tempfile::tempdir().unwrap();
        let fallback = tempfile::tempdir().unwrap();
        let staging = choose_incoming_staging(dest.path(), fallback.path(), "localsend", "sess1").unwrap();
        let part = staging.dir.join("0.part");

        let f = open_safe_part_file(&part, true).unwrap();
        drop(f);
        assert_eq!(open_safe_part_file(&part, true).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        // Resumable mode (`create_new = false`) succeeds on the existing regular file.
        assert!(open_safe_part_file(&part, false).is_ok());

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let outside = tempfile::tempdir().unwrap();
            let victim = outside.path().join("victim.txt");
            std::fs::write(&victim, b"untouched").unwrap();
            let link_part = staging.dir.join("1.part");
            symlink(&victim, &link_part).unwrap();
            assert!(open_safe_part_file(&link_part, true).is_err());
            assert!(open_safe_part_file(&link_part, false).is_err());
            assert_eq!(std::fs::read(&victim).unwrap(), b"untouched");
        }
    }

    // Unix paths only: on Windows `Path::join` writes `\`, so the fake mount table never matches.
    #[cfg(unix)]
    #[test]
    fn linux_missing_mount_detection_covers_udisks2_two_level_and_single_level_mounts() {
        // udisks2 two-level `/run/media/$USER/<label>` and `/media/$USER/<label>`:
        // parent `/run/media/$USER` and `/media/$USER` exist on `/` (same st_dev as prefix).
        let exists_unplugged = |p: &Path| {
            matches!(p.to_str(), Some("/run/media" | "/run/media/alice" | "/media" | "/media/alice" | "/mnt"))
        };
        let dev_same_root = |_: &Path| Some(100u64);

        assert!(is_missing_linux_mount_with(
            Path::new("/run/media/alice/MyUSB/Nectarlink"),
            exists_unplugged,
            dev_same_root,
        ));
        assert!(is_missing_linux_mount_with(
            Path::new("/media/alice/MyUSB/Nectarlink"),
            exists_unplugged,
            dev_same_root,
        ));
        assert!(is_missing_linux_mount_with(
            Path::new("/mnt/nas/Nectarlink"),
            exists_unplugged,
            dev_same_root,
        ));
        assert!(!is_missing_linux_mount_with(
            Path::new("/home/alice/Downloads"),
            exists_unplugged,
            dev_same_root,
        ));

        // When `/media/alice/MyUSB` is mounted, even a not-yet-created subfolder inside it is valid.
        let exists_mounted = |p: &Path| {
            matches!(
                p.to_str(),
                Some(
                    "/media"
                        | "/media/alice"
                        | "/media/alice/MyUSB"
                        | "/run/media"
                        | "/run/media/alice"
                        | "/run/media/alice/MyUSB"
                )
            )
        };
        assert!(!is_missing_linux_mount_with(
            Path::new("/media/alice/MyUSB/NewFolder"),
            exists_mounted,
            dev_same_root,
        ));
        assert!(!is_missing_linux_mount_with(
            Path::new("/run/media/alice/MyUSB/NewFolder"),
            exists_mounted,
            dev_same_root,
        ));

        // Single-level `/media/usb/NewFolder`: `/media/usb` has a different st_dev from `/media`.
        let exists_single = |p: &Path| matches!(p.to_str(), Some("/media" | "/media/usb"));
        let dev_single = |p: &Path| match p.to_str() {
            Some("/media") => Some(100u64),
            Some("/media/usb") => Some(200u64),
            _ => None,
        };
        assert!(!is_missing_linux_mount_with(Path::new("/media/usb/NewFolder"), exists_single, dev_single,));
    }

    #[test]
    fn incoming_staging_sub_dir_creates_missing_save_to_and_create_web_share_part_is_atomic() {
        let base = tempfile::tempdir().unwrap();
        let fallback = tempfile::tempdir().unwrap();
        let not_created_yet = base.path().join("fresh-receive-dir");
        assert!(!not_created_yet.exists());

        let sub = incoming_staging_sub_dir(&not_created_yet, fallback.path(), "web-share");
        assert!(not_created_yet.is_dir(), "save_to should be created if missing");
        assert_eq!(sub, not_created_yet.join(INCOMING_STAGING_DIR).join("web-share"));
        assert!(!not_created_yet.join(INCOMING_STAGING_DIR).exists());

        // Atomic create-dir + create-part keeps `.nectarlink-incoming/web-share` alive while a part exists.
        let (part_path, file) = create_web_share_part(&sub, "aabbccdd11223344.part").unwrap();
        drop(file);
        assert!(part_path.is_file());
        remove_empty_staging_sub_dir(&sub);
        assert!(part_path.is_file(), "non-empty staging dir must stay while a part file exists");
        std::fs::remove_file(&part_path).unwrap();
        remove_empty_staging_sub_dir(&sub);
        assert!(!not_created_yet.join(INCOMING_STAGING_DIR).exists());
    }

    #[tokio::test]
    async fn part_writer_open_truncates_and_resumes_existing_part_file() {
        let dest = tempfile::tempdir().unwrap();
        let fallback = tempfile::tempdir().unwrap();
        let staging = choose_incoming_staging(dest.path(), fallback.path(), "peer1", "offer1").unwrap();
        let part = staging.dir.join("0.part");
        std::fs::write(&part, b"0123456789abcdef").unwrap();

        // Resetting to 0 truncates the corrupt part file (including on Windows where append-only fails set_len).
        let mut writer = PartWriter::open(part.clone(), 0, None, None).await.unwrap();
        writer.write(b"fresh".to_vec()).await.unwrap();
        writer.settle().await.unwrap();
        drop(writer);
        assert_eq!(std::fs::read(&part).unwrap(), b"fresh");

        // Truncating to a shorter prefix and resuming writes at the new end.
        let mut writer = PartWriter::open(part.clone(), 3, None, None).await.unwrap();
        writer.write(b"XY".to_vec()).await.unwrap();
        writer.settle().await.unwrap();
        drop(writer);
        assert_eq!(std::fs::read(&part).unwrap(), b"freXY");

        // Resuming at the exact current length appends cleanly without overwriting earlier bytes.
        let mut writer = PartWriter::open(part.clone(), 5, None, None).await.unwrap();
        writer.write(b"!".to_vec()).await.unwrap();
        writer.settle().await.unwrap();
        drop(writer);
        assert_eq!(std::fs::read(&part).unwrap(), b"freXY!");
    }

    #[test]
    fn staging_cleanup_never_deletes_outside_empty_dirs_through_link() {
        fn link_dir(target: &Path, link: &Path) {
            #[cfg(unix)]
            std::os::unix::fs::symlink(target, link).unwrap();
            #[cfg(windows)]
            {
                let status = std::process::Command::new("cmd")
                    .args(["/C", "mklink", "/J"])
                    .arg(link)
                    .arg(target)
                    .status()
                    .unwrap();
                assert!(status.success(), "mklink /J failed");
            }
        }

        let dest = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let fallback = tempfile::tempdir().unwrap();

        let outside_offer = outside.path().join("peer1").join("offer1");
        let outside_web = outside.path().join("web-share");
        std::fs::create_dir_all(&outside_offer).unwrap();
        std::fs::create_dir_all(&outside_web).unwrap();

        let link = dest.path().join(INCOMING_STAGING_DIR);
        link_dir(outside.path(), &link);

        let chosen = choose_incoming_staging(dest.path(), fallback.path(), "peer1", "offer1").unwrap();
        assert!(!chosen.on_destination);
        assert!(outside_offer.is_dir(), "must not delete empty offer dir through linked staging root");
        assert!(outside.path().join("peer1").is_dir(), "must not delete empty bucket dir through link");

        let sub = incoming_staging_sub_dir(dest.path(), fallback.path(), "web-share");
        assert_eq!(sub, fallback.path().join("web-share"));
        assert!(outside_web.is_dir(), "must not delete empty sub-dir through linked staging root");

        remove_empty_staging_sub_dir(&link.join("web-share"));
        assert!(outside_web.is_dir(), "remove_empty_staging_sub_dir must not follow linked staging root");

        // Also test a real `.nectarlink-incoming` containing a symlinked/junctioned `<bucket>`.
        let dest2 = tempfile::tempdir().unwrap();
        let outside2 = tempfile::tempdir().unwrap();
        let outside2_offer = outside2.path().join("offer2");
        std::fs::create_dir_all(&outside2_offer).unwrap();
        let real_root = dest2.path().join(INCOMING_STAGING_DIR);
        std::fs::create_dir_all(&real_root).unwrap();
        link_dir(outside2.path(), &real_root.join("peer2"));

        let chosen2 = choose_incoming_staging(dest2.path(), fallback.path(), "peer2", "offer2").unwrap();
        assert!(!chosen2.on_destination);
        assert!(outside2_offer.is_dir(), "must not delete empty offer dir through linked bucket dir");
    }

    #[test]
    fn hash_queued_cancellable_stops_immediately_when_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("big.mkv");
        let bytes = vec![0x5Au8; 64 * 1024];
        std::fs::write(&file_path, &bytes).unwrap();
        let spec = crate::QueuedFileSpec {
            path: file_path,
            uri: None,
            name: "big.mkv".into(),
            folder: None,
            size: bytes.len() as u64,
            mtime_ms: 0,
            staged: false,
            blake3: None,
        };

        let cancel = CancellationToken::new();
        let shutdown = CancellationToken::new();
        let stop = HashStop { cancel: cancel.clone(), shutdown: shutdown.clone() };
        let ok =
            hash_queued_cancellable(std::slice::from_ref(&spec), &crate::NoopPlatform, Some(&stop)).unwrap();
        assert_eq!(ok, vec![(bytes.len() as u64, blake3::hash(&bytes).to_hex().to_string())]);

        cancel.cancel();
        let err = hash_queued_cancellable(std::slice::from_ref(&spec), &crate::NoopPlatform, Some(&stop));
        assert!(err.is_err(), "pre-cancelled hash must stop immediately");

        let stop_shutdown = HashStop { cancel: CancellationToken::new(), shutdown: shutdown.clone() };
        shutdown.cancel();
        let err_shutdown =
            hash_queued_cancellable(std::slice::from_ref(&spec), &crate::NoopPlatform, Some(&stop_shutdown));
        assert!(err_shutdown.is_err(), "shutdown token must also stop hashing immediately");
    }

    #[tokio::test]
    async fn wait_for_network_path_waits_on_bluetooth_until_network_returns() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        let on_bt = Arc::new(AtomicBool::new(true));
        let polls = Arc::new(AtomicUsize::new(0));
        let session_cancel = CancellationToken::new();
        let shutdown = CancellationToken::new();
        let notify = tokio::sync::Notify::new();

        let on_bt_bg = on_bt.clone();
        let migrator = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(35)).await;
            on_bt_bg.store(false, Ordering::SeqCst);
        });

        let outcome = wait_for_network_path(
            || {
                polls.fetch_add(1, Ordering::SeqCst);
                Some((on_bt.load(Ordering::SeqCst), session_cancel.clone()))
            },
            BluetoothWaitConfig { poll_every: Duration::from_millis(10), expires_at_ms: 0 },
            None,
            &shutdown,
            &notify,
            None,
            || None,
        )
        .await;
        migrator.await.unwrap();
        assert_eq!(outcome, BluetoothWait::NetworkReady);
        assert!(polls.load(Ordering::SeqCst) >= 2, "must poll across Bluetooth wait until migration");
    }

    #[tokio::test]
    async fn wait_for_network_path_exits_on_cancel_disconnect_pause_expiry_and_shutdown() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let shutdown = CancellationToken::new();
        let notify = Arc::new(tokio::sync::Notify::new());
        let slow = BluetoothWaitConfig { poll_every: Duration::from_secs(60), expires_at_ms: 0 };

        // Immediate ready when already off Bluetooth without invoking stop_early
        // (preserves normal Wi-Fi cancel-cleanup path).
        let ready = wait_for_network_path(
            || Some((false, CancellationToken::new())),
            slow,
            None,
            &shutdown,
            &notify,
            None,
            || Some(BluetoothWait::Cancelled),
        )
        .await;
        assert_eq!(ready, BluetoothWait::NetworkReady);

        // Wakes immediately on session disconnect.
        let connected = Arc::new(AtomicBool::new(true));
        let session_cancel = CancellationToken::new();
        let connected_bg = connected.clone();
        let sc_bg = session_cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            connected_bg.store(false, Ordering::SeqCst);
            sc_bg.cancel();
        });
        let disconnected = wait_for_network_path(
            || connected.load(Ordering::SeqCst).then(|| (true, session_cancel.clone())),
            slow,
            None,
            &shutdown,
            &notify,
            None,
            || None,
        )
        .await;
        assert_eq!(disconnected, BluetoothWait::Disconnected);

        // Wakes immediately on cancel token while waiting on Bluetooth.
        let cancel_mid = CancellationToken::new();
        let cancel_bg = cancel_mid.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            cancel_bg.cancel();
        });
        let token_cancelled_res = wait_for_network_path(
            || Some((true, CancellationToken::new())),
            slow,
            Some(&cancel_mid),
            &shutdown,
            &notify,
            None,
            || None,
        )
        .await;
        assert_eq!(token_cancelled_res, BluetoothWait::Cancelled);

        // Wakes immediately on queue notification when item is cancelled externally.
        let cancelled_flag = Arc::new(AtomicBool::new(false));
        let flag_bg = cancelled_flag.clone();
        let notify_bg = notify.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            flag_bg.store(true, Ordering::SeqCst);
            notify_bg.notify_waiters();
        });
        let cancelled = wait_for_network_path(
            || Some((true, CancellationToken::new())),
            slow,
            None,
            &shutdown,
            &notify,
            None,
            || cancelled_flag.load(Ordering::SeqCst).then_some(BluetoothWait::Cancelled),
        )
        .await;
        assert_eq!(cancelled, BluetoothWait::Cancelled);

        // Wakes immediately on pause watch change, and treats dropped pause sender as Cancelled.
        let (pause_tx, mut pause_rx) = tokio::sync::watch::channel(false);
        let cancel = CancellationToken::new();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            let _ = pause_tx.send(true);
            tokio::time::sleep(Duration::from_millis(20)).await;
            drop(pause_tx);
        });
        let paused = wait_for_network_path(
            || Some((true, CancellationToken::new())),
            slow,
            Some(&cancel),
            &shutdown,
            &notify,
            Some(&mut pause_rx),
            || None,
        )
        .await;
        assert_eq!(paused, BluetoothWait::Paused);
        let dropped_pause = wait_for_network_path(
            || Some((true, CancellationToken::new())),
            slow,
            Some(&cancel),
            &shutdown,
            &notify,
            Some(&mut pause_rx),
            || None,
        )
        .await;
        assert_eq!(dropped_pause, BluetoothWait::Cancelled);

        // Expires promptly at `expires_at_ms` even when `poll_every` is much longer.
        let soon_expiry = BluetoothWaitConfig {
            poll_every: Duration::from_secs(60),
            expires_at_ms: crate::now_unix_ms() + 25,
        };
        let expired = wait_for_network_path(
            || Some((true, CancellationToken::new())),
            soon_expiry,
            None,
            &shutdown,
            &notify,
            None,
            || None,
        )
        .await;
        assert_eq!(expired, BluetoothWait::Expired);

        // Shutdown wins over a pending pause change.
        let (prio_tx, mut prio_rx) = tokio::sync::watch::channel(false);
        let _ = prio_tx.send(true);
        shutdown.cancel();
        let stopped = wait_for_network_path(
            || Some((true, CancellationToken::new())),
            slow,
            None,
            &shutdown,
            &notify,
            Some(&mut prio_rx),
            || None,
        )
        .await;
        assert_eq!(stopped, BluetoothWait::Shutdown);
    }
}
