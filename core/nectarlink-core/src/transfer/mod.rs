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
        ErrorBody, FileEntry, FilesAccept, FilesControl, FilesOffer, FilesPaused, StreamHeader, clip, files,
        is_direction_mark, is_valid_file_name, is_valid_folder, mirror, types,
    },
    read_frame, write_frame,
};
use tokio_util::sync::CancellationToken;

use own_file::open_resolved;

use crate::{Error, NotSent, Result, events::NodeEvent, node::Shared, session::Session};

/// The device toggle that allows files for a device.
pub(crate) const TOGGLE: &str = "files";
/// The device toggle that allows voice recordings for a device.
pub(crate) const RECORDINGS_TOGGLE: &str = "recordings";

/// How long a sender keeps trying to reach the device before giving up.
const RETRY_FOR: Duration = Duration::from_secs(10 * 60);
/// How long an asked-for transfer keeps its mark as a photo or a quiet one. The phone
/// may read many videos before it starts, and the transfer can be interrupted.
const MARKED_FOR: Duration = Duration::from_secs(24 * 60 * 60);
/// Waiting for a stream's first messages, which are sent at once.
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);
/// The longest wait for the receiver's answer or confirmation. It checks and saves the
/// files first, which takes minutes for many gigabytes on a slow drive; a receiver
/// that's gone ends the wait with the connection.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60 * 60);
/// A received file at least this big gets a note that its digest was checked, so a
/// resumed transfer doesn't read it again to find out.
const NOTE_CHECKED_MIN: u64 = 1024 * 1024;
/// Progress events, at most this often per transfer.
const PROGRESS_EVERY: Duration = Duration::from_millis(200);
/// The queue's own copy of the progress is written at most this often per transfer.
const QUEUE_PROGRESS_EVERY: Duration = Duration::from_millis(1000);
/// How often a send that's still reading its files says how far it is.
const READING_EVERY: Duration = Duration::from_millis(400);
/// Partly received files are kept this long for resuming: as long as their sender's
/// queue keeps the send ([`crate::QueueKind::ttl_ms`]). When the drive has no room for
/// another transfer, its sender's own go first, the oldest before the rest
/// ([`make_room`]).
const KEEP_PARTIAL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// What a nearby device, a guest or a write to this phone's storage left half done:
/// nobody goes on with those later.
const KEEP_OTHER_PARTIAL: Duration = Duration::from_secs(60 * 60);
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
    /// What another app opened for this one is gone, and no copy of it was made:
    /// only sharing it again helps.
    ShareAgain,
    /// The connection dropped, and this device has no room to keep a copy of what
    /// another app opened for it.
    NoSpaceToWait,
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
    /// While the sender still reads its files to check them, before the first
    /// byte goes: how many it has read (the state is [`TransferState::Waiting`]).
    /// Known to the sender only.
    pub reading: Option<u64>,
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

/// A name from another device as it's shown: like [`safe_file_name`], it can't hide its
/// ending. The offer itself is taken as it is, so older senders' names still work.
fn shown_name(name: &str) -> String {
    name.chars().map(|c| if is_direction_mark(c) { '_' } else { c }).collect()
}

/// A name Windows can store: no reserved device names (`CON`, `COM1`…),
/// characters it rejects (including `:`, which would make the name a drive
/// prefix or an alternate data stream), marks that reorder text (they'd hide the real
/// ending), or trailing dots and spaces.
pub fn storable_name(name: &str) -> String {
    let mut clean: String = name
        .chars()
        .map(|c| {
            let odd = matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') || is_direction_mark(c);
            if odd { '_' } else { c }
        })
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
    /// A path without links in it, for a file that was checked: refused each time it's opened
    /// if a link has taken its place ([`own_file::open_resolved`]).
    Resolved(PathBuf),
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
    let mut clean: String = base
        .chars()
        .map(|c| if c.is_control() || is_direction_mark(c) { '_' } else { c })
        .collect::<String>()
        .trim()
        .to_owned();
    while clean.len() > files::MAX_NAME_BYTES {
        clean.pop();
    }
    if is_valid_file_name(&clean) { clean } else { "file".into() }
}

/// Taken by everything that saves into the user's folders (transfers,
/// LocalSend, Continuity Camera, agents' copies) while it picks a free name
/// and puts its file there, or holds the name for it ([`put_under_free_name`]). One at
/// a time: two saving `photo.jpg` together would both find the same name free, and the
/// second would replace the first.
pub(crate) fn saving() -> std::sync::MutexGuard<'static, ()> {
    static SAVING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    SAVING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Moves the finished file `from` into `dir` as `name`, or `name (2)` and so
/// on when that's taken, the way received files are saved: under a name any
/// system can store, one save at a time, and marked as from elsewhere.
/// Returns where it went.
pub fn save_received(dir: &Path, name: &str, from: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let to = put_under_free_name(dir, &storable_name(&safe_file_name(name)), from)?;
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

/// The highest number a taken name gets. After it comes a random one.
const LAST_NUMBER: u32 = 10_000;
/// How many names that look free but can't be taken are tried before a random one.
const MAX_REFUSED: u32 = 20;

/// `dir/name`, or `dir/name (2).ext` and so on if that's taken (including by a
/// dangling symlink). It only looks: [`at_free_name`] takes the name.
pub(crate) fn unique_path(dir: &Path, name: &str) -> PathBuf {
    free_path_from(dir, name, 1).0
}

/// [`unique_path`] from number `from` on (1 is `name` itself), and the number it
/// has, `None` for the random name after the last one.
fn free_path_from(dir: &Path, name: &str, from: u32) -> (PathBuf, Option<u32>) {
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    };
    for n in from..=LAST_NUMBER {
        let candidate = if n == 1 { dir.join(name) } else { dir.join(format!("{stem} ({n}){ext}")) };
        match probe_entry(&candidate) {
            EntryState::Free => return (candidate, Some(n)),
            EntryState::Occupied => continue,
            EntryState::Error if n == 1 => continue,
            EntryState::Error => break,
        }
    }
    (dir.join(format!("{stem} ({}){ext}", new_id())), None)
}

/// Runs `take` with `dir/name`, or `dir/name (2).ext` and so on, until it could take
/// one, and returns that path with what `take` did. A name can look free and still be
/// refused: Android doesn't let an app make a file its list of files has as another
/// app's, or as this one's from before it was installed again. The next number is
/// tried then, a few times, and at last a random name. `take` must never replace what's
/// there. In a folder that takes no files at all, the first refusal is the answer.
pub(crate) fn at_free_name<T>(
    dir: &Path,
    name: &str,
    take: impl FnMut(&Path) -> std::io::Result<T>,
) -> std::io::Result<(PathBuf, T)> {
    at_free_name_from(dir, name, &mut 1, take)
}

/// [`at_free_name`] from number `next` on (1 is `name` itself), which becomes the one
/// after what was taken. For many files of one name, which would each look through
/// all the numbers the ones before them took.
pub(super) fn at_free_name_from<T>(
    dir: &Path,
    name: &str,
    next: &mut u32,
    mut take: impl FnMut(&Path) -> std::io::Result<T>,
) -> std::io::Result<(PathBuf, T)> {
    use std::io::ErrorKind;
    let mut from = *next;
    let mut refused = 0;
    let mut folder_works = false;
    loop {
        let (path, number) = free_path_from(dir, name, from);
        let e = match take(&path) {
            Ok(taken) => {
                *next = number.unwrap_or(LAST_NUMBER) + 1;
                return Ok((path, taken));
            }
            Err(e) => e,
        };
        let Some(number) = number else { return Err(e) };
        match e.kind() {
            ErrorKind::AlreadyExists => {}
            ErrorKind::PermissionDenied if folder_works || takes_a_file(dir) => folder_works = true,
            _ => return Err(e),
        }
        refused += 1;
        from = if refused < MAX_REFUSED { number + 1 } else { LAST_NUMBER + 1 };
    }
}

pub(crate) fn new_id() -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    (0..24).map(|_| ALPHABET[rand::random_range(0..ALPHABET.len())] as char).collect()
}

/// Starts the ID of a transfer another app on the sending phone started
/// (`docs/protocol/files.md`). In the ID, so it also holds for a queued one.
const FROM_APP: &str = "app_";

/// Whether transfer `id` came from another app on the sending device, whose
/// user may not have picked these files: saved like any, but not put on the
/// clipboard.
pub fn is_from_app(id: &str) -> bool {
    id.starts_with(FROM_APP)
}

pub(crate) fn cleanup_staging_id(shared: &Shared, id: &str) {
    shared.open_sources.close(id);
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
    /// One for a PC's photo backup, which the phone shows as a whole.
    backup: bool,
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
            backup: false,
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
        Reporter {
            shared,
            transfer,
            last: now,
            last_queue: now,
            cumulative_sizes,
            update_queue: true,
            backup: false,
        }
    }

    fn tell(&self) {
        let t = &self.transfer;
        self.shared.emit(if self.backup {
            NodeEvent::PhotoBackupSending {
                device: t.device,
                sent: t.done,
                total: t.total,
                over: t.state.is_finished(),
            }
        } else {
            NodeEvent::Transfer(t.clone())
        });
    }

    fn files_completed(&self, done: u64) -> u32 {
        u32::try_from(self.cumulative_sizes.iter().filter(|&&end| done >= end).count()).unwrap_or(u32::MAX)
    }

    fn set(&mut self, state: TransferState) {
        self.transfer.state = state;
        self.tell();
        self.last = Instant::now();
    }

    /// Shows a send paused, at what the receiver says it has once it said so
    /// ([`Shared::received_when_paused`] shows an answer that comes later).
    fn pause(&mut self) {
        self.take_received();
        self.set(TransferState::Paused);
        // It came between the two: that one found the transfer still running.
        if self.take_received() {
            self.set(TransferState::Paused);
        }
    }

    /// Counts from what the receiver said it has, if it did; whether that changed anything.
    fn take_received(&mut self) -> bool {
        let Some(have) = self.shared.take_received(&self.transfer.id) else { return false };
        let have = have.min(self.transfer.total);
        std::mem::replace(&mut self.transfer.done, have) != have
    }

    fn progress(&mut self, done: u64) {
        let advanced = done > self.transfer.done;
        self.transfer.done = done;
        if advanced && self.last.elapsed() >= PROGRESS_EVERY {
            if self.update_queue && self.last_queue.elapsed() >= QUEUE_PROGRESS_EVERY {
                let files_done = self.files_completed(done);
                // No `QueueChanged`: an app would read every file of every queued send again
                // each second, for what the transfer below tells it.
                let _ = self.shared.store.update_queue_progress(&self.transfer.id, done, files_done);
                self.last_queue = Instant::now();
            }
            self.tell();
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
        map.retain(|_, t| now.duration_since(*t) < MARKED_FOR);
        map.insert((peer, transfer_id.to_owned()), now);
    }
    if shared.store.update_transfer_kind(&peer, transfer_id, crate::TimelineKind::Photo).unwrap_or(false) {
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
        && shared.store.update_transfer_kind(&peer, transfer_id, crate::TimelineKind::Photo).unwrap_or(false)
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
        map.retain(|_, t| now.duration_since(*t) < MARKED_FOR);
        map.insert((peer, transfer_id.to_owned()), now);
    }
    if shared.store.delete_transfer_entry(&peer, transfer_id).unwrap_or(false) {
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
        map.retain(|_, t| now.duration_since(*t) < MARKED_FOR);
        map.remove(&(peer, transfer_id.to_owned())).is_some()
    })
}

pub(crate) fn take_photo_transfer(peer: DeviceId, transfer_id: &str) -> bool {
    let now = Instant::now();
    PHOTO_TRANSFERS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().is_some_and(|map| {
        map.retain(|_, t| now.duration_since(*t) < MARKED_FOR);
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

mod open;
pub(crate) mod own_file;
mod recv;
mod send;
mod speed;
mod staging;

pub(crate) use open::*;
pub(crate) use recv::*;
pub(crate) use send::*;
pub use staging::*;

#[cfg(test)]
mod tests;
