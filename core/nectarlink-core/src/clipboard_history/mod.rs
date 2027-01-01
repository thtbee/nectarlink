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
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nectarlink_protocol::DeviceId;
use serde::{Deserialize, Serialize};

use crate::{
    Error,
    data_key::{DataKey, write_synced},
    identity::KeyProtector,
    otp, state_file,
};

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
/// What the user chose for the history ([`Choices`]).
const CHOICES_FILE: &str = "clipboard_history.choices.json";
const IMAGES_DIR: &str = "clipboard_images";
pub(crate) const KEY_FILE: &str = "clipboard_history.key";
/// How 0.1.7 and earlier named a history that couldn't be read when it was cleared.
const UNREADABLE_PREFIX: &str = "clipboard_history.unreadable-";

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

mod images;
mod index;

use index::*;

/// Thread-safe encrypted store for clipboard history.
pub struct ClipboardHistoryStore {
    data_dir: PathBuf,
    protector: DataKey,
    state: Mutex<StoredState>,
    /// How often clips were cleared. Changed only with `state` locked.
    clears: AtomicU64,
    /// What [`CHOICES_FILE`] holds, as far as is known.
    kept_choices: Mutex<Option<Choices>>,
    /// The app started empty while the history couldn't be read: its clips go as soon as
    /// it can be, before anything sees them.
    empty_once_read: AtomicBool,
}

/// When a clip began its way to or from a device ([`ClipboardHistoryStore::began`]).
/// Recorded once it arrived, it's listed by that time, and one that was on its way while
/// clips were cleared isn't recorded at all.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Began {
    at: i64,
    clears: u64,
}

impl std::fmt::Debug for ClipboardHistoryStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipboardHistoryStore").field("data_dir", &self.data_dir).finish_non_exhaustive()
    }
}

/// Moves a history that `protector` can't open, and its key, out of the way, to
/// `<name>.bad`, so a new one starts; its pictures go. Only for a device that just got a
/// new key: what lost the old one can have lost this one's too, and nothing would be
/// recorded again. At any other time the key store may only be locked. One that opens stays.
pub(crate) fn set_aside_unreadable(data_dir: &Path, protector: Arc<dyn KeyProtector>) {
    let index = data_dir.join(INDEX_FILE);
    let key = DataKey::new(data_dir, KEY_FILE, protector);
    let sealed = match state_file::read_bytes(&index) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            tracing::warn!(error = %e, "can't read the clipboard history yet");
            return;
        }
    };
    if sealed.as_ref().is_some_and(|bytes| ClipboardHistoryStore::decode(&key, bytes).is_some()) {
        return;
    }
    if let Err(e) = key.set_aside_unreadable() {
        tracing::warn!(error = %e, "can't read the clipboard history's key yet");
        return;
    }
    if sealed.is_some() {
        tracing::warn!("the clipboard history can't be opened with the new key; set aside");
        state_file::set_aside(&index);
        let _ = fs::remove_dir_all(data_dir.join(IMAGES_DIR));
    }
}

impl ClipboardHistoryStore {
    /// Opens the clipboard history store in `data_dir`, decrypting any existing
    /// history with `protector` and applying the saved retention policy.
    pub fn open(data_dir: &Path, protector: Arc<dyn KeyProtector>) -> Self {
        Self::open_with_pruned(data_dir, protector).0
    }

    pub(crate) fn open_with_pruned(data_dir: &Path, protector: Arc<dyn KeyProtector>) -> (Self, Vec<String>) {
        let protector = DataKey::new(data_dir, KEY_FILE, protector);
        let kept_choices = Self::read_choices(data_dir);
        let index = fs::read(data_dir.join(INDEX_FILE));
        let has_index = index.is_ok();
        let state = match index {
            Ok(bytes) => Self::decode(&protector, &bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Some(kept_choices.clone().map_or_else(|| Self::first_state(data_dir), Choices::into_state))
            }
            Err(_) => None,
        }
        .unwrap_or_else(|| StoredState {
            index_read: IndexRead::Failed(Instant::now()),
            enabled: false,
            ..StoredState::default()
        });
        let store = Self {
            data_dir: data_dir.to_path_buf(),
            protector,
            state: Mutex::new(state),
            clears: AtomicU64::new(0),
            kept_choices: Mutex::new(kept_choices),
            empty_once_read: AtomicBool::new(false),
        };
        let pruned = {
            let mut s = store.state.lock().unwrap_or_else(|e| e.into_inner());
            if has_index && matches!(s.index_read, IndexRead::Ready) {
                store.keep_choices(&s);
            }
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
        store.sweep();
        (store, pruned)
    }

    /// Removes what earlier versions left behind: a history that couldn't be read when it
    /// was cleared, kept under another name, and pictures the history doesn't know (it was
    /// cut off between writing one and noting it).
    fn sweep(&self) {
        let in_dir = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten();
        for file in in_dir(&self.data_dir) {
            if file.file_name().to_string_lossy().starts_with(UNREADABLE_PREFIX) {
                let _ = fs::remove_file(file.path());
            }
        }
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !matches!(s.index_read, IndexRead::Ready) {
            return;
        }
        let known: HashSet<PathBuf> = s.items.iter().map(|i| self.image_path(&i.entry.id)).collect();
        for file in in_dir(&self.data_dir.join(IMAGES_DIR)) {
            if !known.contains(&file.path()) {
                let _ = fs::remove_file(file.path());
            }
        }
    }

    /// A history that starts without knowing what was chosen before: on, as on a new device,
    /// unless one that couldn't be opened was set aside. That one may have been off.
    fn first_state(data_dir: &Path) -> StoredState {
        let had_one = state_file::beside(&data_dir.join(INDEX_FILE), ".bad").exists();
        StoredState { enabled: !had_one, ..StoredState::default() }
    }

    fn read_choices(data_dir: &Path) -> Option<Choices> {
        match state_file::read(&data_dir.join(CHOICES_FILE)) {
            state_file::Kept::Read(choices) => Some(choices),
            _ => None,
        }
    }

    fn write_choices(&self, choices: Choices) -> Result<(), Error> {
        let mut kept = self.kept_choices.lock().unwrap_or_else(|e| e.into_inner());
        if kept.as_ref() != Some(&choices) {
            let json = serde_json::to_vec(&choices).map_err(|e| Error::Internal(e.to_string()))?;
            state_file::write(&self.data_dir.join(CHOICES_FILE), &json)?;
            *kept = Some(choices);
        }
        Ok(())
    }

    /// Writes the choices in `state` to their own file, if they aren't there.
    fn keep_choices(&self, state: &StoredState) {
        if let Err(e) = self.write_choices(Choices::of(state)) {
            tracing::warn!(error = %e, "can't keep the clipboard history's settings beside it");
        }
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
            .and_then(|bytes| Self::decode(&self.protector, &bytes))
            .map(|mut recovered| {
                self.backfill_image_hashes_locked(&mut recovered);
                sort_items(&mut recovered.items);
                recovered
            });
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(state.index_read, IndexRead::Retrying) {
            match recovered {
                Some(recovered) => {
                    *state = recovered;
                    if self.empty_once_read.swap(false, Ordering::AcqRel) {
                        // If this can't be saved, the next start deletes them.
                        let removed = Self::take_unpinned(&mut state, None);
                        if let Err(e) = self.save_locked(&state) {
                            tracing::warn!(error = %e, "can't save the emptied clipboard history");
                        }
                        self.remove_images(removed);
                    }
                }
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

    /// Shows `device` under its current `name` on the clips it sent, and on those that went to it
    /// under `old`, its name until now (`None` when another device has that name too: those clips
    /// don't say which of them it was). Returns whether any clip changed.
    pub(crate) fn rename_device(&self, device: &DeviceId, old: Option<&str>, name: &str) -> bool {
        let mut s = self.lock_state();
        let mut changed = false;
        for item in &mut s.items {
            let entry = &mut item.entry;
            let shown = if entry.incoming {
                if entry.device_id.as_ref() != Some(device) {
                    continue;
                }
                name.to_owned()
            } else {
                let Some(old) = old else { continue };
                let names = entry.device_name.split(", ").map(|n| if n == old { name } else { n });
                names.collect::<Vec<_>>().join(", ")
            };
            if entry.device_name != shown {
                entry.device_name = shown;
                changed = true;
            }
        }
        if changed && let Err(e) = self.save_locked(&s) {
            tracing::warn!(error = %e, "failed to save a device's new name in clipboard history");
        }
        changed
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

    /// A clip begins its way to or from a device now.
    pub(crate) fn began(&self) -> Began {
        Began { at: now_unix(), clears: self.clears.load(Ordering::Acquire) }
    }

    /// Whether clips were cleared since `began`. Only with the state locked.
    fn cleared_since(&self, began: Began) -> bool {
        self.clears.load(Ordering::Acquire) != began.clears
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
        self.record_text_from(text, device_name, incoming, None, self.began())
    }

    /// Records a text clip received from `device` and returns
    /// `(clip_id, evicted_ids)` if kept.
    pub fn record_received_text(
        &self,
        text: &str,
        device_name: &str,
        device: DeviceId,
    ) -> Option<(String, Vec<String>)> {
        self.record_text_from(text, device_name, true, Some(device), self.began())
    }

    pub(crate) fn record_text_from(
        &self,
        text: &str,
        device_name: &str,
        incoming: bool,
        device: Option<DeviceId>,
        began: Began,
    ) -> Option<(String, Vec<String>)> {
        if text.trim().is_empty() || otp::is_otp_clip(text) {
            return None;
        }
        let mut s = self.lock_state();
        if !s.enabled || s.incognito || self.cleared_since(began) {
            return None;
        }
        let now = began.at;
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
            if move_to_top && !pinned && s.items[pos].entry.timestamp <= now {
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

    /// Returns one entry by ID.
    pub fn entry(&self, id: &str) -> Option<ClipboardHistoryEntry> {
        let s = self.lock_state();
        s.items.iter().find(|i| i.entry.id == id).map(|i| i.entry.clone())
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

    /// Deletes the unpinned clips as the app starts, and returns their IDs. With a history
    /// that can't be read yet (its key store is locked) they go once it can be.
    pub(crate) fn start_empty(&self) -> Result<Vec<String>, Error> {
        let readable =
            matches!(self.state.lock().unwrap_or_else(|e| e.into_inner()).index_read, IndexRead::Ready);
        if !readable {
            self.empty_once_read.store(true, Ordering::Release);
            return Ok(Vec::new());
        }
        self.clear_recent(None)
    }

    /// Takes the unpinned items copied at or after the cutoff out of `state`.
    fn take_unpinned(state: &mut StoredState, cutoff: Option<i64>) -> Vec<StoredEntry> {
        state
            .items
            .extract_if(.., |i| !i.entry.pinned && cutoff.is_none_or(|cutoff| i.entry.timestamp >= cutoff))
            .collect()
    }

    /// Clears unpinned items copied at or after the cutoff.
    pub(crate) fn clear_recent(&self, cutoff: Option<i64>) -> Result<Vec<String>, Error> {
        let mut s = self.lock_state();
        let mut next = s.clone();
        let removed = Self::take_unpinned(&mut next, cutoff);
        if !removed.is_empty() {
            self.save_locked(&next)?;
            *s = next;
        }
        self.clears.fetch_add(1, Ordering::Release);
        Ok(self.remove_images(removed))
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

    /// Deletes one entry by ID, removing its encrypted image file from disk if any. One that
    /// can't be deleted on disk stays in the list: it would be back at the next start.
    pub fn delete(&self, id: &str) -> Result<(), Error> {
        let mut s = self.lock_state();
        let pos = s.items.iter().position(|i| i.entry.id == id).ok_or(Error::NotFound)?;
        let mut next = s.clone();
        let removed = next.items.remove(pos);
        self.replace_locked(&mut s, next, vec![removed])?;
        Ok(())
    }

    /// Clears the entire clipboard history and deletes the encrypted files from disk.
    pub fn clear(&self) -> Result<(), Error> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let path = self.data_dir.join(INDEX_FILE);
        // What `set_aside_unreadable` kept goes with the rest.
        for name in [INDEX_FILE, KEY_FILE] {
            match fs::remove_file(state_file::beside(&self.data_dir.join(name), ".bad")) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        if !matches!(s.index_read, IndexRead::Ready) {
            // The choices stay. Without them (the last version didn't keep them apart) nobody
            // knows whether anything may be recorded, so nothing is until the user says so.
            let kept = self.kept_choices.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let fresh = kept.map_or_else(
                || StoredState { enabled: false, ..StoredState::default() },
                Choices::into_state,
            );
            // First, so the next start finds the same.
            self.write_choices(Choices::of(&fresh))?;
            // Gone like any other: kept aside, it could be read again once the key store opens.
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
            self.protector.replace_unreadable();
            *s = fresh;
            self.clears.fetch_add(1, Ordering::Release);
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
        self.clears.fetch_add(1, Ordering::Release);
        let _ = fs::remove_dir_all(self.data_dir.join(IMAGES_DIR));
        Ok(())
    }

    fn save_recorded_clip(&self, s: &mut StoredState) -> Vec<String> {
        let removed = Self::evict_locked(s);
        let _ = self.save_locked(s);
        self.remove_images(removed)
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
        write_synced(&tmp, &sealed)?;
        fs::rename(&tmp, &path)?;
        self.keep_choices(state);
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
mod tests;
