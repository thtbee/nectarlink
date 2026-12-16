// SPDX-License-Identifier: MPL-2.0
//! Encrypted-at-rest history of recent clipboard items (text and images)
//! exchanged between paired devices (`docs/PLAN.md` §3.4).
//!
//! Sensitive clips and one-time codes (OTPs) are never stored. Everything is
//! sealed on disk using the platform [`KeyProtector`] (Windows DPAPI or Android
//! Keystore AES-GCM).

use std::{
    borrow::Cow,
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nectarlink_protocol::DeviceId;
use serde::{Deserialize, Serialize};

use crate::{Error, identity::KeyProtector, otp};

/// Maximum number of clips retained in history.
pub const MAX_CLIPBOARD_HISTORY: usize = 50;

/// Maximum age in seconds for unpinned clips in history (7 days).
pub const MAX_CLIPBOARD_AGE_SECS: i64 = 7 * 86_400;

/// Larger images (a big photo) aren't kept, and the oldest unpinned images
/// go once together they'd take more than this, so history stays small on disk.
const MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_IMAGES_TOTAL: u64 = 128 * 1024 * 1024;

/// How long after a clip went to one device it going to another still counts
/// as the same copy sent to each device in turn (#1280).
const SAME_SEND_SECS: i64 = 120;

const INDEX_FILE: &str = "clipboard_history.enc";
const IMAGES_DIR: &str = "clipboard_images";

/// Whether a clipboard history item is text or an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ClipboardItemKind {
    #[default]
    Text,
    Image,
}

/// One clip in the local clipboard history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardHistoryEntry {
    pub id: String,
    #[serde(default)]
    pub kind: ClipboardItemKind,
    /// The text for [`ClipboardItemKind::Text`], or empty for [`ClipboardItemKind::Image`].
    #[serde(default)]
    pub text: String,
    /// `"image/png"` or `"image/jpeg"` for [`ClipboardItemKind::Image`].
    #[serde(default)]
    pub mime: Option<String>,
    /// Name of the paired device it was received from, or the devices it was
    /// sent to (`Pixel, Galaxy Tab` when one copy went to each in turn).
    #[serde(default, alias = "peer_name")]
    pub device_name: String,
    /// The paired device the clip came from, kept when this PC later sends
    /// it on. `None` for clips copied on this PC and for clips stored before
    /// devices were recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<DeviceId>,
    /// `true` when received from a peer; `false` when sent from this device.
    #[serde(default)]
    pub incoming: bool,
    /// Unix timestamp (seconds) when the clip was exchanged.
    #[serde(default)]
    pub timestamp: i64,
    /// Whether the user pinned this clip so it stays at the top and is not evicted.
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredEntry {
    #[serde(flatten)]
    entry: ClipboardHistoryEntry,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pin_order: Option<usize>,
    #[serde(default)]
    image_hash: Option<u64>,
    /// The image's size in bytes (0 for text).
    #[serde(default)]
    size: u64,
    /// Monotonic recency counter so re-copied items move to the top even when
    /// copied within the same second as another clip (#1293).
    #[serde(default)]
    seq: u64,
}

const READ_RETRY: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, Default)]
enum IndexRead {
    #[default]
    Ready,
    Failed(Instant),
    Retrying,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredState {
    #[serde(skip)]
    index_read: IndexRead,
    #[serde(default = "default_enabled")]
    enabled: bool,
    #[serde(default)]
    next_id: u64,
    #[serde(default)]
    next_seq: u64,
    #[serde(default)]
    items: Vec<StoredEntry>,
    #[serde(default)]
    incognito: bool,
    #[serde(default = "default_max_items")]
    max_items: usize,
    #[serde(default = "default_retention_secs")]
    retention_secs: i64,
    #[serde(default = "default_move_to_top")]
    move_to_top: bool,
}

fn default_enabled() -> bool {
    true
}

fn default_max_items() -> usize {
    MAX_CLIPBOARD_HISTORY
}

fn default_retention_secs() -> i64 {
    MAX_CLIPBOARD_AGE_SECS
}

fn default_move_to_top() -> bool {
    true
}

impl StoredState {
    fn require_readable(&self) -> Result<(), Error> {
        if !matches!(self.index_read, IndexRead::Ready) {
            return Err(Error::Internal("clipboard history is unavailable".into()));
        }
        Ok(())
    }
}

impl Default for StoredState {
    fn default() -> Self {
        Self {
            index_read: IndexRead::Ready,
            enabled: true,
            next_id: 1,
            next_seq: 1,
            items: Vec::new(),
            incognito: false,
            max_items: default_max_items(),
            retention_secs: default_retention_secs(),
            move_to_top: default_move_to_top(),
        }
    }
}

/// Parses current `StoredState` JSON or migrates legacy v0.1 clipboard history JSON
/// (entries missing `kind`/`html`/`rtf`/`pinned` fields or stored as a top-level array).
fn parse_stored_state(plain: &[u8]) -> Option<StoredState> {
    let mut state = if let Ok(s) = serde_json::from_slice::<StoredState>(plain) {
        s
    } else if let Ok(raw_items) = serde_json::from_slice::<Vec<serde_json::Value>>(plain) {
        let mut items = Vec::with_capacity(raw_items.len());
        for (idx, val) in raw_items.into_iter().enumerate() {
            if let Ok(entry) = serde_json::from_value::<StoredEntry>(val.clone())
                && (!entry.entry.text.is_empty() || entry.entry.mime.is_some())
            {
                items.push(entry);
                continue;
            }
            // Legacy v0.1 format: `{ id: 1, direction: "received", peer_name: "Pixel", timestamp: 123, content: { type: "text", text: "..." }, pinned: false }`
            let id = match val.get("id") {
                Some(serde_json::Value::String(s)) if !s.is_empty() => s.clone(),
                Some(serde_json::Value::Number(n)) => {
                    format!("clip_{:08}", n.as_u64().unwrap_or((idx + 1) as u64))
                }
                _ => format!("clip_{:08}", idx + 1),
            };
            let device_name = val
                .get("device_name")
                .or_else(|| val.get("peer_name"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let incoming = val.get("incoming").and_then(serde_json::Value::as_bool).unwrap_or_else(|| {
                val.get("direction")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|d| d.eq_ignore_ascii_case("received"))
            });
            let timestamp = val.get("timestamp").and_then(serde_json::Value::as_i64).unwrap_or(0);
            let pinned = val.get("pinned").and_then(serde_json::Value::as_bool).unwrap_or(false);
            let mut text = val.get("text").and_then(serde_json::Value::as_str).unwrap_or("").to_owned();
            let mut mime = val.get("mime").and_then(serde_json::Value::as_str).map(str::to_owned);
            let mut kind = match val.get("kind").and_then(serde_json::Value::as_str) {
                Some("image") => ClipboardItemKind::Image,
                _ => ClipboardItemKind::Text,
            };
            if let Some(content) = val.get("content") {
                if text.is_empty()
                    && let Some(t) = content.get("text").and_then(serde_json::Value::as_str)
                {
                    text = t.to_owned();
                }
                if mime.is_none()
                    && let Some(m) = content.get("mime").and_then(serde_json::Value::as_str)
                {
                    mime = Some(m.to_owned());
                    kind = ClipboardItemKind::Image;
                }
            }
            if text.is_empty() && mime.is_some() {
                kind = ClipboardItemKind::Image;
            }
            items.push(StoredEntry {
                entry: ClipboardHistoryEntry {
                    id,
                    kind,
                    text,
                    mime,
                    device_name,
                    device_id: None,
                    incoming,
                    timestamp,
                    pinned,
                },
                pin_order: None,
                image_hash: val.get("image_hash").and_then(serde_json::Value::as_u64),
                size: val.get("size").and_then(serde_json::Value::as_u64).unwrap_or(0),
                seq: 0,
            });
        }
        let next_id = (items.len() as u64).saturating_add(1);
        StoredState { next_id, items, ..StoredState::default() }
    } else {
        return None;
    };

    for item in &mut state.items {
        if item.entry.kind == ClipboardItemKind::Text
            && item.entry.text.is_empty()
            && item.entry.mime.is_some()
        {
            item.entry.kind = ClipboardItemKind::Image;
        }
    }
    if state.next_id == 0 {
        state.next_id = (state.items.len() as u64).saturating_add(1);
    }
    let min_next_seq = state.items.iter().map(|i| i.seq).max().unwrap_or(0).saturating_add(1);
    if state.next_seq < min_next_seq {
        state.next_seq = min_next_seq;
    }
    state.max_items = state.max_items.max(1);
    state.retention_secs = state.retention_secs.max(0);
    Some(state)
}

/// Thread-safe encrypted store for clipboard history.
pub struct ClipboardHistoryStore {
    data_dir: PathBuf,
    protector: Arc<dyn KeyProtector>,
    state: Mutex<StoredState>,
}

impl std::fmt::Debug for ClipboardHistoryStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipboardHistoryStore").field("data_dir", &self.data_dir).finish_non_exhaustive()
    }
}

impl ClipboardHistoryStore {
    /// Opens the clipboard history store in `data_dir`, decrypting any existing
    /// history with `protector` and applying the saved retention policy.
    pub fn open(data_dir: &Path, protector: Arc<dyn KeyProtector>) -> Self {
        Self::open_with_pruned(data_dir, protector).0
    }

    pub(crate) fn open_with_pruned(data_dir: &Path, protector: Arc<dyn KeyProtector>) -> (Self, Vec<String>) {
        let state = match fs::read(data_dir.join(INDEX_FILE)) {
            Ok(bytes) => Self::decode(protector.as_ref(), &bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(StoredState::default()),
            Err(_) => None,
        }
        .unwrap_or_else(|| StoredState {
            index_read: IndexRead::Failed(Instant::now()),
            enabled: false,
            ..StoredState::default()
        });
        let store = Self { data_dir: data_dir.to_path_buf(), protector, state: Mutex::new(state) };
        let pruned = {
            let mut s = store.state.lock().unwrap_or_else(|e| e.into_inner());
            let backfilled = store.backfill_image_hashes_locked(&mut s);
            sort_items(&mut s.items);
            let mut next = s.clone();
            let mut removed = Self::dedup_locked(&mut next);
            removed.extend(Self::evict_locked(&mut next));
            if removed.is_empty() {
                if backfilled {
                    let _ = store.save_locked(&s);
                }
                Vec::new()
            } else {
                store.replace_locked(&mut s, next, removed).unwrap_or_default()
            }
        };
        (store, pruned)
    }

    fn decode(protector: &dyn KeyProtector, bytes: &[u8]) -> Option<StoredState> {
        parse_stored_state(&protector.unprotect(bytes).ok()?)
    }

    // Only one caller retries. Others can still read the disabled state while
    // the keyring answers. An explicit clear takes precedence over a late read.
    fn lock_state(&self) -> std::sync::MutexGuard<'_, StoredState> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !matches!(state.index_read, IndexRead::Failed(at) if at.elapsed() >= READ_RETRY) {
            return state;
        }
        state.index_read = IndexRead::Retrying;
        drop(state);
        let recovered = fs::read(self.data_dir.join(INDEX_FILE))
            .ok()
            .and_then(|bytes| Self::decode(self.protector.as_ref(), &bytes))
            .map(|mut recovered| {
                self.backfill_image_hashes_locked(&mut recovered);
                sort_items(&mut recovered.items);
                recovered
            });
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(state.index_read, IndexRead::Retrying) {
            match recovered {
                Some(recovered) => *state = recovered,
                None => state.index_read = IndexRead::Failed(Instant::now()),
            }
        }
        state
    }

    /// Returns `(item_count, total_bytes)` currently stored in clipboard history.
    pub fn count_and_bytes(&self) -> (usize, u64) {
        let s = self.lock_state();
        let bytes = s.items.iter().map(|i| i.size.saturating_add(i.entry.text.len() as u64)).sum();
        (s.items.len(), bytes)
    }

    /// Whether clipboard history recording is enabled.
    pub fn enabled(&self) -> bool {
        self.lock_state().enabled
    }

    /// Turns clipboard history recording on or off.
    pub fn set_enabled(&self, enabled: bool) -> Result<(), Error> {
        let mut s = self.lock_state();
        s.require_readable()?;
        s.enabled = enabled;
        self.save_locked(&s)
    }

    /// Whether copying an item already in history moves it to the top of
    /// recent clips (#1293).
    pub fn move_to_top(&self) -> bool {
        self.lock_state().move_to_top
    }

    /// Sets whether re-copying an existing clip moves it to the top of recent
    /// clips (#1293).
    pub fn set_move_to_top(&self, move_to_top: bool) -> Result<(), Error> {
        let mut s = self.lock_state();
        s.require_readable()?;
        if s.move_to_top == move_to_top {
            return Ok(());
        }
        s.move_to_top = move_to_top;
        self.save_locked(&s)
    }

    /// Marks an existing unpinned clip as just copied when `move_to_top` is
    /// enabled, moving it to the top of recent clips. Pinned clips keep their
    /// pinned position (#1293).
    pub(crate) fn touch_copied(&self, id: &str) -> bool {
        let mut s = self.lock_state();
        if !s.move_to_top {
            return false;
        }
        let Some(pos) = s.items.iter().position(|i| i.entry.id == id) else {
            return false;
        };
        if s.items[pos].entry.pinned {
            return false;
        }
        let now = now_unix();
        let seq = alloc_seq(&mut s.next_seq);
        s.items[pos].entry.timestamp = now;
        s.items[pos].seq = seq;
        sort_items(&mut s.items);
        let _ = self.save_locked(&s);
        true
    }

    pub(crate) fn policy(&self) -> (bool, usize, i64) {
        let s = self.lock_state();
        (s.incognito, s.max_items, s.retention_secs)
    }

    pub(crate) fn set_policy(
        &self,
        incognito: bool,
        max_items: usize,
        retention_secs: i64,
    ) -> Result<Vec<String>, Error> {
        let mut s = self.lock_state();
        let mut next = s.clone();
        next.incognito = incognito;
        next.max_items = max_items.max(1);
        next.retention_secs = retention_secs.max(0);
        let removed = Self::evict_locked(&mut next);
        self.replace_locked(&mut s, next, removed)
    }

    /// How many clips a policy with these limits would delete now, to ask first.
    pub(crate) fn removed_by_policy(&self, max_items: usize, retention_secs: i64) -> usize {
        let mut next = self.lock_state().clone();
        next.max_items = max_items.max(1);
        next.retention_secs = retention_secs.max(0);
        Self::evict_locked(&mut next).len()
    }

    /// When the oldest unpinned clip runs out of time (Unix seconds), or `None`
    /// when nothing expires.
    pub(crate) fn next_expiry(&self) -> Option<i64> {
        let s = self.lock_state();
        if s.retention_secs == 0 {
            return None;
        }
        s.items
            .iter()
            .filter(|i| !i.entry.pinned && i.entry.timestamp > 0)
            .map(|i| i.entry.timestamp.saturating_add(s.retention_secs).saturating_add(1))
            .min()
    }

    pub(crate) fn prune(&self) -> Result<Vec<String>, Error> {
        let mut s = self.lock_state();
        self.prune_locked(&mut s)
    }

    fn prune_locked(&self, s: &mut StoredState) -> Result<Vec<String>, Error> {
        let cutoff = now_unix().saturating_sub(s.retention_secs);
        if s.retention_secs == 0 || !s.items.iter().any(|i| is_expired(i, cutoff)) {
            return Ok(Vec::new());
        }
        let mut next = s.clone();
        let removed = Self::evict_locked(&mut next);
        self.replace_locked(s, next, removed)
    }

    /// Records a text clip that went between devices. Returns `false` if
    /// history is disabled, the text is empty, or the text is/contains an OTP.
    pub fn record_text(&self, text: &str, device_name: &str, incoming: bool) -> bool {
        self.record_text_with_id(text, device_name, incoming).is_some()
    }

    /// Records a text clip and returns `(clip_id, evicted_ids)` if kept.
    pub fn record_text_with_id(
        &self,
        text: &str,
        device_name: &str,
        incoming: bool,
    ) -> Option<(String, Vec<String>)> {
        self.record_text_from(text, device_name, incoming, None)
    }

    /// Records a text clip received from `device` and returns
    /// `(clip_id, evicted_ids)` if kept.
    pub fn record_received_text(
        &self,
        text: &str,
        device_name: &str,
        device: DeviceId,
    ) -> Option<(String, Vec<String>)> {
        self.record_text_from(text, device_name, true, Some(device))
    }

    fn record_text_from(
        &self,
        text: &str,
        device_name: &str,
        incoming: bool,
        device: Option<DeviceId>,
    ) -> Option<(String, Vec<String>)> {
        if text.trim().is_empty() || otp::is_otp_clip(text) {
            return None;
        }
        let mut s = self.lock_state();
        if !s.enabled || s.incognito {
            return None;
        }
        let now = now_unix();
        if let Some(pos) = s
            .items
            .iter()
            .position(|i| i.entry.kind == ClipboardItemKind::Text && same_text(&i.entry.text, text))
        {
            let move_to_top = s.move_to_top;
            let pinned = s.items[pos].entry.pinned;
            let id = s.items[pos].entry.id.clone();
            s.items[pos].entry.device_name =
                merged_device_name(&s.items[pos].entry, device_name, incoming, now);
            if incoming {
                s.items[pos].entry.device_id = device;
            }
            s.items[pos].entry.incoming = incoming;
            if move_to_top && !pinned {
                let seq = alloc_seq(&mut s.next_seq);
                s.items[pos].entry.timestamp = now;
                s.items[pos].seq = seq;
                sort_items(&mut s.items);
            }
            let evicted = self.save_recorded_clip(&mut s);
            return Some((id, evicted));
        }

        let id = alloc_id(&mut s.next_id);
        let seq = alloc_seq(&mut s.next_seq);
        s.items.push(StoredEntry {
            entry: ClipboardHistoryEntry {
                id: id.clone(),
                kind: ClipboardItemKind::Text,
                text: text.to_owned(),
                mime: None,
                device_name: device_name.to_owned(),
                device_id: device,
                incoming,
                timestamp: now,
                pinned: false,
            },
            pin_order: None,
            image_hash: None,
            size: 0,
            seq,
        });
        sort_items(&mut s.items);
        let evicted = self.save_recorded_clip(&mut s);
        Some((id, evicted))
    }

    /// Records an image clip that went between devices. Returns `false` if
    /// history is disabled, the image is too large to keep, or it cannot be
    /// encrypted to disk.
    pub fn record_image(&self, mime: &str, bytes: &[u8], device_name: &str, incoming: bool) -> bool {
        self.record_image_with_id(mime, bytes, device_name, incoming).is_some()
    }

    /// Records an image clip and returns `(clip_id, evicted_ids)` if kept.
    pub fn record_image_with_id(
        &self,
        mime: &str,
        bytes: &[u8],
        device_name: &str,
        incoming: bool,
    ) -> Option<(String, Vec<String>)> {
        self.record_image_from(mime, bytes, device_name, incoming, None)
    }

    /// Records an image clip received from `device` and returns
    /// `(clip_id, evicted_ids)` if kept.
    pub fn record_received_image(
        &self,
        mime: &str,
        bytes: &[u8],
        device_name: &str,
        device: DeviceId,
    ) -> Option<(String, Vec<String>)> {
        self.record_image_from(mime, bytes, device_name, true, Some(device))
    }

    fn record_image_from(
        &self,
        mime: &str,
        bytes: &[u8],
        device_name: &str,
        incoming: bool,
        device: Option<DeviceId>,
    ) -> Option<(String, Vec<String>)> {
        if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
            return None;
        }
        let hash = fnv1a(bytes);
        let now = now_unix();
        // Keep the index and image file together with respect to clear and delete.
        let mut s = self.lock_state();
        if !s.enabled || s.incognito {
            return None;
        }
        if let Some(pos) = s.items.iter().position(|i| {
            i.entry.kind == ClipboardItemKind::Image
                && i.image_hash == Some(hash)
                && (i.size == 0 || i.size == bytes.len() as u64)
        }) {
            let existing_id = s.items[pos].entry.id.clone();
            if !self.image_path(&existing_id).is_file() {
                self.write_encrypted_image(&existing_id, bytes).ok()?;
            }
            if s.items[pos].size == 0 {
                s.items[pos].size = bytes.len() as u64;
            }
            let move_to_top = s.move_to_top;
            let pinned = s.items[pos].entry.pinned;
            s.items[pos].entry.device_name =
                merged_device_name(&s.items[pos].entry, device_name, incoming, now);
            if incoming {
                s.items[pos].entry.device_id = device;
            }
            s.items[pos].entry.incoming = incoming;
            if move_to_top && !pinned {
                let seq = alloc_seq(&mut s.next_seq);
                s.items[pos].entry.timestamp = now;
                s.items[pos].seq = seq;
                sort_items(&mut s.items);
            }
            let evicted = self.save_recorded_clip(&mut s);
            return Some((existing_id, evicted));
        }

        let target_id = alloc_id(&mut s.next_id);
        let seq = alloc_seq(&mut s.next_seq);
        self.write_encrypted_image(&target_id, bytes).ok()?;
        s.items.push(StoredEntry {
            entry: ClipboardHistoryEntry {
                id: target_id.clone(),
                kind: ClipboardItemKind::Image,
                text: String::new(),
                mime: Some(mime.to_owned()),
                device_name: device_name.to_owned(),
                device_id: device,
                incoming,
                timestamp: now,
                pinned: false,
            },
            pin_order: None,
            image_hash: Some(hash),
            size: bytes.len() as u64,
            seq,
        });
        sort_items(&mut s.items);
        let evicted = self.save_recorded_clip(&mut s);
        Some((target_id, evicted))
    }

    /// Lists clipboard history items (pinned in display order, then newest first),
    /// optionally filtered by `query`.
    pub fn list(&self, query: Option<&str>) -> Vec<ClipboardHistoryEntry> {
        let s = self.lock_state();
        let q = query.map(str::trim).filter(|q| !q.is_empty()).map(str::to_lowercase);
        s.items
            .iter()
            .filter(|i| match &q {
                None => true,
                Some(q) => {
                    i.entry.text.to_lowercase().contains(q)
                        || i.entry.device_name.to_lowercase().contains(q)
                        || (i.entry.kind == ClipboardItemKind::Image
                            && ("image".contains(q.as_str())
                                || "picture".contains(q.as_str())
                                || "photo".contains(q.as_str())
                                || i.entry.mime.as_deref().is_some_and(|m| m.to_lowercase().contains(q))))
                }
            })
            .map(|i| i.entry.clone())
            .collect()
    }

    /// Returns the top entry (first pinned clip, or newest recent clip) without
    /// cloning the entire history.
    pub fn first(&self) -> Option<ClipboardHistoryEntry> {
        let s = self.lock_state();
        s.items.first().map(|i| i.entry.clone())
    }

    /// Returns one entry by ID.
    pub fn entry(&self, id: &str) -> Option<ClipboardHistoryEntry> {
        let s = self.lock_state();
        s.items.iter().find(|i| i.entry.id == id).map(|i| i.entry.clone())
    }

    /// Decrypts and returns `(mime, bytes)` for an image entry.
    pub fn image_bytes(&self, id: &str) -> Option<(String, Vec<u8>)> {
        let mime = {
            let s = self.lock_state();
            let item = s.items.iter().find(|i| i.entry.id == id)?;
            if item.entry.kind != ClipboardItemKind::Image {
                return None;
            }
            item.entry.mime.clone().unwrap_or_else(|| "image/png".to_owned())
        };
        let sealed = fs::read(self.image_path(id)).ok()?;
        let plain = self.protector.unprotect(&sealed).ok()?;
        Some((mime, plain))
    }

    /// Pins or unpins an entry by ID.
    pub fn set_pinned(&self, id: &str, pinned: bool) -> bool {
        self.update_pin(id, pinned).is_ok()
    }

    pub(crate) fn update_pin(&self, id: &str, pinned: bool) -> Result<Vec<String>, Error> {
        let mut s = self.lock_state();
        let mut next = s.clone();
        let item = next.items.iter_mut().find(|i| i.entry.id == id).ok_or(Error::NotFound)?;
        if item.entry.pinned == pinned {
            return Err(Error::Denied);
        }
        item.entry.pinned = pinned;
        item.pin_order = None;
        sort_items(&mut next.items);
        let removed = Self::evict_locked(&mut next);
        self.replace_locked(&mut s, next, removed)
    }

    /// Moves a pinned clip before another pinned clip, or to the end.
    pub(crate) fn move_pinned(&self, id: &str, before_id: Option<&str>) -> Result<(), Error> {
        let mut s = self.lock_state();
        let mut next = s.clone();
        let source =
            next.items.iter().position(|i| i.entry.pinned && i.entry.id == id).ok_or(Error::NotFound)?;
        if before_id == Some(id) {
            return Ok(());
        }
        let entry = next.items.remove(source);
        let target = match before_id {
            Some(before) => next
                .items
                .iter()
                .position(|i| i.entry.pinned && i.entry.id == before)
                .ok_or(Error::NotFound)?,
            None => next.items.iter().take_while(|i| i.entry.pinned).count(),
        };
        next.items.insert(target, entry);
        for (order, item) in next.items.iter_mut().take_while(|i| i.entry.pinned).enumerate() {
            item.pin_order = Some(order);
        }
        self.save_locked(&next)?;
        *s = next;
        Ok(())
    }

    /// Edits text locally while retaining the clip ID and metadata. If the
    /// edited text matches another clip in history, removes the duplicate and
    /// returns its ID so callers can clean up Timeline references (#1293).
    pub(crate) fn edit_text(&self, id: &str, text: &str) -> Result<Vec<String>, Error> {
        if text.len() > nectarlink_protocol::messages::CLIP_MAX_BYTES {
            return Err(Error::TooLarge);
        }
        if text.trim().is_empty() || otp::is_otp_clip(text) {
            return Err(Error::Denied);
        }
        let mut s = self.lock_state();
        let mut next = s.clone();
        let Some(pos) = next.items.iter().position(|i| i.entry.id == id) else {
            return Err(Error::NotFound);
        };
        if next.items[pos].entry.kind != ClipboardItemKind::Text {
            return Err(Error::Denied);
        }
        next.items[pos].entry.text = text.to_owned();
        let mut dup_pinned = false;
        let removed: Vec<_> = next
            .items
            .extract_if(.., |i| {
                i.entry.id != id && i.entry.kind == ClipboardItemKind::Text && same_text(&i.entry.text, text)
            })
            .inspect(|i| {
                dup_pinned |= i.entry.pinned;
            })
            .collect();
        if dup_pinned && let Some(item) = next.items.iter_mut().find(|i| i.entry.id == id) {
            item.entry.pinned = true;
        }
        if !removed.is_empty() {
            sort_items(&mut next.items);
        }
        self.replace_locked(&mut s, next, removed)
    }

    /// Clears unpinned items copied at or after the cutoff.
    pub(crate) fn clear_recent(&self, cutoff: Option<i64>) -> Result<Vec<String>, Error> {
        let mut s = self.lock_state();
        let mut next = s.clone();
        let removed: Vec<_> = next
            .items
            .extract_if(.., |i| !i.entry.pinned && cutoff.is_none_or(|cutoff| i.entry.timestamp >= cutoff))
            .collect();
        if removed.is_empty() {
            return Ok(Vec::new());
        }
        self.replace_locked(&mut s, next, removed)
    }

    fn replace_locked(
        &self,
        state: &mut StoredState,
        next: StoredState,
        removed: Vec<StoredEntry>,
    ) -> Result<Vec<String>, Error> {
        self.save_locked(&next)?;
        *state = next;
        Ok(self.remove_images(removed))
    }

    fn remove_images(&self, removed: Vec<StoredEntry>) -> Vec<String> {
        removed
            .into_iter()
            .map(|item| {
                if item.entry.kind == ClipboardItemKind::Image {
                    let _ = fs::remove_file(self.image_path(&item.entry.id));
                }
                item.entry.id
            })
            .collect()
    }

    /// Deletes one entry by ID, removing its encrypted image file from disk if any.
    pub fn delete(&self, id: &str) -> bool {
        let mut s = self.lock_state();
        let Some(pos) = s.items.iter().position(|i| i.entry.id == id) else {
            return false;
        };
        let removed = s.items.remove(pos);
        if removed.entry.kind == ClipboardItemKind::Image {
            let _ = fs::remove_file(self.image_path(&removed.entry.id));
        }
        let _ = self.save_locked(&s);
        true
    }

    /// Clears the entire clipboard history and deletes the encrypted files from disk.
    pub fn clear(&self) -> Result<(), Error> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let path = self.data_dir.join(INDEX_FILE);
        if !matches!(s.index_read, IndexRead::Ready) {
            let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
            let backup = path.with_extension(format!("unreadable-{stamp}"));
            if backup.try_exists()? {
                return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists).into());
            }
            match fs::rename(&path, backup) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
            *s = StoredState::default();
            let _ = fs::remove_dir_all(self.data_dir.join(IMAGES_DIR));
            return Ok(());
        }
        let empty = StoredState { items: Vec::new(), ..s.clone() };
        if s.enabled
            && !s.incognito
            && s.max_items == default_max_items()
            && s.retention_secs == default_retention_secs()
            && s.move_to_top
        {
            if path.exists() {
                fs::remove_file(path)?;
            }
        } else {
            self.save_locked(&empty)?;
        }
        *s = empty;
        let _ = fs::remove_dir_all(self.data_dir.join(IMAGES_DIR));
        Ok(())
    }

    fn image_path(&self, id: &str) -> PathBuf {
        let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        self.data_dir.join(IMAGES_DIR).join(format!("{safe}.enc"))
    }

    fn write_encrypted_image(&self, id: &str, bytes: &[u8]) -> Result<(), Error> {
        let sealed = self.protector.protect(bytes)?;
        let dir = self.data_dir.join(IMAGES_DIR);
        fs::create_dir_all(&dir)?;
        let path = self.image_path(id);
        let tmp = path.with_extension("enc.tmp");
        fs::write(&tmp, &sealed)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    fn save_recorded_clip(&self, s: &mut StoredState) -> Vec<String> {
        let removed = Self::evict_locked(s);
        let _ = self.save_locked(s);
        self.remove_images(removed)
    }

    /// Backfills missing `image_hash` / `size` on legacy image entries so
    /// re-copied images match them instead of creating duplicates (#1293).
    fn backfill_image_hashes_locked(&self, s: &mut StoredState) -> bool {
        let mut changed = false;
        for item in &mut s.items {
            if item.entry.kind == ClipboardItemKind::Image
                && item.image_hash.is_none()
                && let Ok(sealed) = fs::read(self.image_path(&item.entry.id))
                && let Ok(plain) = self.protector.unprotect(&sealed)
            {
                item.image_hash = Some(fnv1a(&plain));
                if item.size == 0 {
                    item.size = plain.len() as u64;
                }
                changed = true;
            }
        }
        changed
    }

    /// Removes duplicate text (ignoring CRLF vs LF differences) and image
    /// entries from an already-sorted list, keeping pinned / newest first (#1293).
    fn dedup_locked(s: &mut StoredState) -> Vec<StoredEntry> {
        let mut seen_text: HashSet<String> = HashSet::new();
        let mut seen_images: HashSet<(u64, u64)> = HashSet::new();
        s.items
            .extract_if(.., |item| match item.entry.kind {
                ClipboardItemKind::Text => {
                    !seen_text.insert(normalize_line_endings(&item.entry.text).into_owned())
                }
                ClipboardItemKind::Image => {
                    item.image_hash.is_some_and(|hash| !seen_images.insert((hash, item.size)))
                }
            })
            .collect()
    }

    fn evict_locked(s: &mut StoredState) -> Vec<StoredEntry> {
        let mut removed = Vec::new();
        let items = &mut s.items;
        if s.retention_secs > 0 {
            let cutoff = now_unix().saturating_sub(s.retention_secs);
            removed.extend(items.extract_if(.., |i| is_expired(i, cutoff)));
        }
        // The count limit is for recent clips: pins never push new clips out.
        let mut unpinned = items.iter().filter(|i| !i.entry.pinned).count();
        while unpinned > s.max_items {
            let Some(pos) = items.iter().rposition(|i| !i.entry.pinned) else {
                break;
            };
            removed.push(items.remove(pos));
            unpinned -= 1;
        }
        // Then the oldest unpinned images, while together they're too large.
        while items.iter().map(|i| i.size).sum::<u64>() > MAX_IMAGES_TOTAL {
            let Some(pos) =
                items.iter().rposition(|i| !i.entry.pinned && i.entry.kind == ClipboardItemKind::Image)
            else {
                break;
            };
            removed.push(items.remove(pos));
        }
        removed
    }

    fn save_locked(&self, state: &StoredState) -> Result<(), Error> {
        state.require_readable()?;
        fs::create_dir_all(&self.data_dir)?;
        let plain = serde_json::to_vec(state).map_err(|e| Error::Internal(e.to_string()))?;
        let sealed = self.protector.protect(&plain)?;
        let path = self.data_dir.join(INDEX_FILE);
        let tmp = path.with_extension("enc.tmp");
        fs::write(&tmp, &sealed)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}

fn is_expired(item: &StoredEntry, cutoff: i64) -> bool {
    !item.entry.pinned && item.entry.timestamp > 0 && item.entry.timestamp < cutoff
}

fn sort_items(items: &mut [StoredEntry]) {
    items.sort_by(|a, b| {
        b.entry
            .pinned
            .cmp(&a.entry.pinned)
            .then_with(|| a.pin_order.unwrap_or(usize::MAX).cmp(&b.pin_order.unwrap_or(usize::MAX)))
            .then_with(|| b.entry.timestamp.cmp(&a.entry.timestamp))
            .then_with(|| b.seq.cmp(&a.seq))
            .then_with(|| b.entry.id.cmp(&a.entry.id))
    });
}

fn alloc_id(next_id: &mut u64) -> String {
    let id = *next_id;
    *next_id = next_id.saturating_add(1);
    format!("clip_{id:08}")
}

fn alloc_seq(next_seq: &mut u64) -> u64 {
    let seq = (*next_seq).max(1);
    *next_seq = seq.saturating_add(1);
    seq
}

fn normalize_line_endings(text: &str) -> Cow<'_, str> {
    if !text.contains('\r') {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
}

fn same_text(a: &str, b: &str) -> bool {
    a == b || normalize_line_endings(a) == normalize_line_endings(b)
}

/// The device name `existing` shows once it's recorded again, going to or
/// from `device_name` at `now`. One copy sent to several devices in turn
/// names them all, in the order it went: with only the last, a clip copied
/// on this PC showed whichever phone happened to get it last (#1280).
/// Anything else (a clip received, or copied here again later) names only
/// the device it went to or came from this time.
fn merged_device_name(
    existing: &ClipboardHistoryEntry,
    device_name: &str,
    incoming: bool,
    now: i64,
) -> String {
    let same_send = !incoming
        && !existing.incoming
        && !existing.device_name.is_empty()
        && !device_name.is_empty()
        && (0..=SAME_SEND_SECS).contains(&now.saturating_sub(existing.timestamp));
    if !same_send {
        return device_name.to_owned();
    }
    if existing.device_name.split(", ").any(|name| name == device_name) {
        return existing.device_name.clone();
    }
    format!("{}, {device_name}", existing.device_name)
}

fn now_unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::PlainKeyProtector;

    /// A test key protector that XORs with a non-zero key so we can verify
    /// plaintext never appears on disk.
    struct XorKeyProtector;

    impl KeyProtector for XorKeyProtector {
        fn id(&self) -> u8 {
            99
        }
        fn protect(&self, plaintext: &[u8]) -> std::io::Result<Vec<u8>> {
            Ok(plaintext.iter().map(|b| b ^ 0xA5).collect())
        }
        fn unprotect(&self, sealed: &[u8]) -> std::io::Result<Vec<u8>> {
            Ok(sealed.iter().map(|b| b ^ 0xA5).collect())
        }
    }

    fn sent(device_name: &str, timestamp: i64) -> ClipboardHistoryEntry {
        ClipboardHistoryEntry {
            id: "clip_00000001".into(),
            kind: ClipboardItemKind::Text,
            text: "hello".into(),
            mime: None,
            device_name: device_name.into(),
            device_id: None,
            incoming: false,
            timestamp,
            pinned: false,
        }
    }

    #[test]
    fn one_copy_sent_to_several_devices_names_them_all() {
        let pixel = sent("Pixel", 1_000);
        assert_eq!(merged_device_name(&pixel, "Galaxy Tab", false, 1_001), "Pixel, Galaxy Tab");
        let both = sent("Pixel, Galaxy Tab", 1_001);
        assert_eq!(merged_device_name(&both, "Pixel", false, 1_002), "Pixel, Galaxy Tab", "each once");
        assert_eq!(merged_device_name(&both, "Desk PC", false, 1_003), "Pixel, Galaxy Tab, Desk PC");
        // A queued send that goes once the device is back, within two minutes.
        assert_eq!(
            merged_device_name(&pixel, "Galaxy Tab", false, 1_000 + SAME_SEND_SECS),
            "Pixel, Galaxy Tab"
        );
    }

    #[test]
    fn otherwise_a_clip_names_the_device_it_went_to_or_came_from_this_time() {
        let pixel = sent("Pixel", 1_000);
        assert_eq!(
            merged_device_name(&pixel, "Galaxy Tab", false, 1_001 + SAME_SEND_SECS),
            "Galaxy Tab",
            "copied again later"
        );
        assert_eq!(merged_device_name(&pixel, "Galaxy Tab", true, 1_001), "Galaxy Tab", "received");
        let received = ClipboardHistoryEntry { incoming: true, ..sent("Pixel", 1_000) };
        assert_eq!(
            merged_device_name(&received, "Galaxy Tab", false, 1_001),
            "Galaxy Tab",
            "copied here after"
        );
        assert_eq!(merged_device_name(&sent("", 1_000), "Pixel", false, 1_001), "Pixel");
        assert_eq!(merged_device_name(&pixel, "Galaxy Tab", false, 999), "Galaxy Tab", "the clock went back");
    }

    #[test]
    fn a_copy_sent_to_two_devices_is_kept_once_naming_both() {
        let dir = tempfile::tempdir().unwrap();
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
        assert!(store.record_text("copied on this PC", "Pixel", false));
        assert!(store.record_text("copied on this PC", "Galaxy Tab", false));
        let png = [0x89, b'P', b'N', b'G', 1, 2, 3];
        assert!(store.record_image("image/png", &png, "Pixel", false));
        assert!(store.record_image("image/png", &png, "Galaxy Tab", false));
        let list = store.list(None);
        assert_eq!(list.len(), 2);
        assert!(
            list.iter().all(|entry| entry.device_name == "Pixel, Galaxy Tab" && !entry.incoming),
            "{list:?}"
        );

        // The same text coming back from a phone says where it came from.
        assert!(store.record_text("copied on this PC", "Pixel", true));
        let text = store.list(None).into_iter().find(|entry| entry.kind == ClipboardItemKind::Text).unwrap();
        assert_eq!((text.device_name.as_str(), text.incoming), ("Pixel", true));
    }

    #[test]
    fn a_received_clip_remembers_its_device() {
        let dir = tempfile::tempdir().unwrap();
        let pixel = DeviceId([7; 32]);
        let tab = DeviceId([8; 32]);
        {
            let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
            assert!(store.record_text("copied on this PC", "Pixel", false));
            assert!(store.record_received_text("from the phone", "Pixel", pixel).is_some());
            assert!(store.record_received_image("image/png", b"photo", "Pixel", pixel).is_some());
            // Sending it on from here still says where it came from.
            assert!(store.record_text("from the phone", "Galaxy Tab", false));
            // Received again from another device, it is that device's now.
            assert!(store.record_received_image("image/png", b"photo", "Galaxy Tab", tab).is_some());
        }
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
        let device = |text: &str, kind: ClipboardItemKind| {
            store.list(None).into_iter().find(|e| e.text == text && e.kind == kind).unwrap().device_id
        };
        assert_eq!(device("copied on this PC", ClipboardItemKind::Text), None);
        assert_eq!(device("from the phone", ClipboardItemKind::Text), Some(pixel));
        assert_eq!(device("", ClipboardItemKind::Image), Some(tab));
    }

    #[test]
    fn clips_stored_before_devices_were_kept_still_load() {
        let plain = br#"{"items":[{"id":"clip_00000001","text":"old note","device_name":"Pixel","incoming":true,"timestamp":1}]}"#;
        let state = parse_stored_state(plain).unwrap();
        assert_eq!(state.items.len(), 1);
        assert_eq!(state.items[0].entry.device_id, None);
        assert_eq!(state.items[0].entry.device_name, "Pixel");
    }

    #[test]
    fn an_unreadable_index_waits_before_retrying_and_preserves_pins() {
        let dir = tempfile::tempdir().unwrap();
        let open = || ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
        let store = open();
        let (id, _) = store.record_text_with_id("keep this", "PC", false).unwrap();
        assert!(store.set_pinned(&id, true));
        drop(store);
        let path = dir.path().join(INDEX_FILE);
        let original = fs::read(&path).unwrap();
        fs::write(&path, b"unreadable").unwrap();
        let store = open();
        assert!(store.set_enabled(true).is_err());
        assert!(!store.record_image("image/png", b"image", "PC", false));
        assert_eq!(fs::read(&path).unwrap(), b"unreadable");
        fs::write(&path, original).unwrap();
        assert!(!store.enabled());
        store.state.lock().unwrap().index_read = IndexRead::Failed(
            Instant::now().checked_sub(READ_RETRY).expect("the clock has run longer than the retry wait"),
        );
        assert!(store.record_text("new clip", "PC", false));
        assert!(open().entry(&id).unwrap().pinned);
    }

    #[test]
    fn clearing_an_unreadable_index_keeps_the_original_and_starts_fresh() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(INDEX_FILE), b"unreadable").unwrap();
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
        store.clear().unwrap();
        let backup = fs::read_dir(dir.path()).unwrap().next().unwrap().unwrap();
        assert!(backup.file_name().to_string_lossy().starts_with("clipboard_history.unreadable-"));
        assert!(store.record_text("new clip", "PC", false));
        assert_eq!(fs::read(backup.path()).unwrap(), b"unreadable");
        assert_eq!(store.list(None).len(), 1);
    }

    #[test]
    fn stores_encrypted_at_rest_and_excludes_otps() {
        let dir = tempfile::tempdir().unwrap();
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));

        // OTPs (both full messages and bare codes) are never stored.
        assert!(!store.record_text("Your verification code is 482913", "Pixel", true));
        assert!(!store.record_text("482913", "Pixel", true));
        assert!(!store.record_text("G-482913", "Pixel", true));
        assert!(store.list(None).is_empty());

        // Normal text and images are stored encrypted.
        assert!(store.record_text("secret meeting notes", "Pixel", true));
        let png = b"\x89PNG\r\n\x1a\nfake-image-payload";
        assert!(store.record_image("image/png", png, "Desktop", false));

        // Verify disk files do not contain plaintext.
        let raw_index = fs::read(dir.path().join(INDEX_FILE)).unwrap();
        assert!(
            !String::from_utf8_lossy(&raw_index).contains("secret meeting notes"),
            "index must be encrypted on disk"
        );
        let items = store.list(None);
        assert_eq!(items.len(), 2);
        let img_item = items.iter().find(|i| i.kind == ClipboardItemKind::Image).unwrap();
        let raw_img = fs::read(store.image_path(&img_item.id)).unwrap();
        assert_ne!(raw_img, png, "image must be encrypted on disk");

        // Re-opening decrypts both text and image.
        let reopened = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
        assert_eq!(reopened.list(None).len(), 2);
        let (mime, decrypted) = reopened.image_bytes(&img_item.id).unwrap();
        assert_eq!(mime, "image/png");
        assert_eq!(decrypted, png);
    }

    #[test]
    fn manual_pin_order_survives_new_clips_and_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
        let (first, _) = store.record_text_with_id("first note", "PC", false).unwrap();
        let (second, _) = store.record_text_with_id("second note", "PC", false).unwrap();
        assert!(store.set_pinned(&first, true));
        assert!(store.set_pinned(&second, true));
        drop(store);

        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
        assert_eq!(store.list(None)[0].id, second);
        assert!(store.move_pinned(&first, Some(&second)).is_ok());
        assert!(store.record_text("second note", "Phone", true));
        let (recent, _) = store.record_text_with_id("recent note", "PC", false).unwrap();
        assert!(matches!(store.move_pinned(&first, Some(&recent)), Err(Error::NotFound)));
        drop(store);

        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
        let ids: Vec<_> = store.list(None).into_iter().map(|clip| clip.id).collect();
        assert_eq!(ids, vec![first.clone(), second.clone(), recent]);
        store.move_pinned(&first, None).unwrap();
        assert_eq!(store.list(None)[0].id, second);
    }

    #[test]
    fn edit_and_clear_recent_preserve_saved_pins() {
        let dir = tempfile::tempdir().unwrap();
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
        let (text, _) = store.record_text_with_id("original note", "PC", false).unwrap();
        let (pinned_image, _) =
            store.record_image_with_id("image/png", b"pinned image", "PC", false).unwrap();
        let (recent_image, _) =
            store.record_image_with_id("image/png", b"recent image", "PC", false).unwrap();
        assert!(store.set_pinned(&text, true));
        assert!(store.set_pinned(&pinned_image, true));
        let oversized = "a".repeat(nectarlink_protocol::messages::CLIP_MAX_BYTES + 1);
        assert!(matches!(store.edit_text(&text, &oversized), Err(Error::TooLarge)));
        assert!(matches!(store.edit_text(&text, "482913"), Err(Error::Denied)));
        assert!(matches!(store.edit_text(&pinned_image, "note"), Err(Error::Denied)));
        assert!(store.edit_text(&text, "updated note").unwrap().is_empty());
        assert_eq!(store.clear_recent(None).unwrap(), vec![recent_image.clone()]);
        assert!(!store.image_path(&recent_image).exists());
        drop(store);

        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
        assert_eq!(store.list(None).len(), 2);
        let edited = store.entry(&text).unwrap();
        assert_eq!(edited.text, "updated note");
        assert!(edited.pinned);
        assert_eq!(store.image_bytes(&pinned_image).unwrap().1.as_slice(), b"pinned image");

        let (recorded_again, _) =
            store.record_image_with_id("image/png", b"recent image", "PC", false).unwrap();
        assert_ne!(recorded_again, recent_image);
        assert!(store.image_bytes(&recorded_again).is_some());
    }

    #[test]
    fn queued_clips_remember_whether_to_skip_history() {
        use crate::QueuePayload;

        let old = r#"{"type":"clipboard","text":"queued clip"}"#;
        let payload = serde_json::from_str::<QueuePayload>(old).unwrap();
        assert!(matches!(payload, QueuePayload::Clipboard { skip_history: false, no_history: false, .. }));

        let payload = QueuePayload::ClipboardImage {
            mime: "image/png".into(),
            width: 30,
            height: 30,
            skip_history: true,
            no_history: true,
        };
        let saved = serde_json::to_vec(&payload).unwrap();
        assert_eq!(serde_json::from_slice::<QueuePayload>(&saved).unwrap(), payload);
    }

    #[test]
    fn policy_persists_and_never_evicts_pins() {
        let dir = tempfile::tempdir().unwrap();
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
        let (first, _) = store.record_text_with_id("first pin", "PC", false).unwrap();
        let (second, _) = store.record_text_with_id("second pin", "PC", false).unwrap();
        assert!(store.set_pinned(&first, true));
        assert!(store.set_pinned(&second, true));
        let (older, _) = store.record_text_with_id("older clip", "PC", false).unwrap();
        let (recent, _) = store.record_text_with_id("recent clip", "PC", false).unwrap();
        assert_eq!(store.removed_by_policy(1, 0), 1, "counted before it's applied");
        assert_eq!(store.list(None).len(), 4);
        assert_eq!(store.set_policy(true, 1, 0).unwrap(), vec![older]);
        assert!(!store.record_text("private note", "PC", false));
        assert!(!store.record_image("image/png", b"private image", "PC", true));
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
        assert_eq!(store.policy(), (true, 1, 0));
        let kept: Vec<_> = store.list(None).into_iter().map(|clip| clip.id).collect();
        assert_eq!(kept.len(), 3, "both pins and the newest clip: pins don't use up the limit");
        assert!(kept.contains(&recent));
        store.set_policy(false, 4, 3600).unwrap();
        assert!(store.record_text("normal note", "PC", false));
        store.clear().unwrap();
        let reopened = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
        assert_eq!(reopened.policy(), (false, 4, 3600));
    }

    #[test]
    fn range_clear_and_shorter_retention_keep_pins() {
        let dir = tempfile::tempdir().unwrap();
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
        let (old, _) = store.record_text_with_id("old clip", "PC", false).unwrap();
        let (pin, _) = store.record_text_with_id("pin clip", "PC", false).unwrap();
        let (recent, _) = store.record_text_with_id("recent clip", "PC", false).unwrap();
        assert!(store.set_pinned(&pin, true));
        let old_at = now_unix() - 7200;
        {
            let mut state = store.state.lock().unwrap();
            state.items.iter_mut().find(|i| i.entry.id == old).unwrap().entry.timestamp = old_at;
        }
        assert_eq!(store.next_expiry(), Some(old_at + MAX_CLIPBOARD_AGE_SECS + 1));
        assert_eq!(store.clear_recent(Some(now_unix() - 900)).unwrap(), vec![recent]);
        assert_eq!(store.removed_by_policy(50, 3600), 1);
        assert_eq!(store.set_policy(false, 50, 3600).unwrap(), vec![old]);
        assert_eq!(store.list(None)[0].id, pin);
        assert_eq!(store.next_expiry(), None, "only a pin is left");
        store.set_policy(false, 50, 0).unwrap();
        store.record_text("kept forever", "PC", false);
        assert_eq!(store.next_expiry(), None, "forever never expires");
    }

    #[test]
    fn failed_recent_clear_preserves_the_live_and_saved_entries() {
        let dir = tempfile::tempdir().unwrap();
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
        let (image, _) = store.record_image_with_id("image/png", b"image", "PC", false).unwrap();
        fs::create_dir(dir.path().join(INDEX_FILE).with_extension("enc.tmp")).unwrap();
        assert!(store.clear_recent(None).is_err());
        assert!(store.image_bytes(&image).is_some());
        drop(store);

        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
        assert!(store.image_bytes(&image).is_some());
    }

    #[test]
    fn caps_at_50_keeps_pinned_and_clears_disk() {
        let dir = tempfile::tempdir().unwrap();
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));

        for i in 0..55 {
            assert!(store.record_text(&format!("clip number {i}"), "Pixel", true));
            if i == 0 {
                let first_id = store.list(None).first().unwrap().id.clone();
                assert!(store.set_pinned(&first_id, true));
            }
        }

        let all = store.list(None);
        assert_eq!(all.len(), MAX_CLIPBOARD_HISTORY + 1, "the pin doesn't count toward the limit");
        assert_eq!(all[0].text, "clip number 0", "pinned clip stays at top and is not evicted");
        assert!(all[0].pinned);

        // Search filters by text or device name.
        let filtered = store.list(Some("number 54"));
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].text, "clip number 54");

        // Delete removes one item.
        assert!(store.delete(&filtered[0].id));
        assert_eq!(store.list(None).len(), MAX_CLIPBOARD_HISTORY);

        // Clear really deletes from disk.
        store.clear().unwrap();
        assert!(store.list(None).is_empty());
        assert!(!dir.path().join(INDEX_FILE).exists());
        assert!(!dir.path().join(IMAGES_DIR).exists());

        // Images too large to keep are skipped; many large ones keep only
        // the newest that fit.
        assert!(!store.record_image("image/png", &vec![1u8; MAX_IMAGE_BYTES + 1], "Pixel", true));
        let big = MAX_IMAGE_BYTES;
        for i in 0..10u8 {
            let mut image = vec![i; big];
            image[0] = i;
            assert!(store.record_image("image/png", &image, "Pixel", true));
        }
        let kept = store.list(None);
        assert_eq!(kept.len() as u64, MAX_IMAGES_TOTAL / big as u64);
        assert_eq!(fs::read_dir(dir.path().join(IMAGES_DIR)).unwrap().count(), kept.len());
        store.clear().unwrap();

        // Turning off stops recording.
        store.set_enabled(false).unwrap();
        assert!(!store.enabled());
        assert!(!store.record_text("should not record", "Pixel", false));
        assert!(store.list(None).is_empty());
    }

    #[test]
    fn evicts_unpinned_entries_older_than_7_days_and_keeps_pinned() {
        let dir = tempfile::tempdir().unwrap();
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));

        let (old_text_id, _) = store.record_text_with_id("old unpinned text", "Pixel", true).unwrap();
        let (pinned_old_id, _) = store.record_text_with_id("old pinned text", "Pixel", true).unwrap();
        assert!(store.set_pinned(&pinned_old_id, true));
        let png = b"\x89PNG\r\n\x1a\nold-image";
        let (old_img_id, _) = store.record_image_with_id("image/png", png, "Pixel", true).unwrap();

        // Backdate all three entries to 8 days ago and save to disk.
        let eight_days_ago = now_unix() - MAX_CLIPBOARD_AGE_SECS - 86_400;
        {
            let mut s = store.state.lock().unwrap();
            for item in &mut s.items {
                item.entry.timestamp = eight_days_ago;
            }
            store.save_locked(&s).unwrap();
        }
        assert!(store.image_path(&old_img_id).exists());

        // Re-opening purges the expired unpinned text and image, keeping the pinned entry.
        let reopened = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
        let remaining = reopened.list(None);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, pinned_old_id);
        assert!(remaining[0].pinned);
        assert!(reopened.entry(&old_text_id).is_none());
        assert!(reopened.entry(&old_img_id).is_none());
        assert!(!reopened.image_path(&old_img_id).exists());

        let (count, bytes) = reopened.count_and_bytes();
        assert_eq!(count, 1);
        assert_eq!(bytes, "old pinned text".len() as u64);
    }

    #[test]
    fn migrates_v0_1_clipboard_history_entry_without_kind_html_rtf_fields() {
        let dir = tempfile::tempdir().unwrap();
        let protector = Arc::new(PlainKeyProtector);
        let now = now_unix();

        // 1. StoredState JSON with v0.1 entries missing `kind`, `mime`, `pinned`, `html`, and `rtf`,
        //    plus an image entry inferred from `mime` when `kind` is absent.
        let v0_1_state_json = format!(
            r#"{{
                "enabled": true,
                "next_id": 3,
                "items": [
                    {{
                        "id": "clip_00000002",
                        "text": "legacy plain text without kind/html/rtf",
                        "device_name": "Pixel 8",
                        "incoming": true,
                        "timestamp": {now}
                    }},
                    {{
                        "id": "clip_00000001",
                        "mime": "image/png",
                        "device_name": "Desktop",
                        "incoming": false,
                        "timestamp": {},
                        "size": 64
                    }}
                ]
            }}"#,
            now - 10
        );
        let sealed = protector.protect(v0_1_state_json.as_bytes()).unwrap();
        fs::write(dir.path().join(INDEX_FILE), sealed).unwrap();

        let store = ClipboardHistoryStore::open(dir.path(), protector.clone());
        let list = store.list(None);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "clip_00000002");
        assert_eq!(list[0].kind, ClipboardItemKind::Text);
        assert_eq!(list[0].text, "legacy plain text without kind/html/rtf");
        assert_eq!(list[0].device_name, "Pixel 8");
        assert!(list[0].incoming);
        assert!(!list[0].pinned);

        assert_eq!(list[1].id, "clip_00000001");
        assert_eq!(list[1].kind, ClipboardItemKind::Image);
        assert_eq!(list[1].mime.as_deref(), Some("image/png"));

        // 2. Also verify migration from a top-level v0.1 JSON array (`direction`, `peer_name`, `content.text`).
        let dir2 = tempfile::tempdir().unwrap();
        let v0_1_array_json = format!(
            r#"[
                {{
                    "id": 1,
                    "direction": "received",
                    "peer_name": "Pixel 7",
                    "timestamp": {now},
                    "content": {{ "type": "text", "text": "v0.1 array clip" }},
                    "pinned": true
                }}
            ]"#
        );
        let sealed2 = protector.protect(v0_1_array_json.as_bytes()).unwrap();
        fs::write(dir2.path().join(INDEX_FILE), sealed2).unwrap();

        let store2 = ClipboardHistoryStore::open(dir2.path(), protector);
        let list2 = store2.list(None);
        assert_eq!(list2.len(), 1);
        assert_eq!(list2[0].id, "clip_00000001");
        assert_eq!(list2[0].kind, ClipboardItemKind::Text);
        assert_eq!(list2[0].text, "v0.1 array clip");
        assert_eq!(list2[0].device_name, "Pixel 7");
        assert!(list2[0].incoming);
        assert!(list2[0].pinned);
    }

    #[test]
    fn move_to_top_reorders_recopied_unpinned_items_without_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
        assert!(store.move_to_top(), "on by default");

        let (first, _) = store.record_text_with_id("first clip", "Pixel", true).unwrap();
        let (second, _) = store.record_text_with_id("second clip", "Pixel", true).unwrap();
        let (img_id, _) = store.record_image_with_id("image/png", b"img-a", "Pixel", true).unwrap();
        let (pin_a, _) = store.record_text_with_id("pin A", "Pixel", true).unwrap();
        let (pin_b, _) = store.record_text_with_id("pin B", "Pixel", true).unwrap();
        assert!(store.set_pinned(&pin_a, true));
        assert!(store.set_pinned(&pin_b, true));

        // Backdate `first` so its timestamp visibly updates when moved to top.
        let earlier = now_unix() - 300;
        {
            let mut s = store.state.lock().unwrap();
            s.items.iter_mut().find(|i| i.entry.id == first).unwrap().entry.timestamp = earlier;
            sort_items(&mut s.items);
        }

        // Re-copying `first` moves it to the top of unpinned items (even within the same second)
        // with an updated timestamp and no duplicate.
        let (same_id, _) = store.record_text_with_id("first clip", "Pixel", true).unwrap();
        assert_eq!(same_id, first);
        let list = store.list(None);
        assert_eq!(list.len(), 5);
        assert_eq!(list[0].id, pin_b);
        assert_eq!(list[1].id, pin_a);
        assert_eq!(list[2].id, first);
        assert!(list[2].timestamp > earlier);

        // Copying from history via touch_copied also moves unpinned items to the top.
        assert!(store.touch_copied(&second));
        assert_eq!(store.list(None)[2].id, second);

        // Re-copying an image moves it to the top with no duplicate.
        let (same_img, _) = store.record_image_with_id("image/png", b"img-a", "Pixel", true).unwrap();
        assert_eq!(same_img, img_id);
        assert_eq!(store.list(None).len(), 5);
        assert_eq!(store.list(None)[2].id, img_id);

        // Re-copying a pinned clip keeps its pinned position untouched even without pin_order.
        let (same_pin, _) = store.record_text_with_id("pin A", "Pixel", true).unwrap();
        assert_eq!(same_pin, pin_a);
        assert!(!store.touch_copied(&pin_a));
        let ids: Vec<_> = store.list(None).into_iter().map(|e| e.id).collect();
        assert_eq!(&ids[..2], &[pin_b.clone(), pin_a.clone()]);
    }

    #[test]
    fn move_to_top_off_keeps_position_and_persists_across_reopen_and_clear() {
        let dir = tempfile::tempdir().unwrap();
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
        store.set_move_to_top(false).unwrap();
        assert!(!store.move_to_top());

        let (first, _) = store.record_text_with_id("first clip", "Pixel", true).unwrap();
        let (second, _) = store.record_text_with_id("second clip", "Pixel", true).unwrap();
        let earlier = now_unix() - 300;
        {
            let mut s = store.state.lock().unwrap();
            s.items.iter_mut().find(|i| i.entry.id == first).unwrap().entry.timestamp = earlier;
            sort_items(&mut s.items);
        }

        // Re-copying `first` creates no duplicate and keeps it in place with its original timestamp.
        let (same_id, _) = store.record_text_with_id("first clip", "Pixel", true).unwrap();
        assert_eq!(same_id, first);
        assert!(!store.touch_copied(&first));
        let list = store.list(None);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, second);
        assert_eq!(list[1].id, first);
        assert_eq!(list[1].timestamp, earlier);

        // Preference survives clear() and reopen.
        store.clear().unwrap();
        drop(store);
        let reopened = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
        assert!(!reopened.move_to_top());
    }

    #[test]
    fn deduplicates_line_endings_legacy_images_and_edits() {
        let dir = tempfile::tempdir().unwrap();
        let protector = Arc::new(PlainKeyProtector);
        let store = ClipboardHistoryStore::open(dir.path(), protector.clone());

        // Windows CRLF and Android/Linux LF of the same multi-line text stay one entry.
        let (id_crlf, _) = store.record_text_with_id("line one\r\nline two", "PC", false).unwrap();
        let (id_lf, _) = store.record_text_with_id("line one\nline two", "Pixel", true).unwrap();
        assert_eq!(id_crlf, id_lf);
        assert_eq!(store.list(None).len(), 1);

        // Editing a clip so it matches another removes the duplicate and returns its ID.
        let (other_id, _) = store.record_text_with_id("different text", "Pixel", true).unwrap();
        assert_eq!(store.list(None).len(), 2);
        let removed = store.edit_text(&other_id, "line one\nline two").unwrap();
        assert_eq!(removed, vec![id_crlf]);
        assert_eq!(store.list(None).len(), 1);
        assert_eq!(store.list(None)[0].id, other_id);
        drop(store);

        // Existing CRLF/LF duplicates and legacy images missing image_hash are cleaned up on open.
        let now = now_unix();
        let png = b"\x89PNG\r\n\x1a\ndup-image";
        let dir2 = tempfile::tempdir().unwrap();
        let images_dir = dir2.path().join(IMAGES_DIR);
        fs::create_dir_all(&images_dir).unwrap();
        fs::write(images_dir.join("clip_00000003.enc"), protector.protect(png).unwrap()).unwrap();
        let json = format!(
            r#"{{
                "enabled": true,
                "next_id": 4,
                "items": [
                    {{ "id": "clip_00000001", "kind": "text", "text": "a\r\nb", "timestamp": {} }},
                    {{ "id": "clip_00000002", "kind": "text", "text": "a\nb", "timestamp": {now} }},
                    {{ "id": "clip_00000003", "kind": "image", "mime": "image/png", "timestamp": {now} }}
                ]
            }}"#,
            now - 10
        );
        fs::write(dir2.path().join(INDEX_FILE), protector.protect(json.as_bytes()).unwrap()).unwrap();

        let (reopened, pruned) = ClipboardHistoryStore::open_with_pruned(dir2.path(), protector);
        assert_eq!(pruned, vec!["clip_00000001"]);
        assert_eq!(reopened.list(None).len(), 2);

        // Re-recording the legacy image now matches its backfilled hash with no duplicate.
        let (same_img, _) = reopened.record_image_with_id("image/png", png, "Pixel", true).unwrap();
        assert_eq!(same_img, "clip_00000003");
        assert_eq!(reopened.list(None).len(), 2);
    }
}
