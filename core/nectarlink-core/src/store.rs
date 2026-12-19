// SPDX-License-Identifier: MPL-2.0
//! SQLite storage: the trust store of paired devices, their last known
//! addresses and capabilities, and per-device settings.

use std::{
    collections::{BTreeSet, HashMap},
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
};

use nectarlink_protocol::{
    DeviceId,
    messages::{DeviceInfo, DeviceKind, Notification, PcWakeInfo, PowerLevel, ScreenShape},
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    CameraCaptureMode, Error, QueueFullError, QueueFullKind, RecordingMarker, Result, TaskNotify,
    timeline::{
        DEFAULT_TIMELINE_PAGE_LIMIT, MAX_TIMELINE_PAGE_LIMIT, NewTimelineEntry, TimelineEntry, TimelineKind,
        TimelinePage, TimelineQuery, TimelineRetention,
    },
};

const FILE_NAME: &str = "nectarlink.db";

/// Maximum active (`Waiting` + `Sending`) items in `send_queue` across all peers.
pub const MAX_QUEUE_ACTIVE_ITEMS: usize = 200;
/// Maximum bytes NectarLink holds copies of for active (`Waiting` + `Sending`) queue items (10 GiB):
/// files copied into `queue_staging` (shared from a content URI or file descriptor) and clipboard
/// images. A file sent from its path is read from where it is, takes no space, and isn't counted,
/// so one file can be any size.
pub const MAX_QUEUE_ACTIVE_BYTES: u64 = 10 * 1024 * 1024 * 1024;
/// Maximum size in bytes of a single queued clipboard image (`payload_blob`) (50 MiB).
pub const MAX_QUEUE_CLIPBOARD_IMAGE_BYTES: usize = 50 * 1024 * 1024;
/// How long cancelled transfer IDs are remembered on disk so a reconnect or
/// restart never revives a cancelled transfer (30 days; queued file sends expire
/// after 7 days and partial downloads after 1 hour).
pub const CANCELLED_TRANSFER_RETENTION_SECS: i64 = 30 * 24 * 60 * 60;
/// Cap on persisted cancelled transfer records to keep the table bounded.
const MAX_CANCELLED_TRANSFERS: usize = 4096;

/// How long clipboard items keep trying to send to offline devices (#1300).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfflineClipboardExpiry {
    /// Do not queue clipboard items for offline devices.
    Never,
    /// Keep trying for this many milliseconds, then drop expired items.
    ExpireAfterMs(i64),
    /// Keep trying until the device reconnects and receives the item.
    UntilSent,
}

impl OfflineClipboardExpiry {
    /// Default retention matching the original 24-hour clipboard queue TTL.
    pub const DEFAULT_MS: i64 = 24 * 60 * 60 * 1000;

    #[must_use]
    pub const fn to_atomic(self) -> i64 {
        match self {
            OfflineClipboardExpiry::Never => -1,
            OfflineClipboardExpiry::UntilSent => 0,
            OfflineClipboardExpiry::ExpireAfterMs(ms) if ms > 0 => ms,
            OfflineClipboardExpiry::ExpireAfterMs(_) => Self::DEFAULT_MS,
        }
    }

    #[must_use]
    pub const fn from_atomic(raw: i64) -> Self {
        if raw < 0 {
            OfflineClipboardExpiry::Never
        } else if raw == 0 {
            OfflineClipboardExpiry::UntilSent
        } else {
            OfflineClipboardExpiry::ExpireAfterMs(raw)
        }
    }

    /// Computes the `expires_at` timestamp (`0` = never expires) for an item
    /// created at `created_at_ms`, or `None` when offline queueing is off.
    #[must_use]
    pub const fn expires_at(self, created_at_ms: i64) -> Option<i64> {
        match self {
            OfflineClipboardExpiry::Never => None,
            OfflineClipboardExpiry::UntilSent => Some(0),
            OfflineClipboardExpiry::ExpireAfterMs(ms) => Some(created_at_ms.saturating_add(ms)),
        }
    }

    /// Whether a stored `expires_at` timestamp has passed at `now_ms`.
    /// `0` means "until sent" and never expires.
    #[must_use]
    pub const fn is_expired(expires_at: i64, now_ms: i64) -> bool {
        expires_at > 0 && expires_at <= now_ms
    }
}

impl Default for OfflineClipboardExpiry {
    fn default() -> Self {
        OfflineClipboardExpiry::ExpireAfterMs(Self::DEFAULT_MS)
    }
}

/// Returns a file's modification time in Unix milliseconds (or `0` if unavailable).
#[must_use]
pub fn file_mtime_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// Kind of outgoing action stored in the persistent send queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueueKind {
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

impl QueueKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            QueueKind::Files => "files",
            QueueKind::Folder => "folder",
            QueueKind::Clipboard => "clipboard",
            QueueKind::ClipboardImage => "clipboard_image",
            QueueKind::Link => "link",
            QueueKind::HandoffDocument => "handoff_document",
            QueueKind::Recording => "recording",
            QueueKind::TaskNotify => "task_notify",
            QueueKind::CameraRequest => "camera_request",
        }
    }

    #[must_use]
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s {
            "files" => Some(QueueKind::Files),
            "folder" => Some(QueueKind::Folder),
            "clipboard" => Some(QueueKind::Clipboard),
            "clipboard_image" => Some(QueueKind::ClipboardImage),
            "link" => Some(QueueKind::Link),
            "handoff_document" => Some(QueueKind::HandoffDocument),
            "recording" => Some(QueueKind::Recording),
            "task_notify" => Some(QueueKind::TaskNotify),
            "camera_request" => Some(QueueKind::CameraRequest),
            _ => None,
        }
    }

    /// Per-type time-to-live in milliseconds (`task-queue.md` §4).
    #[must_use]
    pub const fn ttl_ms(self) -> i64 {
        match self {
            QueueKind::CameraRequest => 2 * 60 * 1000,
            QueueKind::Link | QueueKind::Clipboard | QueueKind::ClipboardImage | QueueKind::TaskNotify => {
                24 * 60 * 60 * 1000
            }
            QueueKind::Files | QueueKind::Folder | QueueKind::HandoffDocument | QueueKind::Recording => {
                7 * 24 * 60 * 60 * 1000
            }
        }
    }

    /// Human-readable expiry message when an item exceeds its TTL.
    #[must_use]
    pub const fn expiry_error_message(self) -> &'static str {
        match self {
            QueueKind::CameraRequest => "Expired (camera requests expire after 2 minutes)",
            QueueKind::Link | QueueKind::Clipboard | QueueKind::ClipboardImage | QueueKind::TaskNotify => {
                "Expired (waited more than 24 hours)"
            }
            QueueKind::Files | QueueKind::Folder | QueueKind::HandoffDocument | QueueKind::Recording => {
                "Expired (waited more than 7 days)"
            }
        }
    }

    #[must_use]
    pub const fn is_clipboard(self) -> bool {
        matches!(self, QueueKind::Clipboard | QueueKind::ClipboardImage)
    }

    /// What this kind holds is the user's own content rather than a reference
    /// to a file, so it's sealed in the database and gone when it expires.
    #[must_use]
    pub const fn is_sealed(self) -> bool {
        matches!(
            self,
            QueueKind::Clipboard | QueueKind::ClipboardImage | QueueKind::Link | QueueKind::TaskNotify
        )
    }

    #[must_use]
    pub const fn is_file_based(self) -> bool {
        matches!(
            self,
            QueueKind::Files | QueueKind::Folder | QueueKind::HandoffDocument | QueueKind::Recording
        )
    }

    /// Which of a device's two lanes this kind waits in.
    #[must_use]
    pub(crate) const fn lane(self) -> QueueLane {
        if self.is_file_based() { QueueLane::Files } else { QueueLane::Messages }
    }
}

/// A device's queue drains in two lanes, each in the order it was queued:
/// files one after another, and the small things (clipboard, links, alerts,
/// camera requests) alongside them, so a copied text never waits behind a
/// large file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum QueueLane {
    Files,
    Messages,
}

impl QueueLane {
    /// An SQL condition on `kind` that holds for this lane's items (a test
    /// keeps it in step with [`QueueKind::is_file_based`]).
    const fn kind_sql(self) -> &'static str {
        match self {
            QueueLane::Files => "kind IN ('files', 'folder', 'handoff_document', 'recording')",
            QueueLane::Messages => "kind NOT IN ('files', 'folder', 'handoff_document', 'recording')",
        }
    }
}

/// On-disk file reference and integrity snapshot for a queued file transfer.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct QueuedFileSpec {
    /// Absolute path on disk (or staged path under `<data_dir>/queue_staging/<id>/` when `staged == true`).
    /// Empty when `uri` is `Some(...)`.
    pub path: PathBuf,
    /// Platform content URI (e.g. Android `content://` with a persisted read
    /// permission), opened on demand via [`crate::Platform::open_uri`] so the
    /// file is read directly at send time without copying it into `queue_staging`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// Sanitized file name sent to the peer.
    pub name: String,
    /// Relative folder path inside a folder transfer (`None` for flat files).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// File size in bytes recorded at enqueue time.
    pub size: u64,
    /// Last-modified timestamp (Unix ms) recorded at enqueue time.
    pub mtime_ms: i64,
    /// `true` if the file was copied into `<data_dir>/queue_staging/<id>/` from an ephemeral FD/URI.
    #[serde(default)]
    pub staged: bool,
    /// BLAKE3 digest (hex) of a staged copy, taken while it was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blake3: Option<String>,
}

impl QueuedFileSpec {
    /// Verifies that the file still exists on disk and has the exact same `size` and `mtime_ms`
    /// recorded when it was enqueued.
    pub fn verify_integrity(&self) -> std::result::Result<(), String> {
        let meta = std::fs::metadata(&self.path)
            .map_err(|_| format!("File was deleted before sending: {}", self.name))?;
        if meta.len() != self.size || file_mtime_ms(&meta) != self.mtime_ms {
            return Err(format!("File was modified before sending: {}", self.name));
        }
        Ok(())
    }

    /// Like [`verify_integrity`](Self::verify_integrity), also supporting
    /// by-reference platform URIs (`self.uri`) opened through `platform`.
    pub fn verify_integrity_with(&self, platform: &dyn crate::Platform) -> std::result::Result<(), String> {
        if let Some(uri) = self.uri.as_deref() {
            let file = platform
                .open_uri(uri)
                .map_err(|_| format!("File was deleted before sending: {}", self.name))?;
            let meta = file.metadata().map_err(|_| format!("Cannot read source file: {}", self.name))?;
            if meta.len() != self.size || file_mtime_ms(&meta) != self.mtime_ms {
                return Err(format!("File was modified before sending: {}", self.name));
            }
            return Ok(());
        }
        self.verify_integrity()
    }
}

/// Typed payload persisted in `send_queue.payload_json`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum QueuePayload {
    Files {
        files: Vec<QueuedFileSpec>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        share_on_arrival: bool,
    },
    Folder {
        root_name: String,
        files: Vec<QueuedFileSpec>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        share_on_arrival: bool,
    },
    Clipboard {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        html: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rtf: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        skip_history: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        no_history: bool,
    },
    ClipboardImage {
        mime: String,
        width: u32,
        height: u32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        skip_history: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        no_history: bool,
    },
    Link {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    HandoffDocument {
        file: QueuedFileSpec,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position_json: Option<String>,
    },
    Recording {
        file: QueuedFileSpec,
        markers: Vec<RecordingMarker>,
    },
    TaskNotify {
        task: TaskNotify,
    },
    CameraRequest {
        request_id: String,
        mode: CameraCaptureMode,
    },
}

impl QueuePayload {
    pub(crate) fn share_on_arrival(&self) -> bool {
        matches!(
            self,
            Self::Files { share_on_arrival: true, .. } | Self::Folder { share_on_arrival: true, .. }
        )
    }

    /// The bytes NectarLink holds a copy of for this item, the only ones the
    /// queue's 10 GiB cap counts: files copied into `queue_staging` and a
    /// clipboard image's data. Files sent from their own path take no space.
    #[must_use]
    pub fn staged_bytes(&self, payload_blob: Option<&[u8]>) -> u64 {
        let staged = |files: &[QueuedFileSpec]| -> u64 {
            files.iter().filter(|f| f.staged).map(|f| f.size).fold(0, u64::saturating_add)
        };
        match self {
            QueuePayload::Files { files, .. } | QueuePayload::Folder { files, .. } => staged(files),
            QueuePayload::HandoffDocument { file, .. } | QueuePayload::Recording { file, .. } => {
                staged(std::slice::from_ref(file))
            }
            QueuePayload::ClipboardImage { .. } => payload_blob.map_or(0, |b| bytes_from_len(b.len())),
            _ => 0,
        }
    }

    #[must_use]
    pub const fn kind(&self) -> QueueKind {
        match self {
            QueuePayload::Files { .. } => QueueKind::Files,
            QueuePayload::Folder { .. } => QueueKind::Folder,
            QueuePayload::Clipboard { .. } => QueueKind::Clipboard,
            QueuePayload::ClipboardImage { .. } => QueueKind::ClipboardImage,
            QueuePayload::Link { .. } => QueueKind::Link,
            QueuePayload::HandoffDocument { .. } => QueueKind::HandoffDocument,
            QueuePayload::Recording { .. } => QueueKind::Recording,
            QueuePayload::TaskNotify { .. } => QueueKind::TaskNotify,
            QueuePayload::CameraRequest { .. } => QueueKind::CameraRequest,
        }
    }

    #[must_use]
    pub fn files_vec(&self) -> Vec<QueuedFileSpec> {
        match self {
            QueuePayload::Files { files, .. } | QueuePayload::Folder { files, .. } => files.clone(),
            QueuePayload::HandoffDocument { file, .. } | QueuePayload::Recording { file, .. } => {
                vec![file.clone()]
            }
            _ => Vec::new(),
        }
    }

    #[must_use]
    pub fn totals(&self, payload_blob: Option<&[u8]>) -> (u64, u32) {
        match self {
            QueuePayload::Files { files, .. } | QueuePayload::Folder { files, .. } => {
                let bytes = files.iter().map(|f| f.size).fold(0u64, u64::saturating_add);
                let count = u32::try_from(files.len()).unwrap_or(u32::MAX);
                (bytes, count)
            }
            QueuePayload::HandoffDocument { file, .. } | QueuePayload::Recording { file, .. } => {
                (file.size, 1)
            }
            QueuePayload::ClipboardImage { .. } => (payload_blob.map_or(0, |b| b.len() as u64), 0),
            _ => (0, 0),
        }
    }

    #[must_use]
    /// What the database shows for this item: for sealed kinds a label that
    /// says nothing about the content, and otherwise [`Self::title_and_detail`].
    fn stored_title_and_detail(&self) -> (String, String) {
        match self {
            QueuePayload::Clipboard { .. } => ("Copied text".into(), "Clipboard text".into()),
            QueuePayload::ClipboardImage { .. } => ("Copied image".into(), "Clipboard image".into()),
            QueuePayload::Link { .. } => ("Link".into(), "Link".into()),
            QueuePayload::TaskNotify { .. } => ("Task".into(), "Task".into()),
            _ => self.title_and_detail(),
        }
    }

    pub fn title_and_detail(&self) -> (String, String) {
        match self {
            QueuePayload::Files { files, .. } => {
                let title = match files.len() {
                    0 => "Files".into(),
                    1 => files[0].name.clone(),
                    n => format!("{} (+{} more)", files[0].name, n - 1),
                };
                let detail = match files.len() {
                    1 => "1 file".into(),
                    n => format!("{n} files"),
                };
                (title, detail)
            }
            QueuePayload::Folder { root_name, files, .. } => {
                let title = if root_name.trim().is_empty() {
                    files
                        .first()
                        .and_then(|f| f.folder.as_deref())
                        .and_then(|f| f.split('/').find(|s| !s.is_empty()))
                        .unwrap_or("Folder")
                        .to_owned()
                } else {
                    root_name.clone()
                };
                let detail = match files.len() {
                    1 => "Folder · 1 file".into(),
                    n => format!("Folder · {n} files"),
                };
                (title, detail)
            }
            QueuePayload::Clipboard { text, .. } => {
                let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
                let title = if collapsed.chars().count() > 80 {
                    let prefix: String = collapsed.chars().take(79).collect();
                    format!("{prefix}…")
                } else if collapsed.is_empty() {
                    "Copied text".into()
                } else {
                    collapsed
                };
                (title, "Clipboard text".into())
            }
            QueuePayload::ClipboardImage { mime, width, height, .. } => {
                let detail = if *width > 0 && *height > 0 {
                    format!("{mime} · {width}×{height}")
                } else {
                    mime.clone()
                };
                ("Copied image".into(), detail)
            }
            QueuePayload::Link { url, title } => {
                let display_title = title
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(url.as_str())
                    .to_owned();
                (display_title, url.clone())
            }
            QueuePayload::HandoffDocument { file, .. } => (file.name.clone(), "Document handoff".into()),
            QueuePayload::Recording { file, markers } => {
                let detail = match markers.len() {
                    0 => "Voice recording".into(),
                    1 => "Voice recording · 1 marker".into(),
                    n => format!("Voice recording · {n} markers"),
                };
                (file.name.clone(), detail)
            }
            QueuePayload::TaskNotify { task } => {
                let detail = if task.active { "Task started".into() } else { "Task finished".into() };
                (task.title.clone(), detail)
            }
            QueuePayload::CameraRequest { mode, .. } => {
                let title = match mode {
                    CameraCaptureMode::Photo => "Take photo with phone".into(),
                    CameraCaptureMode::Scan => "Scan document with phone".into(),
                };
                (title, "Camera request".into())
            }
        }
    }
}

/// Lifecycle state of an item in the persistent send queue.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum QueueStatus {
    Waiting,
    Sending,
    Failed { error: String },
    Expired { error: String },
}

/// An item in the persistent outgoing send queue.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct QueueItem {
    pub id: String,
    pub seq: i64,
    pub peer: DeviceId,
    pub peer_name: String,
    pub kind: QueueKind,
    pub status: QueueStatus,
    pub created_at: i64,
    pub expires_at: i64,
    pub attempts: u32,
    pub title: String,
    pub detail: String,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub files_total: u32,
    pub files_done: u32,
    pub files: Vec<QueuedFileSpec>,
}

/// Retention window for persisted notification-backed chat threads (90 days).
pub const CHAT_RETENTION_SECS: i64 = 90 * 86_400;
/// Maximum persisted notification-backed chat threads per paired phone.
pub const MAX_CHAT_THREADS_PER_PEER: usize = 200;
/// Maximum persisted messages per notification-backed chat thread.
pub const MAX_CHAT_MESSAGES_PER_THREAD: usize = 200;

/// Deterministic thread ID for a notification-backed messaging conversation.
pub fn chat_thread_id(app: &str, title: &str) -> String {
    format!("chat:{}:{}", app.trim(), title.trim().to_lowercase())
}

/// A persisted conversation from a messaging app notification (`MessagingStyle`).
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChatThreadRecord {
    pub peer: DeviceId,
    pub thread_id: String,
    pub app: String,
    pub app_name: String,
    pub notification_key: String,
    pub reply_action_id: Option<String>,
    pub title: String,
    pub is_group: bool,
    pub snippet: String,
    pub last_sender: Option<String>,
    pub updated_ms: i64,
    pub unread: u32,
    pub active: bool,
    pub avatar: Option<Vec<u8>>,
    pub app_icon: Option<Vec<u8>>,
}

/// Never prints conversation titles, snippets, or sender names (protocol v0 §11).
impl std::fmt::Debug for ChatThreadRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatThreadRecord")
            .field("peer", &self.peer)
            .field("thread_id", &self.thread_id)
            .field("app", &self.app)
            .field("is_group", &self.is_group)
            .field("updated_ms", &self.updated_ms)
            .field("unread", &self.unread)
            .field("active", &self.active)
            .finish_non_exhaustive()
    }
}

impl ChatThreadRecord {
    /// Whether this conversation's latest notification is still active and has
    /// an inline reply action.
    pub fn can_reply(&self) -> bool {
        self.active && self.reply_action_id.is_some()
    }
}

/// One persisted message inside a [`ChatThreadRecord`].
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChatMessageRecord {
    pub id: i64,
    pub peer: DeviceId,
    pub thread_id: String,
    pub sender: Option<String>,
    pub text: String,
    pub time_ms: i64,
    pub self_sent: bool,
    pub avatar: Option<Vec<u8>>,
}

/// Never prints message text or sender names (protocol v0 §11).
impl std::fmt::Debug for ChatMessageRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatMessageRecord")
            .field("id", &self.id)
            .field("peer", &self.peer)
            .field("thread_id", &self.thread_id)
            .field("time_ms", &self.time_ms)
            .field("self_sent", &self.self_sent)
            .finish_non_exhaustive()
    }
}

/// Where [`Store::notify_hidden`] keeps a PC's hidden apps.
fn notify_hidden_key(peer: &DeviceId) -> String {
    format!("notify_hidden:{peer}")
}

/// Phone side: the beacon secret a PC gave (`crate::beacon`).
fn beacon_key_key(peer: &DeviceId) -> String {
    format!("beacon_key:{peer}")
}

/// PC side: this PC's own beacon secret.
const OWN_BEACON_KEY: &str = "beacon_key";

/// Schema migrations, applied in order. Index + 1 is the schema version.
const MIGRATIONS: &[&str] = &[
    // v1: trust store
    "CREATE TABLE peers (
        id          BLOB PRIMARY KEY NOT NULL CHECK (length(id) = 32),
        name        TEXT NOT NULL,
        kind        TEXT NOT NULL,
        os          TEXT NOT NULL,
        os_ver      TEXT NOT NULL,
        model       TEXT,
        accent      INTEGER,
        paired_at   INTEGER NOT NULL,
        last_seen   INTEGER,
        last_addrs  TEXT NOT NULL DEFAULT ''
    ) STRICT;",
    // v2: last known capabilities and power level (for the capability matrix
    // while a device is offline), and per-device toggles.
    "ALTER TABLE peers ADD COLUMN caps TEXT NOT NULL DEFAULT '';
     ALTER TABLE peers ADD COLUMN power TEXT NOT NULL DEFAULT 'basic';
     CREATE TABLE peer_toggles (
        peer        BLOB NOT NULL REFERENCES peers(id) ON DELETE CASCADE,
        toggle      TEXT NOT NULL,
        enabled     INTEGER NOT NULL CHECK (enabled IN (0, 1)),
        PRIMARY KEY (peer, toggle)
     ) STRICT;",
    // v3: Wake-on-LAN adapter MAC and subnet broadcast addresses per paired PC.
    "ALTER TABLE peers ADD COLUMN wake_info TEXT NOT NULL DEFAULT '';",
    // v4: measured phone/tablet front-screen geometry (`DeviceInfo.screen`).
    "ALTER TABLE peers ADD COLUMN screen TEXT NOT NULL DEFAULT '';",
    // v5: local timeline of items shared between devices (files/folders, clips
    // linked by ID without content duplication, links, saved photos, voice
    // recordings, and mirroring/webcam sessions) and key-value settings.
    "CREATE TABLE timeline (
        id            INTEGER PRIMARY KEY AUTOINCREMENT,
        kind          TEXT NOT NULL,
        device_id     BLOB NOT NULL CHECK (length(device_id) = 32),
        device_name   TEXT NOT NULL,
        incoming      INTEGER NOT NULL CHECK (incoming IN (0, 1)),
        timestamp     INTEGER NOT NULL,
        title         TEXT NOT NULL DEFAULT '',
        detail        TEXT NOT NULL DEFAULT '',
        target        TEXT NOT NULL DEFAULT '',
        size_bytes    INTEGER NOT NULL DEFAULT 0,
        duration_secs INTEGER NOT NULL DEFAULT 0,
        ref_id        TEXT
     ) STRICT;
     CREATE INDEX idx_timeline_time ON timeline(timestamp DESC, id DESC);
     CREATE INDEX idx_timeline_ref ON timeline(ref_id) WHERE ref_id IS NOT NULL;
     CREATE TABLE meta (
        key           TEXT PRIMARY KEY NOT NULL,
        value         TEXT NOT NULL
     ) STRICT;",
    // v6: unified conversations persisted from MessagingStyle notifications.
    "CREATE TABLE IF NOT EXISTS chat_threads (
        peer             TEXT NOT NULL,
        thread_id        TEXT NOT NULL,
        app              TEXT NOT NULL,
        app_name         TEXT NOT NULL,
        notification_key TEXT NOT NULL,
        reply_action_id  TEXT,
        title            TEXT NOT NULL,
        is_group         INTEGER NOT NULL DEFAULT 0,
        snippet          TEXT NOT NULL DEFAULT '',
        last_sender      TEXT,
        updated_ms       INTEGER NOT NULL,
        unread           INTEGER NOT NULL DEFAULT 0,
        active           INTEGER NOT NULL DEFAULT 1,
        avatar           BLOB,
        app_icon         BLOB,
        PRIMARY KEY (peer, thread_id)
    );
    CREATE INDEX IF NOT EXISTS idx_chat_threads_peer_updated
        ON chat_threads (peer, updated_ms DESC);

    CREATE TABLE IF NOT EXISTS chat_messages (
        id         INTEGER PRIMARY KEY AUTOINCREMENT,
        peer       TEXT NOT NULL,
        thread_id  TEXT NOT NULL,
        sender     TEXT,
        text       TEXT NOT NULL,
        time_ms    INTEGER NOT NULL,
        self_sent  INTEGER NOT NULL DEFAULT 0,
        avatar     BLOB
    );
    CREATE INDEX IF NOT EXISTS idx_chat_messages_thread_time
        ON chat_messages (peer, thread_id, time_ms DESC, id DESC);",
    // v7: persistent bidirectional outgoing send queue.
    "CREATE TABLE IF NOT EXISTS send_queue (
        id              TEXT PRIMARY KEY,
        seq             INTEGER NOT NULL,
        peer_id         TEXT NOT NULL,
        kind            TEXT NOT NULL,
        status          TEXT NOT NULL,
        created_at      INTEGER NOT NULL,
        expires_at      INTEGER NOT NULL,
        next_retry_ms   INTEGER NOT NULL DEFAULT 0,
        attempts        INTEGER NOT NULL DEFAULT 0,
        title           TEXT NOT NULL,
        detail          TEXT NOT NULL,
        payload_json    TEXT NOT NULL,
        payload_blob    BLOB,
        bytes_total     INTEGER NOT NULL DEFAULT 0,
        bytes_done      INTEGER NOT NULL DEFAULT 0,
        files_total     INTEGER NOT NULL DEFAULT 0,
        files_done      INTEGER NOT NULL DEFAULT 0,
        error_msg       TEXT
    );
    CREATE INDEX IF NOT EXISTS idx_send_queue_peer_fifo
        ON send_queue(peer_id, status, seq ASC);
    CREATE INDEX IF NOT EXISTS idx_send_queue_status_wake
        ON send_queue(status, next_retry_ms ASC, expires_at ASC);",
    // v8: a device's install-stable ID, the only key used to merge re-paired entries
    "ALTER TABLE peers ADD COLUMN install_id TEXT;",
    // v9: unlock the PC with a phone (ADR 0009): per phone and Windows user, the
    // password sealed under a key only the phone holds, and that key as the
    // phone wrapped it. Neither opens anything on its own.
    "CREATE TABLE unlock_vault (
        peer        BLOB NOT NULL REFERENCES peers(id) ON DELETE CASCADE,
        user        TEXT NOT NULL,
        user_name   TEXT NOT NULL,
        nonce       BLOB NOT NULL,
        sealed      BLOB NOT NULL,
        wrapped     BLOB NOT NULL,
        enrolled_at INTEGER NOT NULL,
        PRIMARY KEY (peer, user)
    ) STRICT;",
    // v10: chat messages deleted on the PC stay as hidden rows, so the
    // notification that repeats them doesn't bring them back.
    "ALTER TABLE chat_messages ADD COLUMN deleted INTEGER NOT NULL DEFAULT 0;",
    // v11: the bytes NectarLink holds copies of for each queued item, the only bytes
    // the 10 GiB cap counts. Items queued before this count in full until they finish.
    "ALTER TABLE send_queue ADD COLUMN staged_bytes INTEGER NOT NULL DEFAULT 0;
     UPDATE send_queue SET staged_bytes = bytes_total
      WHERE status IN ('waiting', 'sending', 'failed', 'expired')
        AND kind IN ('files', 'folder', 'handoff_document', 'recording', 'clipboard_image');",
    // v12: unlock forgets a device couldn't be told when they happened (it was
    // away), sent at its next connection. `kind` is FORGET_UNLOCK or
    // FORGET_LINUX; `user` is a Windows SID or a Linux uid, '' for everyone.
    // `id` is never reused, so a delivery finishing late can only remove the
    // forget it sent, never one noted again since.
    "CREATE TABLE unlock_forget_pending (
        id   INTEGER PRIMARY KEY AUTOINCREMENT,
        peer BLOB NOT NULL REFERENCES peers(id) ON DELETE CASCADE,
        kind TEXT NOT NULL,
        user TEXT NOT NULL,
        UNIQUE (peer, kind, user)
    ) STRICT;",
    // v13: transfer IDs cancelled by either side, persisted across restarts and
    // reconnects so a lost `files.cancel` or late `files.offer` never restarts
    // a cancelled transfer. `notify_peer = 1` marks locally initiated cancels
    // that still need to be sent when the peer next connects.
    "CREATE TABLE IF NOT EXISTS cancelled_transfers (
        peer_id      TEXT NOT NULL,
        transfer_id  TEXT NOT NULL,
        cancelled_at INTEGER NOT NULL,
        notify_peer  INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (peer_id, transfer_id)
    );
    CREATE INDEX IF NOT EXISTS idx_cancelled_transfers_time
        ON cancelled_transfers(cancelled_at ASC);
    CREATE INDEX IF NOT EXISTS idx_cancelled_transfers_notify
        ON cancelled_transfers(peer_id, notify_peer) WHERE notify_peer != 0;",
];

/// A pending forget of Windows unlock keys (`unlock.forget`).
pub(crate) const FORGET_UNLOCK: &str = "unlock";
/// A pending forget of Linux unlock keys (`unlock.linux.v1.forget`).
pub(crate) const FORGET_LINUX: &str = "linux";

/// An unlock forget a device still has to be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwedForget {
    pub id: i64,
    /// [`FORGET_UNLOCK`] or [`FORGET_LINUX`].
    pub kind: String,
    /// The user (a Windows SID or a Linux uid), `None` for everyone.
    pub user: Option<String>,
}

/// One Windows user enrolled to unlock with a phone (ADR 0009).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlockEntry {
    pub user: String,
    pub user_name: String,
    pub sealed: crate::unlock::Sealed,
    pub wrapped: Vec<u8>,
    pub enrolled_at: i64,
}

/// A paired device as stored on disk.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PeerRecord {
    pub id: DeviceId,
    pub info: DeviceInfo,
    pub paired_at: i64,
    pub last_seen: Option<i64>,
    pub last_addrs: Vec<SocketAddr>,
    /// Capabilities from the device's last `hello`.
    pub caps: BTreeSet<String>,
    pub power: PowerLevel,
    /// Wake-on-LAN addresses from a paired PC's last `pc.wake_info`.
    pub wake_info: Option<PcWakeInfo>,
}

/// How a sealed `payload_json` starts: the rest is base64 of the sealed JSON.
const SEALED_PREFIX: &str = "sealed1:";

/// Seals queued content with the platform's key protector, as the clipboard
/// history is, so a copied password waiting to send isn't readable in the
/// database. On a platform without a protector (Linux) this is only encoding.
#[derive(Default)]
struct QueueSeal(OnceLock<Arc<dyn crate::identity::KeyProtector>>);

impl std::fmt::Debug for QueueSeal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("QueueSeal")
    }
}

impl QueueSeal {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>> {
        match self.0.get() {
            Some(protector) => protector.protect(plain).map_err(|e| Error::Internal(e.to_string())),
            None => Ok(plain.to_vec()),
        }
    }

    fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        match self.0.get() {
            Some(protector) => protector.unprotect(sealed).ok(),
            None => Some(sealed.to_vec()),
        }
    }

    fn seal_json(&self, json: &str) -> Result<String> {
        let sealed = self.seal(json.as_bytes())?;
        Ok(format!("{SEALED_PREFIX}{}", data_encoding::BASE64.encode(&sealed)))
    }

    /// The payload in `stored`, sealed or from before sealing.
    fn payload(&self, stored: &str) -> Option<QueuePayload> {
        match stored.strip_prefix(SEALED_PREFIX) {
            Some(encoded) => {
                let sealed = data_encoding::BASE64.decode(encoded.as_bytes()).ok()?;
                serde_json::from_slice(&self.open(&sealed)?).ok()
            }
            None => serde_json::from_str(stored).ok(),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Store {
    conn: Mutex<Connection>,
    data_dir: Option<PathBuf>,
    queue_seal: QueueSeal,
    /// Each device's toggles as stored, read once: they're checked on every
    /// message (each touch while mirroring), and change only when the user
    /// flips one. Filled and cleared while `conn` is held, so a write never
    /// leaves an old copy behind.
    toggles: Mutex<HashMap<DeviceId, Arc<HashMap<String, bool>>>>,
    /// Every paired device, read once: checked on every input packet and API
    /// call. Loaded on first use; changed or dropped only while `conn` is held,
    /// after the write succeeded, so a reader never sees a device the database
    /// no longer has. Lock order: `conn`, then this.
    peers: Mutex<Option<HashMap<DeviceId, Arc<PeerRecord>>>>,
    /// The timeline limits, read once: every new timeline entry needs them.
    /// Filled and replaced only while `conn` is held. Lock order: `conn`, then
    /// this.
    timeline_retention: Mutex<Option<TimelineRetention>>,
}

/// The database lock as `Store::lock_conn` gives it: the plain guard, or
/// with `perf-tests` one that records how long it was held.
#[cfg(not(feature = "perf-tests"))]
type ConnGuard<'a> = MutexGuard<'a, Connection>;

#[cfg(feature = "perf-tests")]
#[derive(Debug)]
struct ConnGuard<'a> {
    conn: MutexGuard<'a, Connection>,
    taken: std::time::Instant,
}

#[cfg(feature = "perf-tests")]
impl<'a> ConnGuard<'a> {
    fn taken(conn: MutexGuard<'a, Connection>, asked: std::time::Instant) -> Self {
        let taken = std::time::Instant::now();
        lock_timing::record_wait(taken.duration_since(asked));
        ConnGuard { conn, taken }
    }
}

#[cfg(feature = "perf-tests")]
impl std::ops::Deref for ConnGuard<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        &self.conn
    }
}

#[cfg(feature = "perf-tests")]
impl Drop for ConnGuard<'_> {
    fn drop(&mut self) {
        lock_timing::record_hold(self.taken.elapsed());
    }
}

/// How long callers wait for the database lock and how long they hold it,
/// kept apart, for benchmarks only (the `perf-tests` feature; not built
/// otherwise). The figures are for the whole process: a benchmark calls
/// [`lock_timing::reset`], runs with nothing else using a store, then reads
/// [`lock_timing::snapshot`].
#[cfg(feature = "perf-tests")]
pub mod lock_timing {
    use std::{
        sync::atomic::{AtomicU64, Ordering},
        time::Duration,
    };

    static TAKEN: AtomicU64 = AtomicU64::new(0);
    static WAIT_NS: AtomicU64 = AtomicU64::new(0);
    static WAIT_MAX_NS: AtomicU64 = AtomicU64::new(0);
    static RELEASED: AtomicU64 = AtomicU64::new(0);
    static HOLD_NS: AtomicU64 = AtomicU64::new(0);
    static HOLD_MAX_NS: AtomicU64 = AtomicU64::new(0);

    /// Lock timings since the last [`reset`].
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct LockTimes {
        /// Times the lock was taken.
        pub taken: u64,
        /// Time spent waiting to take it, in all and at most once.
        pub wait_total: Duration,
        pub wait_max: Duration,
        /// Times it was let go (fewer than `taken` while a holder still has it).
        pub released: u64,
        /// Time it was held, in all and at most once.
        pub hold_total: Duration,
        pub hold_max: Duration,
    }

    /// The timings so far.
    pub fn snapshot() -> LockTimes {
        let ns = |a: &AtomicU64| Duration::from_nanos(a.load(Ordering::Relaxed));
        LockTimes {
            taken: TAKEN.load(Ordering::Relaxed),
            wait_total: ns(&WAIT_NS),
            wait_max: ns(&WAIT_MAX_NS),
            released: RELEASED.load(Ordering::Relaxed),
            hold_total: ns(&HOLD_NS),
            hold_max: ns(&HOLD_MAX_NS),
        }
    }

    /// Starts counting again from zero.
    pub fn reset() {
        for a in [&TAKEN, &WAIT_NS, &WAIT_MAX_NS, &RELEASED, &HOLD_NS, &HOLD_MAX_NS] {
            a.store(0, Ordering::Relaxed);
        }
    }

    pub(super) fn record_wait(wait: Duration) {
        TAKEN.fetch_add(1, Ordering::Relaxed);
        add(&WAIT_NS, &WAIT_MAX_NS, wait);
    }

    pub(super) fn record_hold(hold: Duration) {
        RELEASED.fetch_add(1, Ordering::Relaxed);
        add(&HOLD_NS, &HOLD_MAX_NS, hold);
    }

    fn add(total: &AtomicU64, max: &AtomicU64, d: Duration) {
        let ns = u64::try_from(d.as_nanos()).unwrap_or(u64::MAX);
        total.fetch_add(ns, Ordering::Relaxed);
        max.fetch_max(ns, Ordering::Relaxed);
    }
}

/// On Unix, takes the group's and others' access off NectarLink's data folder
/// (`dir`), so other accounts on the computer can't read chats, codes or the
/// timeline whatever the umask was. Never the home folder itself. Elsewhere the
/// folder already belongs to the user alone.
pub(crate) fn keep_private(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if home.is_some_and(|home| same_path(&home, dir)) {
            return;
        }
        if let Ok(meta) = std::fs::metadata(dir) {
            let mode = meta.permissions().mode();
            if mode & 0o077 != 0
                && let Err(e) = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode & !0o077))
            {
                tracing::warn!(error = %e, "can't make the data folder private");
            }
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
}

#[cfg(unix)]
fn same_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// On Unix, makes the database readable by this user only before SQLite opens
/// it; its `-wal` and `-shm` files take the database's mode.
fn private_database(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let _ = std::fs::OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(path);
        for suffix in ["", "-wal", "-shm"] {
            let mut file = path.as_os_str().to_owned();
            file.push(suffix);
            if let Ok(meta) = std::fs::metadata(&file)
                && meta.permissions().mode() & 0o077 != 0
            {
                let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
            }
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        let path = dir.join(FILE_NAME);
        private_database(&path);
        Self::init_with_dir(Connection::open(&path)?, Some(dir.to_path_buf()))
    }

    #[cfg(test)]
    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    #[cfg(test)]
    fn init(conn: Connection) -> Result<Self> {
        Self::init_with_dir(conn, None)
    }

    fn init_with_dir(conn: Connection, data_dir: Option<PathBuf>) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        // The write-ahead log shrinks back after a checkpoint. Without a limit it
        // keeps the size of its busiest moment (as big as the database itself, seen
        // on a real install), and what was deleted stays readable in it.
        conn.pragma_update(None, "journal_size_limit", 1_048_576)?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        // What's deleted is overwritten, not left in free pages.
        conn.pragma_update(None, "secure_delete", "ON")?;
        migrate(&conn)?;
        Ok(Store {
            conn: Mutex::new(conn),
            data_dir,
            queue_seal: QueueSeal::default(),
            toggles: Mutex::default(),
            peers: Mutex::default(),
            timeline_retention: Mutex::default(),
        })
    }

    /// Seals queued content with `protector` from now on, and seals what
    /// earlier versions left in the queue unsealed. Call once, at startup.
    pub fn seal_queue_with(&self, protector: Arc<dyn crate::identity::KeyProtector>) -> Result<usize> {
        let _ = self.queue_seal.0.set(protector);
        self.with(|c| {
            let rows: Vec<(String, String, Option<Vec<u8>>)> = {
                let mut stmt = c.prepare(
                    "SELECT id, payload_json, payload_blob FROM send_queue
                     WHERE kind IN ('clipboard', 'clipboard_image', 'link', 'task_notify')
                       AND payload_json NOT LIKE 'sealed1:%'",
                )?;
                stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            };
            let mut sealed = 0;
            for (id, json, blob) in rows {
                let Some(payload) = serde_json::from_str::<QueuePayload>(&json).ok() else { continue };
                let (title, detail) = payload.stored_title_and_detail();
                let Ok(stored) = self.queue_seal.seal_json(&json) else { continue };
                let blob = match blob.map(|b| self.queue_seal.seal(&b)).transpose() {
                    Ok(blob) => blob,
                    Err(_) => continue,
                };
                c.execute(
                    "UPDATE send_queue SET title = ?1, detail = ?2, payload_json = ?3, payload_blob = ?4
                     WHERE id = ?5",
                    params![title, detail, stored, blob, id],
                )?;
                sealed += 1;
            }
            if sealed > 0 {
                // The old rows shouldn't linger in the log or in free pages.
                let _ = c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;");
            }
            Ok(sealed)
        })
    }

    /// Removes queued items of `kinds` whatever their state, for clearing
    /// what the user asked to forget. Returns how many went.
    pub fn remove_queue_items_of_kinds(&self, kinds: &[QueueKind]) -> Result<usize> {
        self.with(|c| {
            let mut removed = 0;
            for kind in kinds {
                removed += c.execute("DELETE FROM send_queue WHERE kind = ?1", [kind.as_str()])?;
            }
            if removed > 0 {
                let _ = c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            }
            Ok(removed)
        })
    }

    /// Whether a queue item is still there: it may have been cleared while it was being sent.
    pub fn has_queue_item(&self, id: &str) -> bool {
        self.with(|c| {
            c.query_row("SELECT 1 FROM send_queue WHERE id = ?1", [id], |_| Ok(()))
                .optional()
                .map(|r| r.is_some())
        })
        .unwrap_or(false)
    }

    fn with<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T> {
        let conn = self.lock_conn()?;
        f(&conn).map_err(Error::from)
    }

    /// Takes the database lock. With `perf-tests`, also times the wait for it
    /// and, when the guard drops, how long it was held (`lock_timing`).
    fn lock_conn(&self) -> Result<ConnGuard<'_>> {
        #[cfg(feature = "perf-tests")]
        let asked = std::time::Instant::now();
        let conn = self.conn.lock().map_err(|_| Error::Internal("store lock poisoned".into()))?;
        #[cfg(feature = "perf-tests")]
        let conn = ConnGuard::taken(conn, asked);
        Ok(conn)
    }

    fn toggle_cache(&self) -> MutexGuard<'_, HashMap<DeviceId, Arc<HashMap<String, bool>>>> {
        self.toggles.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn peer_cache(&self) -> MutexGuard<'_, Option<HashMap<DeviceId, Arc<PeerRecord>>>> {
        self.peers.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn retention_cache(&self) -> MutexGuard<'_, Option<TimelineRetention>> {
        self.timeline_retention.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The timeline limits, from the cache or (filling it) from `c`. Call with
    /// `conn` held.
    fn cached_retention(&self, c: &Connection) -> rusqlite::Result<TimelineRetention> {
        let mut cache = self.retention_cache();
        if let Some(retention) = *cache {
            return Ok(retention);
        }
        let retention = read_retention_conn(c)?;
        *cache = Some(retention);
        Ok(retention)
    }

    /// Reads `id` again into the cached peers after a write to its row. Call
    /// with `conn` held (`c`), once the write is committed. Nothing to do
    /// before the first read; if the row can't be read the copy goes, and the
    /// next read loads every device afresh.
    fn refresh_cached_peer(&self, c: &Connection, id: &DeviceId) {
        // Only a reader holding `conn` loads the cache, so it can't appear
        // between this check and the one below; readers aren't kept waiting
        // while the row is read.
        if self.peer_cache().is_none() {
            return;
        }
        let row = c
            .prepare_cached(&format!("{SELECT} WHERE id = ?1"))
            .and_then(|mut stmt| stmt.query_row([id.as_bytes().as_slice()], row_to_peer).optional());
        let mut cache = self.peer_cache();
        let Some(peers) = cache.as_mut() else { return };
        match row {
            Ok(Some(peer)) => {
                peers.insert(*id, Arc::new(peer));
            }
            Ok(None) => {
                peers.remove(id);
            }
            Err(_) => *cache = None,
        }
    }

    /// Takes `id` out of the cached peers once its row is deleted. Call with
    /// `conn` held, after the commit.
    fn forget_cached_peer(&self, id: &DeviceId) {
        if let Some(peers) = self.peer_cache().as_mut() {
            peers.remove(id);
        }
    }

    /// Adds or replaces a paired device.
    pub fn upsert_peer(&self, id: &DeviceId, info: &DeviceInfo, paired_at: i64) -> Result<()> {
        self.upsert_peer_skipping(id, info, paired_at, &[])
    }

    /// Adds or replaces a paired device, leaving any peer in `skip_ids` (such as
    /// currently online peers) untouched during duplicate-install cleanup.
    pub fn upsert_peer_skipping(
        &self,
        id: &DeviceId,
        info: &DeviceInfo,
        paired_at: i64,
        skip_ids: &[DeviceId],
    ) -> Result<()> {
        let screen = encode_screen(info.screen.as_ref());
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute(
                "INSERT INTO peers (id, name, kind, os, os_ver, model, accent, paired_at, screen, install_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT(id) DO UPDATE SET
                    name = excluded.name, kind = excluded.kind, os = excluded.os,
                    os_ver = excluded.os_ver, model = excluded.model,
                    accent = COALESCE(excluded.accent, peers.accent),
                    paired_at = excluded.paired_at,
                    screen = CASE WHEN excluded.screen = '' THEN peers.screen ELSE excluded.screen END,
                    install_id = COALESCE(excluded.install_id, peers.install_id)",
                params![
                    id.as_bytes().as_slice(),
                    info.name,
                    kind_to_str(info.kind),
                    info.os,
                    info.os_ver,
                    info.model,
                    info.accent.map(i64::from),
                    paired_at,
                    screen,
                    valid_install_id(info)
                ],
            )?;
            cleanup_peers_in_tx(&tx, Some(id), skip_ids)?;
            tx.commit()?;
            // A stale copy of this device may be gone, toggles and all, and
            // with it any other identity of the same install: the next read
            // loads every device again.
            self.toggle_cache().clear();
            *self.peer_cache() = None;
            Ok(())
        })
    }

    /// Reassigns timeline entries from `from` to `to` when deduplicating a
    /// re-paired physical device.
    pub fn reassign_timeline(&self, from: &DeviceId, to: &DeviceId) -> Result<usize> {
        self.with(|c| {
            c.execute(
                "UPDATE timeline SET device_id = ?1 WHERE device_id = ?2",
                params![to.as_bytes().as_slice(), from.as_bytes().as_slice()],
            )
        })
    }

    /// Updates the stored description of a device (e.g. after a rename).
    ///
    /// Never its install ID: that is recorded only when the user pairs the
    /// device, so a paired device can't later claim to be another one and
    /// take over its pairing and history.
    pub fn update_info(&self, id: &DeviceId, info: &DeviceInfo) -> Result<()> {
        let screen = encode_screen(info.screen.as_ref());
        // The device and its timeline name change together.
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute(
                "UPDATE peers SET name = ?2, kind = ?3, os = ?4, os_ver = ?5, model = ?6,
                    accent = COALESCE(?7, accent),
                    screen = CASE WHEN ?8 = '' THEN screen ELSE ?8 END
                 WHERE id = ?1",
                params![
                    id.as_bytes().as_slice(),
                    info.name,
                    kind_to_str(info.kind),
                    info.os,
                    info.os_ver,
                    info.model,
                    info.accent.map(i64::from),
                    screen,
                ],
            )?;
            // Only rows with another name: a device says its name on every
            // reconnect, and rewriting the whole timeline each time was wasted.
            tx.execute(
                "UPDATE timeline SET device_name = ?2 WHERE device_id = ?1 AND device_name != ?2",
                params![id.as_bytes().as_slice(), info.name],
            )?;
            tx.commit()?;
            self.refresh_cached_peer(c, id);
            Ok(())
        })
    }

    /// Records a successful connection and the peer's current direct addresses.
    pub fn record_seen(&self, id: &DeviceId, at: i64, addrs: &[SocketAddr]) -> Result<()> {
        let addrs: Vec<String> = addrs.iter().map(ToString::to_string).collect();
        self.with(|c| {
            c.execute(
                "UPDATE peers SET last_seen = ?2, last_addrs = ?3 WHERE id = ?1",
                params![id.as_bytes().as_slice(), at, addrs.join(",")],
            )?;
            self.refresh_cached_peer(c, id);
            Ok(())
        })
    }

    /// Records the capabilities and power level a device last announced.
    /// `None` keeps the stored value.
    pub fn update_capabilities(
        &self,
        id: &DeviceId,
        caps: Option<&BTreeSet<String>>,
        power: Option<PowerLevel>,
    ) -> Result<()> {
        let caps = caps.map(|c| c.iter().map(String::as_str).collect::<Vec<_>>().join(","));
        self.with(|c| {
            c.execute(
                "UPDATE peers SET caps = coalesce(?2, caps), power = coalesce(?3, power) WHERE id = ?1",
                params![id.as_bytes().as_slice(), caps, power.map(power_to_str)],
            )?;
            self.refresh_cached_peer(c, id);
            Ok(())
        })
    }

    /// Records or clears the Wake-on-LAN addresses reported by a paired PC.
    pub fn update_wake_info(&self, id: &DeviceId, info: Option<&PcWakeInfo>) -> Result<()> {
        let encoded = info.map(PcWakeInfo::to_storage_string).unwrap_or_default();
        self.with(|c| {
            c.execute(
                "UPDATE peers SET wake_info = ?2 WHERE id = ?1",
                params![id.as_bytes().as_slice(), encoded],
            )?;
            self.refresh_cached_peer(c, id);
            Ok(())
        })
    }

    /// The per-device toggles the user has set. Unset toggles are absent;
    /// callers apply the defaults.
    pub fn toggles(&self, id: &DeviceId) -> Result<HashMap<String, bool>> {
        Ok((*self.cached_toggles(id)?).clone())
    }

    /// One toggle as the user set it, or `None` if they never did.
    pub fn toggle(&self, id: &DeviceId, toggle: &str) -> Result<Option<bool>> {
        Ok(self.cached_toggles(id)?.get(toggle).copied())
    }

    fn cached_toggles(&self, id: &DeviceId) -> Result<Arc<HashMap<String, bool>>> {
        if let Some(toggles) = self.toggle_cache().get(id) {
            return Ok(toggles.clone());
        }
        self.with(|c| {
            let mut stmt = c.prepare_cached("SELECT toggle, enabled FROM peer_toggles WHERE peer = ?1")?;
            let toggles: HashMap<String, bool> = stmt
                .query_map([id.as_bytes().as_slice()], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0))
                })?
                .collect::<rusqlite::Result<_>>()?;
            let toggles = Arc::new(toggles);
            self.toggle_cache().insert(*id, toggles.clone());
            Ok(toggles)
        })
    }

    pub fn set_toggle(&self, id: &DeviceId, toggle: &str, enabled: bool) -> Result<()> {
        self.with(|c| {
            c.execute(
                "INSERT INTO peer_toggles (peer, toggle, enabled) VALUES (?1, ?2, ?3)
                 ON CONFLICT(peer, toggle) DO UPDATE SET enabled = excluded.enabled",
                params![id.as_bytes().as_slice(), toggle, i64::from(enabled)],
            )?;
            self.toggle_cache().remove(id);
            Ok(())
        })
    }

    /// PC side: this PC's beacon secret, if it made one.
    pub fn own_beacon_key(&self) -> Result<Option<[u8; 32]>> {
        self.meta_secret(OWN_BEACON_KEY)
    }

    /// PC side: keeps a new beacon secret.
    pub fn set_own_beacon_key(&self, key: &[u8; 32]) -> Result<()> {
        self.set_meta_secret(OWN_BEACON_KEY, key)
    }

    /// Phone side: the beacon secret `peer` (a PC) gave, if any.
    pub fn peer_beacon_key(&self, peer: &DeviceId) -> Result<Option<[u8; 32]>> {
        self.meta_secret(&beacon_key_key(peer))
    }

    /// Phone side: keeps the beacon secret `peer` gave. Only for a paired
    /// device, so nothing outlives its pairing.
    pub fn set_peer_beacon_key(&self, peer: &DeviceId, key: &[u8; 32]) -> Result<()> {
        if !self.is_paired(peer)? {
            return Ok(());
        }
        self.set_meta_secret(&beacon_key_key(peer), key)
    }

    /// A 32-byte secret kept in `meta`, sealed like queued content.
    fn meta_secret(&self, key: &str) -> Result<Option<[u8; 32]>> {
        let stored: Option<String> = self
            .with(|c| c.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional())?;
        Ok(stored.and_then(|value| {
            let encoded = value.strip_prefix(SEALED_PREFIX)?;
            let sealed = data_encoding::BASE64.decode(encoded.as_bytes()).ok()?;
            self.queue_seal.open(&sealed)?.try_into().ok()
        }))
    }

    fn set_meta_secret(&self, key: &str, secret: &[u8; 32]) -> Result<()> {
        let sealed = self.queue_seal.seal(secret)?;
        let value = format!("{SEALED_PREFIX}{}", data_encoding::BASE64.encode(&sealed));
        self.with(|c| {
            c.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?;
            Ok(())
        })
    }

    /// The apps `peer` (a PC) hides, whose notifications stay on this phone (#701).
    pub fn notify_hidden(&self, peer: &DeviceId) -> Result<BTreeSet<String>> {
        self.with(|c| {
            let json: Option<String> = c
                .query_row("SELECT value FROM meta WHERE key = ?1", [notify_hidden_key(peer)], |r| r.get(0))
                .optional()?;
            Ok(json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
        })
    }

    /// Keeps the apps `peer` hides; an empty list forgets them.
    pub fn set_notify_hidden(&self, peer: &DeviceId, apps: &BTreeSet<String>) -> Result<()> {
        self.with(|c| {
            if apps.is_empty() {
                c.execute("DELETE FROM meta WHERE key = ?1", [notify_hidden_key(peer)])?;
            } else {
                c.execute(
                    "INSERT INTO meta (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![notify_hidden_key(peer), serde_json::to_string(apps).unwrap_or_default()],
                )?;
            }
            Ok(())
        })
    }

    /// Phone side: this phone's proximity settings for `pc` (#862), all off
    /// until set.
    pub fn proximity_settings(&self, pc: &DeviceId) -> Result<crate::proximity::Settings> {
        self.with(|c| {
            let json: Option<String> = c
                .query_row(
                    "SELECT value FROM meta WHERE key = ?1",
                    [crate::proximity::settings_key(pc)],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(json.map(|j| crate::proximity::Settings::from_json(&j)).unwrap_or_default())
        })
    }

    /// Keeps this phone's proximity settings for `pc`; all off forgets them.
    pub fn set_proximity_settings(&self, pc: &DeviceId, settings: &crate::proximity::Settings) -> Result<()> {
        self.with(|c| {
            if *settings == crate::proximity::Settings::default() {
                c.execute("DELETE FROM meta WHERE key = ?1", [crate::proximity::settings_key(pc)])?;
            } else {
                c.execute(
                    "INSERT INTO meta (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![crate::proximity::settings_key(pc), settings.to_json()],
                )?;
            }
            Ok(())
        })
    }

    /// Keeps `entry` for `peer`, replacing an earlier one for the same user.
    pub fn save_unlock(&self, peer: &DeviceId, entry: &UnlockEntry) -> Result<()> {
        self.with(|c| {
            c.execute(
                "INSERT INTO unlock_vault (peer, user, user_name, nonce, sealed, wrapped, enrolled_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(peer, user) DO UPDATE SET user_name = excluded.user_name,
                    nonce = excluded.nonce, sealed = excluded.sealed, wrapped = excluded.wrapped,
                    enrolled_at = excluded.enrolled_at",
                params![
                    peer.as_bytes().as_slice(),
                    entry.user,
                    entry.user_name,
                    entry.sealed.nonce.as_slice(),
                    entry.sealed.ciphertext,
                    entry.wrapped,
                    entry.enrolled_at
                ],
            )?;
            Ok(())
        })
    }

    /// What's kept to unlock `user` with `peer`.
    pub fn unlock_entry(&self, peer: &DeviceId, user: &str) -> Result<Option<UnlockEntry>> {
        Ok(self.unlock_entries_where(peer, Some(user))?.into_iter().next())
    }

    /// Every user enrolled to unlock with `peer`.
    pub fn unlock_entries(&self, peer: &DeviceId) -> Result<Vec<UnlockEntry>> {
        self.unlock_entries_where(peer, None)
    }

    fn unlock_entries_where(&self, peer: &DeviceId, user: Option<&str>) -> Result<Vec<UnlockEntry>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT user, user_name, nonce, sealed, wrapped, enrolled_at FROM unlock_vault
                 WHERE peer = ?1 AND (?2 IS NULL OR user = ?2) ORDER BY user_name",
            )?;
            let rows = stmt.query_map(params![peer.as_bytes().as_slice(), user], |r| {
                let nonce: Vec<u8> = r.get(2)?;
                Ok((r.get(0)?, r.get(1)?, nonce, r.get(3)?, r.get(4)?, r.get(5)?))
            })?;
            let mut out = Vec::new();
            for row in rows {
                let (user, user_name, nonce, ciphertext, wrapped, enrolled_at): (
                    String,
                    String,
                    Vec<u8>,
                    Vec<u8>,
                    Vec<u8>,
                    i64,
                ) = row?;
                // A row that isn't whole can't open anything: skip it.
                let Ok(nonce) = <[u8; ring::aead::NONCE_LEN]>::try_from(nonce.as_slice()) else { continue };
                out.push(UnlockEntry {
                    user,
                    user_name,
                    sealed: crate::unlock::Sealed { nonce, ciphertext },
                    wrapped,
                    enrolled_at,
                });
            }
            Ok(out)
        })
    }

    /// Drops what's kept to unlock with `peer`, for `user` or for everyone.
    /// Returns how many users it was.
    pub fn remove_unlock(&self, peer: &DeviceId, user: Option<&str>) -> Result<usize> {
        self.with(|c| {
            c.execute(
                "DELETE FROM unlock_vault WHERE peer = ?1 AND (?2 IS NULL OR user = ?2)",
                params![peer.as_bytes().as_slice(), user],
            )
        })
    }

    /// Notes that `peer` must be told to forget `user`'s unlock keys (`None`:
    /// everyone's) of `kind` at its next connection. Everyone covers, and
    /// replaces, single users. Noting one again gives it a new id, so it's
    /// sent again even if an earlier copy is on its way. An empty user is
    /// ignored: it must never read as everyone.
    pub fn add_unlock_forget_pending(&self, peer: &DeviceId, kind: &str, user: Option<&str>) -> Result<()> {
        if user.is_some_and(str::is_empty) {
            return Ok(());
        }
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let peer = peer.as_bytes().as_slice();
            let covered: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM unlock_forget_pending WHERE peer = ?1 AND kind = ?2 AND user = '')",
                params![peer, kind],
                |r| r.get(0),
            )?;
            if user.is_none() || !covered {
                tx.execute(
                    "DELETE FROM unlock_forget_pending WHERE peer = ?1 AND kind = ?2 AND (?3 IS NULL OR user = ?3)",
                    params![peer, kind, user],
                )?;
                tx.execute(
                    "INSERT INTO unlock_forget_pending (peer, kind, user) VALUES (?1, ?2, ?3)",
                    params![peer, kind, user.unwrap_or_default()],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// The forgets owed to `peer`, oldest first.
    pub fn unlock_forget_pending(&self, peer: &DeviceId) -> Result<Vec<OwedForget>> {
        self.with(|c| {
            let mut stmt =
                c.prepare("SELECT id, kind, user FROM unlock_forget_pending WHERE peer = ?1 ORDER BY id")?;
            stmt.query_map([peer.as_bytes().as_slice()], |r| {
                let user: String = r.get(2)?;
                Ok(OwedForget { id: r.get(0)?, kind: r.get(1)?, user: Some(user).filter(|u| !u.is_empty()) })
            })?
            .collect()
        })
    }

    /// Whether the owed forget `id` is still owed.
    pub fn unlock_forget_pending_has(&self, id: i64) -> Result<bool> {
        self.with(|c| {
            c.query_row("SELECT EXISTS (SELECT 1 FROM unlock_forget_pending WHERE id = ?1)", [id], |r| {
                r.get(0)
            })
        })
    }

    /// The owed forget `id` was delivered (or refused for good).
    pub fn remove_unlock_forget_pending(&self, id: i64) -> Result<()> {
        self.with(|c| {
            c.execute("DELETE FROM unlock_forget_pending WHERE id = ?1", [id])?;
            Ok(())
        })
    }

    /// `user` enrolled again with `peer`: drops owed forgets of `kind` for that
    /// user and for everyone, which would drop the new key.
    pub fn clear_unlock_forget_pending_for(&self, peer: &DeviceId, kind: &str, user: &str) -> Result<()> {
        if user.is_empty() {
            return Ok(());
        }
        self.with(|c| {
            c.execute(
                "DELETE FROM unlock_forget_pending WHERE peer = ?1 AND kind = ?2 AND user IN (?3, '')",
                params![peer.as_bytes().as_slice(), kind, user],
            )?;
            Ok(())
        })
    }

    /// Drops every forget owed to `peer` (unlocking was turned back on).
    pub fn clear_unlock_forget_pending(&self, peer: &DeviceId) -> Result<()> {
        self.with(|c| {
            c.execute("DELETE FROM unlock_forget_pending WHERE peer = ?1", [peer.as_bytes().as_slice()])?;
            Ok(())
        })
    }

    /// Removes a device. Returns whether it existed.
    /// The device alone; the app unpairs with [`Store::remove_peer_with_queue`].
    #[cfg(test)]
    pub fn remove_peer(&self, id: &DeviceId) -> Result<bool> {
        let peer_str = id.to_string();
        self.with(|c| {
            let _ = c.execute("DELETE FROM cancelled_transfers WHERE peer_id = ?1", [&peer_str]);
            let _ = c.execute("DELETE FROM chat_messages WHERE peer = ?1", [&peer_str]);
            let _ = c.execute("DELETE FROM chat_threads WHERE peer = ?1", [&peer_str]);
            let _ = c.execute("DELETE FROM meta WHERE key = ?1", [notify_hidden_key(id)]);
            let _ = c.execute("DELETE FROM meta WHERE key = ?1", [beacon_key_key(id)]);
            let _ = c.execute("DELETE FROM meta WHERE key = ?1", [crate::proximity::settings_key(id)]);
            let removed = c.execute("DELETE FROM peers WHERE id = ?1", [id.as_bytes().as_slice()])? > 0;
            // Its toggles went with it.
            self.toggle_cache().remove(id);
            self.forget_cached_peer(id);
            Ok(removed)
        })
    }

    /// Removes a device and its send queue together, so unpairing never drops
    /// the queue but keeps the device (or the reverse). Returns whether it
    /// existed and the queue items that went with it.
    pub fn remove_peer_with_queue(&self, id: &DeviceId) -> Result<(bool, Vec<(String, QueuePayload)>)> {
        let peer_str = id.to_string();
        let (existed, rows) = self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let rows: Vec<(String, String)> = {
                let mut stmt =
                    tx.prepare_cached("SELECT id, payload_json FROM send_queue WHERE peer_id = ?1")?;
                stmt.query_map([&peer_str], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            };
            tx.execute("DELETE FROM send_queue WHERE peer_id = ?1", [&peer_str])?;
            tx.execute("DELETE FROM cancelled_transfers WHERE peer_id = ?1", [&peer_str])?;
            tx.execute("DELETE FROM chat_messages WHERE peer = ?1", [&peer_str])?;
            tx.execute("DELETE FROM chat_threads WHERE peer = ?1", [&peer_str])?;
            tx.execute("DELETE FROM meta WHERE key = ?1", [notify_hidden_key(id)])?;
            tx.execute("DELETE FROM meta WHERE key = ?1", [beacon_key_key(id)])?;
            tx.execute("DELETE FROM meta WHERE key = ?1", [crate::proximity::settings_key(id)])?;
            let existed = tx.execute("DELETE FROM peers WHERE id = ?1", [id.as_bytes().as_slice()])? > 0;
            tx.commit()?;
            // Before `conn` is let go: an unpaired device is never paired again
            // from an old copy.
            self.forget_cached_peer(id);
            Ok((existed, rows))
        })?;
        // Its toggles went with it.
        self.toggle_cache().remove(id);
        Ok((existed, self.drop_staged(rows)))
    }

    pub fn get_peer(&self, id: &DeviceId) -> Result<Option<PeerRecord>> {
        Ok(self.peer(id)?.map(|peer| (*peer).clone()))
    }

    /// A paired device as stored, without copying it: for checks made on every
    /// packet. Read from memory once the devices are loaded.
    pub fn peer(&self, id: &DeviceId) -> Result<Option<Arc<PeerRecord>>> {
        let cached = self.peer_cache().as_ref().map(|peers| peers.get(id).cloned());
        if let Some(peer) = cached {
            return Ok(peer);
        }
        self.with(|c| {
            let mut cache = self.peer_cache();
            if cache.is_none() {
                let mut stmt = c.prepare_cached(SELECT)?;
                let peers = stmt
                    .query_map([], row_to_peer)?
                    .map(|peer| peer.map(|peer| (peer.id, Arc::new(peer))))
                    .collect::<rusqlite::Result<HashMap<_, _>>>()?;
                *cache = Some(peers);
            }
            Ok(cache.as_ref().and_then(|peers| peers.get(id).cloned()))
        })
    }

    /// Whether `id` is paired and announced `cap`.
    pub fn peer_has_cap(&self, id: &DeviceId, cap: &str) -> Result<bool> {
        Ok(self.peer(id)?.is_some_and(|peer| peer.caps.contains(cap)))
    }

    pub fn is_paired(&self, id: &DeviceId) -> Result<bool> {
        Ok(self.peer(id)?.is_some())
    }

    /// Every paired device, oldest pairing first, from the cached peers.
    pub fn list_peers(&self) -> Result<Vec<PeerRecord>> {
        fn sorted(peers: &HashMap<DeviceId, Arc<PeerRecord>>) -> Vec<PeerRecord> {
            let mut list: Vec<PeerRecord> = peers.values().map(|p| (**p).clone()).collect();
            list.sort_by(|a, b| {
                a.paired_at.cmp(&b.paired_at).then_with(|| a.id.as_bytes().cmp(b.id.as_bytes()))
            });
            list
        }
        if let Some(peers) = self.peer_cache().as_ref() {
            return Ok(sorted(peers));
        }
        self.with(|c| {
            let mut cache = self.peer_cache();
            if cache.is_none() {
                let mut stmt = c.prepare_cached(SELECT)?;
                let peers = stmt
                    .query_map([], row_to_peer)?
                    .map(|peer| peer.map(|peer| (peer.id, Arc::new(peer))))
                    .collect::<rusqlite::Result<HashMap<_, _>>>()?;
                *cache = Some(peers);
            }
            Ok(cache.as_ref().map(sorted).unwrap_or_default())
        })
    }

    pub(crate) fn relay_settings(&self) -> Result<crate::relays::RelaySettings> {
        let json: Option<String> = self.with(|c| {
            c.query_row("SELECT value FROM meta WHERE key = 'relay_settings'", [], |r| r.get(0)).optional()
        })?;
        json.map(|json| serde_json::from_str(&json).map_err(|e| Error::Storage(e.to_string())))
            .transpose()
            .map(Option::unwrap_or_default)
    }

    pub(crate) fn save_relay_settings(&self, settings: &crate::relays::RelaySettings) -> Result<()> {
        let json = serde_json::to_string(settings).map_err(|e| Error::Storage(e.to_string()))?;
        self.with(|c| {
            c.execute(
                "INSERT INTO meta (key, value) VALUES ('relay_settings', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [json],
            )?;
            Ok(())
        })
    }

    // ---- Timeline ----

    pub fn timeline_retention(&self) -> Result<TimelineRetention> {
        if let Some(retention) = *self.retention_cache() {
            return Ok(retention);
        }
        self.with(|c| self.cached_retention(c))
    }

    pub fn set_timeline_retention(&self, retention: TimelineRetention, now_unix: i64) -> Result<()> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute(
                "INSERT INTO meta (key, value) VALUES ('timeline_max_days', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![retention.max_days.to_string()],
            )?;
            tx.execute(
                "INSERT INTO meta (key, value) VALUES ('timeline_max_entries', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![retention.max_entries.to_string()],
            )?;
            purge_timeline_conn(&tx, now_unix, retention)?;
            tx.commit()?;
            *self.retention_cache() = Some(retention);
            Ok(())
        })
    }

    pub fn insert_timeline(&self, entry: &NewTimelineEntry, now_unix: i64) -> Result<i64> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let retention = self.cached_retention(&tx)?;
            tx.execute(
                "INSERT INTO timeline (
                    kind, device_id, device_name, incoming, timestamp,
                    title, detail, target, size_bytes, duration_secs, ref_id
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    entry.kind.as_str(),
                    entry.device_id.as_bytes().as_slice(),
                    entry.device_name,
                    i64::from(entry.incoming),
                    entry.timestamp,
                    entry.title,
                    entry.detail,
                    entry.target,
                    entry.size_bytes.min(i64::MAX as u64) as i64,
                    entry.duration_secs.min(i64::MAX as u64) as i64,
                    entry.ref_id,
                ],
            )?;
            let id = tx.last_insert_rowid();
            purge_timeline_conn(&tx, now_unix, retention)?;
            tx.commit()?;
            Ok(id)
        })
    }

    pub fn update_timeline_by_ref(
        &self,
        ref_id: &str,
        kind: TimelineKind,
        title: &str,
        detail: &str,
        target: &str,
        size_bytes: u64,
    ) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "UPDATE timeline SET kind = ?2, title = ?3, detail = ?4, target = ?5, size_bytes = ?6
                 WHERE ref_id = ?1",
                params![ref_id, kind.as_str(), title, detail, target, size_bytes.min(i64::MAX as u64) as i64],
            )
            .map(|n| n > 0)
        })
    }

    pub fn update_timeline_kind_by_ref(&self, ref_id: &str, kind: TimelineKind) -> Result<bool> {
        self.with(|c| {
            c.execute("UPDATE timeline SET kind = ?2 WHERE ref_id = ?1", params![ref_id, kind.as_str()])
                .map(|n| n > 0)
        })
    }

    pub fn update_timeline_duration(&self, id: i64, duration_secs: u64) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "UPDATE timeline SET duration_secs = ?2 WHERE id = ?1",
                params![id, duration_secs.min(i64::MAX as u64) as i64],
            )
            .map(|n| n > 0)
        })
    }

    pub fn delete_timeline(&self, id: i64) -> Result<bool> {
        self.with(|c| c.execute("DELETE FROM timeline WHERE id = ?1", [id]).map(|n| n > 0))
    }

    /// Whether `device` already has a chat note with `ref_id` here.
    pub fn chat_note_exists(&self, device: &DeviceId, ref_id: &str) -> Result<bool> {
        self.with(|c| {
            c.query_row(
                "SELECT 1 FROM timeline WHERE kind = 'message' AND device_id = ?1 AND ref_id = ?2",
                params![device.as_bytes().as_slice(), ref_id],
                |_| Ok(()),
            )
            .optional()
            .map(|row| row.is_some())
        })
    }

    /// Changes the text of a chat note with `device`. Only a note in that
    /// chat, written by `incoming` (true: the device; false: this one).
    pub fn edit_chat_note(
        &self,
        device: &DeviceId,
        ref_id: &str,
        incoming: bool,
        text: &str,
    ) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "UPDATE timeline SET detail = ?4
                 WHERE kind = 'message' AND device_id = ?1 AND ref_id = ?2 AND incoming = ?3",
                params![device.as_bytes().as_slice(), ref_id, i64::from(incoming), text],
            )
            .map(|n| n > 0)
        })
    }

    /// Deletes a chat note with `device`, and nothing else.
    pub fn delete_chat_note(&self, device: &DeviceId, ref_id: &str) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "DELETE FROM timeline WHERE kind = 'message' AND device_id = ?1 AND ref_id = ?2",
                params![device.as_bytes().as_slice(), ref_id],
            )
            .map(|n| n > 0)
        })
    }

    /// Whether the chat with `device` has any notes on this device.
    pub fn has_chat_notes(&self, device: &DeviceId) -> Result<bool> {
        self.with(|c| {
            c.query_row(
                "SELECT EXISTS(SELECT 1 FROM timeline
                 WHERE device_id = ?1 AND kind = 'message' AND ref_id GLOB 'chat:?*')",
                [device.as_bytes().as_slice()],
                |row| row.get(0),
            )
        })
    }

    /// Deletes every note of the chat with `device` here, and nothing else:
    /// the files, photos and recordings sent between the two stay. Returns
    /// how many went.
    pub fn clear_chat_notes(&self, device: &DeviceId) -> Result<usize> {
        self.with(|c| {
            c.execute(
                "DELETE FROM timeline WHERE device_id = ?1 AND kind = 'message' AND ref_id GLOB 'chat:?*'",
                [device.as_bytes().as_slice()],
            )
        })
    }

    /// Keeps chat notes `days` days (`0`: no age limit of their own) and
    /// deletes the older ones at once. Returns how many went.
    pub fn set_chat_retention_days(&self, days: u32, now_unix: i64) -> Result<usize> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute(
                "INSERT INTO meta (key, value) VALUES ('chat_max_days', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [days.to_string()],
            )?;
            let removed = purge_chat_notes_conn(&tx, now_unix)?;
            tx.commit()?;
            Ok(removed)
        })
    }

    /// Deletes the chat notes older than the kept days. Returns how many went.
    pub fn purge_chat_notes(&self, now_unix: i64) -> Result<usize> {
        self.with(|c| purge_chat_notes_conn(c, now_unix))
    }

    /// How many chat notes, in every chat, keeping them `days` days would
    /// delete now: the ones older than that. `0` for `days == 0`.
    pub fn count_chat_notes_older_than(&self, days: u32, now_unix: i64) -> Result<u64> {
        if days == 0 || now_unix <= 0 {
            return Ok(0);
        }
        self.with(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM timeline WHERE kind = 'message' AND ref_id GLOB 'chat:?*'
                 AND timestamp < ?1 - ?2 * 86400",
                params![now_unix, i64::from(days)],
                |row| row.get::<_, i64>(0),
            )
            .map(|n| u64::try_from(n).unwrap_or(0))
        })
    }

    pub fn delete_timeline_by_ref(&self, ref_id: &str) -> Result<bool> {
        self.with(|c| c.execute("DELETE FROM timeline WHERE ref_id = ?1", [ref_id]).map(|n| n > 0))
    }

    pub fn delete_timeline_clips(&self) -> Result<usize> {
        self.with(|c| c.execute("DELETE FROM timeline WHERE kind = 'clip'", []))
    }

    pub fn clear_timeline(&self) -> Result<usize> {
        self.with(|c| c.execute("DELETE FROM timeline", []))
    }

    #[cfg(test)]
    pub fn get_timeline(&self, id: i64) -> Result<Option<TimelineEntry>> {
        self.with(|c| {
            c.query_row(&format!("{SELECT_TIMELINE} WHERE id = ?1"), [id], row_to_timeline).optional()
        })
    }

    pub fn query_timeline(
        &self,
        query: &TimelineQuery,
        matching_clip_refs: &[String],
    ) -> Result<TimelinePage> {
        let limit = if query.limit == 0 {
            DEFAULT_TIMELINE_PAGE_LIMIT
        } else {
            query.limit.min(MAX_TIMELINE_PAGE_LIMIT)
        };
        let search_trimmed = query.search.as_deref().map(str::trim).filter(|s| !s.is_empty());
        self.with(|c| {
            let mut clauses: Vec<String> = Vec::new();
            let mut values: Vec<rusqlite::types::Value> = Vec::new();

            if let Some(kind) = query.kind {
                values.push(rusqlite::types::Value::Text(kind.as_str().to_owned()));
                clauses.push(format!("kind = ?{}", values.len()));
            }
            if let Some(device) = &query.device {
                values.push(rusqlite::types::Value::Blob(device.as_bytes().to_vec()));
                clauses.push(format!("device_id = ?{}", values.len()));
            }
            if let Some(search) = search_trimmed {
                let pattern = format!("%{}%", escape_like(&search.to_lowercase()));
                values.push(rusqlite::types::Value::Text(pattern));
                let idx = values.len();
                let mut search_or = format!(
                    "(lower(title) LIKE ?{idx} ESCAPE '\\' \
                     OR lower(detail) LIKE ?{idx} ESCAPE '\\' \
                     OR lower(device_name) LIKE ?{idx} ESCAPE '\\'"
                );
                if !matching_clip_refs.is_empty() {
                    let mut placeholders = Vec::with_capacity(matching_clip_refs.len());
                    for r in matching_clip_refs {
                        values.push(rusqlite::types::Value::Text(r.clone()));
                        placeholders.push(format!("?{}", values.len()));
                    }
                    search_or.push_str(&format!(" OR ref_id IN ({})", placeholders.join(", ")));
                }
                search_or.push(')');
                clauses.push(search_or);
            }

            let where_sql = if clauses.is_empty() {
                String::new()
            } else {
                format!(" WHERE {}", clauses.join(" AND "))
            };

            let total_sql = format!("SELECT COUNT(*) FROM timeline{where_sql}");
            let total: i64 = c.query_row(
                &total_sql,
                rusqlite::params_from_iter(values.iter()),
                |r| r.get(0),
            )?;
            let total = u32::try_from(total.max(0)).unwrap_or(u32::MAX);

            values.push(rusqlite::types::Value::Integer(i64::from(limit)));
            let limit_idx = values.len();
            values.push(rusqlite::types::Value::Integer(i64::from(query.offset)));
            let offset_idx = values.len();

            let page_sql = format!(
                "{SELECT_TIMELINE}{where_sql} ORDER BY timestamp DESC, id DESC LIMIT ?{limit_idx} OFFSET ?{offset_idx}"
            );
            let mut stmt = c.prepare_cached(&page_sql)?;
            let entries: Vec<TimelineEntry> = stmt
                .query_map(rusqlite::params_from_iter(values.iter()), row_to_timeline)?
                .collect::<rusqlite::Result<Vec<_>>>()?;

            let loaded = query.offset.saturating_add(entries.len() as u32);
            Ok(TimelinePage {
                entries,
                total,
                has_more: loaded < total,
            })
        })
    }

    // ---- Unified conversations (`MessagingStyle` notifications) ----

    pub fn upsert_chat_notification(
        &self,
        peer: &DeviceId,
        n: &Notification,
        app_icon: Option<&[u8]>,
        is_snapshot: bool,
    ) -> Result<Option<String>> {
        if !is_chat_notification(n) {
            return Ok(None);
        }
        let peer_str = peer.to_string();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let thread = upsert_chat_notification_tx(&tx, &peer_str, n, app_icon, is_snapshot)?;
            if let Some(thread_id) = &thread {
                prune_chat_conn(&tx, &peer_str, thread_id)?;
            }
            tx.commit()?;
            Ok(thread)
        })
    }

    /// Records many notifications (a phone's snapshot after it connects) in one
    /// transaction, pruning each touched thread and the thread list once at the
    /// end instead of after every item. Returns the last thread that changed.
    pub fn upsert_chat_notifications_batch(
        &self,
        peer: &DeviceId,
        items: &[(Notification, Option<Vec<u8>>)],
        is_snapshot: bool,
    ) -> Result<Option<String>> {
        if !items.iter().any(|(n, _)| is_chat_notification(n)) {
            return Ok(None);
        }
        let peer_str = peer.to_string();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let mut last_changed = None;
            let mut touched: Vec<String> = Vec::new();
            for (n, icon) in items {
                if let Some(thread_id) =
                    upsert_chat_notification_tx(&tx, &peer_str, n, icon.as_deref(), is_snapshot)?
                {
                    if !touched.contains(&thread_id) {
                        touched.push(thread_id.clone());
                    }
                    last_changed = Some(thread_id);
                }
            }
            for thread_id in &touched {
                prune_chat_messages_conn(&tx, &peer_str, thread_id)?;
            }
            if !touched.is_empty() {
                prune_chat_threads_conn(&tx, &peer_str)?;
            }
            tx.commit()?;
            Ok(last_changed)
        })
    }

    pub fn append_chat_reply(
        &self,
        peer: &DeviceId,
        thread_id: &str,
        text: &str,
        time_ms: i64,
    ) -> Result<bool> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(false);
        }
        let peer_str = peer.to_string();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let exists_thread: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM chat_threads WHERE peer = ?1 AND thread_id = ?2",
                    params![peer_str, thread_id],
                    |r| r.get(0),
                )
                .optional()?;
            if exists_thread.is_none() {
                return Ok(false);
            }
            let dup: Option<i64> = tx
                .query_row(
                    "SELECT id FROM chat_messages
                     WHERE peer = ?1 AND thread_id = ?2 AND self_sent = 1
                       AND text = ?3 AND ABS(time_ms - ?4) <= 2000
                     LIMIT 1",
                    params![peer_str, thread_id, trimmed, time_ms],
                    |r| r.get(0),
                )
                .optional()?;
            if dup.is_none() {
                tx.execute(
                    "INSERT INTO chat_messages (peer, thread_id, sender, text, time_ms, self_sent, avatar)
                     VALUES (?1, ?2, NULL, ?3, ?4, 1, NULL)",
                    params![peer_str, thread_id, trimmed, time_ms],
                )?;
            }
            let snippet = format!("You: {trimmed}");
            tx.execute(
                "UPDATE chat_threads
                 SET snippet = ?3,
                     last_sender = NULL,
                     updated_ms = MAX(updated_ms, ?4),
                     unread = 0
                 WHERE peer = ?1 AND thread_id = ?2",
                params![peer_str, thread_id, snippet, time_ms],
            )?;
            prune_chat_messages_conn(&tx, &peer_str, thread_id)?;
            tx.commit()?;
            Ok(true)
        })
    }

    pub fn append_chat_reply_by_key(
        &self,
        peer: &DeviceId,
        notification_key: &str,
        text: &str,
        time_ms: i64,
    ) -> Result<Option<String>> {
        let peer_str = peer.to_string();
        let thread_id: Option<String> = self.with(|c| {
            c.query_row(
                "SELECT thread_id FROM chat_threads
                 WHERE peer = ?1 AND notification_key = ?2
                 ORDER BY updated_ms DESC LIMIT 1",
                params![peer_str, notification_key],
                |r| r.get(0),
            )
            .optional()
        })?;
        let Some(tid) = thread_id else {
            return Ok(None);
        };
        if self.append_chat_reply(peer, &tid, text, time_ms)? { Ok(Some(tid)) } else { Ok(None) }
    }

    pub fn mark_chat_notification_removed(
        &self,
        peer: &DeviceId,
        notification_key: &str,
    ) -> Result<Option<String>> {
        let peer_str = peer.to_string();
        self.with(|c| {
            let thread_id: Option<String> = c
                .query_row(
                    "SELECT thread_id FROM chat_threads
                     WHERE peer = ?1 AND notification_key = ?2 AND active = 1
                     ORDER BY updated_ms DESC LIMIT 1",
                    params![peer_str, notification_key],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(ref tid) = thread_id {
                c.execute(
                    "UPDATE chat_threads SET active = 0, unread = 0
                     WHERE peer = ?1 AND thread_id = ?2",
                    params![peer_str, tid],
                )?;
            }
            Ok(thread_id)
        })
    }

    pub fn chat_threads(&self, peer: &DeviceId) -> Result<Vec<ChatThreadRecord>> {
        let peer_str = peer.to_string();
        let peer_id = *peer;
        self.with(|c| {
            let mut stmt = c.prepare_cached(&format!(
                "{SELECT_CHAT_THREADS} WHERE peer = ?1 ORDER BY updated_ms DESC, thread_id ASC"
            ))?;
            stmt.query_map([&peer_str], |r| row_to_chat_thread(&peer_id, r))?.collect()
        })
    }

    pub fn chat_thread(&self, peer: &DeviceId, thread_id: &str) -> Result<Option<ChatThreadRecord>> {
        let peer_str = peer.to_string();
        let peer_id = *peer;
        self.with(|c| {
            c.query_row(
                &format!("{SELECT_CHAT_THREADS} WHERE peer = ?1 AND thread_id = ?2"),
                params![peer_str, thread_id],
                |r| row_to_chat_thread(&peer_id, r),
            )
            .optional()
        })
    }

    pub fn chat_messages(
        &self,
        peer: &DeviceId,
        thread_id: &str,
        limit: usize,
    ) -> Result<Vec<ChatMessageRecord>> {
        let peer_str = peer.to_string();
        let peer_id = *peer;
        let capped = limit.clamp(1, MAX_CHAT_MESSAGES_PER_THREAD) as i64;
        self.with(|c| {
            let mut stmt = c.prepare_cached(
                "SELECT id, thread_id, sender, text, time_ms, self_sent, avatar
                 FROM chat_messages
                 WHERE peer = ?1 AND thread_id = ?2 AND deleted = 0
                 ORDER BY time_ms DESC, id DESC
                 LIMIT ?3",
            )?;
            stmt.query_map(params![peer_str, thread_id, capped], |r| row_to_chat_message(&peer_id, r))?
                .collect()
        })
    }

    pub fn mark_chat_thread_read(&self, peer: &DeviceId, thread_id: &str) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            c.execute(
                "UPDATE chat_threads SET unread = 0 WHERE peer = ?1 AND thread_id = ?2 AND unread != 0",
                params![peer_str, thread_id],
            )
            .map(|n| n > 0)
        })
    }

    /// Deletes one message of a chat conversation, by its row ID. The row stays,
    /// hidden and without its picture: the next notification repeats the recent
    /// messages, and finding it there keeps it from coming back as a new one.
    pub fn delete_chat_message(&self, peer: &DeviceId, thread_id: &str, id: i64) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            c.execute(
                "UPDATE chat_messages SET deleted = 1, avatar = NULL
                 WHERE peer = ?1 AND thread_id = ?2 AND id = ?3 AND deleted = 0",
                params![peer_str, thread_id, id],
            )
            .map(|n| n > 0)
        })
    }

    pub fn delete_chat_thread(&self, peer: &DeviceId, thread_id: &str) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute(
                "DELETE FROM chat_messages WHERE peer = ?1 AND thread_id = ?2",
                params![peer_str, thread_id],
            )?;
            let removed = tx.execute(
                "DELETE FROM chat_threads WHERE peer = ?1 AND thread_id = ?2",
                params![peer_str, thread_id],
            )? > 0;
            tx.commit()?;
            Ok(removed)
        })
    }

    pub fn clear_chat_threads(&self) -> Result<usize> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute("DELETE FROM chat_messages", [])?;
            let removed = tx.execute("DELETE FROM chat_threads", [])?;
            tx.commit()?;
            Ok(removed)
        })
    }

    pub fn delete_timeline_kind(&self, kind: TimelineKind) -> Result<u64> {
        self.with(|c| c.execute("DELETE FROM timeline WHERE kind = ?1", [kind.as_str()]).map(|n| n as u64))
    }

    pub fn timeline_count_by_kind(&self, kind: TimelineKind) -> Result<u32> {
        self.with(|c| {
            let n: i64 =
                c.query_row("SELECT COUNT(*) FROM timeline WHERE kind = ?1", [kind.as_str()], |r| r.get(0))?;
            Ok(u32::try_from(n.max(0)).unwrap_or(u32::MAX))
        })
    }

    pub fn timeline_total_count(&self) -> Result<u32> {
        self.with(|c| {
            let n: i64 = c.query_row("SELECT COUNT(*) FROM timeline", [], |r| r.get(0))?;
            Ok(u32::try_from(n.max(0)).unwrap_or(u32::MAX))
        })
    }

    pub fn chat_cache_counts(&self) -> Result<(u32, u32)> {
        self.with(|c| {
            let threads: i64 = c.query_row("SELECT COUNT(*) FROM chat_threads", [], |r| r.get(0))?;
            let msgs: i64 = c.query_row("SELECT COUNT(*) FROM chat_messages", [], |r| r.get(0))?;
            Ok((
                u32::try_from(threads.max(0)).unwrap_or(u32::MAX),
                u32::try_from(msgs.max(0)).unwrap_or(u32::MAX),
            ))
        })
    }

    pub fn clear_all_history_and_cache(&self) -> Result<()> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute("DELETE FROM timeline", [])?;
            tx.execute("DELETE FROM chat_messages", [])?;
            tx.execute("DELETE FROM chat_threads", [])?;
            tx.commit()?;
            let _ = c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            Ok(())
        })
    }

    // ---- Persistent Outgoing Send Queue ----

    /// On node startup, resets any items left in `'sending'` state back to `'waiting'`
    /// (`next_retry_ms = 0`) so they resume cleanly when the peer reconnects.
    pub fn reset_interrupted_sending(&self) -> Result<usize> {
        self.with(|c| {
            c.execute(
                "UPDATE send_queue
                 SET status = 'waiting', next_retry_ms = 0, error_msg = NULL
                 WHERE status = 'sending'",
                [],
            )
        })
    }

    /// Resets `next_retry_ms = 0` on all `'waiting'` queue items for `peer` when the peer disconnects.
    pub fn clear_send_queue_retry_delays(&self, peer: &DeviceId) -> Result<usize> {
        let peer_str = peer.to_string();
        self.with(|c| {
            c.execute(
                "UPDATE send_queue
                 SET next_retry_ms = 0
                 WHERE peer_id = ?1 AND status = 'waiting' AND next_retry_ms != 0",
                [&peer_str],
            )
        })
    }

    /// Reassigns queued outgoing items from `from` to `to` when deduplicating a re-paired device.
    pub fn reassign_send_queue_peer(&self, from: &DeviceId, to: &DeviceId) -> Result<usize> {
        let from_str = from.to_string();
        let to_str = to.to_string();
        self.with(|c| {
            c.execute("UPDATE send_queue SET peer_id = ?1 WHERE peer_id = ?2", params![to_str, from_str])
        })
    }

    // ---- Persisted Cancelled Transfers ----

    /// Persists that `(peer, transfer_id)` was cancelled so neither a restart nor
    /// a reconnect can resume or accept it again. `notify_peer` is `true` for
    /// locally initiated cancels that should be sent to `peer` if offline.
    pub fn record_cancelled_transfer(
        &self,
        peer: &DeviceId,
        transfer_id: &str,
        now_unix: i64,
        notify_peer: bool,
    ) -> Result<()> {
        if transfer_id.is_empty() {
            return Ok(());
        }
        let peer_str = peer.to_string();
        let notify = i64::from(notify_peer);
        self.with(|c| {
            c.execute(
                "INSERT INTO cancelled_transfers (peer_id, transfer_id, cancelled_at, notify_peer)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(peer_id, transfer_id) DO UPDATE SET
                    cancelled_at = MAX(cancelled_at, excluded.cancelled_at),
                    notify_peer = excluded.notify_peer",
                params![peer_str, transfer_id, now_unix, notify],
            )?;
            Ok(())
        })
    }

    /// Returns whether `(peer, transfer_id)` was persisted as cancelled.
    #[cfg(test)]
    pub fn is_transfer_cancelled(&self, peer: &DeviceId, transfer_id: &str) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            let found: Option<i64> = c
                .query_row(
                    "SELECT 1 FROM cancelled_transfers WHERE peer_id = ?1 AND transfer_id = ?2",
                    params![peer_str, transfer_id],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(found.is_some())
        })
    }

    /// Lists all persisted cancelled `(peer, transfer_id)` pairs (loaded on node start).
    pub fn list_cancelled_transfers(&self) -> Result<Vec<(DeviceId, String)>> {
        self.with(|c| {
            let mut stmt = c.prepare_cached("SELECT peer_id, transfer_id FROM cancelled_transfers")?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut out = Vec::with_capacity(rows.len());
            for (peer_str, transfer_id) in rows {
                if let Ok(peer) = peer_str.parse::<DeviceId>() {
                    out.push((peer, transfer_id));
                }
            }
            Ok(out)
        })
    }

    /// Lists transfer IDs cancelled locally for `peer` whose `files.cancel` has
    /// not yet been sent on a live connection.
    pub fn pending_cancel_notifications(&self, peer: &DeviceId) -> Result<Vec<String>> {
        let peer_str = peer.to_string();
        self.with(|c| {
            let mut stmt = c.prepare_cached(
                "SELECT transfer_id FROM cancelled_transfers
                 WHERE peer_id = ?1 AND notify_peer != 0
                 ORDER BY cancelled_at ASC",
            )?;
            let mapped = stmt.query_map([&peer_str], |r| r.get(0))?;
            mapped.collect::<rusqlite::Result<Vec<String>>>()
        })
    }

    /// Marks `files.cancel` for `(peer, transfer_id)` as delivered to `peer`.
    pub fn clear_cancel_notification(&self, peer: &DeviceId, transfer_id: &str) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            c.execute(
                "UPDATE cancelled_transfers
                 SET notify_peer = 0
                 WHERE peer_id = ?1 AND transfer_id = ?2 AND notify_peer != 0",
                params![peer_str, transfer_id],
            )
            .map(|n| n > 0)
        })
    }

    /// Drops cancelled transfer records older than `cutoff_unix` and caps the table size.
    pub fn prune_cancelled_transfers(&self, cutoff_unix: i64) -> Result<usize> {
        self.with(|c| {
            let mut removed =
                c.execute("DELETE FROM cancelled_transfers WHERE cancelled_at < ?1", [cutoff_unix])?;
            let count: i64 = c.query_row("SELECT COUNT(*) FROM cancelled_transfers", [], |r| r.get(0))?;
            let count_usize = usize::try_from(count.max(0)).unwrap_or(0);
            if count_usize > MAX_CANCELLED_TRANSFERS {
                let excess = (count_usize - MAX_CANCELLED_TRANSFERS) as i64;
                removed += c.execute(
                    "DELETE FROM cancelled_transfers
                     WHERE rowid IN (
                         SELECT rowid FROM cancelled_transfers
                         ORDER BY cancelled_at ASC
                         LIMIT ?1
                     )",
                    [excess],
                )?;
            }
            Ok(removed)
        })
    }

    /// Reassigns persisted cancelled transfer records when deduplicating a re-paired device.
    pub fn reassign_cancelled_transfers_peer(&self, from: &DeviceId, to: &DeviceId) -> Result<usize> {
        let from_str = from.to_string();
        let to_str = to.to_string();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let moved = tx.execute(
                "UPDATE OR IGNORE cancelled_transfers SET peer_id = ?1 WHERE peer_id = ?2",
                params![to_str, from_str],
            )?;
            tx.execute("DELETE FROM cancelled_transfers WHERE peer_id = ?1", [&from_str])?;
            tx.commit()?;
            Ok(moved)
        })
    }

    /// Checks whether adding one active item that stages `staged_bytes` fits
    /// within [`MAX_QUEUE_ACTIVE_ITEMS`] and [`MAX_QUEUE_ACTIVE_BYTES`].
    /// Returns the remaining staging byte budget on success, or records and
    /// returns [`Error::QueueFull`] without copying anything first.
    pub fn check_queue_capacity(&self, kind: QueueKind, staged_bytes: u64) -> Result<u64> {
        let (active_count, current_bytes) = self.with(|c| {
            let count: i64 = c.query_row(
                "SELECT COUNT(*) FROM send_queue WHERE status IN ('waiting', 'sending')",
                [],
                |r| r.get(0),
            )?;
            let bytes: i64 = c.query_row(
                "SELECT COALESCE(SUM(staged_bytes), 0) FROM send_queue
                 WHERE status IN ('waiting', 'sending')
                   AND kind IN ('files', 'folder', 'handoff_document', 'recording', 'clipboard_image')",
                [],
                |r| r.get(0),
            )?;
            Ok((
                usize::try_from(count.max(0)).unwrap_or(usize::MAX),
                u64::try_from(bytes.max(0)).unwrap_or(u64::MAX),
            ))
        })?;
        if active_count >= MAX_QUEUE_ACTIVE_ITEMS {
            return Err(record_queue_full(
                kind,
                QueueFullError {
                    kind: QueueFullKind::TooManyItems,
                    requested: 1,
                    used: active_count as u64,
                    limit: MAX_QUEUE_ACTIVE_ITEMS as u64,
                },
            ));
        }
        if staged_bytes > 0 && current_bytes.saturating_add(staged_bytes) > MAX_QUEUE_ACTIVE_BYTES {
            return Err(record_queue_full(
                kind,
                QueueFullError {
                    kind: QueueFullKind::BytesLimit,
                    requested: staged_bytes,
                    used: current_bytes,
                    limit: MAX_QUEUE_ACTIVE_BYTES,
                },
            ));
        }
        Ok(MAX_QUEUE_ACTIVE_BYTES.saturating_sub(current_bytes))
    }

    /// Enqueues a new outgoing item for `peer` in `send_queue`.
    ///
    /// - Enforces `MAX_QUEUE_ACTIVE_ITEMS` (200), `MAX_QUEUE_ACTIVE_BYTES` (10 GiB of copies; see
    ///   [`QueuePayload::staged_bytes`]), and
    ///   `MAX_QUEUE_CLIPBOARD_IMAGE_BYTES` (50 MiB) across active (`waiting` + `sending`) items,
    ///   returning `Error::QueueFull` if exceeded.
    /// - If `payload` is `Clipboard` or `ClipboardImage` and there is already a `waiting`
    ///   clipboard item for `peer`, replaces it and assigns a new `seq = MAX(seq) + 1` so it
    ///   moves to the end of the queue.
    pub fn enqueue_send_item(
        &self,
        id: &str,
        peer: &DeviceId,
        payload: &QueuePayload,
        payload_blob: Option<&[u8]>,
        now_ms: i64,
    ) -> Result<QueueItem> {
        self.enqueue_send_item_with_expiry(id, peer, payload, payload_blob, now_ms, None)
    }

    /// Like [`Self::enqueue_send_item`], optionally overriding `expires_at`
    /// (`Some(0)` means never expire until sent, #1300).
    pub fn enqueue_send_item_with_expiry(
        &self,
        id: &str,
        peer: &DeviceId,
        payload: &QueuePayload,
        payload_blob: Option<&[u8]>,
        now_ms: i64,
        custom_expires_at: Option<i64>,
    ) -> Result<QueueItem> {
        self.enqueue_send_item_inner(id, peer, payload, payload_blob, now_ms, custom_expires_at, false)
            .map(|(item, _)| item)
    }

    /// Enqueues an outgoing file item unless an identical active (`waiting` or
    /// `sending`) item for the same `peer` is already queued; returns
    /// `(item, true)` when newly inserted or `(existing, false)` when matched.
    pub fn enqueue_send_item_or_existing(
        &self,
        id: &str,
        peer: &DeviceId,
        payload: &QueuePayload,
        payload_blob: Option<&[u8]>,
        now_ms: i64,
    ) -> Result<(QueueItem, bool)> {
        self.enqueue_send_item_inner(id, peer, payload, payload_blob, now_ms, None, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn enqueue_send_item_inner(
        &self,
        id: &str,
        peer: &DeviceId,
        payload: &QueuePayload,
        payload_blob: Option<&[u8]>,
        now_ms: i64,
        custom_expires_at: Option<i64>,
        dedupe_active_files: bool,
    ) -> Result<(QueueItem, bool)> {
        let kind = payload.kind();
        if kind == QueueKind::ClipboardImage {
            let blob_len = payload_blob.map_or(0, <[u8]>::len);
            if blob_len > MAX_QUEUE_CLIPBOARD_IMAGE_BYTES
                || bytes_from_len(blob_len) > MAX_QUEUE_CLIPBOARD_IMAGE_BYTES as u64
            {
                return Err(record_queue_full(
                    kind,
                    QueueFullError {
                        kind: QueueFullKind::ClipboardImageTooLarge,
                        requested: bytes_from_len(blob_len),
                        used: 0,
                        limit: MAX_QUEUE_CLIPBOARD_IMAGE_BYTES as u64,
                    },
                ));
            }
        }
        let ttl_ms = kind.ttl_ms();
        let expires_at = custom_expires_at.unwrap_or_else(|| now_ms.saturating_add(ttl_ms));
        let (title, detail) = payload.title_and_detail();
        let (bytes_total, files_total) = payload.totals(payload_blob);
        let staged_bytes = payload.staged_bytes(payload_blob);
        let payload_json = serde_json::to_string(payload).map_err(|e| Error::Internal(e.to_string()))?;
        // Sealed content goes to disk under a plain label: the real title is
        // worked out from the payload when it's read back.
        let sealed_blob;
        let (stored_title, stored_detail, stored_json, stored_blob) = if kind.is_sealed() {
            let (t, d) = payload.stored_title_and_detail();
            sealed_blob = payload_blob.map(|b| self.queue_seal.seal(b)).transpose()?;
            (t, d, self.queue_seal.seal_json(&payload_json)?, sealed_blob.as_deref())
        } else {
            (title.clone(), detail.clone(), payload_json, payload_blob)
        };
        let peer_str = peer.to_string();
        let files = payload.files_vec();

        let conn = self.lock_conn()?;
        let tx = conn.unchecked_transaction()?;
        let peer_name = lookup_peer_name_conn(&tx, peer);

        if kind.is_clipboard() {
            let existing: Option<(String, i64)> = tx
                .query_row(
                    "SELECT id, seq FROM send_queue
                     WHERE peer_id = ?1 AND status = 'waiting'
                       AND kind IN ('clipboard', 'clipboard_image')
                     ORDER BY seq ASC LIMIT 1",
                    [&peer_str],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((old_id, _old_seq)) = existing {
                tx.execute(
                    "DELETE FROM send_queue
                     WHERE peer_id = ?1 AND status = 'waiting'
                       AND kind IN ('clipboard', 'clipboard_image')
                       AND id != ?2",
                    params![peer_str, old_id],
                )?;
                if kind == QueueKind::ClipboardImage {
                    let active_file_bytes: i64 = tx.query_row(
                        "SELECT COALESCE(SUM(staged_bytes), 0) FROM send_queue
                         WHERE status IN ('waiting', 'sending')
                           AND kind IN ('files', 'folder', 'handoff_document', 'recording', 'clipboard_image')
                           AND id != ?1",
                        [&old_id],
                        |r| r.get(0),
                    )?;
                    let current_bytes = u64::try_from(active_file_bytes.max(0)).unwrap_or(u64::MAX);
                    if current_bytes.saturating_add(staged_bytes) > MAX_QUEUE_ACTIVE_BYTES {
                        return Err(record_queue_full(
                            kind,
                            QueueFullError {
                                kind: QueueFullKind::BytesLimit,
                                requested: staged_bytes,
                                used: current_bytes,
                                limit: MAX_QUEUE_ACTIVE_BYTES,
                            },
                        ));
                    }
                }
                let new_seq: i64 =
                    tx.query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM send_queue", [], |r| r.get(0))?;
                tx.execute(
                    "UPDATE send_queue
                     SET id = ?1, seq = ?2, kind = ?3, created_at = ?4, expires_at = ?5,
                         next_retry_ms = 0, attempts = 0, title = ?6, detail = ?7,
                         payload_json = ?8, payload_blob = ?9,
                         bytes_total = ?10, bytes_done = 0, files_total = 0, files_done = 0,
                         error_msg = NULL, staged_bytes = ?12
                     WHERE id = ?11",
                    params![
                        id,
                        new_seq,
                        kind.as_str(),
                        now_ms,
                        expires_at,
                        stored_title,
                        stored_detail,
                        stored_json,
                        stored_blob,
                        bytes_total as i64,
                        old_id,
                        staged_bytes as i64
                    ],
                )?;
                tx.commit()?;
                return Ok((
                    QueueItem {
                        id: id.to_owned(),
                        seq: new_seq,
                        peer: *peer,
                        peer_name,
                        kind,
                        status: QueueStatus::Waiting,
                        created_at: now_ms,
                        expires_at,
                        attempts: 0,
                        title,
                        detail,
                        bytes_total,
                        bytes_done: 0,
                        files_total: 0,
                        files_done: 0,
                        files: Vec::new(),
                    },
                    true,
                ));
            }
        }

        if dedupe_active_files && kind.is_file_based() {
            let active_rows: Vec<RawQueueRow> = {
                let mut stmt = tx.prepare_cached(&format!(
                    "{SELECT_SEND_QUEUE}
                     WHERE peer_id = ?1 AND kind = ?2 AND status IN ('waiting', 'sending')
                       AND NOT EXISTS (
                           SELECT 1 FROM cancelled_transfers ct
                           WHERE ct.peer_id = send_queue.peer_id AND ct.transfer_id = send_queue.id
                       )
                     ORDER BY seq ASC"
                ))?;
                let mapped = stmt.query_map(params![&peer_str, kind.as_str()], raw_queue_row)?;
                mapped.collect::<rusqlite::Result<Vec<_>>>()?
            };
            for raw in active_rows {
                if let Some((existing_item, existing_payload, _, _)) =
                    decode_queue_row(&tx, &self.queue_seal, raw, false)
                    && same_active_file_payload(&existing_payload, payload)
                {
                    return Ok((existing_item, false));
                }
            }
        }

        let active_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM send_queue WHERE status IN ('waiting', 'sending')",
            [],
            |r| r.get(0),
        )?;
        let active_count_usize = usize::try_from(active_count.max(0)).unwrap_or(usize::MAX);
        if active_count_usize >= MAX_QUEUE_ACTIVE_ITEMS {
            return Err(record_queue_full(
                kind,
                QueueFullError {
                    kind: QueueFullKind::TooManyItems,
                    requested: 1,
                    used: active_count_usize as u64,
                    limit: MAX_QUEUE_ACTIVE_ITEMS as u64,
                },
            ));
        }

        if staged_bytes > 0 {
            let active_file_bytes: i64 = tx.query_row(
                "SELECT COALESCE(SUM(staged_bytes), 0) FROM send_queue
                 WHERE status IN ('waiting', 'sending')
                   AND kind IN ('files', 'folder', 'handoff_document', 'recording', 'clipboard_image')",
                [],
                |r| r.get(0),
            )?;
            let current_bytes = u64::try_from(active_file_bytes.max(0)).unwrap_or(u64::MAX);
            if current_bytes.saturating_add(staged_bytes) > MAX_QUEUE_ACTIVE_BYTES {
                return Err(record_queue_full(
                    kind,
                    QueueFullError {
                        kind: QueueFullKind::BytesLimit,
                        requested: staged_bytes,
                        used: current_bytes,
                        limit: MAX_QUEUE_ACTIVE_BYTES,
                    },
                ));
            }
        }

        let seq: i64 = tx.query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM send_queue", [], |r| r.get(0))?;
        tx.execute(
            "INSERT INTO send_queue (
                id, seq, peer_id, kind, status, created_at, expires_at, next_retry_ms, attempts,
                title, detail, payload_json, payload_blob, bytes_total, bytes_done, files_total, files_done, error_msg,
                staged_bytes
            ) VALUES (?1, ?2, ?3, ?4, 'waiting', ?5, ?6, 0, 0, ?7, ?8, ?9, ?10, ?11, 0, ?12, 0, NULL, ?13)",
            params![
                id,
                seq,
                peer_str,
                kind.as_str(),
                now_ms,
                expires_at,
                stored_title,
                stored_detail,
                stored_json,
                stored_blob,
                bytes_total as i64,
                i64::from(files_total),
                staged_bytes as i64,
            ],
        )?;
        tx.commit()?;

        Ok((
            QueueItem {
                id: id.to_owned(),
                seq,
                peer: *peer,
                peer_name,
                kind,
                status: QueueStatus::Waiting,
                created_at: now_ms,
                expires_at,
                attempts: 0,
                title,
                detail,
                bytes_total,
                bytes_done: 0,
                files_total,
                files_done: 0,
                files,
            },
            true,
        ))
    }

    /// Marks any `'waiting'` queue items whose `expires_at <= now_ms` as `'expired'`
    /// with the appropriate per-type expiry message and deletes any staged files.
    /// Returns how many items expired.
    pub fn expire_stale_queue_items(&self, now_ms: i64) -> Result<usize> {
        // Staged files stay, as for a failed item, so Retry still has them;
        // clearing finished items removes them.
        let expired: Vec<String> = self.with(|c| {
            let mut stmt = c.prepare_cached(
                "SELECT id, kind FROM send_queue WHERE status = 'waiting' AND expires_at > 0 AND expires_at <= ?1",
            )?;
            let stale: Vec<(String, String)> = stmt
                .query_map([now_ms], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if stale.is_empty() {
                return Ok(Vec::new());
            }
            let tx = c.unchecked_transaction()?;
            let mut out = Vec::with_capacity(stale.len());
            for (id, kind_str) in stale {
                let kind = QueueKind::from_str_opt(&kind_str).unwrap_or(QueueKind::Files);
                // Nothing keeps a clip or link past its deadline, not even for Retry.
                if kind.is_sealed() {
                    if tx.execute("DELETE FROM send_queue WHERE id = ?1", [&id])? > 0 {
                        out.push(id);
                    }
                    continue;
                }
                let msg = kind.expiry_error_message();
                let updated = tx.execute(
                    "UPDATE send_queue
                     SET status = 'expired', next_retry_ms = 0, error_msg = ?2
                     WHERE id = ?1 AND status = 'waiting'",
                    params![id, msg],
                )?;
                if updated > 0 {
                    out.push(id);
                }
            }
            tx.commit()?;
            Ok(out)
        })?;
        Ok(expired.len())
    }

    /// Reapplies `policy` to waiting clipboard items in `send_queue` (#1300):
    /// drops them when `Never` or past the new deadline, clears expiry when
    /// `UntilSent`, or updates `expires_at` relative to each item's `created_at`.
    pub fn apply_clipboard_queue_expiry(&self, policy: OfflineClipboardExpiry, now_ms: i64) -> Result<usize> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let changed = match policy {
                OfflineClipboardExpiry::Never => tx.execute(
                    "DELETE FROM send_queue WHERE status = 'waiting' AND kind IN ('clipboard', 'clipboard_image')",
                    [],
                )?,
                OfflineClipboardExpiry::UntilSent => tx.execute(
                    "UPDATE send_queue SET expires_at = 0
                     WHERE status = 'waiting' AND kind IN ('clipboard', 'clipboard_image') AND expires_at != 0",
                    [],
                )?,
                OfflineClipboardExpiry::ExpireAfterMs(ttl_ms) => {
                    let mut stmt = tx.prepare_cached(
                        "SELECT id, created_at FROM send_queue
                         WHERE status = 'waiting' AND kind IN ('clipboard', 'clipboard_image')",
                    )?;
                    let rows: Vec<(String, i64)> = stmt
                        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    drop(stmt);
                    let mut count = 0usize;
                    for (id, created_at) in rows {
                        let next_exp = created_at.saturating_add(ttl_ms);
                        if OfflineClipboardExpiry::is_expired(next_exp, now_ms) {
                            count += tx.execute("DELETE FROM send_queue WHERE id = ?1", [&id])?;
                        } else {
                            count += tx.execute(
                                "UPDATE send_queue SET expires_at = ?2 WHERE id = ?1 AND expires_at != ?2",
                                params![id, next_exp],
                            )?;
                        }
                    }
                    count
                }
            };
            tx.commit()?;
            Ok(changed)
        })
    }

    /// Lists items in `send_queue` (for `peer` when `Some`, or all peers when `None`),
    /// ordered by `seq ASC`.
    pub fn list_send_queue(&self, peer: Option<&DeviceId>) -> Result<Vec<QueueItem>> {
        self.with(|c| {
            let rows: Vec<RawQueueRow> = if let Some(p) = peer {
                let peer_str = p.to_string();
                let mut stmt =
                    c.prepare_cached(&format!("{SELECT_SEND_QUEUE} WHERE peer_id = ?1 ORDER BY seq ASC"))?;
                let mapped = stmt.query_map([&peer_str], raw_queue_row)?;
                mapped.collect::<rusqlite::Result<Vec<_>>>()?
            } else {
                let mut stmt = c.prepare_cached(&format!("{SELECT_SEND_QUEUE} ORDER BY seq ASC"))?;
                let mapped = stmt.query_map([], raw_queue_row)?;
                mapped.collect::<rusqlite::Result<Vec<_>>>()?
            };
            let mut out = Vec::with_capacity(rows.len());
            for raw in rows {
                if let Some((item, _, _, _)) = decode_queue_row(c, &self.queue_seal, raw, false) {
                    out.push(item);
                }
            }
            Ok(out)
        })
    }

    /// Returns whether `peer` has any `'waiting'` or `'sending'` items in `send_queue`.
    pub fn has_active_queue_for_peer(&self, peer: &DeviceId) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            let count: i64 = c.query_row(
                "SELECT COUNT(*) FROM send_queue WHERE peer_id = ?1 AND status IN ('waiting', 'sending')",
                [&peer_str],
                |r| r.get(0),
            )?;
            Ok(count > 0)
        })
    }

    /// Whether `peer` has clipboard items, links, alerts or camera requests
    /// waiting or on their way: a new one queues behind them to keep their
    /// order. Files don't count; they have a lane of their own ([`QueueLane`]).
    pub fn has_active_messages_for_peer(&self, peer: &DeviceId) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            let found: Option<i64> = c
                .query_row(
                    &format!(
                        "SELECT 1 FROM send_queue WHERE peer_id = ?1 AND status IN ('waiting', 'sending') AND {} LIMIT 1",
                        QueueLane::Messages.kind_sql()
                    ),
                    [&peer_str],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(found.is_some())
        })
    }

    /// Returns the head-of-line (`seq ASC LIMIT 1`) `'waiting'` item in `lane` for `peer` along
    /// with its decoded `QueuePayload`, optional `payload_blob`, and `next_retry_ms`.
    pub(crate) fn head_waiting_item_for_peer(
        &self,
        peer: &DeviceId,
        lane: QueueLane,
    ) -> Result<Option<DecodedQueueRow>> {
        let peer_str = peer.to_string();
        self.with(|c| {
            let raw = c
                .query_row(
                    &format!(
                        "{SELECT_SEND_QUEUE_WITH_BLOB}
                         WHERE peer_id = ?1 AND status = 'waiting' AND {}
                         ORDER BY seq ASC LIMIT 1",
                        lane.kind_sql()
                    ),
                    [&peer_str],
                    raw_queue_row_with_blob,
                )
                .optional()?;
            Ok(raw.and_then(|r| decode_queue_row(c, &self.queue_seal, r, true)))
        })
    }

    /// Returns a specific queue item by `id` along with its `QueuePayload`, `payload_blob`, and `next_retry_ms`.
    pub fn get_queue_item(&self, id: &str) -> Result<Option<DecodedQueueRow>> {
        self.with(|c| {
            let raw = c
                .query_row(
                    &format!("{SELECT_SEND_QUEUE_WITH_BLOB} WHERE id = ?1"),
                    [id],
                    raw_queue_row_with_blob,
                )
                .optional()?;
            Ok(raw.and_then(|r| decode_queue_row(c, &self.queue_seal, r, true)))
        })
    }

    /// Each device and lane with an item waiting.
    pub(crate) fn lanes_with_waiting_items(&self) -> Result<Vec<(DeviceId, QueueLane)>> {
        self.with(|c| {
            let mut stmt =
                c.prepare_cached("SELECT DISTINCT peer_id, kind FROM send_queue WHERE status = 'waiting'")?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut lanes = Vec::new();
            for (peer, kind) in rows {
                let (Ok(peer), Some(kind)) = (peer.parse::<DeviceId>(), QueueKind::from_str_opt(&kind))
                else {
                    continue;
                };
                if !lanes.contains(&(peer, kind.lane())) {
                    lanes.push((peer, kind.lane()));
                }
            }
            Ok(lanes)
        })
    }

    /// Computes the earliest wakeup timestamp (`expires_at` across all waiting items, or
    /// `next_retry_ms` across waiting items for `online_peers`), or `None` if no items are waiting.
    ///
    /// Retries in a lane listed in `busy_lanes` are left out: that lane's worker is already
    /// on it and wakes the coordinator when it stops, so counting them would only make the
    /// coordinator spin while the worker is busy with something else in the same lane.
    pub(crate) fn next_queue_wake_ms(
        &self,
        online_peers: &[DeviceId],
        busy_lanes: &std::collections::HashSet<(DeviceId, QueueLane)>,
    ) -> Result<Option<i64>> {
        self.with(|c| {
            let min_expire: Option<i64> = c
                .query_row(
                    "SELECT MIN(expires_at) FROM send_queue WHERE status = 'waiting' AND expires_at > 0",
                    [],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            let min_retry: Option<i64> = if online_peers.is_empty() {
                None
            } else {
                let mut stmt = c.prepare_cached(
                    "SELECT peer_id, kind, next_retry_ms FROM send_queue
                     WHERE status = 'waiting' AND next_retry_ms > 0",
                )?;
                let rows = stmt.query_map([], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
                })?;
                let mut best: Option<i64> = None;
                for row in rows {
                    let (peer_str, kind, retry_ms) = row?;
                    let Ok(peer) = peer_str.parse::<DeviceId>() else { continue };
                    if !online_peers.contains(&peer) {
                        continue;
                    }
                    if let Some(kind) = QueueKind::from_str_opt(&kind)
                        && busy_lanes.contains(&(peer, kind.lane()))
                    {
                        continue;
                    }
                    best = Some(best.map_or(retry_ms, |b| b.min(retry_ms)));
                }
                best
            };
            Ok(match (min_expire, min_retry) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            })
        })
    }

    /// Transitions a queue item from `'waiting'` to `'sending'`.
    pub fn mark_queue_sending(&self, id: &str) -> Result<bool> {
        self.with(|c| {
            // Only a live item: one that just expired or failed stays that way.
            c.execute(
                "UPDATE send_queue SET status = 'sending', error_msg = NULL
                 WHERE id = ?1 AND status IN ('waiting', 'sending')",
                [id],
            )
            .map(|n| n > 0)
        })
    }

    /// Updates byte and file progress for an in-flight queue item.
    pub fn update_queue_progress(&self, id: &str, bytes_done: u64, files_done: u32) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "UPDATE send_queue SET bytes_done = ?2, files_done = ?3 WHERE id = ?1",
                params![id, bytes_done as i64, i64::from(files_done)],
            )
            .map(|n| n > 0)
        })
    }

    /// Removes a completed queue item from `send_queue` and returns its decoded `QueuePayload`
    /// after cleaning up any staged files.
    pub fn complete_queue_item(&self, id: &str) -> Result<Option<QueuePayload>> {
        let payload = self.with(|c| {
            let payload_json: Option<String> = c
                .query_row("SELECT payload_json FROM send_queue WHERE id = ?1", [id], |r| r.get(0))
                .optional()?;
            c.execute("DELETE FROM send_queue WHERE id = ?1", [id])?;
            Ok(payload_json.and_then(|j| self.queue_seal.payload(&j)))
        })?;
        cleanup_staged_payload(self.data_dir.as_deref(), id, payload.as_ref());
        Ok(payload)
    }

    /// Transitions a queue item back to `'waiting'` after a disconnect or transient error,
    /// recording `attempts` and `next_retry_ms`.
    pub fn mark_queue_retry_or_wait(
        &self,
        id: &str,
        attempts: u32,
        next_retry_ms: i64,
        last_error: Option<&str>,
    ) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "UPDATE send_queue
                 SET status = 'waiting', attempts = ?2, next_retry_ms = ?3, error_msg = ?4
                 WHERE id = ?1 AND status IN ('waiting', 'sending')",
                params![id, i64::from(attempts), next_retry_ms, last_error],
            )
            .map(|n| n > 0)
        })
    }

    /// Marks a queue item as permanently `'failed'` with a human-readable `error` reason.
    pub fn mark_queue_failed(&self, id: &str, error: &str) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "UPDATE send_queue
                 SET status = 'failed', next_retry_ms = 0, error_msg = ?2
                 WHERE id = ?1",
                params![id, error],
            )
            .map(|n| n > 0)
        })
    }

    /// Resets a `'failed'` or `'expired'` queue item back to `'waiting'` with `attempts = 0`,
    /// `next_retry_ms = 0`, and a fresh `expires_at` window starting at `now_ms`.
    pub fn retry_queue_item(&self, id: &str, now_ms: i64) -> Result<bool> {
        let conn = self.lock_conn()?;
        let tx = conn.unchecked_transaction()?;
        let row: Option<(String, String, String, i64)> = tx
            .query_row(
                "SELECT peer_id, kind, status, staged_bytes FROM send_queue WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((peer_str, kind_str, status_str, bytes_total_raw)) = row else {
            return Ok(false);
        };
        if status_str != "failed" && status_str != "expired" {
            return Ok(false);
        }
        let kind = QueueKind::from_str_opt(&kind_str).unwrap_or(QueueKind::Files);
        let staged_bytes = u64::try_from(bytes_total_raw.max(0)).unwrap_or(0);
        if kind.is_clipboard() {
            tx.execute(
                "DELETE FROM send_queue
                 WHERE peer_id = ?1 AND status = 'waiting'
                   AND kind IN ('clipboard', 'clipboard_image')
                   AND id != ?2",
                params![peer_str, id],
            )?;
        }
        let active_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM send_queue WHERE status IN ('waiting', 'sending')",
            [],
            |r| r.get(0),
        )?;
        let active_count_usize = usize::try_from(active_count.max(0)).unwrap_or(usize::MAX);
        if active_count_usize >= MAX_QUEUE_ACTIVE_ITEMS {
            return Err(record_queue_full(
                kind,
                QueueFullError {
                    kind: QueueFullKind::TooManyItems,
                    requested: 1,
                    used: active_count_usize as u64,
                    limit: MAX_QUEUE_ACTIVE_ITEMS as u64,
                },
            ));
        }
        if staged_bytes > 0 {
            let active_file_bytes: i64 = tx.query_row(
                "SELECT COALESCE(SUM(staged_bytes), 0) FROM send_queue
                 WHERE status IN ('waiting', 'sending')
                   AND kind IN ('files', 'folder', 'handoff_document', 'recording', 'clipboard_image')",
                [],
                |r| r.get(0),
            )?;
            let current_bytes = u64::try_from(active_file_bytes.max(0)).unwrap_or(u64::MAX);
            if current_bytes.saturating_add(staged_bytes) > MAX_QUEUE_ACTIVE_BYTES {
                return Err(record_queue_full(
                    kind,
                    QueueFullError {
                        kind: QueueFullKind::BytesLimit,
                        requested: staged_bytes,
                        used: current_bytes,
                        limit: MAX_QUEUE_ACTIVE_BYTES,
                    },
                ));
            }
        }
        let expires_at = now_ms.saturating_add(kind.ttl_ms());
        let updated = tx.execute(
            "UPDATE send_queue
             SET status = 'waiting', attempts = 0, next_retry_ms = 0,
                 expires_at = ?2, error_msg = NULL, bytes_done = 0, files_done = 0
             WHERE id = ?1",
            params![id, expires_at],
        )?;
        tx.commit()?;
        Ok(updated > 0)
    }

    /// Resets all `'failed'` and `'expired'` items (for `peer` when `Some`, or all peers when `None`)
    /// back to `'waiting'` with fresh TTLs. Returns the count of reset items.
    pub fn retry_all_failed_queue_items(&self, peer: Option<&DeviceId>, now_ms: i64) -> Result<u32> {
        let conn = self.lock_conn()?;
        let rows: Vec<(String, String, String, i64)> = if let Some(p) = peer {
            let peer_str = p.to_string();
            let mut stmt = conn.prepare_cached(
                "SELECT id, peer_id, kind, staged_bytes FROM send_queue
                 WHERE peer_id = ?1 AND status IN ('failed', 'expired')
                 ORDER BY seq ASC",
            )?;
            let mapped = stmt.query_map([&peer_str], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            mapped.collect::<rusqlite::Result<Vec<_>>>()?
        } else {
            let mut stmt = conn.prepare_cached(
                "SELECT id, peer_id, kind, staged_bytes FROM send_queue
                 WHERE status IN ('failed', 'expired')
                 ORDER BY seq ASC",
            )?;
            let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            mapped.collect::<rusqlite::Result<Vec<_>>>()?
        };
        if rows.is_empty() {
            return Ok(0);
        }
        let tx = conn.unchecked_transaction()?;
        let mut count = 0u32;
        for (id, peer_str, kind_str, bytes_total_raw) in rows {
            let kind = QueueKind::from_str_opt(&kind_str).unwrap_or(QueueKind::Files);
            let staged_bytes = u64::try_from(bytes_total_raw.max(0)).unwrap_or(0);
            if kind.is_clipboard() {
                tx.execute(
                    "DELETE FROM send_queue
                     WHERE peer_id = ?1 AND status = 'waiting'
                       AND kind IN ('clipboard', 'clipboard_image')
                       AND id != ?2",
                    params![peer_str, id],
                )?;
            }
            let active_count: i64 = tx.query_row(
                "SELECT COUNT(*) FROM send_queue WHERE status IN ('waiting', 'sending')",
                [],
                |r| r.get(0),
            )?;
            let active_count_u64 = u64::try_from(active_count.max(0)).unwrap_or(u64::MAX);
            if usize::try_from(active_count.max(0)).unwrap_or(usize::MAX) >= MAX_QUEUE_ACTIVE_ITEMS {
                let _ = record_queue_full(
                    kind,
                    QueueFullError {
                        kind: QueueFullKind::TooManyItems,
                        requested: 1,
                        used: active_count_u64,
                        limit: MAX_QUEUE_ACTIVE_ITEMS as u64,
                    },
                );
                break;
            }
            if staged_bytes > 0 {
                let active_file_bytes: i64 = tx.query_row(
                    "SELECT COALESCE(SUM(staged_bytes), 0) FROM send_queue
                     WHERE status IN ('waiting', 'sending')
                       AND kind IN ('files', 'folder', 'handoff_document', 'recording', 'clipboard_image')",
                    [],
                    |r| r.get(0),
                )?;
                let current_bytes = u64::try_from(active_file_bytes.max(0)).unwrap_or(u64::MAX);
                if current_bytes.saturating_add(staged_bytes) > MAX_QUEUE_ACTIVE_BYTES {
                    let _ = record_queue_full(
                        kind,
                        QueueFullError {
                            kind: QueueFullKind::BytesLimit,
                            requested: staged_bytes,
                            used: current_bytes,
                            limit: MAX_QUEUE_ACTIVE_BYTES,
                        },
                    );
                    continue;
                }
            }
            let expires_at = now_ms.saturating_add(kind.ttl_ms());
            let updated = tx.execute(
                "UPDATE send_queue
                 SET status = 'waiting', attempts = 0, next_retry_ms = 0,
                     expires_at = ?2, error_msg = NULL, bytes_done = 0, files_done = 0
                 WHERE id = ?1",
                params![id, expires_at],
            )?;
            count = count.saturating_add(u32::try_from(updated).unwrap_or(0));
        }
        tx.commit()?;
        Ok(count)
    }

    /// Deletes a queue item by `id`, cleans up any staged files, and returns its `(QueueItem, QueuePayload)`.
    pub fn remove_queue_item(&self, id: &str) -> Result<Option<(QueueItem, QueuePayload)>> {
        let removed = self.with(|c| {
            let raw =
                c.query_row(&format!("{SELECT_SEND_QUEUE} WHERE id = ?1"), [id], raw_queue_row).optional()?;
            let Some(raw) = raw else {
                return Ok(None);
            };
            c.execute("DELETE FROM send_queue WHERE id = ?1", [id])?;
            Ok(decode_queue_row(c, &self.queue_seal, raw, false).map(|(item, payload, _, _)| (item, payload)))
        })?;
        if let Some((_, ref payload)) = removed {
            cleanup_staged_payload(self.data_dir.as_deref(), id, Some(payload));
        } else {
            cleanup_staged_payload(self.data_dir.as_deref(), id, None);
        }
        Ok(removed)
    }

    /// Deletes a queue item by `id` only if it belongs to `peer`, cleans up any
    /// staged files for that item, and returns its `(QueueItem, QueuePayload)`.
    pub fn remove_queue_item_for_peer(
        &self,
        id: &str,
        peer: &DeviceId,
    ) -> Result<Option<(QueueItem, QueuePayload)>> {
        let peer_str = peer.to_string();
        let (existed, removed) = self.with(|c| {
            let raw = c
                .query_row(
                    &format!("{SELECT_SEND_QUEUE} WHERE id = ?1 AND peer_id = ?2"),
                    params![id, peer_str],
                    raw_queue_row,
                )
                .optional()?;
            let Some(raw) = raw else {
                return Ok((false, None));
            };
            c.execute("DELETE FROM send_queue WHERE id = ?1 AND peer_id = ?2", params![id, peer_str])?;
            Ok((
                true,
                decode_queue_row(c, &self.queue_seal, raw, false)
                    .map(|(item, payload, _, _)| (item, payload)),
            ))
        })?;
        if existed {
            cleanup_staged_payload(self.data_dir.as_deref(), id, removed.as_ref().map(|(_, p)| p));
        }
        Ok(removed)
    }

    /// Removes all `'failed'` and `'expired'` items (for `peer` when `Some`, or all peers when `None`),
    /// cleans up their staged files, and returns their `(id, payload)` pairs.
    pub fn clear_finished_queue_items(&self, peer: Option<&DeviceId>) -> Result<Vec<(String, QueuePayload)>> {
        let rows: Vec<(String, String)> = self.with(|c| {
            let rows: Vec<(String, String)> = if let Some(p) = peer {
                let peer_str = p.to_string();
                let mut stmt = c.prepare_cached(
                    "SELECT id, payload_json FROM send_queue
                     WHERE peer_id = ?1 AND status IN ('failed', 'expired')",
                )?;
                let mapped = stmt.query_map([&peer_str], |r| Ok((r.get(0)?, r.get(1)?)))?;
                mapped.collect::<rusqlite::Result<Vec<_>>>()?
            } else {
                let mut stmt = c.prepare_cached(
                    "SELECT id, payload_json FROM send_queue
                     WHERE status IN ('failed', 'expired')",
                )?;
                let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                mapped.collect::<rusqlite::Result<Vec<_>>>()?
            };
            if rows.is_empty() {
                return Ok(Vec::new());
            }
            if let Some(p) = peer {
                c.execute(
                    "DELETE FROM send_queue WHERE peer_id = ?1 AND status IN ('failed', 'expired')",
                    [p.to_string()],
                )?;
            } else {
                c.execute("DELETE FROM send_queue WHERE status IN ('failed', 'expired')", [])?;
            }
            Ok(rows)
        })?;
        Ok(self.drop_staged(rows))
    }

    /// The payloads of queue rows just deleted, `(id, payload_json)`, once
    /// their staged copies are removed. Each row's staging folder goes even
    /// when its payload can't be read back; that row is left out of the list.
    fn drop_staged(&self, rows: Vec<(String, String)>) -> Vec<(String, QueuePayload)> {
        let mut dropped = Vec::with_capacity(rows.len());
        // After the commit: files are only removed once nothing refers to them.
        for (id, json) in rows {
            let payload = self.queue_seal.payload(&json);
            cleanup_staged_payload(self.data_dir.as_deref(), &id, payload.as_ref());
            if let Some(payload) = payload {
                dropped.push((id, payload));
            }
        }
        dropped
    }
}

/// Records a send-queue refusal in health diagnostics and logs (without file
/// names) and wraps it in [`Error::QueueFull`].
pub(crate) fn record_queue_full(kind: QueueKind, err: QueueFullError) -> Error {
    let feature = if kind.is_clipboard() {
        crate::diag::health::Feature::Clipboard
    } else {
        crate::diag::health::Feature::Files
    };
    crate::diag::health::count(feature, crate::diag::health::Code::QueueFull);
    tracing::warn!(
        kind = ?err.kind,
        requested = err.requested,
        used = err.used,
        limit = err.limit,
        "send queue refused item"
    );
    Error::QueueFull(err)
}

const fn bytes_from_len(len: usize) -> u64 {
    len as u64
}

/// How often, and how many times, a staged copy that couldn't be removed is tried again.
const STAGE_CLEANUP_EVERY: std::time::Duration = std::time::Duration::from_millis(100);
const STAGE_CLEANUP_TRIES: u32 = 100;

fn cleanup_staged_payload(data_dir: Option<&Path>, id: &str, payload: Option<&QueuePayload>) {
    // Staged copies live in `<data_dir>/queue_staging/<id>/` and nowhere else,
    // so nothing outside it is deleted, whatever a (damaged) row says.
    let Some(dir) = data_dir else { return };
    if id.is_empty() || id == "." || id == ".." || id.contains(['/', '\\']) {
        return;
    }
    let stage = dir.join("queue_staging").join(id);
    if std::fs::remove_dir_all(&stage).is_err() && stage.exists() {
        // On Windows a file still open (the send that just finished letting go
        // of it) can't be deleted yet: try again for a while, off this thread,
        // so the copy isn't left behind for good.
        let stage = stage.clone();
        let _ = std::thread::Builder::new().name("queue-cleanup".into()).spawn(move || {
            for _ in 0..STAGE_CLEANUP_TRIES {
                std::thread::sleep(STAGE_CLEANUP_EVERY);
                if std::fs::remove_dir_all(&stage).is_ok() || !stage.exists() {
                    return;
                }
            }
            tracing::debug!("a staged copy couldn't be removed");
        });
    }
    if let Some(p) = payload {
        for spec in p.files_vec() {
            let inside = spec.path.starts_with(&stage)
                && !spec.path.components().any(|c| matches!(c, std::path::Component::ParentDir));
            if spec.staged && inside {
                let _ = std::fs::remove_file(&spec.path);
            }
        }
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum FileIdentityKey<'a> {
    Uri { uri: &'a str, folder: Option<&'a str>, size: u64, mtime_ms: i64 },
    Path { path: &'a Path, folder: Option<&'a str>, size: u64, mtime_ms: i64 },
    Staged { name: &'a str, folder: Option<&'a str>, size: u64, blake3: &'a str },
}

fn file_identity_key(spec: &QueuedFileSpec) -> Option<FileIdentityKey<'_>> {
    if let Some(uri) = spec.uri.as_deref().filter(|u| !u.is_empty()) {
        return Some(FileIdentityKey::Uri {
            uri,
            folder: spec.folder.as_deref(),
            size: spec.size,
            mtime_ms: spec.mtime_ms,
        });
    }
    if !spec.staged && !spec.path.as_os_str().is_empty() {
        return Some(FileIdentityKey::Path {
            path: spec.path.as_path(),
            folder: spec.folder.as_deref(),
            size: spec.size,
            mtime_ms: spec.mtime_ms,
        });
    }
    if spec.staged {
        return spec.blake3.as_deref().filter(|h| !h.is_empty()).map(|blake3| FileIdentityKey::Staged {
            name: spec.name.as_str(),
            folder: spec.folder.as_deref(),
            size: spec.size,
            blake3,
        });
    }
    None
}

fn same_file_specs(a: &[QueuedFileSpec], b: &[QueuedFileSpec]) -> bool {
    if a.is_empty() || a.len() != b.len() {
        return false;
    }
    let (Some(mut keys_a), Some(mut keys_b)) = (
        a.iter().map(file_identity_key).collect::<Option<Vec<_>>>(),
        b.iter().map(file_identity_key).collect::<Option<Vec<_>>>(),
    ) else {
        return false;
    };
    keys_a.sort();
    keys_b.sort();
    keys_a == keys_b
}

/// Whether two file-backed outgoing queue payloads represent the exact same send.
fn same_active_file_payload(existing: &QueuePayload, incoming: &QueuePayload) -> bool {
    match (existing, incoming) {
        (
            QueuePayload::Files { files: a, share_on_arrival: sa },
            QueuePayload::Files { files: b, share_on_arrival: sb },
        ) => sa == sb && same_file_specs(a, b),
        (
            QueuePayload::Folder { root_name: ra, files: a, share_on_arrival: sa },
            QueuePayload::Folder { root_name: rb, files: b, share_on_arrival: sb },
        ) => ra == rb && sa == sb && same_file_specs(a, b),
        (QueuePayload::HandoffDocument { file: a, .. }, QueuePayload::HandoffDocument { file: b, .. }) => {
            same_file_specs(std::slice::from_ref(a), std::slice::from_ref(b))
        }
        (QueuePayload::Recording { file: a, .. }, QueuePayload::Recording { file: b, .. }) => {
            same_file_specs(std::slice::from_ref(a), std::slice::from_ref(b))
        }
        _ => false,
    }
}

const SELECT_SEND_QUEUE: &str = "SELECT id, seq, peer_id, kind, status, created_at, expires_at, \
     next_retry_ms, attempts, title, detail, payload_json, bytes_total, bytes_done, \
     files_total, files_done, error_msg FROM send_queue";

const SELECT_SEND_QUEUE_WITH_BLOB: &str = "SELECT id, seq, peer_id, kind, status, created_at, expires_at, \
     next_retry_ms, attempts, title, detail, payload_json, bytes_total, bytes_done, \
     files_total, files_done, error_msg, payload_blob FROM send_queue";

struct RawQueueRow {
    id: String,
    seq: i64,
    peer_str: String,
    kind_str: String,
    status_str: String,
    created_at: i64,
    expires_at: i64,
    next_retry_ms: i64,
    attempts: i64,
    title: String,
    detail: String,
    payload_json: String,
    bytes_total: i64,
    bytes_done: i64,
    files_total: i64,
    files_done: i64,
    error_msg: Option<String>,
    payload_blob: Option<Vec<u8>>,
}

fn raw_queue_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawQueueRow> {
    Ok(RawQueueRow {
        id: row.get(0)?,
        seq: row.get(1)?,
        peer_str: row.get(2)?,
        kind_str: row.get(3)?,
        status_str: row.get(4)?,
        created_at: row.get(5)?,
        expires_at: row.get(6)?,
        next_retry_ms: row.get(7)?,
        attempts: row.get(8)?,
        title: row.get(9)?,
        detail: row.get(10)?,
        payload_json: row.get(11)?,
        bytes_total: row.get(12)?,
        bytes_done: row.get(13)?,
        files_total: row.get(14)?,
        files_done: row.get(15)?,
        error_msg: row.get(16)?,
        payload_blob: None,
    })
}

fn raw_queue_row_with_blob(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawQueueRow> {
    let mut r = raw_queue_row(row)?;
    r.payload_blob = row.get(17)?;
    Ok(r)
}

fn lookup_peer_name_conn(c: &Connection, peer: &DeviceId) -> String {
    c.query_row("SELECT name FROM peers WHERE id = ?1", [peer.as_bytes().as_slice()], |r| {
        r.get::<_, String>(0)
    })
    .ok()
    .filter(|s| !s.trim().is_empty())
    .unwrap_or_else(|| peer.short().to_owned())
}

/// Decoded row from `send_queue`: `(item, payload, payload_blob, next_retry_ms)`.
pub type DecodedQueueRow = (QueueItem, QueuePayload, Option<Vec<u8>>, i64);

fn decode_queue_row(
    c: &Connection,
    seal: &QueueSeal,
    mut raw: RawQueueRow,
    include_blob: bool,
) -> Option<DecodedQueueRow> {
    // A row this version can't read is left out of the queue; say so, so it
    // doesn't just vanish.
    let decoded = raw.peer_str.parse::<DeviceId>().ok().zip(seal.payload(&raw.payload_json));
    let Some((peer, payload)) = decoded else {
        tracing::warn!(id = %raw.id, "can't read a queued send; leaving it out of the queue");
        return None;
    };
    let kind = QueueKind::from_str_opt(&raw.kind_str).unwrap_or_else(|| payload.kind());
    if raw.payload_json.starts_with(SEALED_PREFIX) {
        (raw.title, raw.detail) = payload.title_and_detail();
        if include_blob && let Some(sealed) = raw.payload_blob.take() {
            let Some(blob) = seal.open(&sealed) else {
                tracing::warn!(id = %raw.id, "can't open a queued image; leaving it out of the queue");
                return None;
            };
            raw.payload_blob = Some(blob);
        }
    }
    let status = match raw.status_str.as_str() {
        "sending" => QueueStatus::Sending,
        "failed" => QueueStatus::Failed { error: raw.error_msg.unwrap_or_else(|| "Failed to send".into()) },
        "expired" => QueueStatus::Expired {
            error: raw.error_msg.unwrap_or_else(|| kind.expiry_error_message().into()),
        },
        _ => QueueStatus::Waiting,
    };
    let peer_name = lookup_peer_name_conn(c, &peer);
    let files = payload.files_vec();
    let item = QueueItem {
        id: raw.id,
        seq: raw.seq,
        peer,
        peer_name,
        kind,
        status,
        created_at: raw.created_at,
        expires_at: raw.expires_at,
        attempts: u32::try_from(raw.attempts.max(0)).unwrap_or(0),
        title: raw.title,
        detail: raw.detail,
        bytes_total: u64::try_from(raw.bytes_total.max(0)).unwrap_or(0),
        bytes_done: u64::try_from(raw.bytes_done.max(0)).unwrap_or(0),
        files_total: u32::try_from(raw.files_total.max(0)).unwrap_or(0),
        files_done: u32::try_from(raw.files_done.max(0)).unwrap_or(0),
        files,
    };
    let blob = if include_blob { raw.payload_blob } else { None };
    Some((item, payload, blob, raw.next_retry_ms))
}

const SELECT: &str = "SELECT id, name, kind, os, os_ver, model, accent, paired_at, last_seen, last_addrs, \
     caps, power, wake_info, screen, install_id FROM peers";

/// The device's install ID when it's well formed (others are never stored).
fn valid_install_id(info: &DeviceInfo) -> Option<&str> {
    info.install_id.as_deref().filter(|id| nectarlink_protocol::messages::is_valid_install_id(id))
}

const SELECT_TIMELINE: &str = "SELECT id, kind, device_id, device_name, incoming, timestamp, \
     title, detail, target, size_bytes, duration_secs, ref_id FROM timeline";

const SELECT_CHAT_THREADS: &str = "SELECT thread_id, app, app_name, notification_key, reply_action_id, \
     title, is_group, snippet, last_sender, updated_ms, unread, active, avatar, app_icon \
     FROM chat_threads";

/// Whether `n` is a conversation that has a thread: a titled
/// `MessagingStyle` notification with at least one message.
pub(crate) fn is_chat_notification(n: &Notification) -> bool {
    n.conversation.as_ref().is_some_and(|c| !c.messages.is_empty() && !c.title.trim().is_empty())
}

/// Records one `MessagingStyle` notification in its thread (new messages and
/// the thread's row) inside the caller's transaction `tx`, without pruning.
/// Returns the thread, or `None` for a notification that isn't a conversation.
fn upsert_chat_notification_tx(
    tx: &Connection,
    peer_str: &str,
    n: &Notification,
    app_icon: Option<&[u8]>,
    is_snapshot: bool,
) -> rusqlite::Result<Option<String>> {
    let Some(conv) = &n.conversation else {
        return Ok(None);
    };
    if conv.messages.is_empty() || conv.title.trim().is_empty() {
        return Ok(None);
    };
    let thread_id = chat_thread_id(&n.app, &conv.title);
    let reply_action_id = n.actions.iter().find(|a| a.reply).map(|a| a.id.clone());
    let Some(latest) = conv.messages.last() else {
        return Ok(None);
    };
    let snippet = latest.text.clone();
    let last_sender = if latest.self_sent { None } else { latest.sender.clone() };
    let updated_ms = conv.messages.iter().map(|m| m.time).max().unwrap_or(n.when).max(n.when);
    let icon_bytes = app_icon.or(n.icon.as_deref());

    let existing: Vec<(String, String, bool)> = {
        let mut stmt = tx.prepare_cached(
            "SELECT IFNULL(sender, ''), text, self_sent
             FROM (
                 SELECT id, sender, text, time_ms, self_sent
                 FROM chat_messages
                 WHERE peer = ?1 AND thread_id = ?2
                 ORDER BY time_ms DESC, id DESC
                 LIMIT 50
             )
             ORDER BY time_ms ASC, id ASC",
        )?;
        stmt.query_map(params![peer_str, thread_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)? != 0))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };

    let incoming_keys: Vec<(String, String, bool)> = conv
        .messages
        .iter()
        .map(|m| (m.sender.clone().unwrap_or_default(), m.text.clone(), m.self_sent))
        .collect();

    let mut matched_prefix = 0usize;
    for p in (1..=incoming_keys.len().min(existing.len())).rev() {
        let prefix = &incoming_keys[..p];
        if existing.windows(p).any(|w| w == prefix) {
            matched_prefix = p;
            break;
        }
    }

    let mut new_incoming_count = 0i64;
    for msg in conv.messages.iter().skip(matched_prefix) {
        let exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM chat_messages
                 WHERE peer = ?1 AND thread_id = ?2
                   AND IFNULL(sender, '') = IFNULL(?3, '')
                   AND text = ?4
                   AND self_sent = ?5
                   AND (time_ms = ?6 OR (self_sent != 0 AND ABS(time_ms - ?6) <= 5000))
                 LIMIT 1",
                params![peer_str, thread_id, msg.sender, msg.text, i64::from(msg.self_sent), msg.time,],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            tx.execute(
                "INSERT INTO chat_messages (peer, thread_id, sender, text, time_ms, self_sent, avatar)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    peer_str,
                    thread_id,
                    msg.sender,
                    msg.text,
                    msg.time,
                    i64::from(msg.self_sent),
                    msg.avatar,
                ],
            )?;
            if !msg.self_sent {
                new_incoming_count += 1;
            }
        }
    }

    let snapshot_unread = new_incoming_count.min(conv.messages.len() as i64);
    let initial_unread = if is_snapshot { snapshot_unread } else { new_incoming_count };
    tx.execute(
        "INSERT INTO chat_threads (
            peer, thread_id, app, app_name, notification_key, reply_action_id,
            title, is_group, snippet, last_sender, updated_ms, unread, active, avatar, app_icon
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 1, ?13, ?14)
         ON CONFLICT(peer, thread_id) DO UPDATE SET
            app = excluded.app,
            app_name = excluded.app_name,
            notification_key = CASE WHEN excluded.updated_ms >= chat_threads.updated_ms
                THEN excluded.notification_key ELSE chat_threads.notification_key END,
            reply_action_id = CASE WHEN excluded.updated_ms >= chat_threads.updated_ms
                THEN excluded.reply_action_id ELSE chat_threads.reply_action_id END,
            title = CASE WHEN excluded.updated_ms >= chat_threads.updated_ms
                THEN excluded.title ELSE chat_threads.title END,
            is_group = excluded.is_group,
            -- An older notification (a replay after reconnecting) doesn't
            -- replace what the newest one said.
            snippet = CASE WHEN excluded.updated_ms >= chat_threads.updated_ms
                THEN excluded.snippet ELSE chat_threads.snippet END,
            last_sender = CASE WHEN excluded.updated_ms >= chat_threads.updated_ms
                THEN excluded.last_sender ELSE chat_threads.last_sender END,
            updated_ms = MAX(chat_threads.updated_ms, excluded.updated_ms),
            unread = CASE
                WHEN ?15 != 0 THEN CASE
                    WHEN ?16 > 0 THEN ?16
                    ELSE chat_threads.unread
                END
                ELSE chat_threads.unread + ?17
            END,
            active = 1,
            avatar = COALESCE(excluded.avatar, chat_threads.avatar),
            app_icon = COALESCE(excluded.app_icon, chat_threads.app_icon)",
        params![
            peer_str,
            thread_id,
            n.app,
            n.app_name,
            n.key,
            reply_action_id,
            conv.title.trim(),
            i64::from(conv.group),
            snippet,
            last_sender,
            updated_ms,
            initial_unread,
            conv.avatar,
            icon_bytes,
            i64::from(is_snapshot),
            snapshot_unread,
            new_incoming_count,
        ],
    )?;
    Ok(Some(thread_id))
}

fn prune_chat_messages_conn(c: &Connection, peer_str: &str, thread_id: &str) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM chat_messages
         WHERE peer = ?1 AND thread_id = ?2
           AND id NOT IN (
               SELECT id FROM chat_messages
               WHERE peer = ?1 AND thread_id = ?2
               ORDER BY time_ms DESC, id DESC
               LIMIT ?3
           )",
        params![peer_str, thread_id, MAX_CHAT_MESSAGES_PER_THREAD as i64],
    )?;
    Ok(())
}

fn prune_chat_conn(c: &Connection, peer_str: &str, thread_id: &str) -> rusqlite::Result<()> {
    prune_chat_messages_conn(c, peer_str, thread_id)?;
    prune_chat_threads_conn(c, peer_str)
}

/// Drops `peer_str`'s threads that are too old or past the per-device limit,
/// and any messages left without a thread.
fn prune_chat_threads_conn(c: &Connection, peer_str: &str) -> rusqlite::Result<()> {
    let max_updated: Option<i64> = c
        .query_row("SELECT MAX(updated_ms) FROM chat_threads WHERE peer = ?1", [peer_str], |r| r.get(0))
        .optional()?
        .flatten();
    if let Some(latest_ms) = max_updated {
        let retention_ms = CHAT_RETENTION_SECS * 1000;
        // Never later than now: one message stamped in the future (a phone
        // whose clock is wrong) would otherwise age out every other thread.
        let now_ms = crate::now_unix().saturating_mul(1000);
        let latest_ms = latest_ms.min(now_ms);
        if latest_ms > retention_ms {
            let cutoff_ms = latest_ms - retention_ms;
            c.execute(
                "DELETE FROM chat_threads WHERE peer = ?1 AND updated_ms < ?2",
                params![peer_str, cutoff_ms],
            )?;
        }
    }
    c.execute(
        "DELETE FROM chat_threads
         WHERE peer = ?1
           AND thread_id NOT IN (
               SELECT thread_id FROM chat_threads
               WHERE peer = ?1
               ORDER BY updated_ms DESC, thread_id ASC
               LIMIT ?2
           )",
        params![peer_str, MAX_CHAT_THREADS_PER_PEER as i64],
    )?;
    c.execute(
        "DELETE FROM chat_messages
         WHERE peer = ?1
           AND thread_id NOT IN (
               SELECT thread_id FROM chat_threads WHERE peer = ?1
           )",
        [peer_str],
    )?;
    Ok(())
}

fn row_to_chat_thread(peer: &DeviceId, row: &rusqlite::Row<'_>) -> rusqlite::Result<ChatThreadRecord> {
    let is_group: i64 = row.get(6)?;
    let unread: i64 = row.get(10)?;
    let active: i64 = row.get(11)?;
    Ok(ChatThreadRecord {
        peer: *peer,
        thread_id: row.get(0)?,
        app: row.get(1)?,
        app_name: row.get(2)?,
        notification_key: row.get(3)?,
        reply_action_id: row.get(4)?,
        title: row.get(5)?,
        is_group: is_group != 0,
        snippet: row.get(7)?,
        last_sender: row.get(8)?,
        updated_ms: row.get(9)?,
        unread: u32::try_from(unread.max(0)).unwrap_or(0),
        active: active != 0,
        avatar: row.get(12)?,
        app_icon: row.get(13)?,
    })
}

fn row_to_chat_message(peer: &DeviceId, row: &rusqlite::Row<'_>) -> rusqlite::Result<ChatMessageRecord> {
    let self_sent: i64 = row.get(5)?;
    Ok(ChatMessageRecord {
        id: row.get(0)?,
        peer: *peer,
        thread_id: row.get(1)?,
        sender: row.get(2)?,
        text: row.get(3)?,
        time_ms: row.get(4)?,
        self_sent: self_sent != 0,
        avatar: row.get(6)?,
    })
}

fn read_retention_conn(c: &Connection) -> rusqlite::Result<TimelineRetention> {
    let mut retention = TimelineRetention::default();
    if let Some(raw) = c
        .query_row("SELECT value FROM meta WHERE key = 'timeline_max_days'", [], |r| r.get::<_, String>(0))
        .optional()?
        && let Ok(v) = raw.parse::<u32>()
    {
        retention.max_days = v;
    }
    if let Some(raw) = c
        .query_row("SELECT value FROM meta WHERE key = 'timeline_max_entries'", [], |r| r.get::<_, String>(0))
        .optional()?
        && let Ok(v) = raw.parse::<u32>()
    {
        retention.max_entries = v;
    }
    Ok(retention)
}

fn purge_timeline_conn(c: &Connection, now_unix: i64, retention: TimelineRetention) -> rusqlite::Result<()> {
    purge_chat_notes_conn(c, now_unix)?;
    if retention.max_days > 0 && now_unix > 0 {
        let cutoff = now_unix.saturating_sub(i64::from(retention.max_days) * 86_400);
        c.execute("DELETE FROM timeline WHERE timestamp < ?1", [cutoff])?;
    }
    if retention.max_entries > 0 {
        let boundary: Option<(i64, i64)> = c
            .query_row(
                "SELECT timestamp, id FROM timeline ORDER BY timestamp DESC, id DESC LIMIT 1 OFFSET ?1",
                [i64::from(retention.max_entries)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((ts, id)) = boundary {
            c.execute(
                "DELETE FROM timeline WHERE timestamp < ?1 OR (timestamp = ?1 AND id <= ?2)",
                params![ts, id],
            )?;
        }
    }
    Ok(())
}

/// Deletes the chat notes older than `chat_max_days` (none while it's `0` or
/// unset). Its cutoff is `count_chat_notes_older_than`'s.
fn purge_chat_notes_conn(c: &Connection, now_unix: i64) -> rusqlite::Result<usize> {
    if now_unix <= 0 {
        return Ok(0);
    }
    c.execute(
        "DELETE FROM timeline WHERE kind = 'message' AND ref_id GLOB 'chat:?*'
         AND timestamp < (SELECT ?1 - CAST(value AS INTEGER) * 86400 FROM meta
                          WHERE key = 'chat_max_days' AND CAST(value AS INTEGER) > 0)",
        [now_unix],
    )
}

fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn row_to_timeline(row: &rusqlite::Row<'_>) -> rusqlite::Result<TimelineEntry> {
    let id: i64 = row.get(0)?;
    let kind_str: String = row.get(1)?;
    let dev_bytes: Vec<u8> = row.get(2)?;
    let dev_arr: [u8; 32] = dev_bytes.try_into().map_err(|_| {
        rusqlite::Error::InvalidColumnType(2, "device_id".into(), rusqlite::types::Type::Blob)
    })?;
    let incoming: i64 = row.get(4)?;
    let size_bytes: i64 = row.get(9)?;
    let duration_secs: i64 = row.get(10)?;
    let kind = TimelineKind::from_str_opt(&kind_str).unwrap_or(TimelineKind::File);
    Ok(TimelineEntry {
        id,
        kind,
        device_id: DeviceId(dev_arr),
        device_name: row.get(3)?,
        incoming: incoming != 0,
        timestamp: row.get(5)?,
        title: row.get(6)?,
        detail: row.get(7)?,
        target: row.get(8)?,
        size_bytes: u64::try_from(size_bytes.max(0)).unwrap_or(0),
        duration_secs: u64::try_from(duration_secs.max(0)).unwrap_or(0),
        ref_id: row.get(11)?,
        clip_available: false,
        image_data_url: None,
    })
}

fn encode_screen(screen: Option<&ScreenShape>) -> String {
    screen
        .cloned()
        .and_then(ScreenShape::sanitized)
        .and_then(|s| serde_json::to_string(&s).ok())
        .unwrap_or_default()
}

fn decode_screen(s: &str) -> Option<ScreenShape> {
    if s.is_empty() {
        return None;
    }
    serde_json::from_str::<ScreenShape>(s).ok().and_then(ScreenShape::sanitized)
}

fn row_to_peer(row: &rusqlite::Row<'_>) -> rusqlite::Result<PeerRecord> {
    let id: Vec<u8> = row.get(0)?;
    let id: [u8; 32] = id
        .try_into()
        .map_err(|_| rusqlite::Error::InvalidColumnType(0, "id".into(), rusqlite::types::Type::Blob))?;
    let kind: String = row.get(2)?;
    let accent: Option<i64> = row.get(6)?;
    let addrs: String = row.get(9)?;
    let caps: String = row.get(10)?;
    let power: String = row.get(11)?;
    let wake_info: String = row.get(12)?;
    let screen: String = row.get(13)?;
    Ok(PeerRecord {
        id: DeviceId(id),
        info: DeviceInfo {
            name: row.get(1)?,
            kind: kind_from_str(&kind),
            os: row.get(3)?,
            os_ver: row.get(4)?,
            model: row.get(5)?,
            accent: accent.and_then(|a| u32::try_from(a).ok()),
            screen: decode_screen(&screen),
            install_id: row.get(14)?,
        },
        paired_at: row.get(7)?,
        last_seen: row.get(8)?,
        // Skip entries that no longer parse instead of failing the whole read.
        last_addrs: addrs.split(',').filter_map(|a| a.parse().ok()).collect(),
        caps: caps.split(',').filter(|c| !c.is_empty()).map(str::to_owned).collect(),
        power: power_from_str(&power),
        wake_info: PcWakeInfo::from_storage_str(&wake_info),
    })
}

fn power_to_str(power: PowerLevel) -> &'static str {
    match power {
        PowerLevel::Basic | PowerLevel::Unknown => "basic",
        PowerLevel::Assist => "assist",
        PowerLevel::Elevated => "elevated",
        PowerLevel::NotApplicable => "n/a",
    }
}

fn power_from_str(power: &str) -> PowerLevel {
    match power {
        "assist" => PowerLevel::Assist,
        "elevated" => PowerLevel::Elevated,
        "n/a" => PowerLevel::NotApplicable,
        _ => PowerLevel::Basic,
    }
}

fn kind_to_str(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Phone => "phone",
        DeviceKind::Tablet => "tablet",
        DeviceKind::Desktop => "desktop",
        DeviceKind::Laptop => "laptop",
        DeviceKind::Server => "server",
        DeviceKind::Unknown => "unknown",
    }
}

fn kind_from_str(kind: &str) -> DeviceKind {
    match kind {
        "phone" => DeviceKind::Phone,
        "tablet" => DeviceKind::Tablet,
        "desktop" => DeviceKind::Desktop,
        "laptop" => DeviceKind::Laptop,
        "server" => DeviceKind::Server,
        _ => DeviceKind::Unknown,
    }
}

fn migrate(conn: &Connection) -> Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let current = usize::try_from(current).unwrap_or(usize::MAX);
    if current > MIGRATIONS.len() {
        return Err(Error::Storage(format!(
            "the database was created by a newer NectarLink (schema {current}); please update"
        )));
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        let version = index + 1;
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", version as i64)?;
        tx.commit()?;
        tracing::debug!(version, "applied storage migration");
    }
    cleanup_peers(conn, None, &[])?;
    Ok(())
}

/// Merges entries for the same physical device paired again after a reinstall (which
/// creates a new identity), keeping timeline history under the current entry.
///
/// Devices count as the same only when they report the same install ID. Name and model
/// never do: two family phones of the same model often share a default name, and
/// merging them would silently unpair one.
fn cleanup_peers(
    conn: &Connection,
    keep_id: Option<&DeviceId>,
    skip_ids: &[DeviceId],
) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    cleanup_peers_in_tx(&tx, keep_id, skip_ids)?;
    tx.commit()
}

fn cleanup_peers_in_tx(
    conn: &Connection,
    keep_id: Option<&DeviceId>,
    skip_ids: &[DeviceId],
) -> rusqlite::Result<()> {
    struct PeerRow {
        id: DeviceId,
        kind: String,
        install_id: String,
        paired_at: i64,
        last_seen: Option<i64>,
    }

    let rows: Vec<PeerRow> = {
        let mut stmt = conn.prepare(
            "SELECT id, kind, install_id, paired_at, last_seen FROM peers
             WHERE install_id IS NOT NULL AND install_id != ''",
        )?;
        let mapped = stmt.query_map([], |r| {
            let bytes: Vec<u8> = r.get(0)?;
            let arr: [u8; 32] = bytes.try_into().map_err(|_| {
                rusqlite::Error::InvalidColumnType(0, "id".into(), rusqlite::types::Type::Blob)
            })?;
            Ok(PeerRow {
                id: DeviceId(arr),
                kind: r.get(1)?,
                install_id: r.get(2)?,
                paired_at: r.get(3)?,
                last_seen: r.get(4)?,
            })
        })?;
        mapped.collect::<rusqlite::Result<Vec<_>>>()?
    };

    let mut groups: Vec<Vec<PeerRow>> = Vec::new();
    for row in rows {
        if let Some(group) =
            groups.iter_mut().find(|g| g[0].install_id == row.install_id && g[0].kind == row.kind)
        {
            group.push(row);
        } else {
            groups.push(vec![row]);
        }
    }

    for group in groups {
        if group.len() <= 1 {
            continue;
        }
        let winner_id = if let Some(keep) = keep_id
            && group.iter().any(|r| &r.id == keep)
        {
            *keep
        } else {
            group.iter().max_by_key(|r| (r.last_seen.unwrap_or(0), r.paired_at)).expect("non-empty group").id
        };
        let winner_str = winner_id.to_string();
        for row in &group {
            if row.id == winner_id || skip_ids.contains(&row.id) {
                continue;
            }
            let stale_str = row.id.to_string();
            // Unlocking with the phone is never carried over: the new identity is turned
            // on for it again by hand (ADR 0009).
            conn.execute(
                "INSERT OR IGNORE INTO peer_toggles (peer, toggle, enabled)
                 SELECT ?1, toggle, enabled FROM peer_toggles WHERE peer = ?2 AND toggle <> 'unlock'",
                params![winner_id.as_bytes().as_slice(), row.id.as_bytes().as_slice()],
            )?;
            conn.execute(
                "UPDATE timeline SET device_id = ?1 WHERE device_id = ?2",
                params![winner_id.as_bytes().as_slice(), row.id.as_bytes().as_slice()],
            )?;
            conn.execute(
                "UPDATE send_queue SET peer_id = ?1 WHERE peer_id = ?2",
                params![&winner_str, &stale_str],
            )?;
            conn.execute("DELETE FROM chat_messages WHERE peer = ?1", [&stale_str])?;
            conn.execute("DELETE FROM chat_threads WHERE peer = ?1", [&stale_str])?;
            // What unpairing removes of its settings too.
            conn.execute("DELETE FROM meta WHERE key = ?1", [notify_hidden_key(&row.id)])?;
            conn.execute("DELETE FROM meta WHERE key = ?1", [beacon_key_key(&row.id)])?;
            conn.execute("DELETE FROM meta WHERE key = ?1", [crate::proximity::settings_key(&row.id)])?;
            conn.execute("DELETE FROM peers WHERE id = ?1", [row.id.as_bytes().as_slice()])?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nectarlink_protocol::messages::{ScreenCorners, ScreenRect};

    #[cfg(unix)]
    #[test]
    fn the_data_folder_and_database_are_private_whatever_the_umask() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("nectarlink");
        std::fs::create_dir(&data).unwrap();
        std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o755)).unwrap();
        // An older version left the database readable by everyone.
        std::fs::write(data.join(FILE_NAME), b"").unwrap();
        std::fs::set_permissions(data.join(FILE_NAME), std::fs::Permissions::from_mode(0o644)).unwrap();

        keep_private(&data);
        let store = Store::open(&data).unwrap();
        store.upsert_peer(&DeviceId([7; 32]), &info("Pixel"), 1).unwrap();

        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&data), 0o700);
        assert_eq!(mode(&data.join(FILE_NAME)), 0o600);
        let wal = data.join(format!("{FILE_NAME}-wal"));
        if wal.exists() {
            assert_eq!(mode(&wal), 0o600, "SQLite gives the WAL the database's mode");
        }
    }

    fn info(name: &str) -> DeviceInfo {
        DeviceInfo {
            name: name.into(),
            kind: DeviceKind::Phone,
            os: "android".into(),
            os_ver: "16".into(),
            model: None,
            accent: Some(0xFF8A5100),
            screen: Some(ScreenShape {
                v: 1,
                aspect: 0.45,
                corners: Some(ScreenCorners { tl: 0.085, tr: 0.085, br: 0.085, bl: 0.085 }),
                cutouts: vec![ScreenRect { x: 0.46, y: 0.018, w: 0.08, h: 0.036 }],
                cutout_path: Some("M 0.5 0.018 L 0.54 0.036 L 0.5 0.054 L 0.46 0.036 Z".into()),
            }),
            install_id: None,
        }
    }

    /// The device as the database has it, bypassing the cache.
    fn stored_peer(store: &Store, id: &DeviceId) -> Option<PeerRecord> {
        store
            .with(|c| {
                c.query_row(&format!("{SELECT} WHERE id = ?1"), [id.as_bytes().as_slice()], row_to_peer)
                    .optional()
            })
            .unwrap()
    }

    fn assert_cache_matches(store: &Store, ids: &[DeviceId]) {
        for id in ids {
            assert_eq!(store.get_peer(id).unwrap(), stored_peer(store, id), "cached copy of {id}");
            assert_eq!(store.is_paired(id).unwrap(), stored_peer(store, id).is_some());
        }
    }

    #[test]
    fn cached_peers_follow_every_write() {
        let store = Store::in_memory().unwrap();
        let (phone, pc) = (DeviceId([0x31; 32]), DeviceId([0x32; 32]));
        // Loaded before the first device exists: absence isn't cached for good.
        assert!(!store.is_paired(&phone).unwrap());
        store.upsert_peer(&phone, &info("Pixel"), 100).unwrap();
        assert_cache_matches(&store, &[phone, pc]);
        store.upsert_peer(&pc, &DeviceInfo { kind: DeviceKind::Desktop, ..info("Desk") }, 110).unwrap();
        assert_cache_matches(&store, &[phone, pc]);

        store.update_info(&phone, &DeviceInfo { model: Some("Pixel 9".into()), ..info("Renamed") }).unwrap();
        assert_eq!(store.get_peer(&phone).unwrap().unwrap().info.name, "Renamed");
        assert_cache_matches(&store, &[phone, pc]);

        let caps: BTreeSet<String> = ["pointer".to_owned(), "input.inject".to_owned()].into();
        store.update_capabilities(&phone, Some(&caps), Some(PowerLevel::Assist)).unwrap();
        assert!(store.peer_has_cap(&phone, "pointer").unwrap());
        assert!(!store.peer_has_cap(&phone, "input.gamepad").unwrap());
        assert!(!store.peer_has_cap(&DeviceId([0x99; 32]), "pointer").unwrap());
        assert_cache_matches(&store, &[phone, pc]);

        store.record_seen(&phone, 500, &["192.168.1.20:42718".parse().unwrap()]).unwrap();
        assert_eq!(store.get_peer(&phone).unwrap().unwrap().last_seen, Some(500));
        assert_cache_matches(&store, &[phone, pc]);

        let wake = PcWakeInfo { macs: vec!["aa:bb:cc:dd:ee:ff".into()], broadcasts: vec![] };
        store.update_wake_info(&pc, Some(&wake)).unwrap();
        assert_eq!(store.get_peer(&pc).unwrap().unwrap().wake_info, Some(wake));
        assert_cache_matches(&store, &[phone, pc]);

        // Pairing again replaces the record.
        store.upsert_peer(&phone, &info("Paired again"), 900).unwrap();
        assert_eq!(store.get_peer(&phone).unwrap().unwrap().paired_at, 900);
        assert_cache_matches(&store, &[phone, pc]);
    }

    #[test]
    fn a_re_paired_device_s_old_identity_is_not_paired_at_once() {
        let store = Store::in_memory().unwrap();
        let (old, new, other) = (DeviceId([0x41; 32]), DeviceId([0x42; 32]), DeviceId([0x43; 32]));
        let install = |id: &str| DeviceInfo { install_id: Some(id.into()), ..info("Phone") };
        let reinstalled = "0123456789abcdef0123456789abcdef";
        store.upsert_peer(&old, &install(reinstalled), 100).unwrap();
        store.upsert_peer(&other, &install("fedcba9876543210fedcba9876543210"), 110).unwrap();
        assert!(store.is_paired(&old).unwrap(), "loads the cache with the old identity in it");

        store.upsert_peer(&new, &install(reinstalled), 200).unwrap();
        assert!(stored_peer(&store, &old).is_none(), "the upsert merged the old identity away");
        assert!(!store.is_paired(&old).unwrap());
        assert!(store.peer(&old).unwrap().is_none());
        assert!(store.is_paired(&new).unwrap());
        assert!(store.is_paired(&other).unwrap());
        assert_cache_matches(&store, &[old, new, other]);
    }

    #[test]
    fn an_unpaired_device_is_not_paired_at_once() {
        let store = Store::in_memory().unwrap();
        let (a, b) = (DeviceId([0x51; 32]), DeviceId([0x52; 32]));
        store.upsert_peer(&a, &info("A"), 100).unwrap();
        store.upsert_peer(&b, &info("B"), 110).unwrap();
        assert!(store.is_paired(&a).unwrap() && store.is_paired(&b).unwrap());

        assert!(store.remove_peer_with_queue(&a).unwrap().0);
        assert!(!store.is_paired(&a).unwrap());
        assert!(store.remove_peer(&b).unwrap());
        assert!(!store.is_paired(&b).unwrap());
        assert_cache_matches(&store, &[a, b]);

        // And pairing it again brings it back.
        store.upsert_peer(&a, &info("A"), 300).unwrap();
        assert!(store.is_paired(&a).unwrap());
    }

    #[test]
    fn a_failed_write_leaves_the_cached_peer_alone() {
        let store = Store::in_memory().unwrap();
        let id = DeviceId([0x61; 32]);
        store.upsert_peer(&id, &info("Pixel"), 100).unwrap();
        let before = store.get_peer(&id).unwrap().unwrap();
        store
            .with(|c| {
                c.execute_batch(
                    "CREATE TRIGGER no_update BEFORE UPDATE ON peers BEGIN SELECT RAISE(ABORT, 'no'); END;
                     CREATE TRIGGER no_delete BEFORE DELETE ON peers BEGIN SELECT RAISE(ABORT, 'no'); END;",
                )
            })
            .unwrap();

        assert!(store.update_info(&id, &info("Renamed")).is_err());
        assert!(store.update_capabilities(&id, Some(&["pointer".to_owned()].into()), None).is_err());
        assert!(store.record_seen(&id, 500, &[]).is_err());
        assert!(store.update_wake_info(&id, None).is_err());
        assert!(store.remove_peer_with_queue(&id).is_err(), "the transaction rolls back");
        assert_eq!(store.get_peer(&id).unwrap().unwrap(), before);
        assert!(store.is_paired(&id).unwrap());
        assert_cache_matches(&store, &[id]);
    }

    #[test]
    fn another_store_on_the_same_file_reads_it_afresh() {
        let dir = tempfile::tempdir().unwrap();
        let id = DeviceId([0x71; 32]);
        let first = Store::open(dir.path()).unwrap();
        assert!(!first.is_paired(&id).unwrap());
        first.upsert_peer(&id, &info("Pixel"), 100).unwrap();
        first.update_info(&id, &info("Renamed")).unwrap();
        assert_eq!(first.get_peer(&id).unwrap().unwrap().info.name, "Renamed");

        let second = Store::open(dir.path()).unwrap();
        assert_eq!(second.get_peer(&id).unwrap().unwrap().info.name, "Renamed");
        assert_cache_matches(&second, &[id]);
    }

    #[test]
    fn peer_lifecycle() {
        let store = Store::in_memory().unwrap();
        let id = DeviceId([1; 32]);
        assert!(!store.is_paired(&id).unwrap());

        store.upsert_peer(&id, &info("Pixel"), 100).unwrap();
        let peer = store.get_peer(&id).unwrap().unwrap();
        assert_eq!(peer.info, info("Pixel"));
        assert_eq!(peer.paired_at, 100);
        assert_eq!(peer.last_seen, None);
        assert!(peer.last_addrs.is_empty());

        let addrs: Vec<SocketAddr> =
            vec!["10.0.0.2:41641".parse().unwrap(), "[fe80::2]:41641".parse().unwrap()];
        store.record_seen(&id, 200, &addrs).unwrap();
        let mut without_accent = info("Pixel 9");
        without_accent.accent = None;
        store.update_info(&id, &without_accent).unwrap();
        let peer = store.get_peer(&id).unwrap().unwrap();
        assert_eq!(peer.last_seen, Some(200));
        assert_eq!(peer.last_addrs, addrs);
        assert_eq!(peer.info.name, "Pixel 9");
        // Stored accent is preserved when a later update omits it.
        assert_eq!(peer.info.accent, Some(0xFF8A5100));
        assert_eq!(peer.info.screen, info("Pixel 9").screen);

        assert!(store.remove_peer(&id).unwrap());
        assert!(!store.remove_peer(&id).unwrap());
        assert!(store.list_peers().unwrap().is_empty());
    }

    #[test]
    fn a_chat_note_is_changed_and_deleted_only_in_its_own_chat() {
        let store = Store::in_memory().unwrap();
        let (a, b) = (DeviceId([6; 32]), DeviceId([7; 32]));
        let entry = |kind, device, incoming| NewTimelineEntry {
            kind,
            device_id: device,
            device_name: "D".into(),
            incoming,
            timestamp: 100,
            title: String::new(),
            detail: "text".into(),
            target: String::new(),
            size_bytes: 0,
            duration_secs: 0,
            ref_id: Some("chat:x".into()),
        };
        // A link that happens to carry the same ref, and B's note under it.
        store.insert_timeline(&entry(TimelineKind::Link, a, true), 100).unwrap();
        store.insert_timeline(&entry(TimelineKind::Message, b, true), 100).unwrap();
        assert!(!store.chat_note_exists(&a, "chat:x").unwrap());
        assert!(!store.edit_chat_note(&a, "chat:x", true, "changed").unwrap(), "not A's note");
        assert!(
            !store.edit_chat_note(&b, "chat:x", false, "changed").unwrap(),
            "B wrote it, not this device"
        );
        assert!(!store.delete_chat_note(&a, "chat:x").unwrap(), "the link stays");
        assert!(store.edit_chat_note(&b, "chat:x", true, "changed").unwrap());
        assert!(store.delete_chat_note(&b, "chat:x").unwrap());
        assert_eq!(store.query_timeline(&TimelineQuery::default(), &[]).unwrap().entries.len(), 1);
    }

    fn chat_history_entry(device_id: DeviceId, timestamp: i64) -> NewTimelineEntry {
        NewTimelineEntry {
            kind: TimelineKind::Message,
            device_id,
            device_name: "Phone".into(),
            incoming: true,
            timestamp,
            title: String::new(),
            detail: "A note".into(),
            target: String::new(),
            size_bytes: 0,
            duration_secs: 0,
            ref_id: Some("chat:note".into()),
        }
    }

    #[test]
    fn chat_history_clear_is_local_to_one_chats_notes() {
        let store = Store::in_memory().unwrap();
        let (phone, other) = (DeviceId([6; 32]), DeviceId([7; 32]));
        let note = chat_history_entry(phone, 100);
        let incoming = store.insert_timeline(&note, 100).unwrap();
        let outgoing =
            store.insert_timeline(&NewTimelineEntry { incoming: false, ..note.clone() }, 100).unwrap();
        let other_note = store.insert_timeline(&chat_history_entry(other, 100), 100).unwrap();
        let file = store
            .insert_timeline(&NewTimelineEntry { kind: TimelineKind::File, ..note.clone() }, 100)
            .unwrap();
        let other_message = store.insert_timeline(&NewTimelineEntry { ref_id: None, ..note }, 100).unwrap();

        assert!(store.has_chat_notes(&phone).unwrap());
        assert_eq!(store.clear_chat_notes(&phone).unwrap(), 2);
        assert!(!store.has_chat_notes(&phone).unwrap());
        assert_eq!(store.clear_chat_notes(&phone).unwrap(), 0);
        for id in [incoming, outgoing] {
            assert!(store.get_timeline(id).unwrap().is_none());
        }
        for id in [other_note, file, other_message] {
            assert!(store.get_timeline(id).unwrap().is_some());
        }
    }

    #[test]
    fn chat_history_retention_keeps_the_cutoff_and_newer_notes() {
        let store = Store::in_memory().unwrap();
        let now = 10 * 86_400;
        let cutoff = now - 86_400;
        let note = chat_history_entry(DeviceId([6; 32]), cutoff - 1);
        let expired = store.insert_timeline(&note, now).unwrap();
        let boundary =
            store.insert_timeline(&NewTimelineEntry { timestamp: cutoff, ..note.clone() }, now).unwrap();
        let recent = store.insert_timeline(&chat_history_entry(DeviceId([7; 32]), now), now).unwrap();
        let file = store
            .insert_timeline(&NewTimelineEntry { kind: TimelineKind::File, ..note.clone() }, now)
            .unwrap();
        let other_message = store
            .insert_timeline(&NewTimelineEntry { ref_id: Some("sms:note".into()), ..note.clone() }, now)
            .unwrap();

        assert_eq!(store.purge_chat_notes(now).unwrap(), 0, "off by default");
        assert_eq!(store.set_chat_retention_days(1, now).unwrap(), 1);
        assert!(store.get_timeline(expired).unwrap().is_none());
        for id in [boundary, recent, file, other_message] {
            assert!(store.get_timeline(id).unwrap().is_some());
        }
        let late = store.insert_timeline(&note, now).unwrap();
        assert!(store.get_timeline(late).unwrap().is_none(), "normal timeline writes prune old notes");
        // The boundary note is now older than a day, even without a timeline write.
        assert_eq!(store.purge_chat_notes(now + 1).unwrap(), 1);
        assert!(store.get_timeline(boundary).unwrap().is_none());
        assert_eq!(store.set_chat_retention_days(0, now + 86_401).unwrap(), 0);
        assert_eq!(store.purge_chat_notes(now + 86_401).unwrap(), 0);
        assert!(store.get_timeline(recent).unwrap().is_some());
    }

    #[test]
    fn chat_history_count_is_what_the_retention_would_delete() {
        let store = Store::in_memory().unwrap();
        let now = 40 * 86_400;
        let (phone, tablet) = (DeviceId([6; 32]), DeviceId([7; 32]));
        let note = chat_history_entry(phone, now - 8 * 86_400);
        store.insert_timeline(&note, now).unwrap();
        store.insert_timeline(&chat_history_entry(tablet, now - 2 * 86_400), now).unwrap();
        store.insert_timeline(&chat_history_entry(phone, now - 86_400), now).unwrap();
        store.insert_timeline(&chat_history_entry(phone, now), now).unwrap();
        // Not notes: they stay whatever the setting, so they're never counted.
        store.insert_timeline(&NewTimelineEntry { kind: TimelineKind::File, ..note.clone() }, now).unwrap();
        store.insert_timeline(&NewTimelineEntry { ref_id: Some("sms:x".into()), ..note }, now).unwrap();

        assert_eq!(store.count_chat_notes_older_than(0, now).unwrap(), 0, "off deletes nothing");
        assert_eq!(store.count_chat_notes_older_than(30, now).unwrap(), 0);
        assert_eq!(store.count_chat_notes_older_than(7, now).unwrap(), 1);
        // Exactly a day old is kept, as the purge keeps it.
        assert_eq!(store.count_chat_notes_older_than(1, now).unwrap(), 2);
        assert_eq!(store.count_chat_notes_older_than(1, 0).unwrap(), 0, "no clock, no count");

        // The count is what the setting then deletes, in every chat.
        let counted = store.count_chat_notes_older_than(1, now).unwrap();
        assert_eq!(store.set_chat_retention_days(1, now).unwrap() as u64, counted);
        assert_eq!(store.count_chat_notes_older_than(1, now).unwrap(), 0);
        assert!(store.has_chat_notes(&phone).unwrap());
        assert!(!store.has_chat_notes(&tablet).unwrap());
    }

    #[test]
    fn the_apps_a_pc_hides_are_kept_until_shown_or_unpaired() {
        let store = Store::in_memory().unwrap();
        let pc = DeviceId([4; 32]);
        store.upsert_peer(&pc, &info("Desk"), 1).unwrap();
        assert!(store.notify_hidden(&pc).unwrap().is_empty());
        let hidden: BTreeSet<String> = ["com.secret".to_owned(), "com.bank".to_owned()].into();
        store.set_notify_hidden(&pc, &hidden).unwrap();
        assert_eq!(store.notify_hidden(&pc).unwrap(), hidden);
        assert!(store.notify_hidden(&DeviceId([5; 32])).unwrap().is_empty(), "another PC hides nothing");
        store.set_notify_hidden(&pc, &BTreeSet::new()).unwrap();
        assert!(store.notify_hidden(&pc).unwrap().is_empty());
        store.set_notify_hidden(&pc, &hidden).unwrap();
        store.remove_peer_with_queue(&pc).unwrap();
        assert!(store.notify_hidden(&pc).unwrap().is_empty(), "unpairing forgets them");
    }

    #[test]
    fn proximity_settings_are_kept_per_pc_until_unpaired() {
        use crate::proximity::{Level, Settings};
        let store = Store::in_memory().unwrap();
        let (pc, other) = (DeviceId([4; 32]), DeviceId([5; 32]));
        store.upsert_peer(&pc, &info("Desk"), 1).unwrap();
        store.upsert_peer(&other, &info("Laptop"), 1).unwrap();
        assert_eq!(store.proximity_settings(&pc).unwrap(), Settings::default(), "all off at first");
        let on = Settings { notify: true, control: true, level: Level::Network, ..Settings::default() };
        store.set_proximity_settings(&pc, &on).unwrap();
        assert_eq!(store.proximity_settings(&pc).unwrap(), on);
        assert_eq!(store.proximity_settings(&other).unwrap(), Settings::default(), "per PC");
        store.set_proximity_settings(&other, &on).unwrap();
        store.remove_peer(&other).unwrap();
        assert_eq!(store.proximity_settings(&other).unwrap(), Settings::default());
        store.remove_peer_with_queue(&pc).unwrap();
        assert_eq!(store.proximity_settings(&pc).unwrap(), Settings::default(), "unpairing forgets them");
    }

    #[test]
    fn owed_unlock_forgets_cover_everyone_and_go_with_a_new_enrollment() {
        // From the version before: the table comes with the upgrade.
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        for sql in &MIGRATIONS[..MIGRATIONS.len() - 1] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", (MIGRATIONS.len() - 1) as i64).unwrap();
        let store = Store::init(conn).unwrap();
        let (phone, other) = (DeviceId([4; 32]), DeviceId([5; 32]));
        store.upsert_peer(&phone, &info("Pixel"), 1).unwrap();
        store.upsert_peer(&other, &info("Galaxy"), 1).unwrap();
        let owed = |peer: &DeviceId| {
            store
                .unlock_forget_pending(peer)
                .unwrap()
                .into_iter()
                .map(|o| (o.kind, o.user))
                .collect::<Vec<_>>()
        };
        let entry = |kind: &str, user: Option<&str>| (kind.to_owned(), user.map(str::to_owned));
        const A: &str = "S-1-5-21-1-2-3-1001";
        const B: &str = "S-1-5-21-1-2-3-1002";

        store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, Some(A)).unwrap();
        store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, Some(A)).unwrap();
        store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, Some(B)).unwrap();
        store.add_unlock_forget_pending(&phone, FORGET_LINUX, Some("1000")).unwrap();
        store.add_unlock_forget_pending(&other, FORGET_UNLOCK, Some(A)).unwrap();
        assert_eq!(owed(&phone).len(), 3, "once each");
        // An empty user never turns into everyone.
        store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, Some("")).unwrap();
        assert_eq!(owed(&phone).len(), 3);
        store.clear_unlock_forget_pending_for(&phone, FORGET_UNLOCK, "").unwrap();
        assert_eq!(owed(&phone).len(), 3);

        // Noted again: a new id, so a delivery of the older copy can't remove it.
        let first = store.unlock_forget_pending(&phone).unwrap()[0].clone();
        store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, Some(A)).unwrap();
        assert!(!store.unlock_forget_pending_has(first.id).unwrap());
        store.remove_unlock_forget_pending(first.id).unwrap();
        assert_eq!(owed(&phone).len(), 3, "the newer copy stays");

        // Everyone replaces single users of that kind, and covers later ones.
        store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, None).unwrap();
        store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, Some("S-1-5-21-1-2-3-1003")).unwrap();
        assert_eq!(owed(&phone), vec![entry(FORGET_LINUX, Some("1000")), entry(FORGET_UNLOCK, None)]);

        // Enrolling a user again drops what would undo it: that user's and everyone's.
        store.clear_unlock_forget_pending_for(&phone, FORGET_UNLOCK, A).unwrap();
        assert_eq!(owed(&phone), vec![entry(FORGET_LINUX, Some("1000"))]);
        store.add_unlock_forget_pending(&phone, FORGET_UNLOCK, Some(B)).unwrap();
        store.clear_unlock_forget_pending_for(&phone, FORGET_UNLOCK, A).unwrap();
        assert_eq!(owed(&phone).len(), 2, "another user's stays");

        // Delivered: removed by id, the rest stays.
        let linux = store.unlock_forget_pending(&phone).unwrap()[0].clone();
        assert_eq!((linux.kind.as_str(), linux.user.as_deref()), (FORGET_LINUX, Some("1000")));
        assert!(store.unlock_forget_pending_has(linux.id).unwrap());
        store.remove_unlock_forget_pending(linux.id).unwrap();
        assert_eq!(owed(&phone), vec![entry(FORGET_UNLOCK, Some(B))]);

        // Turned back on: nothing owed. Other devices keep theirs.
        store.clear_unlock_forget_pending(&phone).unwrap();
        assert!(owed(&phone).is_empty());
        assert_eq!(owed(&other).len(), 1);
        // Unpaired: gone with the device.
        store.remove_peer(&other).unwrap();
        assert!(owed(&other).is_empty());
    }

    #[test]
    fn capabilities_and_toggles() {
        let store = Store::in_memory().unwrap();
        let id = DeviceId([3; 32]);
        store.upsert_peer(&id, &info("Pixel"), 1).unwrap();
        let peer = store.get_peer(&id).unwrap().unwrap();
        assert!(peer.caps.is_empty());
        assert_eq!(peer.power, PowerLevel::Basic);

        let caps: BTreeSet<String> = ["clip.write".to_owned(), "device.ring".to_owned()].into();
        store.update_capabilities(&id, Some(&caps), Some(PowerLevel::Elevated)).unwrap();
        // None keeps what's stored.
        store.update_capabilities(&id, None, None).unwrap();
        let peer = store.get_peer(&id).unwrap().unwrap();
        assert_eq!(peer.caps, caps);
        assert_eq!(peer.power, PowerLevel::Elevated);
        store.update_capabilities(&id, Some(&BTreeSet::new()), None).unwrap();
        assert!(store.get_peer(&id).unwrap().unwrap().caps.is_empty());

        assert!(store.toggles(&id).unwrap().is_empty());
        store.set_toggle(&id, "clipboard", false).unwrap();
        store.set_toggle(&id, "clipboard", true).unwrap();
        store.set_toggle(&id, "photos", false).unwrap();
        let toggles = store.toggles(&id).unwrap();
        assert_eq!(toggles.len(), 2);
        assert_eq!(toggles.get("clipboard"), Some(&true));
        assert_eq!(toggles.get("photos"), Some(&false));
        assert_eq!(store.toggle(&id, "photos").unwrap(), Some(false));
        assert_eq!(store.toggle(&id, "sms").unwrap(), None);
        // Read back from memory now, so a change must show at once.
        store.set_toggle(&id, "photos", true).unwrap();
        assert_eq!(store.toggle(&id, "photos").unwrap(), Some(true));

        // Unpairing forgets the device's settings too.
        store.remove_peer(&id).unwrap();
        assert!(store.toggles(&id).unwrap().is_empty());
        assert_eq!(store.toggle(&id, "photos").unwrap(), None);
        // Paired again, it starts from the defaults.
        store.upsert_peer(&id, &info("Pixel"), 2).unwrap();
        assert_eq!(store.toggle(&id, "clipboard").unwrap(), None);
    }

    #[test]
    fn upgrades_a_version_1_database() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        conn.execute(
            "INSERT INTO peers (id, name, kind, os, os_ver, paired_at) VALUES (?1, 'Old', 'phone', 'android', '15', 5)",
            [[9u8; 32].as_slice()],
        )
        .unwrap();
        let store = Store::init(conn).unwrap();
        let peer = store.get_peer(&DeviceId([9; 32])).unwrap().unwrap();
        assert_eq!(peer.info.name, "Old");
        assert!(peer.caps.is_empty());
        assert_eq!(peer.power, PowerLevel::Basic);
    }

    #[test]
    fn lists_in_pairing_order_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        {
            let store = Store::open(dir.path()).unwrap();
            store.upsert_peer(&DeviceId([2; 32]), &info("second"), 20).unwrap();
            store.upsert_peer(&DeviceId([1; 32]), &info("first"), 10).unwrap();
        }
        let store = Store::open(dir.path()).unwrap();
        let names: Vec<_> = store.list_peers().unwrap().into_iter().map(|p| p.info.name).collect();
        assert_eq!(names, ["first", "second"]);
    }

    #[test]
    fn refuses_a_database_from_a_newer_version() {
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(Store::init(conn), Err(Error::Storage(_))));
    }

    #[test]
    fn wake_info_persists_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let id = DeviceId([7; 32]);
        let wake =
            PcWakeInfo { macs: vec!["00:00:5e:00:53:01".into()], broadcasts: vec!["192.168.1.255".into()] };
        {
            let store = Store::open(dir.path()).unwrap();
            store.upsert_peer(&id, &info("Studio"), 42).unwrap();
            assert_eq!(store.get_peer(&id).unwrap().unwrap().wake_info, None);
            store.update_wake_info(&id, Some(&wake)).unwrap();
        }
        {
            let store = Store::open(dir.path()).unwrap();
            assert_eq!(store.get_peer(&id).unwrap().unwrap().wake_info, Some(wake));
            store.update_wake_info(&id, None).unwrap();
            assert_eq!(store.get_peer(&id).unwrap().unwrap().wake_info, None);
        }
    }

    #[test]
    fn timeline_crud_filters_and_retention() {
        let store = Store::in_memory().unwrap();
        let dev_a = DeviceId([1; 32]);
        let dev_b = DeviceId([2; 32]);
        let now = 1_700_000_000i64;

        let file_id = store
            .insert_timeline(
                &NewTimelineEntry {
                    kind: TimelineKind::File,
                    device_id: dev_a,
                    device_name: "Pixel 9".into(),
                    incoming: true,
                    timestamp: now - 300,
                    title: "report.pdf".into(),
                    detail: "1 file".into(),
                    target: "/tmp/report.pdf".into(),
                    size_bytes: 4096,
                    duration_secs: 0,
                    ref_id: Some("tx-1".into()),
                },
                now,
            )
            .unwrap();
        let _clip_id = store
            .insert_timeline(
                &NewTimelineEntry {
                    kind: TimelineKind::Clip,
                    device_id: dev_a,
                    device_name: "Pixel 9".into(),
                    incoming: false,
                    timestamp: now - 200,
                    title: String::new(),
                    detail: "text".into(),
                    target: String::new(),
                    size_bytes: 0,
                    duration_secs: 0,
                    ref_id: Some("clip-42".into()),
                },
                now,
            )
            .unwrap();
        let session_id = store
            .insert_timeline(
                &NewTimelineEntry {
                    kind: TimelineKind::Session,
                    device_id: dev_b,
                    device_name: "Galaxy Tab".into(),
                    incoming: true,
                    timestamp: now - 100,
                    title: "Webcam".into(),
                    detail: "1920×1080 · 30 fps".into(),
                    target: String::new(),
                    size_bytes: 0,
                    duration_secs: 0,
                    ref_id: None,
                },
                now,
            )
            .unwrap();

        // Update session duration on stream end.
        assert!(store.update_timeline_duration(session_id, 95).unwrap());
        assert_eq!(store.get_timeline(session_id).unwrap().unwrap().duration_secs, 95);

        // Upgrade transfer row to Photo when saved by the photo pipeline.
        assert!(
            store
                .update_timeline_by_ref(
                    "tx-1",
                    TimelineKind::Photo,
                    "IMG_0001.jpg",
                    "Saved photo",
                    "/tmp/IMG_0001.jpg",
                    8192
                )
                .unwrap()
        );
        let updated = store.get_timeline(file_id).unwrap().unwrap();
        assert_eq!(updated.kind, TimelineKind::Photo);
        assert_eq!(updated.title, "IMG_0001.jpg");
        assert_eq!(updated.size_bytes, 8192);

        // Filter by kind.
        let photos = store
            .query_timeline(
                &TimelineQuery { kind: Some(TimelineKind::Photo), limit: 10, ..Default::default() },
                &[],
            )
            .unwrap();
        assert_eq!(photos.total, 1);
        assert_eq!(photos.entries[0].title, "IMG_0001.jpg");

        // Filter by device.
        let tab = store
            .query_timeline(&TimelineQuery { device: Some(dev_b), limit: 10, ..Default::default() }, &[])
            .unwrap();
        assert_eq!(tab.total, 1);
        assert_eq!(tab.entries[0].title, "Webcam");

        // Search matching linked clip IDs (without clip text in SQLite).
        let clips = store
            .query_timeline(
                &TimelineQuery { search: Some("secret-phrase".into()), limit: 10, ..Default::default() },
                &["clip-42".to_owned()],
            )
            .unwrap();
        assert_eq!(clips.total, 1);
        assert_eq!(clips.entries[0].kind, TimelineKind::Clip);

        // Retention auto-purge by max_entries and max_days.
        store.set_timeline_retention(TimelineRetention { max_days: 1, max_entries: 2 }, now).unwrap();
        let all = store.query_timeline(&TimelineQuery { limit: 10, ..Default::default() }, &[]).unwrap();
        assert_eq!(all.total, 2);

        assert!(store.delete_timeline(session_id).unwrap());
        assert_eq!(store.clear_timeline().unwrap(), 1);
    }

    #[test]
    fn timeline_5000_entries_paging_is_fast() {
        let store = Store::in_memory().unwrap();
        let dev = DeviceId([5; 32]);
        let base = 1_700_000_000i64;
        for i in 0..5_050i64 {
            store
                .insert_timeline(
                    &NewTimelineEntry {
                        kind: if i % 2 == 0 { TimelineKind::File } else { TimelineKind::Link },
                        device_id: dev,
                        device_name: "Pixel 9".into(),
                        incoming: i % 3 == 0,
                        timestamp: base + i,
                        title: format!("item-{i}.txt"),
                        detail: "1 file".into(),
                        target: format!("/tmp/item-{i}.txt"),
                        size_bytes: 128,
                        duration_secs: 0,
                        ref_id: None,
                    },
                    base + i,
                )
                .unwrap();
        }
        let started = std::time::Instant::now();
        let page0 = store
            .query_timeline(&TimelineQuery { offset: 0, limit: 100, ..Default::default() }, &[])
            .unwrap();
        let page25 = store
            .query_timeline(&TimelineQuery { offset: 2500, limit: 100, ..Default::default() }, &[])
            .unwrap();
        let elapsed = started.elapsed();
        // Default cap is 5,000 entries, so oldest 50 were auto-purged.
        assert_eq!(page0.total, 5_000);
        assert_eq!(page0.entries.len(), 100);
        assert!(page0.has_more);
        assert_eq!(page0.entries[0].title, "item-5049.txt");
        assert_eq!(page25.entries.len(), 100);
        assert!(elapsed.as_millis() < 200, "paging 5,000 entries took {elapsed:?}");
    }

    #[test]
    fn chat_notifications_deduplicate_reply_and_prune() {
        use nectarlink_protocol::messages::{
            Notification, NotificationAction, NotificationChatMessage, NotificationConversation,
        };
        let store = Store::in_memory().unwrap();
        let peer = DeviceId([7u8; 32]);
        let now_ms = 1_760_000_000_000i64;

        let conv = NotificationConversation {
            v: 1,
            title: "Design Team".into(),
            group: true,
            avatar: Some(vec![0xff, 0xd8, 1]),
            messages: vec![
                NotificationChatMessage {
                    sender: Some("Maya".into()),
                    text: "Standup in 5?".into(),
                    time: now_ms - 120_000,
                    self_sent: false,
                    avatar: Some(vec![0xff, 0xd8, 2]),
                },
                NotificationChatMessage {
                    sender: None,
                    text: "Joining now".into(),
                    time: now_ms - 60_000,
                    self_sent: true,
                    avatar: None,
                },
            ],
        };
        let note = Notification {
            key: "wa|design".into(),
            app: "com.whatsapp".into(),
            app_name: "WhatsApp".into(),
            title: Some("Design Team".into()),
            text: Some("Joining now".into()),
            sub: None,
            when: now_ms - 60_000,
            actions: vec![NotificationAction { id: "reply".into(), title: "Reply".into(), reply: true }],
            silent: false,
            ongoing: false,
            sounded: false,
            icon: Some(vec![0x89, b'P', b'N', b'G']),
            image: None,
            live: None,
            conversation: Some(conv),
        };

        let tid = store.upsert_chat_notification(&peer, &note, None, false).unwrap().unwrap();
        // Repeated snapshot of the exact same notification must not duplicate messages or bump unread.
        let tid_again = store.upsert_chat_notification(&peer, &note, None, true).unwrap().unwrap();
        assert_eq!(tid, tid_again);

        let threads = store.chat_threads(&peer).unwrap();
        assert_eq!(threads.len(), 1);
        assert_eq!(threads[0].thread_id, tid);
        assert_eq!(threads[0].title, "Design Team");
        assert!(threads[0].is_group);
        assert_eq!(threads[0].unread, 1, "only incoming message increments unread");
        assert!(threads[0].can_reply());
        assert!(threads[0].app_icon.is_some());
        assert!(threads[0].avatar.is_some());

        let msgs = store.chat_messages(&peer, &tid, 20).unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].text, "Joining now");
        assert!(msgs[0].self_sent);
        assert_eq!(msgs[1].text, "Standup in 5?");
        assert_eq!(msgs[1].sender.as_deref(), Some("Maya"));

        // Replying appends an outgoing message and resets unread count.
        assert!(store.append_chat_reply(&peer, &tid, "See you there!", now_ms + 5_000).unwrap());
        let thread = store.chat_thread(&peer, &tid).unwrap().unwrap();
        assert_eq!(thread.unread, 0);
        assert_eq!(thread.snippet, "You: See you there!");
        let msgs = store.chat_messages(&peer, &tid, 20).unwrap();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0].text, "See you there!");
        assert!(msgs[0].self_sent);

        // Removing the notification clears the active reply target while keeping history.
        let cleared = store.mark_chat_notification_removed(&peer, "wa|design").unwrap();
        assert_eq!(cleared.as_deref(), Some(tid.as_str()));
        let thread = store.chat_thread(&peer, &tid).unwrap().unwrap();
        assert!(!thread.can_reply());
        assert_eq!(store.chat_messages(&peer, &tid, 20).unwrap().len(), 3);

        // One message can go on its own, and only from its own conversation.
        let msgs = store.chat_messages(&peer, &tid, 20).unwrap();
        let doomed = msgs[0].id;
        assert!(!store.delete_chat_message(&peer, "chat:other:thread", doomed).unwrap());
        assert!(store.delete_chat_message(&peer, &tid, doomed).unwrap());
        assert!(!store.delete_chat_message(&peer, &tid, doomed).unwrap());
        assert_eq!(store.chat_messages(&peer, &tid, 20).unwrap().len(), 2);

        assert!(store.delete_chat_thread(&peer, &tid).unwrap());
        assert!(store.chat_threads(&peer).unwrap().is_empty());
    }

    #[test]
    fn a_deleted_chat_message_stays_deleted_when_the_notification_repeats_it() {
        use nectarlink_protocol::messages::{
            Notification, NotificationChatMessage, NotificationConversation,
        };
        let store = Store::in_memory().unwrap();
        let peer = DeviceId([8u8; 32]);
        let now_ms = 1_760_000_000_000i64;
        let message =
            |sender: Option<&str>, text: &str, time: i64, self_sent: bool| NotificationChatMessage {
                sender: sender.map(str::to_owned),
                text: text.into(),
                time,
                self_sent,
                avatar: None,
            };
        let note = |messages: Vec<NotificationChatMessage>| Notification {
            key: "wa|maya".into(),
            app: "com.whatsapp".into(),
            app_name: "WhatsApp".into(),
            title: Some("Maya".into()),
            text: None,
            sub: None,
            when: messages.last().map_or(now_ms, |m| m.time),
            actions: Vec::new(),
            silent: false,
            ongoing: false,
            sounded: false,
            icon: None,
            image: None,
            live: None,
            conversation: Some(NotificationConversation {
                v: 1,
                title: "Maya".into(),
                group: false,
                avatar: None,
                messages,
            }),
        };
        let hi = message(Some("Maya"), "Hi", now_ms, false);
        let reply = message(None, "Hello", now_ms + 1_000, true);
        let tid = store.upsert_chat_notification(&peer, &note(vec![hi.clone(), reply.clone()]), None, false);
        let tid = tid.unwrap().unwrap();
        assert!(store.mark_chat_thread_read(&peer, &tid).unwrap());

        // Delete the incoming one and the reply.
        for m in store.chat_messages(&peer, &tid, 20).unwrap() {
            assert!(store.delete_chat_message(&peer, &tid, m.id).unwrap());
        }
        assert!(store.chat_messages(&peer, &tid, 20).unwrap().is_empty());

        // The next notification repeats both (the phone stamps the reply 3 s
        // later than the PC did) and brings one new message.
        let echo = message(None, "Hello", now_ms + 4_000, true);
        let new = message(Some("Maya"), "Lunch?", now_ms + 10_000, false);
        store.upsert_chat_notification(&peer, &note(vec![hi, echo, new]), None, false).unwrap();
        let shown: Vec<String> =
            store.chat_messages(&peer, &tid, 20).unwrap().into_iter().map(|m| m.text).collect();
        assert_eq!(shown, ["Lunch?"], "only the new message shows");
        assert_eq!(store.chat_thread(&peer, &tid).unwrap().unwrap().unread, 1, "and only it is unread");
    }

    #[test]
    fn data_retention_counts_and_clear_all_preserves_peers_and_meta() {
        use nectarlink_protocol::messages::{
            Notification, NotificationChatMessage, NotificationConversation,
        };
        let store = Store::in_memory().unwrap();
        let peer = DeviceId([8; 32]);
        let now = 1_700_000_000i64;

        // Seed peer, toggle, and meta.
        store.upsert_peer(&peer, &info("Pixel 9"), now).unwrap();
        store.set_toggle(&peer, "clipboard", false).unwrap();
        store.set_timeline_retention(TimelineRetention { max_days: 30, max_entries: 5000 }, now).unwrap();

        // Seed timeline entries (2 File + 1 Link).
        for (i, kind) in [TimelineKind::File, TimelineKind::File, TimelineKind::Link].into_iter().enumerate()
        {
            store
                .insert_timeline(
                    &NewTimelineEntry {
                        kind,
                        device_id: peer,
                        device_name: "Pixel 9".into(),
                        incoming: true,
                        timestamp: now + i as i64,
                        title: format!("entry-{i}"),
                        detail: "detail".into(),
                        target: String::new(),
                        size_bytes: 1024,
                        duration_secs: 0,
                        ref_id: None,
                    },
                    now + i as i64,
                )
                .unwrap();
        }

        // Seed chat conversation cache.
        let note = Notification {
            key: "wa|alex".into(),
            app: "com.whatsapp".into(),
            app_name: "WhatsApp".into(),
            title: Some("Alex".into()),
            text: Some("Hey there".into()),
            sub: None,
            when: now * 1000,
            actions: vec![],
            silent: false,
            ongoing: false,
            sounded: false,
            icon: None,
            image: None,
            live: None,
            conversation: Some(NotificationConversation {
                v: 1,
                title: "Alex".into(),
                group: false,
                avatar: None,
                messages: vec![
                    NotificationChatMessage {
                        sender: Some("Alex".into()),
                        text: "Hello!".into(),
                        time: now * 1000 - 1000,
                        self_sent: false,
                        avatar: None,
                    },
                    NotificationChatMessage {
                        sender: None,
                        text: "Hi Alex".into(),
                        time: now * 1000,
                        self_sent: true,
                        avatar: None,
                    },
                ],
            }),
        };
        store.upsert_chat_notification(&peer, &note, None, false).unwrap();

        assert_eq!(store.timeline_total_count().unwrap(), 3);
        assert_eq!(store.timeline_count_by_kind(TimelineKind::File).unwrap(), 2);
        assert_eq!(store.timeline_count_by_kind(TimelineKind::Link).unwrap(), 1);
        assert_eq!(store.chat_cache_counts().unwrap(), (1, 2));

        // Deleting only File timeline entries leaves Link entries intact.
        assert_eq!(store.delete_timeline_kind(TimelineKind::File).unwrap(), 2);
        assert_eq!(store.timeline_count_by_kind(TimelineKind::File).unwrap(), 0);
        assert_eq!(store.timeline_total_count().unwrap(), 1);

        // Clear all history and cache wipes timeline + chat tables while preserving peers, toggles, and meta.
        store.clear_all_history_and_cache().unwrap();
        assert_eq!(store.timeline_total_count().unwrap(), 0);
        assert_eq!(store.chat_cache_counts().unwrap(), (0, 0));
        assert_eq!(store.list_peers().unwrap().len(), 1);
        assert_eq!(store.toggles(&peer).unwrap().get("clipboard"), Some(&false));
        assert_eq!(store.timeline_retention().unwrap().max_days, 30);
    }

    #[test]
    fn migrates_from_every_historical_schema_version_v1_through_v6_to_v7() {
        use nectarlink_protocol::messages::{
            Notification, NotificationChatMessage, NotificationConversation, ScreenCorners, ScreenRect,
            ScreenShape,
        };

        for start_version in 1..=6usize {
            let conn = Connection::open_in_memory().unwrap();
            conn.pragma_update(None, "foreign_keys", "ON").unwrap();
            for sql in &MIGRATIONS[..start_version] {
                conn.execute_batch(sql).unwrap();
            }
            conn.pragma_update(None, "user_version", start_version as i64).unwrap();

            let peer = DeviceId([start_version as u8; 32]);
            let paired_at = 1_700_000_000i64 + start_version as i64;
            let last_seen = paired_at + 50;
            let addrs_str = "192.168.1.10:42718";

            // Seed v1 peers row.
            conn.execute(
                "INSERT INTO peers (id, name, kind, os, os_ver, model, accent, paired_at, last_seen, last_addrs)
                 VALUES (?1, ?2, 'phone', 'android', '15', 'Pixel 9', ?3, ?4, ?5, ?6)",
                params![
                    peer.as_bytes().as_slice(),
                    format!("Peer-v{start_version}"),
                    0xFF3B82F6u32 as i64,
                    paired_at,
                    last_seen,
                    addrs_str,
                ],
            )
            .unwrap();

            // Seed v2 columns & peer_toggles.
            if start_version >= 2 {
                conn.execute(
                    "UPDATE peers SET caps = ?2, power = 'assist' WHERE id = ?1",
                    params![peer.as_bytes().as_slice(), "clipboard,files"],
                )
                .unwrap();
                conn.execute(
                    "INSERT INTO peer_toggles (peer, toggle, enabled) VALUES (?1, 'clipboard', 0)",
                    params![peer.as_bytes().as_slice()],
                )
                .unwrap();
            }

            // Seed v3 wake_info column.
            if start_version >= 3 {
                let wake = PcWakeInfo {
                    macs: vec!["aa:bb:cc:dd:ee:ff".into()],
                    broadcasts: vec!["192.168.1.255".into()],
                };
                conn.execute(
                    "UPDATE peers SET wake_info = ?2 WHERE id = ?1",
                    params![peer.as_bytes().as_slice(), wake.to_storage_string()],
                )
                .unwrap();
            }

            // Seed v4 screen column.
            let expected_screen = ScreenShape {
                v: 1,
                aspect: 0.45,
                corners: Some(ScreenCorners { tl: 0.08, tr: 0.08, br: 0.08, bl: 0.08 }),
                cutouts: vec![ScreenRect { x: 0.45, y: 0.01, w: 0.1, h: 0.03 }],
                cutout_path: None,
            };
            if start_version >= 4 {
                conn.execute(
                    "UPDATE peers SET screen = ?2 WHERE id = ?1",
                    params![peer.as_bytes().as_slice(), serde_json::to_string(&expected_screen).unwrap()],
                )
                .unwrap();
            }

            // Seed v5 timeline and meta tables.
            if start_version >= 5 {
                conn.execute(
                    "INSERT INTO timeline (kind, device_id, device_name, incoming, timestamp, title, detail, target, size_bytes, duration_secs, ref_id)
                     VALUES ('file', ?1, 'Pixel 9', 1, ?2, 'photo.jpg', 'Saved', '/tmp/photo.jpg', 4096, 0, 'xfer-1')",
                    params![peer.as_bytes().as_slice(), paired_at],
                )
                .unwrap();
                conn.execute(
                    "INSERT INTO meta (key, value) VALUES ('timeline_max_days', '60'), ('timeline_max_entries', '2500')",
                    [],
                )
                .unwrap();
            }

            // Run Store::init to migrate from `start_version` -> latest (v7).
            let store = Store::init(conn).unwrap();
            let final_ver: i64 =
                store.with(|c| c.pragma_query_value(None, "user_version", |r| r.get(0))).unwrap();
            assert_eq!(final_ver as usize, MIGRATIONS.len(), "migrated from v{start_version} to v7");

            // Verify v1..v4 peer record survived intact.
            let rec = store.get_peer(&peer).unwrap().expect("peer preserved across migration");
            assert_eq!(rec.info.name, format!("Peer-v{start_version}"));
            assert_eq!(rec.info.kind, DeviceKind::Phone);
            assert_eq!(rec.info.model.as_deref(), Some("Pixel 9"));
            assert_eq!(rec.info.accent, Some(0xFF3B82F6));
            assert_eq!(rec.paired_at, paired_at);
            assert_eq!(rec.last_seen, Some(last_seen));
            assert_eq!(rec.last_addrs.len(), 1);

            if start_version >= 2 {
                assert!(rec.caps.contains("clipboard"));
                assert_eq!(rec.power, PowerLevel::Assist);
                assert_eq!(store.toggles(&peer).unwrap().get("clipboard"), Some(&false));
            } else {
                assert!(rec.caps.is_empty());
                assert_eq!(rec.power, PowerLevel::Basic);
            }

            if start_version >= 3 {
                assert_eq!(rec.wake_info.as_ref().unwrap().macs, vec!["aa:bb:cc:dd:ee:ff"]);
                assert_eq!(rec.wake_info.as_ref().unwrap().broadcasts, vec!["192.168.1.255"]);
            } else {
                assert!(rec.wake_info.is_none());
            }

            if start_version >= 4 {
                assert_eq!(rec.info.screen, Some(expected_screen));
            } else {
                assert!(rec.info.screen.is_none());
            }

            if start_version >= 5 {
                assert_eq!(store.timeline_total_count().unwrap(), 1);
                assert_eq!(
                    store.timeline_retention().unwrap(),
                    TimelineRetention { max_days: 60, max_entries: 2500 }
                );
            } else {
                assert_eq!(store.timeline_total_count().unwrap(), 0);
            }

            // Verify v5 timeline, v6 chat, and v7 send_queue tables are writable and queryable after migration.
            store
                .insert_timeline(
                    &NewTimelineEntry {
                        kind: TimelineKind::Link,
                        device_id: peer,
                        device_name: rec.info.name.clone(),
                        incoming: false,
                        timestamp: paired_at + 100,
                        title: "https://nectarlink.app".into(),
                        detail: "Sent".into(),
                        target: "https://nectarlink.app".into(),
                        size_bytes: 0,
                        duration_secs: 0,
                        ref_id: None,
                    },
                    paired_at + 100,
                )
                .unwrap();

            let note = Notification {
                key: "msg|1".into(),
                app: "com.google.android.apps.messaging".into(),
                app_name: "Messages".into(),
                title: Some("Sam".into()),
                text: Some("Migrated!".into()),
                sub: None,
                when: paired_at * 1000,
                actions: vec![],
                silent: false,
                ongoing: false,
                sounded: false,
                icon: None,
                image: None,
                live: None,
                conversation: Some(NotificationConversation {
                    v: 1,
                    title: "Sam".into(),
                    group: false,
                    avatar: None,
                    messages: vec![NotificationChatMessage {
                        sender: Some("Sam".into()),
                        text: "Migrated!".into(),
                        time: paired_at * 1000,
                        self_sent: false,
                        avatar: None,
                    }],
                }),
            };
            let tid = store.upsert_chat_notification(&peer, &note, None, false).unwrap().unwrap();
            assert_eq!(store.chat_messages(&peer, &tid, 10).unwrap().len(), 1);

            store
                .enqueue_send_item(
                    "q-mig-1",
                    &peer,
                    &QueuePayload::Link { url: "https://nectarlink.dev".into(), title: None },
                    None,
                    paired_at * 1000,
                )
                .unwrap();
            assert_eq!(store.list_send_queue(Some(&peer)).unwrap().len(), 1);
        }
    }

    #[cfg(feature = "perf-tests")]
    #[test]
    fn lock_timing_counts_the_wait_and_the_hold_apart() {
        let store = Store::in_memory().unwrap();
        let before = lock_timing::snapshot();
        let (held, wait_for_it) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            s.spawn(|| {
                store
                    .with(|_| {
                        held.send(()).unwrap();
                        std::thread::sleep(std::time::Duration::from_millis(60));
                        Ok(())
                    })
                    .unwrap();
            });
            wait_for_it.recv().unwrap();
            store.with(|_| Ok(())).unwrap();
        });
        let after = lock_timing::snapshot();
        // Other tests may use a store at the same time: only lower bounds hold.
        assert!(after.taken >= before.taken + 2, "{after:?}");
        assert!(after.released >= before.released + 2, "{after:?}");
        assert!(after.hold_max >= std::time::Duration::from_millis(50), "{after:?}");
        assert!(after.wait_max >= std::time::Duration::from_millis(30), "{after:?}");
        assert!(after.wait_total >= after.wait_max && after.hold_total >= after.hold_max, "{after:?}");
    }

    /// Each schema from v7 to the one before the latest, filled with rows for
    /// every table it has, opens with today's code at the latest version with
    /// every row still readable.
    #[test]
    fn migrates_from_every_schema_version_v7_onward_keeping_its_data() {
        assert!(MIGRATIONS.len() > 7, "there are versions after v7 to start from");
        for start_version in 7..MIGRATIONS.len() {
            let conn = Connection::open_in_memory().unwrap();
            conn.pragma_update(None, "foreign_keys", "ON").unwrap();
            for sql in &MIGRATIONS[..start_version] {
                conn.execute_batch(sql).unwrap();
            }
            conn.pragma_update(None, "user_version", start_version as i64).unwrap();

            let peer = DeviceId([0x70 + start_version as u8; 32]);
            let peer_bytes = peer.as_bytes().as_slice();
            let peer_str = peer.to_string();
            let paired_at = 1_750_000_000i64 + start_version as i64;
            let last_seen = paired_at + 60;
            let now_ms = paired_at * 1000;
            let install = "0123456789abcdef0123456789abcdef";
            let screen =
                ScreenShape { v: 1, aspect: 0.46, corners: None, cutouts: vec![], cutout_path: None };

            // v1 to v4: the peer row with its capabilities, toggles and screen.
            conn.execute(
                "INSERT INTO peers (id, name, kind, os, os_ver, model, accent, paired_at, last_seen, last_addrs,
                                    caps, power, screen)
                 VALUES (?1, ?2, 'phone', 'android', '16', 'Pixel 9', ?3, ?4, ?5, '192.168.1.20:42718',
                         'clipboard,files,unlock', 'assist', ?6)",
                params![
                    peer_bytes,
                    format!("Peer-v{start_version}"),
                    0xFF10B981u32 as i64,
                    paired_at,
                    last_seen,
                    serde_json::to_string(&screen).unwrap(),
                ],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO peer_toggles (peer, toggle, enabled) VALUES (?1, 'clipboard', 0), (?1, 'files', 1)",
                params![peer_bytes],
            )
            .unwrap();

            // v5: a timeline entry and the retention settings.
            conn.execute(
                "INSERT INTO timeline (kind, device_id, device_name, incoming, timestamp, title, detail, target,
                                       size_bytes, duration_secs, ref_id)
                 VALUES ('file', ?1, 'Pixel 9', 1, ?2, 'photo.jpg', 'Saved', '/tmp/photo.jpg', 4096, 0, 'xfer-7')",
                params![peer_bytes, paired_at],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO meta (key, value) VALUES ('timeline_max_days', '45'), ('timeline_max_entries', '1200')",
                [],
            )
            .unwrap();

            // v6: a conversation with two messages.
            let thread = chat_thread_id("com.google.android.apps.messaging", "Sam");
            conn.execute(
                "INSERT INTO chat_threads (peer, thread_id, app, app_name, notification_key, reply_action_id,
                                           title, is_group, snippet, last_sender, updated_ms, unread, active)
                 VALUES (?1, ?2, 'com.google.android.apps.messaging', 'Messages', 'msg|7', 'reply', 'Sam', 0,
                         'See you', 'Sam', ?3, 2, 1)",
                params![peer_str, thread, now_ms],
            )
            .unwrap();
            for (text, at) in [("Hello", now_ms - 1000), ("See you", now_ms)] {
                conn.execute(
                    "INSERT INTO chat_messages (peer, thread_id, sender, text, time_ms, self_sent)
                     VALUES (?1, ?2, 'Sam', ?3, ?4, 0)",
                    params![peer_str, thread, text, at],
                )
                .unwrap();
            }

            // v7: a waiting link and a waiting file send.
            let link_json = serde_json::to_string(&QueuePayload::Link {
                url: "https://nectarlink.dev".into(),
                title: Some("NectarLink".into()),
            })
            .unwrap();
            let file = QueuedFileSpec {
                path: PathBuf::from("/tmp/report.pdf"),
                uri: None,
                name: "report.pdf".into(),
                folder: None,
                size: 4096,
                mtime_ms: now_ms - 5000,
                staged: false,
                blake3: None,
            };
            let files_json = serde_json::to_string(&QueuePayload::Files {
                files: vec![file.clone()],
                share_on_arrival: false,
            })
            .unwrap();
            for (id, seq, kind, title, json, bytes, files) in [
                ("q-link", 1, "link", "NectarLink", &link_json, 0i64, 0i64),
                ("q-files", 2, "files", "report.pdf", &files_json, 4096, 1),
            ] {
                conn.execute(
                    "INSERT INTO send_queue (id, seq, peer_id, kind, status, created_at, expires_at, title, detail,
                                             payload_json, bytes_total, files_total)
                     VALUES (?1, ?2, ?3, ?4, 'waiting', ?5, ?6, ?7, '', ?8, ?9, ?10)",
                    params![id, seq, peer_str, kind, now_ms, now_ms + 86_400_000, title, json, bytes, files],
                )
                .unwrap();
            }

            // v8: the install ID.
            if start_version >= 8 {
                conn.execute("UPDATE peers SET install_id = ?2 WHERE id = ?1", params![peer_bytes, install])
                    .unwrap();
            }

            // v9: one Windows user enrolled to unlock with this phone.
            let unlock = UnlockEntry {
                user: "S-1-5-21-1-2-3-1001".into(),
                user_name: "Bee".into(),
                sealed: crate::unlock::Sealed {
                    nonce: [7; ring::aead::NONCE_LEN],
                    ciphertext: vec![1, 2, 3, 4],
                },
                wrapped: vec![9, 8, 7],
                enrolled_at: paired_at + 10,
            };
            if start_version >= 9 {
                conn.execute(
                    "INSERT INTO unlock_vault (peer, user, user_name, nonce, sealed, wrapped, enrolled_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        peer_bytes,
                        unlock.user,
                        unlock.user_name,
                        unlock.sealed.nonce.as_slice(),
                        unlock.sealed.ciphertext,
                        unlock.wrapped,
                        unlock.enrolled_at
                    ],
                )
                .unwrap();
            }

            // v10: the older message was deleted on the PC.
            if start_version >= 10 {
                conn.execute("UPDATE chat_messages SET deleted = 1 WHERE text = 'Hello'", []).unwrap();
            }

            // v11: the file send holds no copy of its own (it reads the file in place).
            if start_version >= 11 {
                conn.execute("UPDATE send_queue SET staged_bytes = 0 WHERE id = 'q-files'", []).unwrap();
            }

            // v12: forgets the phone is still owed.
            if start_version >= 12 {
                conn.execute(
                    "INSERT INTO unlock_forget_pending (peer, kind, user) VALUES (?1, ?2, ?3), (?1, ?4, '')",
                    params![peer_bytes, FORGET_UNLOCK, unlock.user, FORGET_LINUX],
                )
                .unwrap();
            }

            // v13: a transfer cancelled while the phone was away.
            if start_version >= 13 {
                conn.execute(
                    "INSERT INTO cancelled_transfers (peer_id, transfer_id, cancelled_at, notify_peer)
                     VALUES (?1, 'xfer-cancelled', ?2, 1)",
                    params![peer_str, paired_at],
                )
                .unwrap();
            }

            let store = Store::init(conn).unwrap();
            let from = format!("from v{start_version}");
            let final_ver: i64 =
                store.with(|c| c.pragma_query_value(None, "user_version", |r| r.get(0))).unwrap();
            assert_eq!(final_ver as usize, MIGRATIONS.len(), "{from}");

            // The peer, its toggles and its screen.
            let rec = store.get_peer(&peer).unwrap().expect("peer kept");
            assert_eq!(rec.info.name, format!("Peer-v{start_version}"), "{from}");
            assert_eq!(rec.info.kind, DeviceKind::Phone, "{from}");
            assert_eq!(rec.info.model.as_deref(), Some("Pixel 9"), "{from}");
            assert_eq!(rec.info.accent, Some(0xFF10B981), "{from}");
            assert_eq!(rec.info.screen, Some(screen), "{from}");
            assert_eq!(rec.paired_at, paired_at, "{from}");
            assert_eq!(rec.last_seen, Some(last_seen), "{from}");
            assert_eq!(rec.last_addrs, vec!["192.168.1.20:42718".parse::<SocketAddr>().unwrap()], "{from}");
            assert_eq!(
                rec.caps,
                ["clipboard", "files", "unlock"].into_iter().map(String::from).collect::<BTreeSet<_>>(),
                "{from}"
            );
            assert_eq!(rec.power, PowerLevel::Assist, "{from}");
            assert_eq!(rec.info.install_id.as_deref(), (start_version >= 8).then_some(install), "{from}");
            let toggles = store.toggles(&peer).unwrap();
            assert_eq!(
                (toggles.get("clipboard"), toggles.get("files")),
                (Some(&false), Some(&true)),
                "{from}"
            );

            // The timeline and its retention.
            assert_eq!(store.timeline_total_count().unwrap(), 1, "{from}");
            assert_eq!(
                store.timeline_retention().unwrap(),
                TimelineRetention { max_days: 45, max_entries: 1200 },
                "{from}"
            );

            // The conversation; a message deleted before the upgrade stays hidden.
            let threads = store.chat_threads(&peer).unwrap();
            assert_eq!(threads.len(), 1, "{from}");
            assert_eq!(
                (threads[0].title.as_str(), threads[0].unread, threads[0].can_reply()),
                ("Sam", 2, true),
                "{from}"
            );
            let texts: Vec<String> =
                store.chat_messages(&peer, &thread, 10).unwrap().into_iter().map(|m| m.text).collect();
            let expected: &[&str] = if start_version >= 10 { &["See you"] } else { &["See you", "Hello"] };
            assert_eq!(texts, expected, "{from}");

            // The send queue, in order, with what it counts against the cap. Before
            // v11 a waiting file send counts in full; from v11 its own figure stays.
            let queue = store.list_send_queue(Some(&peer)).unwrap();
            let summary: Vec<_> = queue
                .iter()
                .map(|q| {
                    (
                        q.id.as_str(),
                        q.kind,
                        q.status.clone(),
                        q.title.as_str(),
                        q.bytes_total,
                        q.files.clone(),
                    )
                })
                .collect();
            type QueueRow<'a> = (&'a str, QueueKind, QueueStatus, &'a str, u64, Vec<QueuedFileSpec>);
            let expected_queue: Vec<QueueRow<'_>> = vec![
                ("q-link", QueueKind::Link, QueueStatus::Waiting, "NectarLink", 0, vec![]),
                ("q-files", QueueKind::Files, QueueStatus::Waiting, "report.pdf", 4096, vec![file]),
            ];
            assert_eq!(summary, expected_queue, "{from}");
            let staged: Vec<(String, i64)> = store
                .with(|c| {
                    c.prepare("SELECT id, staged_bytes FROM send_queue ORDER BY seq")?
                        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect()
                })
                .unwrap();
            let files_staged = if start_version >= 11 { 0 } else { 4096 };
            assert_eq!(
                staged,
                vec![(String::from("q-link"), 0), (String::from("q-files"), files_staged)],
                "{from}"
            );

            // Unlock enrollments and owed forgets.
            let unlocks = store.unlock_entries(&peer).unwrap();
            if start_version >= 9 {
                assert_eq!(unlocks, vec![unlock.clone()], "{from}");
            } else {
                assert!(unlocks.is_empty(), "{from}");
            }
            let owed: Vec<_> =
                store.unlock_forget_pending(&peer).unwrap().into_iter().map(|o| (o.kind, o.user)).collect();
            if start_version >= 12 {
                assert_eq!(
                    owed,
                    vec![
                        (FORGET_UNLOCK.to_owned(), Some(unlock.user.clone())),
                        (FORGET_LINUX.to_owned(), None)
                    ],
                    "{from}"
                );
            } else {
                assert!(owed.is_empty(), "{from}");
            }

            // Cancelled transfers, and the newest table takes writes.
            let cancelled = store.list_cancelled_transfers().unwrap();
            if start_version >= 13 {
                assert_eq!(cancelled, vec![(peer, "xfer-cancelled".to_owned())], "{from}");
                assert_eq!(
                    store.pending_cancel_notifications(&peer).unwrap(),
                    vec!["xfer-cancelled"],
                    "{from}"
                );
            } else {
                assert!(cancelled.is_empty(), "{from}");
            }
            store.record_cancelled_transfer(&peer, "xfer-after", paired_at + 1, false).unwrap();
            assert!(store.is_transfer_cancelled(&peer, "xfer-after").unwrap(), "{from}");
        }
    }

    #[test]
    fn cleanup_peers_merges_only_the_same_install_id() {
        let dir = tempfile::tempdir().unwrap();
        let pixel = DeviceId([0xD0; 32]);
        let old_phone = DeviceId([0xA1; 32]);
        let new_phone = DeviceId([0xA2; 32]);
        let sibling_a = DeviceId([0xB1; 32]);
        let sibling_b = DeviceId([0xB2; 32]);
        let legacy_a = DeviceId([0xC1; 32]);
        let legacy_b = DeviceId([0xC2; 32]);
        let reinstalled = "0123456789abcdef0123456789abcdef";
        let now = 1_760_000_000i64;

        {
            let conn = Connection::open(dir.path().join(FILE_NAME)).unwrap();
            migrate(&conn).unwrap();
            let insert = |id: DeviceId,
                          name: &str,
                          model: Option<&str>,
                          install: Option<&str>,
                          paired: i64| {
                conn.execute(
                    "INSERT INTO peers (id, name, kind, os, os_ver, model, accent, paired_at, last_seen, install_id)
                     VALUES (?1, ?2, 'phone', 'android', '16', ?3, NULL, ?4, ?4, ?5)",
                    params![id.as_bytes().as_slice(), name, model, paired, install],
                )
                .unwrap();
            };
            // A phone whose model isn't known yet is never removed.
            insert(pixel, "Pixel 9", None, None, now - 500);
            // The same phone paired again after a reinstall: same install ID, new identity.
            insert(old_phone, "Test Phone", Some("Example X1"), Some(reinstalled), now - 300);
            insert(new_phone, "Test Phone", Some("Example X1"), Some(reinstalled), now - 100);
            // Two family phones with the same model and default name: different devices.
            insert(
                sibling_a,
                "Family Phone",
                Some("Example X1"),
                Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
                now - 90,
            );
            insert(
                sibling_b,
                "Family Phone",
                Some("Example X1"),
                Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),
                now - 80,
            );
            // Entries from app versions without install IDs are never merged on name alone.
            insert(legacy_a, "Old Phone", Some("Example X1"), None, now - 70);
            insert(legacy_b, "Old Phone", Some("Example X1"), None, now - 60);

            conn.execute(
                "INSERT INTO timeline (kind, device_id, device_name, incoming, timestamp, title, detail, target, size_bytes, duration_secs)
                 VALUES ('file', ?1, 'Test Phone', 1, ?2, 'notes.pdf', '1 file', '/tmp/notes.pdf', 1024, 0)",
                params![old_phone.as_bytes().as_slice(), now - 250],
            )
            .unwrap();
            // Settings kept for the old entry go with it, as when unpairing.
            for key in [
                notify_hidden_key(&old_phone),
                beacon_key_key(&old_phone),
                crate::proximity::settings_key(&old_phone),
                notify_hidden_key(&new_phone),
            ] {
                conn.execute("INSERT INTO meta (key, value) VALUES (?1, 'x')", [key]).unwrap();
            }
        }

        let store = Store::open(dir.path()).unwrap();
        let meta_keys: Vec<String> = store
            .with(|c| {
                let mut stmt = c.prepare("SELECT key FROM meta ORDER BY key")?;
                let mapped = stmt.query_map([], |r| r.get(0))?;
                mapped.collect()
            })
            .unwrap();
        assert!(!meta_keys.iter().any(|k| k.ends_with(&old_phone.to_string())), "{meta_keys:?}");
        assert!(meta_keys.contains(&notify_hidden_key(&new_phone)), "the current entry's stay");
        let mut ids: Vec<DeviceId> = store.list_peers().unwrap().into_iter().map(|p| p.id).collect();
        ids.sort_by_key(|id| id.0);
        assert_eq!(
            ids,
            vec![new_phone, sibling_a, sibling_b, legacy_a, legacy_b, pixel],
            "only the reinstalled phone's old entry is merged away"
        );

        let page = store.query_timeline(&TimelineQuery { limit: 10, ..Default::default() }, &[]).unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.entries[0].device_id, new_phone, "history moves to the current entry");
    }

    #[test]
    fn re_pairing_with_an_install_id_replaces_the_old_entry() {
        let store = Store::in_memory().unwrap();
        let (old, new) = (DeviceId([0x01; 32]), DeviceId([0x02; 32]));
        let mut phone = info("Test Phone");
        phone.install_id = Some("0123456789abcdef0123456789abcdef".into());
        store.upsert_peer(&old, &phone, 100).unwrap();
        store.set_toggle(&old, "clipboard", false).unwrap();
        store.set_toggle(&old, "remote_input", true).unwrap();
        store.set_toggle(&old, "unlock", true).unwrap();
        store.upsert_peer(&new, &phone, 200).unwrap();
        let ids: Vec<DeviceId> = store.list_peers().unwrap().into_iter().map(|p| p.id).collect();
        assert_eq!(ids, vec![new], "the new pairing wins");
        assert_eq!(
            store.toggle(&new, "clipboard").unwrap(),
            Some(false),
            "disabled privacy toggle is preserved across re-pairing"
        );
        assert_eq!(
            store.toggle(&new, "remote_input").unwrap(),
            Some(true),
            "enabled toggle is preserved across re-pairing"
        );
        assert_eq!(store.toggle(&new, "unlock").unwrap(), None, "unlocking is turned on again by hand");

        // An online peer in skip_ids is not deleted when another peer claims the same install_id.
        let online_new = DeviceId([0x05; 32]);
        store.upsert_peer_skipping(&online_new, &phone, 250, &[new]).unwrap();
        let mut both: Vec<DeviceId> = store.list_peers().unwrap().into_iter().map(|p| p.id).collect();
        both.sort_by_key(|id| id.0);
        assert_eq!(both, vec![new, online_new], "skipped online peer is preserved");
        store.remove_peer(&online_new).unwrap();

        // Malformed IDs are never stored, so they can't merge anything.
        let mut bad = info("Other Phone");
        bad.install_id = Some("not-hex".into());
        store.upsert_peer(&DeviceId([0x03; 32]), &bad, 300).unwrap();
        store.upsert_peer(&DeviceId([0x04; 32]), &bad, 400).unwrap();
        assert_eq!(store.list_peers().unwrap().len(), 3);
    }

    #[test]
    fn failed_peer_cleanup_rolls_back_without_deleting_stale_peer() {
        let store = Store::in_memory().unwrap();
        let (old, new) = (DeviceId([0x91; 32]), DeviceId([0x92; 32]));
        let mut phone = info("Test Phone");
        phone.install_id = Some("fedcba9876543210fedcba9876543210".into());
        store.upsert_peer(&old, &phone, 100).unwrap();
        store.set_toggle(&old, "clipboard", false).unwrap();
        store
            .with(|c| {
                c.execute(
                    "INSERT INTO timeline (kind, device_id, device_name, incoming, timestamp, title)
                     VALUES ('file', ?1, 'Test Phone', 1, 150, 'report.pdf')",
                    params![old.as_bytes().as_slice()],
                )?;
                c.execute_batch(
                    "CREATE TRIGGER fail_timeline_move BEFORE UPDATE ON timeline
                     BEGIN SELECT RAISE(ABORT, 'timeline locked'); END;",
                )
            })
            .unwrap();

        assert!(
            store.upsert_peer(&new, &phone, 200).is_err(),
            "failed timeline migration must propagate instead of deleting the stale peer"
        );
        assert_eq!(store.list_peers().unwrap().into_iter().map(|p| p.id).collect::<Vec<_>>(), vec![old]);
        assert_cache_matches(&store, &[old, new]);
        assert_eq!(store.toggle(&old, "clipboard").unwrap(), Some(false));
        let page = store.query_timeline(&TimelineQuery { limit: 10, ..Default::default() }, &[]).unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.entries[0].device_id, old);

        // Standalone cleanup_peers (used on startup after migrations) also rolls back completely.
        store.upsert_peer_skipping(&new, &phone, 200, &[old]).unwrap();
        store
            .with(|c| {
                assert!(cleanup_peers(c, None, &[]).is_err());
                let peers_count: i64 = c.query_row("SELECT COUNT(*) FROM peers", [], |r| r.get(0))?;
                assert_eq!(peers_count, 2, "stale peer must survive a failed merge");
                let new_toggles: i64 = c.query_row(
                    "SELECT COUNT(*) FROM peer_toggles WHERE peer = ?1",
                    [new.as_bytes().as_slice()],
                    |r| r.get(0),
                )?;
                assert_eq!(new_toggles, 0, "copied toggles must roll back with the failed merge");
                let old_toggles: i64 = c.query_row(
                    "SELECT COUNT(*) FROM peer_toggles WHERE peer = ?1",
                    [old.as_bytes().as_slice()],
                    |r| r.get(0),
                )?;
                assert_eq!(old_toggles, 1, "stale peer toggles must remain intact");
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn an_older_notification_doesnt_replace_the_newest_snippet() {
        use nectarlink_protocol::messages::{NotificationChatMessage, NotificationConversation};
        let store = Store::in_memory().unwrap();
        let peer = DeviceId([8u8; 32]);
        let now_ms = crate::now_unix() * 1000;
        let chat = |text: &str, time: i64| Notification {
            key: "chat|Maya".into(),
            app: "com.whatsapp".into(),
            app_name: "WhatsApp".into(),
            title: Some("Maya".into()),
            text: Some(text.into()),
            sub: None,
            when: time,
            actions: Vec::new(),
            silent: false,
            ongoing: false,
            sounded: false,
            icon: None,
            image: None,
            live: None,
            conversation: Some(NotificationConversation {
                v: 1,
                title: "Maya".into(),
                group: false,
                avatar: None,
                messages: vec![NotificationChatMessage {
                    sender: Some("Maya".into()),
                    text: text.into(),
                    time,
                    self_sent: false,
                    avatar: None,
                }],
            }),
        };
        store.upsert_chat_notification(&peer, &chat("see you at 6", now_ms), None, false).unwrap();
        // The same chat's older notification, replayed after a reconnect.
        store.upsert_chat_notification(&peer, &chat("on my way", now_ms - 60_000), None, false).unwrap();
        let thread = store.chat_threads(&peer).unwrap().into_iter().next().unwrap();
        assert_eq!(thread.snippet, "see you at 6");
    }

    #[test]
    fn a_chat_stamped_in_the_future_does_not_age_out_the_others() {
        use nectarlink_protocol::messages::{NotificationChatMessage, NotificationConversation};
        let store = Store::in_memory().unwrap();
        let peer = DeviceId([7u8; 32]);
        let now_ms = crate::now_unix() * 1000;
        let chat = |title: &str, time: i64| Notification {
            key: format!("chat|{title}"),
            app: "com.whatsapp".into(),
            app_name: "WhatsApp".into(),
            title: Some(title.into()),
            text: Some("hi".into()),
            sub: None,
            when: time,
            actions: Vec::new(),
            silent: false,
            ongoing: false,
            sounded: false,
            icon: None,
            image: None,
            live: None,
            conversation: Some(NotificationConversation {
                v: 1,
                title: title.into(),
                group: false,
                avatar: None,
                messages: vec![NotificationChatMessage {
                    sender: Some(title.into()),
                    text: "hi".into(),
                    time,
                    self_sent: false,
                    avatar: None,
                }],
            }),
        };
        store.upsert_chat_notification(&peer, &chat("Maya", now_ms - 86_400_000), None, false).unwrap();
        // A phone with its clock a year ahead.
        store.upsert_chat_notification(&peer, &chat("Sam", now_ms + 365 * 86_400_000), None, false).unwrap();
        let titles: Vec<String> = store.chat_threads(&peer).unwrap().into_iter().map(|t| t.title).collect();
        assert!(titles.contains(&"Maya".to_owned()), "{titles:?}");
    }

    #[test]
    fn a_paired_device_cannot_claim_another_ones_install_id_later() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let (phone, other) = (DeviceId([0x01; 32]), DeviceId([0x02; 32]));
        let mut mine = info("My Phone");
        mine.install_id = Some("0123456789abcdef0123456789abcdef".into());
        let mut theirs = info("Their Phone");
        theirs.install_id = Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into());
        store.upsert_peer(&phone, &mine, 100).unwrap();
        store.upsert_peer(&other, &theirs, 200).unwrap();

        // On a later connection the other device reports this phone's install ID.
        let mut claimed = theirs.clone();
        claimed.install_id = mine.install_id.clone();
        store.update_info(&other, &claimed).unwrap();
        // Nor at the next start, when duplicates are merged.
        drop(store);
        let store = Store::open(dir.path()).unwrap();

        let mut peers = store.list_peers().unwrap();
        peers.sort_by_key(|p| p.id.0);
        assert_eq!(peers.iter().map(|p| p.id).collect::<Vec<_>>(), vec![phone, other], "both stay paired");
        assert_eq!(peers[1].info.install_id, theirs.install_id, "its own install ID is kept");
    }

    #[test]
    fn send_queue_fifo_clipboard_replacement_capacity_ttl_recovery_and_reassign() {
        let store = Store::in_memory().unwrap();
        let peer_a = DeviceId([0x11; 32]);
        let peer_b = DeviceId([0x22; 32]);
        let peer_a_repaired = DeviceId([0x33; 32]);
        store.upsert_peer(&peer_a, &info("Pixel 9"), 100).unwrap();
        store.upsert_peer(&peer_b, &info("Galaxy Tab"), 100).unwrap();
        store.upsert_peer(&peer_a_repaired, &info("Pixel 9"), 200).unwrap();
        let now_ms = 1_760_000_000_000i64;

        // 1. Clipboard replacement moves the replaced item to the end of the queue per peer
        // (and does not touch another peer's clip).
        let c1 = store
            .enqueue_send_item(
                "clip-a1",
                &peer_a,
                &QueuePayload::Clipboard {
                    text: "First clip".into(),
                    html: None,
                    rtf: None,
                    skip_history: false,
                    no_history: false,
                },
                None,
                now_ms,
            )
            .unwrap();
        assert_eq!(c1.seq, 1);

        let _cb = store
            .enqueue_send_item(
                "clip-b1",
                &peer_b,
                &QueuePayload::Clipboard {
                    text: "Peer B clip".into(),
                    html: None,
                    rtf: None,
                    skip_history: false,
                    no_history: false,
                },
                None,
                now_ms + 10,
            )
            .unwrap();

        let _link_a = store
            .enqueue_send_item(
                "link-a1",
                &peer_a,
                &QueuePayload::Link { url: "https://nectarlink.dev/docs".into(), title: None },
                None,
                now_ms + 20,
            )
            .unwrap();

        let c2 = store
            .enqueue_send_item(
                "clip-a2",
                &peer_a,
                &QueuePayload::Clipboard {
                    text: "Latest clip".into(),
                    html: None,
                    rtf: None,
                    skip_history: false,
                    no_history: false,
                },
                None,
                now_ms + 30,
            )
            .unwrap();
        assert_eq!(c2.seq, 4, "clipboard replacement moves item to the end of the queue");
        assert_eq!(c2.title, "Latest clip");

        // Replacing text clipboard with ClipboardImage also moves to the end for the same peer.
        let c3 = store
            .enqueue_send_item(
                "clip-a3",
                &peer_a,
                &QueuePayload::ClipboardImage {
                    mime: "image/png".into(),
                    width: 100,
                    height: 80,
                    skip_history: false,
                    no_history: false,
                },
                Some(&[1, 2, 3, 4]),
                now_ms + 40,
            )
            .unwrap();
        assert_eq!(c3.seq, 5);
        assert_eq!(c3.kind, QueueKind::ClipboardImage);
        assert_eq!(c3.bytes_total, 4);

        // Replacing ClipboardImage with text Clipboard clears payload_blob and bytes_total.
        let c4 = store
            .enqueue_send_item(
                "clip-a4",
                &peer_a,
                &QueuePayload::Clipboard {
                    text: "Final text clip".into(),
                    html: None,
                    rtf: None,
                    skip_history: false,
                    no_history: false,
                },
                None,
                now_ms + 50,
            )
            .unwrap();
        assert_eq!(c4.seq, 6);
        assert_eq!(c4.kind, QueueKind::Clipboard);
        assert_eq!(c4.bytes_total, 0);
        let (_, _, blob_after, _) = store.get_queue_item("clip-a4").unwrap().unwrap();
        assert!(blob_after.is_none(), "replacing ClipboardImage with text Clipboard frees payload_blob");

        let list_a = store.list_send_queue(Some(&peer_a)).unwrap();
        assert_eq!(list_a.len(), 2);
        assert_eq!(list_a[0].id, "link-a1");
        assert_eq!(list_a[1].id, "clip-a4");

        let list_b = store.list_send_queue(Some(&peer_b)).unwrap();
        assert_eq!(list_b.len(), 1);
        assert_eq!(list_b[0].id, "clip-b1");
        assert_eq!(list_b[0].title, "Peer B clip");

        // 2. Startup recovery: reset_interrupted_sending resets 'sending' back to 'waiting'.
        assert!(store.mark_queue_sending("link-a1").unwrap());
        assert_eq!(store.list_send_queue(Some(&peer_a)).unwrap()[0].status, QueueStatus::Sending);
        assert_eq!(store.reset_interrupted_sending().unwrap(), 1);
        assert_eq!(store.list_send_queue(Some(&peer_a)).unwrap()[0].status, QueueStatus::Waiting);

        // 3. Per-type TTL expiry (CameraRequest = 2 min, Link/Clip = 24h, Files = 7d).
        store
            .enqueue_send_item(
                "cam-a1",
                &peer_a,
                &QueuePayload::CameraRequest { request_id: "req-1".into(), mode: CameraCaptureMode::Photo },
                None,
                now_ms,
            )
            .unwrap();
        store
            .enqueue_send_item(
                "file-a1",
                &peer_a,
                &QueuePayload::Files {
                    share_on_arrival: false,
                    files: vec![QueuedFileSpec {
                        path: PathBuf::from("/tmp/doc.pdf"),
                        uri: None,
                        name: "doc.pdf".into(),
                        folder: None,
                        size: 1024,
                        mtime_ms: now_ms,
                        staged: false,
                        blake3: None,
                    }],
                },
                None,
                now_ms,
            )
            .unwrap();

        // Advance 3 minutes: only CameraRequest expires.
        let expired_2m = store.expire_stale_queue_items(now_ms + 3 * 60 * 1000).unwrap();
        assert_eq!(expired_2m, 1);
        let cam_item =
            store.list_send_queue(Some(&peer_a)).unwrap().into_iter().find(|i| i.id == "cam-a1").unwrap();
        assert_eq!(
            cam_item.status,
            QueueStatus::Expired { error: "Expired (camera requests expire after 2 minutes)".into() }
        );

        // Advance 25 hours: Link and Clipboard items expire and are removed, while Files (7d) stays Waiting.
        let expired_24h = store.expire_stale_queue_items(now_ms + 25 * 3600 * 1000).unwrap();
        assert_eq!(expired_24h, 3); // clip-a4, link-a1, clip-b1
        let file_item =
            store.list_send_queue(Some(&peer_a)).unwrap().into_iter().find(|i| i.id == "file-a1").unwrap();
        assert_eq!(file_item.status, QueueStatus::Waiting);

        // Advance 8 days: Files item expires with 7-day message.
        let expired_7d = store.expire_stale_queue_items(now_ms + 8 * 86_400 * 1000).unwrap();
        assert_eq!(expired_7d, 1);
        let file_item =
            store.list_send_queue(Some(&peer_a)).unwrap().into_iter().find(|i| i.id == "file-a1").unwrap();
        assert_eq!(
            file_item.status,
            QueueStatus::Expired { error: "Expired (waited more than 7 days)".into() }
        );

        // 4. Re-pairing peer ID reassignment moves queued items to the new peer ID:
        // the camera request and the file, as expired clips and links are gone.
        let moved = store.reassign_send_queue_peer(&peer_a, &peer_a_repaired).unwrap();
        assert_eq!(moved, 2);
        assert!(store.list_send_queue(Some(&peer_a)).unwrap().is_empty());
        assert_eq!(store.list_send_queue(Some(&peer_a_repaired)).unwrap().len(), 2);

        // Clear all finished (failed + expired) items.
        store.clear_finished_queue_items(None).unwrap();
        assert!(store.list_send_queue(None).unwrap().is_empty());

        // 5. Capacity limits: > 10 GiB of copies and > 200 active items return Error::QueueFull.
        let huge = |staged: bool| QueuePayload::Files {
            share_on_arrival: false,
            files: vec![QueuedFileSpec {
                path: PathBuf::from("/tmp/huge.bin"),
                uri: None,
                name: "huge.bin".into(),
                folder: None,
                size: MAX_QUEUE_ACTIVE_BYTES + 1,
                mtime_ms: now_ms,
                staged,
                blake3: None,
            }],
        };
        // A file sent from its own path is read from where it is: any size goes.
        let from_path = store.enqueue_send_item("huge-file", &peer_b, &huge(false), None, now_ms);
        assert!(from_path.is_ok(), "a path-referenced file over 10 GiB must queue: {from_path:?}");
        assert!(store.remove_queue_item("huge-file").unwrap().is_some());
        // A copy NectarLink would hold counts against the 10 GiB.
        let copied = store.enqueue_send_item("huge-copy", &peer_b, &huge(true), None, now_ms);
        assert!(
            matches!(copied, Err(Error::QueueFull(_))),
            "expected QueueFull for a >10 GiB copy: {copied:?}"
        );

        for i in 0..MAX_QUEUE_ACTIVE_ITEMS {
            store
                .enqueue_send_item(
                    &format!("item-{i}"),
                    &peer_b,
                    &QueuePayload::Link { url: format!("https://nectarlink.dev/{i}"), title: None },
                    None,
                    now_ms + i as i64,
                )
                .unwrap();
        }
        let over_cap = store.enqueue_send_item(
            "item-200",
            &peer_b,
            &QueuePayload::Link { url: "https://nectarlink.dev/overflow".into(), title: None },
            None,
            now_ms + 999,
        );
        assert!(
            matches!(over_cap, Err(Error::QueueFull(_))),
            "expected QueueFull at 201st item: {over_cap:?}"
        );
    }

    #[test]
    fn a_staged_copy_goes_even_when_its_queue_row_cant_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let peer = DeviceId([0x45; 32]);
        store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
        for id in ["q-unreadable", "q-unpair-unreadable"] {
            let stage_dir = dir.path().join("queue_staging").join(id);
            std::fs::create_dir_all(&stage_dir).unwrap();
            let path = stage_dir.join("0_doc.txt");
            std::fs::write(&path, b"staged-bytes").unwrap();
            let meta = std::fs::metadata(&path).unwrap();
            let spec = QueuedFileSpec {
                path,
                uri: None,
                name: "doc.txt".into(),
                folder: None,
                size: meta.len(),
                mtime_ms: file_mtime_ms(&meta),
                staged: true,
                blake3: None,
            };
            store
                .enqueue_send_item(
                    id,
                    &peer,
                    &QueuePayload::Files { share_on_arrival: false, files: vec![spec] },
                    None,
                    1_760_000_000_000,
                )
                .unwrap();
        }
        // Damaged, or sealed with a key this install no longer has.
        store.with(|c| c.execute("UPDATE send_queue SET payload_json = 'not a payload'", [])).unwrap();

        store.mark_queue_failed("q-unreadable", "Denied").unwrap();
        assert!(store.clear_finished_queue_items(Some(&peer)).unwrap().is_empty());
        assert!(!dir.path().join("queue_staging").join("q-unreadable").exists());

        let (existed, dropped) = store.remove_peer_with_queue(&peer).unwrap();
        assert!(existed && dropped.is_empty());
        assert!(!dir.path().join("queue_staging").join("q-unpair-unreadable").exists());
    }

    #[test]
    fn send_queue_preserved_on_clear_history_and_staged_files_deleted_on_all_terminal_paths() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let peer = DeviceId([0x44; 32]);
        store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
        let now_ms = 1_760_000_000_000i64;

        let stage_file = |id: &str, name: &str| -> QueuedFileSpec {
            let stage_dir = dir.path().join("queue_staging").join(id);
            std::fs::create_dir_all(&stage_dir).unwrap();
            let path = stage_dir.join(format!("0_{name}"));
            std::fs::write(&path, b"staged-bytes").unwrap();
            let meta = std::fs::metadata(&path).unwrap();
            QueuedFileSpec {
                path,
                uri: None,
                name: name.into(),
                folder: None,
                size: meta.len(),
                mtime_ms: file_mtime_ms(&meta),
                staged: true,
                blake3: None,
            }
        };

        // Enqueue 5 staged items for the 5 terminal paths.
        for id in ["q-complete", "q-cancel", "q-expire", "q-fail-clear", "q-unpair"] {
            let spec = stage_file(id, "doc.txt");
            store
                .enqueue_send_item(
                    id,
                    &peer,
                    &QueuePayload::Files { share_on_arrival: false, files: vec![spec] },
                    None,
                    now_ms,
                )
                .unwrap();
            assert!(dir.path().join("queue_staging").join(id).exists());
        }

        // Seed timeline and chat cache, then call clear_all_history_and_cache:
        // timeline and chat cache are cleared, while send_queue and staged files are preserved.
        store
            .insert_timeline(
                &NewTimelineEntry {
                    kind: TimelineKind::Link,
                    device_id: peer,
                    device_name: "Pixel 9".into(),
                    incoming: false,
                    timestamp: 100,
                    title: "Example".into(),
                    detail: "https://example.com".into(),
                    target: "https://example.com".into(),
                    size_bytes: 0,
                    duration_secs: 0,
                    ref_id: None,
                },
                100,
            )
            .unwrap();
        store.clear_all_history_and_cache().unwrap();
        assert_eq!(store.timeline_total_count().unwrap(), 0);
        assert_eq!(
            store.list_send_queue(Some(&peer)).unwrap().len(),
            5,
            "clear_all_history_and_cache must preserve send_queue items"
        );
        for id in ["q-complete", "q-cancel", "q-expire", "q-fail-clear", "q-unpair"] {
            assert!(
                dir.path().join("queue_staging").join(id).exists(),
                "staged directory for {id} must still exist after clear_all_history_and_cache"
            );
        }

        // Terminal path 1: Complete
        store.complete_queue_item("q-complete").unwrap();
        assert!(!dir.path().join("queue_staging").join("q-complete").exists());

        // Terminal path 2: Cancel (remove_queue_item)
        store.remove_queue_item("q-cancel").unwrap();
        assert!(!dir.path().join("queue_staging").join("q-cancel").exists());

        // Terminal path 3: Fail followed by clear_finished_queue_items
        store.mark_queue_failed("q-fail-clear", "Denied").unwrap();
        assert!(
            dir.path().join("queue_staging").join("q-fail-clear").exists(),
            "staged file remains while failed so user can retry before clearing"
        );
        store.clear_finished_queue_items(Some(&peer)).unwrap();
        assert!(!dir.path().join("queue_staging").join("q-fail-clear").exists());

        // Terminal path 4: Expire (isolate q-expire by setting its expires_at earlier than q-unpair)
        store
            .with(|c| {
                c.execute("UPDATE send_queue SET expires_at = ?1 WHERE id = 'q-expire'", [now_ms + 100])
            })
            .unwrap();
        assert_eq!(store.expire_stale_queue_items(now_ms + 200).unwrap(), 1);
        assert!(
            dir.path().join("queue_staging").join("q-expire").exists(),
            "an expired item keeps its staged file, so Retry still works"
        );
        store.clear_finished_queue_items(Some(&peer)).unwrap();
        assert!(!dir.path().join("queue_staging").join("q-expire").exists());

        // Terminal path 5: Unpair, which removes the device and its queue together.
        let (existed, dropped) = store.remove_peer_with_queue(&peer).unwrap();
        assert!(existed);
        assert!(dropped.iter().any(|(id, _)| id == "q-unpair"));
        assert!(!dir.path().join("queue_staging").join("q-unpair").exists());
        assert!(store.list_send_queue(Some(&peer)).unwrap().is_empty());
        assert!(store.get_peer(&peer).unwrap().is_none());
    }

    #[test]
    fn staging_cleanup_never_deletes_outside_the_items_staging_folder() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("precious.txt");
        std::fs::write(&outside, b"keep").unwrap();
        let staged = dir.path().join("queue_staging").join("q1").join("a.txt");
        std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
        std::fs::write(&staged, b"x").unwrap();
        let spec = |path: PathBuf| QueuedFileSpec {
            path,
            uri: None,
            name: "a.txt".into(),
            folder: None,
            size: 1,
            mtime_ms: 0,
            staged: true,
            blake3: None,
        };
        // A damaged row: a staged file outside staging, and a path escaping it.
        let payload = QueuePayload::Files {
            share_on_arrival: false,
            files: vec![
                spec(outside.clone()),
                spec(dir.path().join("queue_staging").join("q1").join("..").join("..").join("precious.txt")),
            ],
        };
        cleanup_staged_payload(Some(dir.path()), "q1", Some(&payload));
        assert!(outside.exists());
        assert!(!staged.exists(), "the item's own staging folder goes");
        cleanup_staged_payload(Some(dir.path()), "..", None);
        assert!(dir.path().join("queue_staging").exists(), "an id can't point at the parent");
    }

    #[test]
    fn a_finished_queue_item_isnt_moved_back_to_sending_or_waiting() {
        let store = Store::in_memory().unwrap();
        let peer = DeviceId([0x56; 32]);
        store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
        let id = "q-guard";
        let link = QueuePayload::Link { url: "https://example.com".into(), title: None };
        store.enqueue_send_item(id, &peer, &link, None, 1_000).unwrap();
        store.mark_queue_failed(id, "Denied").unwrap();
        assert!(!store.mark_queue_sending(id).unwrap(), "a failed item stays failed");
        assert!(!store.mark_queue_retry_or_wait(id, 1, 0, None).unwrap());
        assert!(store.retry_queue_item(id, 2_000).unwrap(), "Retry is the way back");
        assert!(store.mark_queue_sending(id).unwrap());
        assert!(store.mark_queue_retry_or_wait(id, 1, 0, None).unwrap());
    }

    #[test]
    fn files_and_messages_wait_in_lanes_of_their_own() {
        for kind in [
            QueueKind::Files,
            QueueKind::Folder,
            QueueKind::Clipboard,
            QueueKind::ClipboardImage,
            QueueKind::Link,
            QueueKind::HandoffDocument,
            QueueKind::Recording,
            QueueKind::TaskNotify,
            QueueKind::CameraRequest,
        ] {
            let quoted = format!("'{}'", kind.as_str());
            assert_eq!(QueueLane::Files.kind_sql().contains(&quoted), kind.is_file_based(), "{kind:?}");
            assert_eq!(kind.lane() == QueueLane::Files, kind.is_file_based(), "{kind:?}");
        }

        let store = Store::in_memory().unwrap();
        let peer = DeviceId([0x57; 32]);
        store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
        let file = QueuedFileSpec {
            path: PathBuf::from("big.mkv"),
            uri: None,
            name: "big.mkv".into(),
            folder: None,
            size: 1 << 30,
            mtime_ms: 1,
            staged: false,
            blake3: None,
        };
        store
            .enqueue_send_item(
                "q-file",
                &peer,
                &QueuePayload::Files { share_on_arrival: false, files: vec![file] },
                None,
                1_000,
            )
            .unwrap();
        assert!(!store.has_active_messages_for_peer(&peer).unwrap(), "a file holds up no clip");
        let clip = QueuePayload::Clipboard {
            text: "copied".into(),
            html: None,
            rtf: None,
            skip_history: false,
            no_history: false,
        };
        store.enqueue_send_item("q-clip", &peer, &clip, None, 1_001).unwrap();
        let link = QueuePayload::Link { url: "https://example.com".into(), title: None };
        store.enqueue_send_item("q-link", &peer, &link, None, 1_002).unwrap();
        assert!(store.has_active_messages_for_peer(&peer).unwrap());

        let mut lanes = store.lanes_with_waiting_items().unwrap();
        lanes.sort_by_key(|(_, lane)| *lane == QueueLane::Messages);
        assert_eq!(lanes, [(peer, QueueLane::Files), (peer, QueueLane::Messages)]);
        let head = |lane| store.head_waiting_item_for_peer(&peer, lane).unwrap().map(|(item, ..)| item.id);
        assert_eq!(head(QueueLane::Files).as_deref(), Some("q-file"));
        assert_eq!(head(QueueLane::Messages).as_deref(), Some("q-clip"), "oldest first within a lane");

        // The file on its way doesn't stop the next message.
        assert!(store.mark_queue_sending("q-file").unwrap());
        assert_eq!(head(QueueLane::Files), None);
        assert_eq!(head(QueueLane::Messages).as_deref(), Some("q-clip"));
    }

    #[test]
    fn send_queue_clipboard_image_size_cap_and_active_bytes_accounting() {
        let store = Store::in_memory().unwrap();
        let peer = DeviceId([0x55; 32]);
        store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
        let now_ms = 1_760_000_000_000i64;

        // 1. ClipboardImage > MAX_QUEUE_CLIPBOARD_IMAGE_BYTES (50 MiB) is rejected with QueueFull.
        let oversized = vec![0u8; MAX_QUEUE_CLIPBOARD_IMAGE_BYTES + 1];
        let res = store.enqueue_send_item(
            "img-too-big",
            &peer,
            &QueuePayload::ClipboardImage {
                mime: "image/png".into(),
                width: 100,
                height: 100,
                skip_history: false,
                no_history: false,
            },
            Some(&oversized),
            now_ms,
        );
        assert!(matches!(res, Err(Error::QueueFull(_))), "expected QueueFull for >50 MiB image: {res:?}");

        // 2. ClipboardImage bytes count toward MAX_QUEUE_ACTIVE_BYTES (10 GiB).
        store
            .enqueue_send_item(
                "almost-full-file",
                &peer,
                &QueuePayload::Files {
                    share_on_arrival: false,
                    files: vec![QueuedFileSpec {
                        path: PathBuf::from("/tmp/big.bin"),
                        uri: None,
                        name: "big.bin".into(),
                        folder: None,
                        size: MAX_QUEUE_ACTIVE_BYTES - 10,
                        mtime_ms: now_ms,
                        // A copy NectarLink holds: only copies count toward the cap.
                        staged: true,
                        blake3: None,
                    }],
                },
                None,
                now_ms,
            )
            .unwrap();
        let img_exceeding_total = store.enqueue_send_item(
            "img-overflow-total",
            &peer,
            &QueuePayload::ClipboardImage {
                mime: "image/png".into(),
                width: 10,
                height: 10,
                skip_history: false,
                no_history: false,
            },
            Some(&[0u8; 20]),
            now_ms + 1,
        );
        assert!(
            matches!(img_exceeding_total, Err(Error::QueueFull(_))),
            "expected QueueFull when ClipboardImage pushes active bytes over 10 GiB: {img_exceeding_total:?}"
        );
    }

    #[test]
    fn send_queue_wake_ms_ignores_offline_peer_retries_and_clears_retry_delays() {
        let store = Store::in_memory().unwrap();
        let offline_peer = DeviceId([0x66; 32]);
        let online_peer = DeviceId([0x77; 32]);
        store.upsert_peer(&offline_peer, &info("Offline Phone"), 100).unwrap();
        store.upsert_peer(&online_peer, &info("Online Phone"), 100).unwrap();
        let now_ms = 1_760_000_000_000i64;

        let item_off = store
            .enqueue_send_item(
                "off-1",
                &offline_peer,
                &QueuePayload::Link { url: "https://nectarlink.dev/off".into(), title: None },
                None,
                now_ms,
            )
            .unwrap();
        store.mark_queue_retry_or_wait("off-1", 1, now_ms + 1_000, Some("disconnected")).unwrap();

        // When offline_peer is not in online_peers, next_queue_wake_ms ignores its next_retry_ms
        // and returns only min(expires_at).
        let wake_no_online = store.next_queue_wake_ms(&[], &std::collections::HashSet::new()).unwrap();
        assert_eq!(wake_no_online, Some(item_off.expires_at));

        // When offline_peer IS in online_peers, its next_retry_ms is returned.
        let wake_with_online =
            store.next_queue_wake_ms(&[offline_peer], &std::collections::HashSet::new()).unwrap();
        assert_eq!(wake_with_online, Some(now_ms + 1_000));

        // clear_send_queue_retry_delays resets next_retry_ms to 0 for the disconnected peer.
        assert_eq!(store.clear_send_queue_retry_delays(&offline_peer).unwrap(), 1);
        assert_eq!(
            store
                .next_queue_wake_ms(&[offline_peer, online_peer], &std::collections::HashSet::new())
                .unwrap(),
            Some(item_off.expires_at)
        );
    }

    /// A protector that visibly changes the bytes, so a test can tell sealed from plain.
    struct Flip;
    impl crate::identity::KeyProtector for Flip {
        fn id(&self) -> u8 {
            9
        }
        fn protect(&self, plain: &[u8]) -> std::io::Result<Vec<u8>> {
            Ok(plain.iter().map(|b| b ^ 0x5a).collect())
        }
        fn unprotect(&self, sealed: &[u8]) -> std::io::Result<Vec<u8>> {
            self.protect(sealed)
        }
    }

    fn raw_queue_columns(store: &Store) -> Vec<(String, String, String, Option<Vec<u8>>)> {
        store
            .with(|c| {
                let mut stmt =
                    c.prepare("SELECT title, detail, payload_json, payload_blob FROM send_queue")?;
                let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
                rows.collect()
            })
            .unwrap()
    }

    #[test]
    fn queued_clips_are_sealed_on_disk_and_read_back_whole() {
        let store = Store::in_memory().unwrap();
        store.seal_queue_with(Arc::new(Flip)).unwrap();
        let peer = DeviceId([7; 32]);
        store.upsert_peer(&peer, &info("Phone"), 1).unwrap();
        let secret = "hunter2-the-password";
        let payload = QueuePayload::Clipboard {
            text: secret.into(),
            html: None,
            rtf: None,
            skip_history: false,
            no_history: false,
        };
        let item = store.enqueue_send_item("c1", &peer, &payload, None, 1000).unwrap();
        assert_eq!(item.title, secret, "the caller still sees what it queued");

        let (title, detail, json, _) = raw_queue_columns(&store).remove(0);
        assert!(json.starts_with(SEALED_PREFIX));
        for column in [&title, &detail, &json] {
            assert!(!column.contains(secret), "the clip leaked into {column}");
        }

        let listed = store.list_send_queue(None).unwrap();
        assert_eq!(listed[0].title, secret, "the queue shows it after opening it");
        let (_, back, _, _) = store.get_queue_item("c1").unwrap().unwrap();
        assert_eq!(back, payload);
    }

    #[test]
    fn queued_images_are_sealed_and_files_are_left_alone() {
        let store = Store::in_memory().unwrap();
        store.seal_queue_with(Arc::new(Flip)).unwrap();
        let peer = DeviceId([7; 32]);
        store.upsert_peer(&peer, &info("Phone"), 1).unwrap();
        let bytes = b"not really a png".to_vec();
        let image = QueuePayload::ClipboardImage {
            mime: "image/png".into(),
            width: 1,
            height: 1,
            skip_history: false,
            no_history: false,
        };
        store.enqueue_send_item("i1", &peer, &image, Some(&bytes), 1000).unwrap();
        assert_ne!(raw_queue_columns(&store)[0].3.as_deref(), Some(bytes.as_slice()));
        let (_, _, blob, _) = store.get_queue_item("i1").unwrap().unwrap();
        assert_eq!(blob.as_deref(), Some(bytes.as_slice()));
    }

    #[test]
    fn clips_queued_before_sealing_are_sealed_at_startup() {
        let store = Store::in_memory().unwrap();
        let peer = DeviceId([7; 32]);
        store.upsert_peer(&peer, &info("Phone"), 1).unwrap();
        let secret = "from-an-older-version";
        let payload = QueuePayload::Clipboard {
            text: secret.into(),
            html: None,
            rtf: None,
            skip_history: false,
            no_history: false,
        };
        // No protector yet, and written the way an older version did.
        store.enqueue_send_item("old", &peer, &payload, None, 1000).unwrap();
        store
            .with(|c| {
                let json = serde_json::to_string(&payload).unwrap();
                c.execute(
                    "UPDATE send_queue SET title = ?1, payload_json = ?2 WHERE id = 'old'",
                    params![secret, json],
                )
            })
            .unwrap();
        assert_eq!(store.seal_queue_with(Arc::new(Flip)).unwrap(), 1);
        let (title, _, json, _) = raw_queue_columns(&store).remove(0);
        assert!(!title.contains(secret) && !json.contains(secret));
        assert_eq!(store.list_send_queue(None).unwrap()[0].title, secret);
    }

    #[test]
    fn clips_are_removed_at_their_deadline_and_files_stay_for_retry() {
        let store = Store::in_memory().unwrap();
        store.seal_queue_with(Arc::new(Flip)).unwrap();
        let peer = DeviceId([7; 32]);
        store.upsert_peer(&peer, &info("Phone"), 1).unwrap();
        let clip = QueuePayload::Clipboard {
            text: "x".into(),
            html: None,
            rtf: None,
            skip_history: false,
            no_history: false,
        };
        store.enqueue_send_item("c", &peer, &clip, None, 1000).unwrap();
        assert_eq!(store.expire_stale_queue_items(i64::MAX).unwrap(), 1);
        assert!(!store.has_queue_item("c"));
    }

    #[test]
    fn clearing_kinds_leaves_other_kinds() {
        let store = Store::in_memory().unwrap();
        let peer = DeviceId([7; 32]);
        store.upsert_peer(&peer, &info("Phone"), 1).unwrap();
        let clip = QueuePayload::Clipboard {
            text: "x".into(),
            html: None,
            rtf: None,
            skip_history: false,
            no_history: false,
        };
        let link = QueuePayload::Link { url: "https://example.com".into(), title: None };
        store.enqueue_send_item("c", &peer, &clip, None, 1000).unwrap();
        store.enqueue_send_item("l", &peer, &link, None, 1000).unwrap();
        assert_eq!(store.remove_queue_items_of_kinds(&[QueueKind::Clipboard]).unwrap(), 1);
        assert!(!store.has_queue_item("c") && store.has_queue_item("l"));
    }

    #[test]
    fn retry_queue_item_enforces_limits_and_deduplicates_clipboard() {
        let store = Store::in_memory().unwrap();
        let peer = DeviceId([0x88; 32]);
        store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
        let now_ms = 1_760_000_000_000i64;

        store
            .enqueue_send_item(
                "clip-failed",
                &peer,
                &QueuePayload::Clipboard {
                    text: "old".into(),
                    html: None,
                    rtf: None,
                    skip_history: false,
                    no_history: false,
                },
                None,
                now_ms,
            )
            .unwrap();
        store.mark_queue_failed("clip-failed", "offline").unwrap();

        store
            .enqueue_send_item(
                "clip-waiting",
                &peer,
                &QueuePayload::Clipboard {
                    text: "new".into(),
                    html: None,
                    rtf: None,
                    skip_history: false,
                    no_history: false,
                },
                None,
                now_ms + 1,
            )
            .unwrap();

        assert!(store.retry_queue_item("clip-failed", now_ms + 2).unwrap());
        let waiting: Vec<_> = store
            .list_send_queue(Some(&peer))
            .unwrap()
            .into_iter()
            .filter(|i| i.status == QueueStatus::Waiting)
            .collect();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].id, "clip-failed");
    }

    #[test]
    fn a_busy_lanes_retries_dont_wake_the_queue_coordinator() {
        let store = Store::in_memory().unwrap();
        let peer = DeviceId([0x44; 32]);
        store.upsert_peer(&peer, &info("Pixel"), 100).unwrap();
        let now_ms = 1_760_000_000_000i64;
        let link = QueuePayload::Link { url: "https://nectarlink.dev/a".into(), title: None };
        let item = store.enqueue_send_item("l1", &peer, &link, None, now_ms).unwrap();
        store.mark_queue_retry_or_wait("l1", 1, now_ms + 500, Some("retry")).unwrap();
        let none = std::collections::HashSet::new();
        assert_eq!(store.next_queue_wake_ms(&[peer], &none).unwrap(), Some(now_ms + 500));

        // The messages lane has a worker: its retry is the worker's, only the expiry is left.
        let messages_busy: std::collections::HashSet<_> = [(peer, QueueLane::Messages)].into();
        assert_eq!(store.next_queue_wake_ms(&[peer], &messages_busy).unwrap(), Some(item.expires_at));
        // A worker in the other lane changes nothing.
        let files_busy: std::collections::HashSet<_> = [(peer, QueueLane::Files)].into();
        assert_eq!(store.next_queue_wake_ms(&[peer], &files_busy).unwrap(), Some(now_ms + 500));
        // Another device's busy lane neither.
        let other_busy: std::collections::HashSet<_> = [(DeviceId([0x45; 32]), QueueLane::Messages)].into();
        assert_eq!(store.next_queue_wake_ms(&[peer], &other_busy).unwrap(), Some(now_ms + 500));
    }

    #[test]
    fn listed_devices_come_from_the_cache_in_pairing_order_and_follow_every_change() {
        let store = Store::in_memory().unwrap();
        let (a, b, c) = (DeviceId([0x11; 32]), DeviceId([0x22; 32]), DeviceId([0x33; 32]));
        assert!(store.list_peers().unwrap().is_empty());
        store.upsert_peer(&b, &info("Second"), 200).unwrap();
        store.upsert_peer(&c, &info("Same time"), 200).unwrap();
        store.upsert_peer(&a, &info("First"), 100).unwrap();
        let names = |store: &Store| -> Vec<String> {
            store.list_peers().unwrap().into_iter().map(|p| p.info.name).collect()
        };
        // Oldest first; the same pairing time in ID order.
        assert_eq!(names(&store), ["First", "Second", "Same time"]);
        store.update_info(&a, &info("First, renamed")).unwrap();
        assert_eq!(names(&store), ["First, renamed", "Second", "Same time"]);
        store.remove_peer(&b).unwrap();
        assert_eq!(names(&store), ["First, renamed", "Same time"]);
        // Read back from the database, it's the same list.
        *store.peer_cache() = None;
        assert_eq!(names(&store), ["First, renamed", "Same time"]);
    }

    #[test]
    fn the_timeline_limits_are_read_once_and_follow_changes() {
        let store = Store::in_memory().unwrap();
        let device = DeviceId([0x12; 32]);
        assert_eq!(store.timeline_retention().unwrap(), TimelineRetention::default());
        let tight = TimelineRetention { max_days: 0, max_entries: 2 };
        store.set_timeline_retention(tight, 1_000).unwrap();
        assert_eq!(store.timeline_retention().unwrap(), tight);
        assert_eq!(*store.retention_cache(), Some(tight));
        let entry = |at: i64| NewTimelineEntry {
            kind: TimelineKind::Link,
            device_id: device,
            device_name: "D".into(),
            incoming: true,
            timestamp: at,
            title: String::new(),
            detail: String::new(),
            target: String::new(),
            size_bytes: 0,
            duration_secs: 0,
            ref_id: None,
        };
        // New entries keep to the limits just set.
        for at in 1..=3 {
            store.insert_timeline(&entry(at), 1_000).unwrap();
        }
        assert_eq!(store.query_timeline(&TimelineQuery::default(), &[]).unwrap().total, 2);
    }

    #[test]
    fn a_device_saying_the_same_name_again_leaves_its_timeline_rows_alone() {
        let store = Store::in_memory().unwrap();
        let device = DeviceId([0x13; 32]);
        store.upsert_peer(&device, &info("Pixel"), 100).unwrap();
        for at in 1..=3 {
            store
                .insert_timeline(
                    &NewTimelineEntry {
                        kind: TimelineKind::Link,
                        device_id: device,
                        device_name: "Pixel".into(),
                        incoming: true,
                        timestamp: at,
                        title: String::new(),
                        detail: String::new(),
                        target: String::new(),
                        size_bytes: 0,
                        duration_secs: 0,
                        ref_id: None,
                    },
                    10,
                )
                .unwrap();
        }
        let changes = |store: &Store| store.with(|c| Ok(c.total_changes())).unwrap();
        let before = changes(&store);
        store.update_info(&device, &info("Pixel")).unwrap();
        assert_eq!(changes(&store) - before, 1, "only the device's own row");

        let before = changes(&store);
        store.update_info(&device, &info("Pixel 9")).unwrap();
        assert_eq!(changes(&store) - before, 4, "the device and its three timeline rows");
        let entries = store.query_timeline(&TimelineQuery::default(), &[]).unwrap().entries;
        assert!(entries.iter().all(|e| e.device_name == "Pixel 9"));
    }

    fn chat_notification(title: &str, text: &str, when: i64) -> Notification {
        use nectarlink_protocol::messages::{NotificationChatMessage, NotificationConversation};
        Notification {
            key: format!("chat|{title}"),
            app: "com.chat".into(),
            app_name: "Chat".into(),
            title: Some(title.into()),
            text: Some(text.into()),
            sub: None,
            when,
            actions: Vec::new(),
            silent: false,
            ongoing: false,
            sounded: false,
            icon: None,
            image: None,
            live: None,
            conversation: Some(NotificationConversation {
                v: 1,
                title: title.into(),
                group: false,
                avatar: None,
                messages: vec![NotificationChatMessage {
                    sender: Some(title.into()),
                    text: text.into(),
                    time: when,
                    self_sent: false,
                    avatar: None,
                }],
            }),
        }
    }

    #[test]
    fn a_snapshot_of_conversations_is_written_in_one_go_like_one_at_a_time() {
        let now_ms = crate::now_unix() * 1000;
        let (peer, other) = (DeviceId([0x55; 32]), DeviceId([0x56; 32]));
        let plain = Notification { conversation: None, ..chat_notification("Ads", "50% off", now_ms) };
        let items = vec![
            (chat_notification("Alice", "hello", now_ms - 2_000), None),
            (plain.clone(), None),
            (chat_notification("Bob", "world", now_ms - 1_000), Some(vec![1u8, 2, 3])),
            (chat_notification("Alice", "hello again", now_ms), None),
        ];
        let batched = Store::in_memory().unwrap();
        let last = batched.upsert_chat_notifications_batch(&peer, &items, true).unwrap();
        assert_eq!(last.as_deref(), Some(chat_thread_id("com.chat", "Alice").as_str()));

        let one_by_one = Store::in_memory().unwrap();
        for (n, icon) in &items {
            one_by_one.upsert_chat_notification(&other, n, icon.as_deref(), true).unwrap();
        }
        let summary = |store: &Store, peer: &DeviceId| -> Vec<(String, String, u32, bool)> {
            store
                .chat_threads(peer)
                .unwrap()
                .into_iter()
                .map(|t| (t.title, t.snippet, t.unread, t.app_icon.is_some()))
                .collect()
        };
        assert_eq!(summary(&batched, &peer), summary(&one_by_one, &other));
        assert_eq!(summary(&batched, &peer).len(), 2, "the plain notification has no thread");

        // Nothing that is a conversation: nothing written, nothing to report.
        assert_eq!(batched.upsert_chat_notifications_batch(&peer, &[(plain, None)], true).unwrap(), None);
    }

    #[test]
    fn structured_queue_full_errors_report_kind_and_numbers_and_uri_items_bypass_copy_cap() {
        let store = Store::in_memory().unwrap();
        let peer = DeviceId([0x88; 32]);
        store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
        let now_ms = 1_760_000_000_000i64;

        // 1. A >10 GiB by-reference content:// URI item (`staged: false`) queues without hitting the copy cap.
        let uri_payload = QueuePayload::Files {
            share_on_arrival: false,
            files: vec![QueuedFileSpec {
                path: PathBuf::new(),
                uri: Some("content://com.android.providers.media.documents/document/video%3A1".into()),
                name: "big-video.mp4".into(),
                folder: None,
                size: 32 * 1024 * 1024 * 1024,
                mtime_ms: now_ms,
                staged: false,
                blake3: None,
            }],
        };
        assert_eq!(uri_payload.staged_bytes(None), 0);
        let item = store.enqueue_send_item("uri-32gb", &peer, &uri_payload, None, now_ms).unwrap();
        assert_eq!(item.bytes_total, 32 * 1024 * 1024 * 1024);
        assert_eq!(
            item.files[0].uri.as_deref(),
            Some("content://com.android.providers.media.documents/document/video%3A1")
        );
        assert!(store.remove_queue_item("uri-32gb").unwrap().is_some());

        // 2. Staged bytes exceeding 10 GiB return structured BytesLimit with requested, used, and limit.
        let four_gb = 4 * 1024 * 1024 * 1024u64;
        let seven_gb = 7 * 1024 * 1024 * 1024u64;
        store
            .enqueue_send_item(
                "staged-4gb",
                &peer,
                &QueuePayload::Files {
                    share_on_arrival: false,
                    files: vec![QueuedFileSpec {
                        path: PathBuf::from("/tmp/4gb.bin"),
                        uri: None,
                        name: "4gb.bin".into(),
                        folder: None,
                        size: four_gb,
                        mtime_ms: now_ms,
                        staged: true,
                        blake3: None,
                    }],
                },
                None,
                now_ms,
            )
            .unwrap();

        let precheck = store.check_queue_capacity(QueueKind::Files, seven_gb);
        assert!(
            matches!(
                precheck,
                Err(Error::QueueFull(QueueFullError {
                    kind: QueueFullKind::BytesLimit,
                    requested,
                    used,
                    limit,
                })) if requested == seven_gb && used == four_gb && limit == MAX_QUEUE_ACTIVE_BYTES
            ),
            "expected structured BytesLimit from check_queue_capacity, got {precheck:?}"
        );

        let diag_dir = tempfile::tempdir().unwrap();
        let days = crate::diag::health::days(diag_dir.path());
        let queue_full_count: u32 = days
            .iter()
            .filter_map(|d| d.counts.get("files").and_then(|c| c.get("queue_full")))
            .copied()
            .sum();
        assert!(queue_full_count >= 1, "queue_full refusal must be counted in health diagnostics");

        // 3. Oversized clipboard image returns structured ClipboardImageTooLarge.
        let oversized = vec![0u8; MAX_QUEUE_CLIPBOARD_IMAGE_BYTES + 1];
        let clip_err = store.enqueue_send_item(
            "clip-big",
            &peer,
            &QueuePayload::ClipboardImage {
                mime: "image/png".into(),
                width: 10,
                height: 10,
                skip_history: false,
                no_history: false,
            },
            Some(&oversized),
            now_ms + 1,
        );
        assert!(
            matches!(
                clip_err,
                Err(Error::QueueFull(QueueFullError {
                    kind: QueueFullKind::ClipboardImageTooLarge,
                    requested,
                    used: 0,
                    limit,
                })) if requested == (MAX_QUEUE_CLIPBOARD_IMAGE_BYTES + 1) as u64
                    && limit == MAX_QUEUE_CLIPBOARD_IMAGE_BYTES as u64
            ),
            "expected ClipboardImageTooLarge, got {clip_err:?}"
        );
    }

    #[test]
    fn offline_clipboard_expiry_reapplies_and_drops_expired_items() {
        let store = Store::in_memory().unwrap();
        let peer = DeviceId([0x77; 32]);
        let payload = QueuePayload::Clipboard {
            text: "hello offline".into(),
            html: None,
            rtf: None,
            skip_history: false,
            no_history: false,
        };
        let t0 = 1_700_000_000_000i64;
        let hour = 3_600_000i64;

        // UntilSent (expires_at = 0) never expires and never wakes the expiry timer.
        store
            .enqueue_send_item_with_expiry(
                "clip-forever",
                &peer,
                &payload,
                None,
                t0,
                OfflineClipboardExpiry::UntilSent.expires_at(t0),
            )
            .unwrap();
        assert_eq!(store.next_queue_wake_ms(&[], &std::collections::HashSet::new()).unwrap(), None);
        assert_eq!(store.expire_stale_queue_items(t0 + 365 * 24 * hour).unwrap(), 0);
        assert_eq!(store.list_send_queue(Some(&peer)).unwrap().len(), 1);

        // Tightening to 1 hour when 2 hours have passed drops it immediately.
        let changed = store
            .apply_clipboard_queue_expiry(OfflineClipboardExpiry::ExpireAfterMs(hour), t0 + 2 * hour)
            .unwrap();
        assert_eq!(changed, 1);
        assert!(store.list_send_queue(Some(&peer)).unwrap().is_empty());

        // Enqueueing with 1 hour TTL keeps it before the deadline and drops it at/after.
        store
            .enqueue_send_item_with_expiry(
                "clip-1h",
                &peer,
                &payload,
                None,
                t0,
                OfflineClipboardExpiry::ExpireAfterMs(hour).expires_at(t0),
            )
            .unwrap();
        assert_eq!(store.expire_stale_queue_items(t0 + hour - 1).unwrap(), 0);
        assert_eq!(store.list_send_queue(Some(&peer)).unwrap().len(), 1);
        assert_eq!(store.expire_stale_queue_items(t0 + hour).unwrap(), 1);
        assert!(store.list_send_queue(Some(&peer)).unwrap().is_empty());

        // Never removes any waiting clipboard items immediately.
        store.enqueue_send_item("clip-never", &peer, &payload, None, t0).unwrap();
        assert_eq!(store.apply_clipboard_queue_expiry(OfflineClipboardExpiry::Never, t0).unwrap(), 1);
        assert!(store.list_send_queue(Some(&peer)).unwrap().is_empty());
    }

    #[test]
    fn cancelled_transfers_persist_across_migration_prune_reassign_and_peer_removal() {
        // Migrate from v12 (just before `cancelled_transfers`) to current schema.
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        for sql in &MIGRATIONS[..MIGRATIONS.len() - 1] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", (MIGRATIONS.len() - 1) as i64).unwrap();
        let store = Store::init(conn).unwrap();

        let peer_a = DeviceId([0x81; 32]);
        let peer_b = DeviceId([0x82; 32]);
        let peer_a_new = DeviceId([0x83; 32]);
        store.upsert_peer(&peer_a, &info("Vivo T3"), 100).unwrap();
        store.upsert_peer(&peer_b, &info("Other Phone"), 100).unwrap();
        store.upsert_peer(&peer_a_new, &info("Vivo T3 Re-paired"), 200).unwrap();

        // Local cancel records notify_peer = true; peer cancel records notify_peer = false.
        store.record_cancelled_transfer(&peer_a, "tx-local", 1_000, true).unwrap();
        store.record_cancelled_transfer(&peer_a, "tx-peer", 1_001, false).unwrap();
        store.record_cancelled_transfer(&peer_b, "tx-peer", 1_002, true).unwrap();

        assert!(store.is_transfer_cancelled(&peer_a, "tx-local").unwrap());
        assert!(store.is_transfer_cancelled(&peer_a, "tx-peer").unwrap());
        assert!(!store.is_transfer_cancelled(&peer_b, "tx-local").unwrap(), "peer-isolated");
        assert_eq!(store.pending_cancel_notifications(&peer_a).unwrap(), vec!["tx-local".to_owned()]);
        assert_eq!(store.pending_cancel_notifications(&peer_b).unwrap(), vec!["tx-peer".to_owned()]);

        // Clearing pending notification keeps the transfer cancelled.
        assert!(store.clear_cancel_notification(&peer_a, "tx-local").unwrap());
        assert!(!store.clear_cancel_notification(&peer_a, "tx-local").unwrap());
        assert!(store.pending_cancel_notifications(&peer_a).unwrap().is_empty());
        assert!(store.is_transfer_cancelled(&peer_a, "tx-local").unwrap());

        // Reassigning a re-paired device moves its cancelled transfer records.
        store.record_cancelled_transfer(&peer_a, "tx-move", 2_000, true).unwrap();
        store.reassign_cancelled_transfers_peer(&peer_a, &peer_a_new).unwrap();
        assert!(!store.is_transfer_cancelled(&peer_a, "tx-move").unwrap());
        assert!(store.is_transfer_cancelled(&peer_a_new, "tx-move").unwrap());
        assert_eq!(store.pending_cancel_notifications(&peer_a_new).unwrap(), vec!["tx-move".to_owned()]);

        // Pruning drops only records strictly older than the cutoff.
        assert_eq!(store.prune_cancelled_transfers(1_500).unwrap(), 3);
        assert!(!store.is_transfer_cancelled(&peer_a_new, "tx-local").unwrap());
        assert!(store.is_transfer_cancelled(&peer_a_new, "tx-move").unwrap());

        // Unpairing clears that peer's cancelled transfer records.
        store.remove_peer_with_queue(&peer_a_new).unwrap();
        assert!(!store.is_transfer_cancelled(&peer_a_new, "tx-move").unwrap());
    }

    #[test]
    fn remove_queue_item_for_peer_enforces_peer_isolation() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let peer_a = DeviceId([0x91; 32]);
        let peer_b = DeviceId([0x92; 32]);
        store.upsert_peer(&peer_a, &info("Phone A"), 100).unwrap();
        store.upsert_peer(&peer_b, &info("Phone B"), 100).unwrap();

        let stage_dir = dir.path().join("queue_staging").join("q-iso");
        std::fs::create_dir_all(&stage_dir).unwrap();
        let staged_file = stage_dir.join("0_movie.mkv");
        std::fs::write(&staged_file, b"video").unwrap();
        let payload = QueuePayload::Files {
            share_on_arrival: false,
            files: vec![QueuedFileSpec {
                path: staged_file.clone(),
                uri: None,
                name: "movie.mkv".into(),
                folder: None,
                size: 5,
                mtime_ms: 0,
                staged: true,
                blake3: Some("11".repeat(32)),
            }],
        };
        store.enqueue_send_item("q-iso", &peer_a, &payload, None, 1_760_000_000_000).unwrap();

        // A different peer cannot remove peer_a's queue item or staged copy.
        assert!(store.remove_queue_item_for_peer("q-iso", &peer_b).unwrap().is_none());
        assert!(store.has_queue_item("q-iso"));
        assert!(staged_file.exists());

        // The owning peer removes both the row and its staged copy.
        assert!(store.remove_queue_item_for_peer("q-iso", &peer_a).unwrap().is_some());
        assert!(!store.has_queue_item("q-iso"));
        assert!(!stage_dir.exists());
    }

    #[test]
    fn enqueue_send_item_or_existing_deduplicates_active_file_sends_only() {
        let store = Store::in_memory().unwrap();
        let peer_a = DeviceId([0xA1; 32]);
        let peer_b = DeviceId([0xA2; 32]);
        store.upsert_peer(&peer_a, &info("PC A"), 100).unwrap();
        store.upsert_peer(&peer_b, &info("PC B"), 100).unwrap();
        let now_ms = 1_760_000_000_000i64;

        let uri_payload = |uri: &str, size: u64| QueuePayload::Files {
            share_on_arrival: false,
            files: vec![QueuedFileSpec {
                path: PathBuf::new(),
                uri: Some(uri.into()),
                name: "movie.mkv".into(),
                folder: None,
                size,
                mtime_ms: 10,
                staged: false,
                blake3: None,
            }],
        };
        let uri = "content://com.android.externalstorage.documents/document/primary%3AMovies%2Fmovie.mkv";

        let (first, inserted) = store
            .enqueue_send_item_or_existing("tx-1", &peer_a, &uri_payload(uri, 30_000), None, now_ms)
            .unwrap();
        assert!(inserted);
        assert_eq!(first.id, "tx-1");

        // Repeating the identical send while Waiting returns the existing transfer.
        let (dup_waiting, inserted) = store
            .enqueue_send_item_or_existing("tx-2", &peer_a, &uri_payload(uri, 30_000), None, now_ms + 1)
            .unwrap();
        assert!(!inserted);
        assert_eq!(dup_waiting.id, "tx-1");
        assert_eq!(store.list_send_queue(Some(&peer_a)).unwrap().len(), 1);

        // Repeating while Sending also returns the existing transfer.
        assert!(store.mark_queue_sending("tx-1").unwrap());
        let (dup_sending, inserted) = store
            .enqueue_send_item_or_existing("tx-3", &peer_a, &uri_payload(uri, 30_000), None, now_ms + 2)
            .unwrap();
        assert!(!inserted);
        assert_eq!(dup_sending.id, "tx-1");

        // Different peer or different size is NOT a duplicate.
        let (other_peer, inserted) = store
            .enqueue_send_item_or_existing("tx-4", &peer_b, &uri_payload(uri, 30_000), None, now_ms + 3)
            .unwrap();
        assert!(inserted);
        assert_eq!(other_peer.id, "tx-4");

        let (diff_size, inserted) = store
            .enqueue_send_item_or_existing("tx-5", &peer_a, &uri_payload(uri, 30_001), None, now_ms + 4)
            .unwrap();
        assert!(inserted);
        assert_eq!(diff_size.id, "tx-5");

        // The same file edited in place (same size, new mtime) is a new send.
        let mut edited = uri_payload(uri, 30_000);
        if let QueuePayload::Files { files, .. } = &mut edited {
            files[0].mtime_ms = 11;
        }
        let (edited_item, inserted) =
            store.enqueue_send_item_or_existing("tx-5b", &peer_a, &edited, None, now_ms + 4).unwrap();
        assert!(inserted);
        assert_eq!(edited_item.id, "tx-5b");

        // Once failed (or completed/cancelled), sending the same file starts a fresh transfer.
        assert!(store.mark_queue_failed("tx-1", "interrupted").unwrap());
        let (after_fail, inserted) = store
            .enqueue_send_item_or_existing("tx-6", &peer_a, &uri_payload(uri, 30_000), None, now_ms + 5)
            .unwrap();
        assert!(inserted);
        assert_eq!(after_fail.id, "tx-6");

        // Path-referenced desktop sends and hashed staged copies also deduplicate.
        let path_payload = QueuePayload::Files {
            share_on_arrival: false,
            files: vec![QueuedFileSpec {
                path: PathBuf::from("/tmp/big.mkv"),
                uri: None,
                name: "big.mkv".into(),
                folder: None,
                size: 1234,
                mtime_ms: 20,
                staged: false,
                blake3: None,
            }],
        };
        let (p1, ins1) =
            store.enqueue_send_item_or_existing("tx-p1", &peer_a, &path_payload, None, now_ms + 6).unwrap();
        let (p2, ins2) =
            store.enqueue_send_item_or_existing("tx-p2", &peer_a, &path_payload, None, now_ms + 7).unwrap();
        assert!(ins1 && !ins2 && p1.id == "tx-p1" && p2.id == "tx-p1");

        let staged_payload = |stage_id: &str| QueuePayload::Files {
            share_on_arrival: false,
            files: vec![QueuedFileSpec {
                path: PathBuf::from(format!("/tmp/stage/{stage_id}/0_clip.mkv")),
                uri: None,
                name: "clip.mkv".into(),
                folder: None,
                size: 999,
                mtime_ms: 30,
                staged: true,
                blake3: Some("ab".repeat(32)),
            }],
        };
        let (s1, ins_s1) = store
            .enqueue_send_item_or_existing("tx-s1", &peer_a, &staged_payload("tx-s1"), None, now_ms + 8)
            .unwrap();
        let (s2, ins_s2) = store
            .enqueue_send_item_or_existing("tx-s2", &peer_a, &staged_payload("tx-s2"), None, now_ms + 9)
            .unwrap();
        assert!(ins_s1 && !ins_s2 && s1.id == "tx-s1" && s2.id == "tx-s1");
    }
}
