// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TransferDirection {
    Outgoing,
    Incoming,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum TransferStatus {
    /// Incoming transfer waiting for the user to accept or decline (LocalSend).
    Requested,
    /// Waiting for the other device (to connect, or to continue).
    Waiting,
    Running,
    /// Manually paused by either side; partial files are kept on the receiver.
    Paused,
    /// `saved`: where received files are, one path per item in `names`:
    /// each file, and each sent folder (empty when
    /// sending).
    Done {
        saved: Vec<String>,
    },
    /// `reason`: "denied", "unreachable", "noSpace", "interrupted", "integrity"
    /// or "other".
    Failed {
        reason: String,
    },
    Cancelled,
}

/// A timestamped marker within a voice recording (docs/protocol/recorder.md).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RecordingMarker {
    pub at_ms: u64,
    pub label: Option<String>,
}

/// A file transfer (docs/protocol/files.md).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct Transfer {
    pub id: String,
    /// The other device.
    pub device_id: String,
    pub direction: TransferDirection,
    /// What was sent: file and folder names, in order.
    pub names: Vec<String>,
    /// How many files that is (folders' files included).
    pub files: u32,
    pub total: u64,
    pub done: u64,
    pub status: TransferStatus,
    /// True when this transfer is a voice recording from the phone's recorder.
    pub recording: bool,
    /// Markers captured during the recording.
    pub markers: Vec<RecordingMarker>,
    /// True when the sender handed off a single document that should open with
    /// the default app once it arrives (`docs/protocol/files.md`).
    pub open_on_arrival: bool,
    /// True when the sender wants the receiver to open the system Share sheet
    /// once the files arrive (`docs/protocol/files.md`).
    pub share_on_arrival: bool,
    /// While this phone still reads the files to check them, before the first
    /// byte goes: how many bytes it has read (the status is `Waiting`).
    #[uniffi(default = None)]
    pub reading: Option<u64>,
}

/// Never prints file names (protocol v0 §11).
impl std::fmt::Debug for Transfer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Transfer").field("id", &self.id).field("status", &self.status).finish_non_exhaustive()
    }
}

/// A file to send.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FileToSend {
    /// An open, readable descriptor (Android: from a content URI). The core
    /// takes ownership and closes it.
    Fd {
        name: String,
        fd: i32,
        /// The folder it's in, when sending a folder: `/`-separated names,
        /// starting with the folder's own (`Trip/Day 1`).
        folder: Option<String>,
    },
    Path {
        name: String,
        path: String,
        folder: Option<String>,
    },
    /// A platform content URI (Android `content://` with a persisted read
    /// permission), opened on demand via `Platform::open_uri` at send time so
    /// the core does not copy it into `queue_staging`.
    Uri {
        name: String,
        uri: String,
        folder: Option<String>,
    },
}

/// Play on phone: a video file a PC offers for the phone to play itself
/// (`docs/protocol/media.md` §4), read with `watch_file_read`.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct WatchFileOffer {
    /// Its file name, for the player to tell the format by.
    pub name: String,
    pub size: u64,
    /// Where the PC had got to, milliseconds.
    pub position_ms: u64,
}

/// Bytes of an offered file (`watch_file_read`), and the file's size.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WatchFileChunk {
    pub size: u64,
    pub data: Vec<u8>,
}

/// One file or folder returned by `list_remote_storage` (`storage.list`).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct RemoteStorageEntry {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub size: u64,
    pub modified: i64,
}

/// One tile on a PC's Deck (`docs/protocol/deck.md`).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct DeckTile {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub color: String,
    pub kind: String,
    /// The picture shown instead of the icon (#490), by ID: read it with
    /// `deck_image` once the phone has it.
    pub image: Option<String>,
    #[uniffi(default = false)]
    pub needs_commands: bool,
}

impl std::fmt::Debug for DeckTile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckTile")
            .field("id", &self.id)
            .field("icon", &self.icon)
            .field("color", &self.color)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl From<core::DeckTile> for DeckTile {
    fn from(t: core::DeckTile) -> Self {
        DeckTile {
            id: t.id,
            label: t.label,
            icon: t.icon,
            color: t.color,
            kind: t.kind,
            image: t.image,
            needs_commands: t.needs_commands,
        }
    }
}

/// One page of tiles on a PC's Deck (`docs/protocol/deck.md`).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct DeckPage {
    pub id: String,
    pub name: String,
    pub tiles: Vec<DeckTile>,
}

impl std::fmt::Debug for DeckPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckPage")
            .field("id", &self.id)
            .field("tiles", &self.tiles.len())
            .finish_non_exhaustive()
    }
}

impl From<core::DeckPage> for DeckPage {
    fn from(p: core::DeckPage) -> Self {
        DeckPage { id: p.id, name: p.name, tiles: p.tiles.into_iter().map(Into::into).collect() }
    }
}

/// A PC's Deck layout (`docs/protocol/deck.md`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DeckLayout {
    pub pages: Vec<DeckPage>,
}

impl From<core::DeckLayout> for DeckLayout {
    fn from(l: core::DeckLayout) -> Self {
        DeckLayout { pages: l.pages.into_iter().map(Into::into).collect() }
    }
}

/// Live PC state reflected on Deck tiles (`docs/protocol/deck.md`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DeckState {
    pub playing: bool,
    pub volume: u8,
    pub muted: bool,
    pub mic_muted: Option<bool>,
    pub output_devices: Vec<AudioOutputDevice>,
    /// The `toggle` tiles that are on, by ID (#640).
    pub toggles_on: Vec<String>,
    /// Whether the PC's Wi-Fi is on; `None` when it has none or can't tell (#636).
    pub wifi: Option<bool>,
    /// Whether the PC's Bluetooth is on; `None` when it has none or can't tell (#636).
    pub bluetooth: Option<bool>,
    /// Whether the PC's session is locked; `None` when the PC can't tell (#1341).
    pub locked: Option<bool>,
}

impl From<core::DeckState> for DeckState {
    fn from(s: core::DeckState) -> Self {
        DeckState {
            playing: s.playing,
            volume: s.volume,
            muted: s.muted,
            mic_muted: s.mic_muted,
            output_devices: s.output_devices.into_iter().map(Into::into).collect(),
            toggles_on: s.toggles_on,
            wifi: s.wifi,
            bluetooth: s.bluetooth,
            locked: s.locked,
        }
    }
}

/// One file or folder in a phone directory listing (`docs/protocol/storage.md`).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct StorageEntry {
    pub name: String,
    pub size: u64,
    /// Unix milliseconds.
    pub modified: i64,
    pub is_dir: bool,
}

/// An opened file on this phone ready for ranged reading (`storage.read`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StorageReadFile {
    pub source: FileToSend,
    pub size: u64,
    /// Unix milliseconds.
    pub modified: i64,
}

/// How much room one of this phone's storages has, in bytes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StorageSpace {
    pub free: u64,
    pub total: u64,
}

/// Result of writing a file into this phone's storage (`storage.write`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StorageWriteDone {
    pub size: u64,
    /// Unix milliseconds: the date the file has now, which can differ from
    /// the one asked for. The PC compares it with what the phone lists later.
    pub modified: i64,
}

/// Summary of locally stored history and cache counts for Privacy & Data settings.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DataRetentionCounts {
    pub clipboard_items: u32,
    pub clipboard_bytes: u64,
    pub timeline_items: u32,
    pub timeline_retention_days: u32,
    pub chat_threads: u32,
    pub chat_messages: u32,
    pub received_file_records: u32,
}

impl From<core::DataRetentionCounts> for DataRetentionCounts {
    fn from(c: core::DataRetentionCounts) -> Self {
        DataRetentionCounts {
            clipboard_items: c.clipboard_items,
            clipboard_bytes: c.clipboard_bytes,
            timeline_items: c.timeline_items,
            timeline_retention_days: c.timeline_retention_days,
            chat_threads: c.chat_threads,
            chat_messages: c.chat_messages,
            received_file_records: c.received_file_records,
        }
    }
}

/// Kind of item in the persistent outgoing send queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiQueueKind {
    Files,
    Folder,
    Clipboard,
    ClipboardImage,
    Link,
    HandoffDocument,
    Recording,
    TaskNotify,
    CameraRequest,
}

impl From<core::QueueKind> for FfiQueueKind {
    fn from(k: core::QueueKind) -> Self {
        match k {
            core::QueueKind::Files => FfiQueueKind::Files,
            core::QueueKind::Folder => FfiQueueKind::Folder,
            core::QueueKind::Clipboard => FfiQueueKind::Clipboard,
            core::QueueKind::ClipboardImage => FfiQueueKind::ClipboardImage,
            core::QueueKind::Link => FfiQueueKind::Link,
            core::QueueKind::HandoffDocument => FfiQueueKind::HandoffDocument,
            core::QueueKind::Recording => FfiQueueKind::Recording,
            core::QueueKind::TaskNotify => FfiQueueKind::TaskNotify,
            core::QueueKind::CameraRequest => FfiQueueKind::CameraRequest,
        }
    }
}

/// Lifecycle state of an item in the persistent outgoing send queue.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiQueueStatus {
    Waiting,
    Sending,
    Failed { why: FfiNotSent },
    Expired { why: FfiNotSent },
}

/// Why an item of the send queue wasn't sent ([`core::NotSent`]).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiNotSent {
    Refused,
    SharingOff,
    Unreachable,
    PeerFull,
    Interrupted,
    Damaged,
    FileGone { name: String },
    FileChanged { name: String },
    FileUnreadable { name: String },
    FilesUnreadable,
    ShareAgain,
    NoRoomToKeep,
    NoAnswer,
    GaveUp,
    PausedOlder,
    ExpiredRequest,
    ExpiredDay,
    ExpiredWeek,
    ExpiredTwoWeeks,
    Failed,
}

impl From<core::NotSent> for FfiNotSent {
    fn from(why: core::NotSent) -> Self {
        match why {
            core::NotSent::Refused => FfiNotSent::Refused,
            core::NotSent::SharingOff => FfiNotSent::SharingOff,
            core::NotSent::Unreachable => FfiNotSent::Unreachable,
            core::NotSent::PeerFull => FfiNotSent::PeerFull,
            core::NotSent::Interrupted => FfiNotSent::Interrupted,
            core::NotSent::Damaged => FfiNotSent::Damaged,
            core::NotSent::FileGone { name } => FfiNotSent::FileGone { name },
            core::NotSent::FileChanged { name } => FfiNotSent::FileChanged { name },
            core::NotSent::FileUnreadable { name } => FfiNotSent::FileUnreadable { name },
            core::NotSent::FilesUnreadable => FfiNotSent::FilesUnreadable,
            core::NotSent::ShareAgain => FfiNotSent::ShareAgain,
            core::NotSent::NoRoomToKeep => FfiNotSent::NoRoomToKeep,
            core::NotSent::NoAnswer => FfiNotSent::NoAnswer,
            core::NotSent::GaveUp => FfiNotSent::GaveUp,
            core::NotSent::PausedOlder => FfiNotSent::PausedOlder,
            core::NotSent::ExpiredRequest => FfiNotSent::ExpiredRequest,
            core::NotSent::ExpiredDay => FfiNotSent::ExpiredDay,
            core::NotSent::ExpiredWeek => FfiNotSent::ExpiredWeek,
            core::NotSent::ExpiredTwoWeeks => FfiNotSent::ExpiredTwoWeeks,
            core::NotSent::Failed => FfiNotSent::Failed,
        }
    }
}

impl From<core::QueueStatus> for FfiQueueStatus {
    fn from(s: core::QueueStatus) -> Self {
        match s {
            core::QueueStatus::Waiting => FfiQueueStatus::Waiting,
            core::QueueStatus::Sending => FfiQueueStatus::Sending,
            core::QueueStatus::Failed { why } => FfiQueueStatus::Failed { why: why.into() },
            core::QueueStatus::Expired { why } => FfiQueueStatus::Expired { why: why.into() },
        }
    }
}

/// Source or staged file metadata for a queued file, folder, handoff, or recording item.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiQueueFile {
    pub path: String,
    pub uri: Option<String>,
    pub name: String,
    pub folder: Option<String>,
    pub size: u64,
    pub mtime_ms: i64,
    pub staged: bool,
}

impl From<core::QueuedFileSpec> for FfiQueueFile {
    fn from(f: core::QueuedFileSpec) -> Self {
        FfiQueueFile {
            path: f.path.to_string_lossy().into_owned(),
            uri: f.uri,
            name: f.name,
            folder: f.folder,
            size: f.size,
            mtime_ms: f.mtime_ms,
            staged: f.staged,
        }
    }
}

/// One item in the persistent outgoing send queue.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiQueueItem {
    pub id: String,
    pub seq: i64,
    pub device_id: String,
    pub device_name: String,
    pub kind: FfiQueueKind,
    pub status: FfiQueueStatus,
    pub created_at: i64,
    pub expires_at: i64,
    pub attempts: u32,
    pub title: String,
    pub detail: String,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub files_total: u32,
    pub files_done: u32,
    pub files: Vec<FfiQueueFile>,
    /// Sending its files began at least once: they can only be cancelled together.
    #[uniffi(default = false)]
    pub started: bool,
}

impl From<core::QueueItem> for FfiQueueItem {
    fn from(i: core::QueueItem) -> Self {
        FfiQueueItem {
            id: i.id,
            seq: i.seq,
            device_id: i.peer.to_string(),
            device_name: i.peer_name,
            kind: i.kind.into(),
            status: i.status.into(),
            created_at: i.created_at,
            expires_at: i.expires_at,
            attempts: i.attempts,
            title: i.title,
            detail: i.detail,
            bytes_total: i.bytes_total,
            bytes_done: i.bytes_done,
            files_total: i.files_total,
            files_done: i.files_done,
            files: i.files.into_iter().map(Into::into).collect(),
            started: i.started,
        }
    }
}
