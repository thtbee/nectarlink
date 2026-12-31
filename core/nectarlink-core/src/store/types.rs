// SPDX-License-Identifier: MPL-2.0

use super::*;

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

    /// How long it waits for a device that sleeps (`presence.sleeps`): that one connects
    /// only when someone opens the app, so files and links get two weeks. Copied text
    /// and pictures don't: old ones shouldn't replace what's on its clipboard.
    #[must_use]
    pub(crate) const fn ttl_ms_for(self, sleeps: bool) -> i64 {
        if sleeps && self.waits_longer() { 14 * 24 * 60 * 60 * 1000 } else { self.ttl_ms() }
    }

    /// Whether it waits longer for a device that sleeps ([`Self::ttl_ms_for`]).
    const fn waits_longer(self) -> bool {
        self.is_file_based() || matches!(self, QueueKind::Link)
    }

    /// [`Self::expired`] for an item that waited for a device that sleeps or doesn't.
    #[must_use]
    pub(crate) const fn expired_for(self, sleeps: bool) -> NotSent {
        if sleeps && self.waits_longer() { NotSent::ExpiredTwoWeeks } else { self.expired() }
    }

    /// Why an item that waited too long wasn't sent.
    #[must_use]
    pub const fn expired(self) -> NotSent {
        match self {
            QueueKind::CameraRequest => NotSent::ExpiredRequest,
            QueueKind::Link | QueueKind::Clipboard | QueueKind::ClipboardImage | QueueKind::TaskNotify => {
                NotSent::ExpiredDay
            }
            QueueKind::Files | QueueKind::Folder | QueueKind::HandoffDocument | QueueKind::Recording => {
                NotSent::ExpiredWeek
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
/// files one after another (a paused one lets the others go), and the small things (clipboard, links, alerts,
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
    pub(super) const fn kind_sql(self) -> &'static str {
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
    /// Only the file at `path` itself goes, not one a link there leads to
    /// ([`crate::FileSource::Resolved`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resolved: bool,
    /// BLAKE3 digest (hex): of a staged copy, taken while it was made; of a file read
    /// from where it is, once a first try at sending it worked it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blake3: Option<String>,
}

impl QueuedFileSpec {
    /// Verifies that the file still exists on disk and has the exact same `size` and `mtime_ms`
    /// recorded when it was enqueued.
    pub fn verify_integrity(&self) -> std::result::Result<(), NotSent> {
        let meta = std::fs::metadata(&self.path).map_err(|_| {
            if self.staged {
                // Sent straight from what another app opened, and this app ended before
                // that or a copy was done: there's nothing left to read.
                NotSent::ShareAgain
            } else {
                NotSent::FileGone { name: self.name.clone() }
            }
        })?;
        if meta.len() != self.size || file_mtime_ms(&meta) != self.mtime_ms {
            return Err(NotSent::FileChanged { name: self.name.clone() });
        }
        Ok(())
    }

    /// This file as it is now, if it changed since it was queued. `None` when it's the
    /// same, or a copy NectarLink made, which nobody else changes. An error when it's gone.
    pub(crate) fn if_changed(
        &self,
        platform: &dyn crate::Platform,
    ) -> std::result::Result<Option<Self>, NotSent> {
        if self.staged {
            return self.verify_integrity().map(|()| None);
        }
        let gone = || NotSent::FileGone { name: self.name.clone() };
        let meta = match self.uri.as_deref() {
            Some(uri) => platform
                .open_uri(uri)
                .map_err(|_| gone())?
                .metadata()
                .map_err(|_| NotSent::FileUnreadable { name: self.name.clone() })?,
            // Only the file itself, not what a link there leads to by now.
            None if self.resolved => crate::transfer::own_file::open_resolved(&self.path)
                .and_then(|file| file.metadata())
                .map_err(|e| match e.kind() {
                    std::io::ErrorKind::NotFound => gone(),
                    _ => NotSent::FileChanged { name: self.name.clone() },
                })?,
            None => std::fs::metadata(&self.path).ok().filter(std::fs::Metadata::is_file).ok_or_else(gone)?,
        };
        let (size, mtime_ms) = (meta.len(), file_mtime_ms(&meta));
        if (size, mtime_ms) == (self.size, self.mtime_ms) {
            return Ok(None);
        }
        Ok(Some(Self { size, mtime_ms, blake3: None, ..self.clone() }))
    }

    /// Whether [`blake3`](Self::blake3) can stand in for reading the file again, once
    /// its size and time were checked. One whose time isn't known could be another.
    pub(crate) fn has_lasting_digest(&self) -> bool {
        self.blake3.is_some() && (self.staged || self.mtime_ms > 0)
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
        /// The user sent it, instead of only copying it: a newer clip doesn't take its place.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        asked: bool,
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

    pub(crate) fn files_mut(&mut self) -> &mut [QueuedFileSpec] {
        match self {
            QueuePayload::Files { files, .. } | QueuePayload::Folder { files, .. } => files,
            QueuePayload::HandoffDocument { file, .. } | QueuePayload::Recording { file, .. } => {
                std::slice::from_mut(file)
            }
            _ => &mut [],
        }
    }

    /// Notes the digest each file was found to have, in order; `false` when they aren't
    /// the files this names (one changed size since).
    pub(crate) fn note_digests(&mut self, found: &[(u64, String)]) -> bool {
        let files = self.files_mut();
        if files.len() != found.len() || files.iter().zip(found).any(|(file, (size, _))| file.size != *size) {
            return false;
        }
        for (file, (_, digest)) in files.iter_mut().zip(found) {
            file.blake3 = Some(digest.clone());
        }
        true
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
    pub(super) fn stored_title_and_detail(&self) -> (String, String) {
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
    Failed { why: NotSent },
    Expired { why: NotSent },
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
    /// Sending its files began at least once. The other device knows them as one
    /// transfer from then on, so they can only be cancelled together.
    pub started: bool,
}

/// What came of taking one file out of a queued send ([`Store::drop_queued_file`]).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DroppedFile {
    /// It's out; the others still go.
    Dropped,
    /// It's the only one left: the send itself is to be cancelled.
    Last,
    /// Not any more: the send began, is over, or doesn't list that file there.
    TooLate,
}

/// Retention window for persisted notification-backed chat threads (90 days).
pub const CHAT_RETENTION_SECS: i64 = 90 * 86_400;
/// Maximum persisted notification-backed chat threads per paired phone.
pub const MAX_CHAT_THREADS_PER_PEER: usize = 200;
/// Maximum persisted messages per notification-backed chat thread.
pub const MAX_CHAT_MESSAGES_PER_THREAD: usize = 200;

/// Thread ID of an app's first conversation called `title`. Another one of the same
/// name gets a number after it, so an ID says nothing about which chat it is.
pub(crate) fn chat_thread_id(app: &str, title: &str) -> String {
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

/// Where a reply to a [`ChatThreadRecord`] goes.
pub(crate) struct ChatReplyTarget {
    pub key: String,
    pub action: String,
    /// Which chat it is meant for, for a phone that checks.
    pub chat: nectarlink_protocol::messages::NotifyActionChat,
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

/// An item that waited in the send queue as long as it may ([`Store::expire_queue_items`]).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ExpiredItem {
    pub item: QueueItem,
    /// The address, when it was a link: links are deleted as they expire.
    pub link: Option<String>,
    /// It was for a device that sleeps.
    pub sleeps: bool,
}
