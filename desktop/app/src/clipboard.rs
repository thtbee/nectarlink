// SPDX-License-Identifier: GPL-3.0-or-later
//! The clipboard between this PC and paired phones
//! (docs/protocol/clipboard.md): what the user copies (text or an image)
//! goes to connected phones (unless turned off in Settings), "Send
//! clipboard" sends it on demand, and what a phone sends lands on the
//! Windows clipboard.

use crate::i18n::tr;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use nectarlink_core::{
    CLIP_MAX_IMAGE_BYTES, ClipKind, ClipSuggestion, ClipboardItemKind, DeviceId, Error, FeatureState,
    LinkState, Node, NodeEvent,
};
use serde_json::json;

use crate::{
    bridge::app::{describe, open_dialer, show_message, show_message_with_action},
    core_host,
    platform::clipboard::{self, Clip},
    state::Changes,
};

/// Toast group and action ID for smart clipboard context chips.
pub const TOAST_GROUP: &str = "clipboard";
pub const ACTION_CLIP_SUGGESTION: &str = "clip_action";

/// An app entry shown in Settings' clipboard exclusion editor (#1279).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcludedAppEntry {
    /// Executable file name (e.g. `"KeePassXC.exe"`), used for matching and storage.
    pub exe: String,
    /// Display name shown in the UI (e.g. `"KeePassXC"` or `"Google Chrome"`).
    pub name: String,
    /// `data:image/png;base64,...` icon if cheaply available, or empty.
    pub icon: String,
    /// Exclusion mode for listed apps: `"excluded"` or `"history_only"` (empty
    /// for running-app picker candidates).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub mode: String,
}

/// Fallback display name when no executable metadata is available: strips a
/// trailing `.exe` (case-insensitive) from `exe`.
pub fn display_name_from_exe(exe: &str) -> String {
    let trimmed = exe.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() > 4 && bytes[bytes.len() - 4..].eq_ignore_ascii_case(b".exe") {
        trimmed[..bytes.len() - 4].to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// The "Send what you copy to your phone" preference.
static AUTO_SEND: AtomicBool = AtomicBool::new(true);

/// The "Keep clipboard history" preference.
static HISTORY_ENABLED: AtomicBool = AtomicBool::new(true);

/// The "Move a copied item to the top" preference (#1293).
static MOVE_TO_TOP: AtomicBool = AtomicBool::new(true);

/// The "Keep trying to send to offline devices for" preference (#1300),
/// encoded via `OfflineClipboardExpiry::to_atomic`.
static OFFLINE_RETRY_MS: std::sync::atomic::AtomicI64 =
    std::sync::atomic::AtomicI64::new(nectarlink_core::OfflineClipboardExpiry::DEFAULT_MS);

/// The "Suggest actions for copied text" preference.
static SUGGEST_ACTIONS: AtomicBool = AtomicBool::new(true);

/// Most recent incoming clipboard context suggestion, kept only in memory so
/// Windows toast XML arguments never carry the copied text.
static LAST_SUGGESTION: Mutex<Option<(DeviceId, ClipSuggestion)>> = Mutex::new(None);

/// URL scheme prefix handled asynchronously off the UI thread by Qt's
/// `ClipThumbImageProvider` (`cpp/app_helpers.cpp`). Thumbnails live only in
/// RAM (bounded LRU cache) so nothing decrypted is ever written to disk.
pub const CLIP_THUMB_URL_PREFIX: &str = "image://clipthumb/";

/// Maximum Unicode scalar values sent per text clip in `history_json()` and
/// Shelf snapshots so 64–512 KiB clips never bloat JSON or QML layout.
pub const MAX_PREVIEW_CHARS: usize = 512;

/// Maximum Unicode scalar values in the pre-flattened single-line preview.
const MAX_SINGLE_LINE_CHARS: usize = 180;

/// Cached serialized `history_json()`, invalidated whenever clipboard history
/// changes so reopening the Shelf or re-reading the property never re-encodes.
static HISTORY_JSON_CACHE: Mutex<Option<String>> = Mutex::new(None);

/// Returns the `image://clipthumb/<id>` URL for a clipboard history image clip.
pub fn clip_thumb_url(id: &str) -> String {
    format!("{CLIP_THUMB_URL_PREFIX}{id}")
}

/// Invalidates the cached clipboard history JSON snapshot.
pub fn invalidate_history_cache() {
    *HISTORY_JSON_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Classifies a clip for Shelf filters (`"images"`, `"links"`, or `"text"`)
/// from the full text before preview truncation.
pub fn classify_clip_type(kind: ClipboardItemKind, text: &str) -> &'static str {
    if kind == ClipboardItemKind::Image {
        return "images";
    }
    let trimmed = text.trim();
    let rest = if trimmed.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) {
        trimmed.get(8..)
    } else if trimmed.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("http://")) {
        trimmed.get(7..)
    } else {
        None
    };
    match rest {
        Some(after) if !after.is_empty() && !trimmed.chars().any(char::is_whitespace) => "links",
        _ => "text",
    }
}

/// Truncates `text` to at most `max_chars` Unicode scalar values, returning
/// `(preview, was_truncated)`.
pub fn truncate_preview(text: &str, max_chars: usize) -> (String, bool) {
    match text.char_indices().nth(max_chars) {
        Some((idx, _)) => (text[..idx].to_owned(), true),
        None => (text.to_owned(), false),
    }
}

/// Collapses runs of whitespace/newlines into single spaces and stops after
/// `max_chars` Unicode scalar values so QML row titles never run regexes or
/// lay out multi-kilobyte strings.
pub fn single_line_preview(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    let mut pending_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if count > 0 {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            if count >= max_chars {
                break;
            }
            out.push(' ');
            count += 1;
            pending_space = false;
        }
        if count >= max_chars {
            break;
        }
        out.push(ch);
        count += 1;
    }
    out
}

/// Returns the lazy `image://clipthumb/<id>` URL for an image clip in history
/// without decrypting or decoding it on the UI thread.
pub fn thumb_for_clip(id: &str) -> Option<String> {
    if !HISTORY_ENABLED.load(Ordering::Relaxed) {
        return None;
    }
    let node = core_host::node()?;
    let entry = node.clipboard_history_entry(id)?;
    (entry.kind == ClipboardItemKind::Image).then(|| clip_thumb_url(id))
}

/// Returns the full, untruncated text of a saved clipboard history item by ID
/// (for editing, dragging out, or handing off long clips).
pub fn full_text(id: &str) -> String {
    if !HISTORY_ENABLED.load(Ordering::Relaxed) || id.is_empty() {
        return String::new();
    }
    core_host::node()
        .and_then(|node| node.clipboard_history_entry(id))
        .map(|entry| entry.text)
        .unwrap_or_default()
}

fn read_clip_image_bytes(id: &str) -> Option<(String, Vec<u8>)> {
    if !HISTORY_ENABLED.load(Ordering::Relaxed) || id.is_empty() {
        return None;
    }
    core_host::node()?.clipboard_history_image(id)
}

/// Called from Qt's asynchronous `ClipThumbImageProvider` (off the UI thread)
/// to lazily decrypt a single visible clipboard history image on demand.
///
/// # Safety
/// `id` must point to `id_len` valid UTF-8 bytes for the duration of the call,
/// and `accept` (when present) must be safe to call with `ctx` and the image
/// byte slice for the duration of the call.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nectarlink_read_clip_image(
    id: *const u8,
    id_len: usize,
    ctx: *mut std::ffi::c_void,
    accept: Option<unsafe extern "C" fn(*mut std::ffi::c_void, *const u8, usize)>,
) {
    let Some(accept) = accept else { return };
    if id.is_null() || id_len == 0 || id_len > 256 {
        return;
    }
    // SAFETY: C++ passes a live UTF-8 slice of `id_len` bytes for this call.
    let id_bytes = unsafe { std::slice::from_raw_parts(id, id_len) };
    let Ok(clip_id) = std::str::from_utf8(id_bytes) else { return };
    if let Some((_, bytes)) = read_clip_image_bytes(clip_id) {
        // SAFETY: `ctx` and `accept` stay valid for the duration of this call.
        unsafe { accept(ctx, bytes.as_ptr(), bytes.len()) };
    }
}

pub fn set_auto_send(on: bool) {
    AUTO_SEND.store(on, Ordering::Relaxed);
}

pub fn set_suggest_actions(on: bool) {
    SUGGEST_ACTIONS.store(on, Ordering::Relaxed);
    if !on {
        *LAST_SUGGESTION.lock().unwrap_or_else(|e| e.into_inner()) = None;
        crate::platform::toast::remove_device(TOAST_GROUP);
    }
}

pub fn set_history_enabled(on: bool) {
    HISTORY_ENABLED.store(on, Ordering::Relaxed);
    invalidate_history_cache();
    if !on {
        crate::bridge::native::ffi::clear_clip_thumb_cache();
    }
    if let Some(node) = core_host::node() {
        let _ = node.set_clipboard_history_enabled(on);
    }
    core_host::host().hub.changed(Changes::CLIPBOARD);
}

pub fn set_move_to_top(on: bool) {
    MOVE_TO_TOP.store(on, Ordering::Relaxed);
    if let Some(node) = core_host::node() {
        let _ = node.set_clipboard_history_move_to_top(on);
    }
}

pub fn set_offline_retry(choice: &str) {
    let policy = crate::settings::offline_clipboard_expiry(choice);
    OFFLINE_RETRY_MS.store(policy.to_atomic(), Ordering::Relaxed);
    if let Some(node) = core_host::node() {
        let _ = node.set_offline_clipboard_expiry(policy);
    }
}

pub fn apply_history_setting(node: &Node) {
    let _ = node.set_clipboard_history_enabled(HISTORY_ENABLED.load(Ordering::Relaxed));
    let _ = node.set_clipboard_history_move_to_top(MOVE_TO_TOP.load(Ordering::Relaxed));
    let policy =
        nectarlink_core::OfflineClipboardExpiry::from_atomic(OFFLINE_RETRY_MS.load(Ordering::Relaxed));
    let _ = node.set_offline_clipboard_expiry(policy);
    invalidate_history_cache();
    core_host::host().hub.changed(Changes::CLIPBOARD);
}

/// Encrypted local clipboard history serialized as a JSON array for QML.
/// Cached in memory and invalidated on history changes; never embeds image
/// bytes (images reference `image://clipthumb/<id>`) and truncates long text
/// previews so JSON serialization and QML parsing stay small and fast.
pub fn history_json() -> String {
    if !HISTORY_ENABLED.load(Ordering::Relaxed) {
        invalidate_history_cache();
        crate::bridge::native::ffi::clear_clip_thumb_cache();
        return "[]".into();
    }
    if let Some(cached) = HISTORY_JSON_CACHE.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return cached;
    }
    let Some(node) = core_host::node() else {
        return "[]".into();
    };
    let json = history_json_from_entries(node.clipboard_history(None));
    *HISTORY_JSON_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(json.clone());
    json
}

/// Serializes clipboard history entries into the lightweight JSON array QML
/// reads (truncated text previews, pre-computed filter types, lazy image URLs).
pub fn history_json_from_entries(entries: Vec<nectarlink_core::ClipboardHistoryEntry>) -> String {
    let items: Vec<serde_json::Value> = entries.into_iter().map(history_item_json).collect();
    serde_json::Value::Array(items).to_string()
}

/// One clip of the history, as QML reads it.
fn history_item_json(entry: nectarlink_core::ClipboardHistoryEntry) -> serde_json::Value {
    let kind = match entry.kind {
        ClipboardItemKind::Text => "text",
        ClipboardItemKind::Image => "image",
    };
    let clip_type = classify_clip_type(entry.kind, &entry.text);
    let thumb_url =
        if entry.kind == ClipboardItemKind::Image { clip_thumb_url(&entry.id) } else { String::new() };
    let (text, truncated) = if entry.kind == ClipboardItemKind::Text {
        truncate_preview(&entry.text, MAX_PREVIEW_CHARS)
    } else {
        (String::new(), false)
    };
    let preview = if entry.kind == ClipboardItemKind::Text {
        single_line_preview(&text, MAX_SINGLE_LINE_CHARS)
    } else {
        String::new()
    };
    json!({
        "id": entry.id,
        "kind": kind,
        "clipType": clip_type,
        "text": text,
        "preview": preview,
        "truncated": truncated,
        "thumbUrl": thumb_url,
        "imageDataUrl": "",
        "deviceName": entry.device_name,
        "incoming": entry.incoming,
        "timestamp": entry.timestamp,
        "pinned": entry.pinned,
    })
}

pub fn copy_history_item(id: &str) -> bool {
    let Some(node) = core_host::node() else { return false };
    match node.copy_clipboard_history(id) {
        Ok(()) => {
            show_message(tr!("Clipboard", "Copied to clipboard"));
            true
        }
        Err(e) => {
            show_message(describe(&e));
            false
        }
    }
}

/// Copies a saved history item (or uses the current live clipboard when `id` is
/// empty) and pastes it into the previously active external window (#1414).
/// Returns `"pasted"` when synthetic paste was scheduled, `"copied"` when it
/// fell back to copy-only (e.g. Wayland, macOS without Accessibility, or no
/// target window), or `""` if copying failed.
pub fn paste_history_item(id: &str) -> &'static str {
    let is_live = id.trim().is_empty();
    let previous = if is_live { None } else { clipboard::snapshot_for_restore() };
    if !is_live {
        let Some(node) = core_host::node() else { return "" };
        if let Err(e) = node.copy_clipboard_history(id) {
            show_message(describe(&e));
            return "";
        }
    }
    let copied_mark = if previous.is_some() { clipboard::sequence_number() } else { None };
    if crate::paste::spawn_shelf_paste(true, previous, copied_mark) {
        "pasted"
    } else {
        if is_live {
            show_message(tr!("App", "Already on clipboard."));
        } else {
            show_message(tr!("Clipboard", "Copied to clipboard"));
        }
        "copied"
    }
}

pub fn pin_history_item(id: &str, pinned: bool) {
    if let Some(node) = core_host::node() {
        invalidate_history_cache();
        let _ = node.pin_clipboard_history(id, pinned);
    }
}

pub fn move_pinned_history_item(id: &str, before_id: Option<&str>) {
    let Some(node) = core_host::node() else { return };
    invalidate_history_cache();
    if let Err(error) = node.move_pinned_clipboard_history(id, before_id) {
        show_message(describe(&error));
    }
}

pub fn edit_history_text(id: &str, text: &str) {
    let Some(node) = core_host::node() else { return };
    invalidate_history_cache();
    if let Err(error) = node.edit_clipboard_history_text(id, text) {
        show_message(describe(&error));
    }
}

pub fn clear_history_range(minutes: i32) {
    let Some(node) = core_host::node() else { return };
    if minutes <= 0 {
        return;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64);
    let cutoff = now.saturating_sub(i64::from(minutes) * 60);
    invalidate_history_cache();
    crate::bridge::native::ffi::clear_clip_thumb_cache();
    if let Err(error) = node.clear_clipboard_history_since(Some(cutoff)) {
        show_message(describe(&error));
    }
}

pub fn delete_history_item(id: &str) {
    if let Some(node) = core_host::node() {
        invalidate_history_cache();
        crate::bridge::native::ffi::evict_clip_thumb_cache(id);
        let _ = node.delete_clipboard_history(id);
    }
}

pub fn clear_history() {
    if let Some(node) = core_host::node() {
        invalidate_history_cache();
        crate::bridge::native::ffi::clear_clip_thumb_cache();
        if let Err(error) = node.clear_clipboard_history() {
            show_message(describe(&error));
        }
    }
}

/// Clears clipboard history but keeps pinned clips: what every Clear history
/// does (Home, the Shelf, Settings). Pins go only when the Shelf's Clear all
/// history is told to remove them too (#1303).
pub fn clear_unpinned_history() {
    if let Some(node) = core_host::node() {
        invalidate_history_cache();
        crate::bridge::native::ffi::clear_clip_thumb_cache();
        if let Err(error) = node.clear_recent_clipboard_history() {
            show_message(describe(&error));
        }
    }
}

/// Starts watching the Windows clipboard.
pub fn start() {
    // Windows reads a copy only when it will be sent (#688).
    #[cfg(windows)]
    clipboard::set_wanted(|| {
        AUTO_SEND.load(Ordering::Relaxed) && core_host::try_host().is_some() && !receivers().is_empty()
    });
    clipboard::start(on_copy);
}

/// Connected phones and PCs (#432) that take this PC's clipboard (capable
/// and allowed). A PC never sends back what it got from one: it ignores
/// clipboard changes it made itself.
fn receivers() -> Vec<DeviceId> {
    core_host::host().hub.read(|s| {
        s.devices
            .iter()
            .filter(|d| matches!(d.link, LinkState::Online { .. }))
            .filter(|d| !d.clipboard_paused_away())
            .filter(|d| {
                s.matrices.get(&d.id).is_some_and(|m| {
                    m.state("clipboard.pc_to_phone") == Some(FeatureState::Available)
                        || m.state("pc.clipboard") == Some(FeatureState::Available)
                })
            })
            .map(|d| d.id)
            .collect()
    })
}

/// The user copied text or an image on this PC.
fn on_copy(clip: Clip, no_history: bool) {
    if !AUTO_SEND.load(Ordering::Relaxed) {
        return;
    }
    let Some(node) = core_host::node() else { return };
    let devices = receivers();
    if devices.is_empty() {
        return;
    }
    if matches!(clip, Clip::Excluded) {
        return;
    }
    if matches!(clip, Clip::Private) {
        let Some(text) = crate::settings::sync_passwords().then(clipboard::read_private_text).flatten()
        else {
            return;
        };
        core_host::spawn(async move {
            for device in devices {
                if let Err(e) = node.send_clipboard_private(device, text.clone()).await {
                    tracing::debug!(device = %device.short(), error = %e, "private clip not sent");
                }
            }
        });
        return;
    }
    let skip_history = node.clipboard_history_policy().0;
    core_host::spawn(async move {
        let Some(content) = Content::from_clip(clip).await else { return };
        for device in devices {
            // Automatic: nothing to tell the user if a phone can't take it.
            if let Err(e) = content.send(&node, device, skip_history, no_history).await {
                tracing::debug!(device = %device.short(), error = %e, "clipboard not sent");
            }
        }
    });
}

/// What goes to a phone.
enum Content {
    Text { text: String, html: Option<String>, rtf: Option<String> },
    Png(Vec<u8>),
}

impl Content {
    /// Text as is, an image as PNG (converted off the async threads).
    async fn from_clip(clip: Clip) -> Option<Content> {
        match clip {
            Clip::Text { text, html, rtf } => Some(Content::Text { text, html, rtf }),
            Clip::Image(image) => match tokio::task::spawn_blocking(move || image.to_png()).await {
                Ok(Ok(png)) => Some(Content::Png(png)),
                Ok(Err(reason)) => {
                    tracing::warn!(reason, "can't read the copied image");
                    None
                }
                Err(_) => None,
            },
            Clip::Private | Clip::Excluded | Clip::Empty => None,
        }
    }

    async fn send(
        &self,
        node: &Node,
        device: DeviceId,
        skip_history: bool,
        no_history: bool,
    ) -> Result<(), Error> {
        match self {
            Content::Text { text, html, rtf } => {
                node.send_clipboard_rich_with_options(
                    device,
                    text.clone(),
                    html.clone(),
                    rtf.clone(),
                    skip_history,
                    no_history,
                )
                .await
            }
            Content::Png(png) if png.len() as u64 > CLIP_MAX_IMAGE_BYTES => Err(Error::TooLarge),
            Content::Png(png) => {
                node.send_clipboard_image_with_options(
                    device,
                    "image/png".into(),
                    png.clone(),
                    skip_history,
                    no_history,
                )
                .await
            }
        }
    }
}

/// "Send clipboard": sends what's copied to one device, and says how it went.
pub fn send_now(device: DeviceId) {
    let Some(node) = core_host::node() else { return };
    let (name, is_online) = core_host::host().hub.read(|s| {
        let name = s.name_of(&device).unwrap_or_else(|| "the phone".into());
        let online = s.device(&device).is_some_and(|d| matches!(d.link, LinkState::Online { .. }));
        (name, online)
    });
    let (clip, no_history) = clipboard::read_for_sync();
    let image = matches!(clip, Clip::Image(_));
    match clip {
        Clip::Excluded => {
            return show_message(tr!(
                "Clipboard",
                "What you copied came from an excluded app, so it wasn't sent."
            ));
        }
        Clip::Private => {
            let Some(text) = crate::settings::sync_passwords().then(clipboard::read_private_text).flatten()
            else {
                return show_message(tr!(
                    "Clipboard",
                    "What you copied is marked private by its app, so it wasn't sent."
                ));
            };
            core_host::spawn(async move {
                match node.send_clipboard_private(device, text).await {
                    Ok(()) => show_message(tr!("Clipboard", "Sent to %1.", name)),
                    Err(Error::Denied) => {
                        show_message(tr!("Clipboard", "The clipboard is turned off for %1.", name))
                    }
                    Err(e) => show_message(describe(&e)),
                }
            });
            return;
        }
        Clip::Empty => {
            if let Some(files) = clipboard::read_files() {
                crate::transfers::send(device, files);
                if is_online {
                    show_message(tr!("Clipboard", "Sending copied files to %1…", name));
                }
                return;
            }
            return show_message(tr!("Clipboard", "There's no text, image, or file on the clipboard."));
        }
        Clip::Text { .. } | Clip::Image(_) => {}
    }
    let skip_history = node.clipboard_history_policy().0;
    core_host::spawn(async move {
        let Some(content) = Content::from_clip(clip).await else {
            return show_message(tr!("Clipboard", "That image can't be read."));
        };
        match content.send(&node, device, skip_history, no_history).await {
            Ok(()) => {
                if !crate::bridge::app::show_offline_queued_toast(device, None) {
                    show_message(tr!("Clipboard", "Sent to %1.", name));
                }
            }
            Err(Error::TooLarge) if image => {
                show_message(tr!("Clipboard", "That image is too large to send."))
            }
            Err(Error::TooLarge) => show_message(tr!("Clipboard", "That's too much text to send at once.")),
            Err(Error::Unsupported) if image => {
                show_message(tr!("Clipboard", "Update NectarLink on %1 to send it images.", name))
            }
            Err(Error::Denied) => show_message(tr!("Clipboard", "The clipboard is turned off for %1.", name)),
            Err(e) => show_message(describe(&e)),
        }
    });
}

/// Sends a saved clipboard history item to `device`, queueing if offline.
pub fn send_history_item(device: DeviceId, id: &str) {
    let Some(node) = core_host::node() else { return };
    let id = id.to_owned();
    let name = core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_else(|| "the phone".into());
    core_host::spawn(async move {
        match node.resend_clipboard_history(device, &id).await {
            Ok(()) => {
                if !crate::bridge::app::show_offline_queued_toast(device, None) {
                    show_message(tr!("Clipboard", "Sent to %1.", name));
                }
            }
            Err(Error::NotFound) => {
                show_message(tr!("Clipboard", "That clip is no longer in clipboard history."))
            }
            Err(e) => show_message(describe(&e)),
        }
    });
}

/// Places received file paths onto the Windows clipboard (`CF_HDROP`) when
/// `clipboard_auto_copy_received_files` is enabled, so the user can immediately
/// press `Ctrl+V` in File Explorer or any desktop app to paste them.
pub fn copy_received_files_to_clipboard(paths: &[std::path::PathBuf]) -> bool {
    if paths.is_empty() || !crate::settings::clipboard_auto_copy_received_files() {
        return false;
    }
    clipboard::write_files(paths)
}

/// Feedback for clipboard events.
pub fn on_event(event: &NodeEvent) {
    if let NodeEvent::ClipboardReceived { device } = event {
        let name =
            core_host::host().hub.read(|s| s.name_of(device)).unwrap_or_else(|| tr!("App", "your phone"));
        let suggestion = if SUGGEST_ACTIONS.load(Ordering::Relaxed) {
            core_host::node()
                .and_then(|node| node.last_clip_suggestion())
                .filter(|(sug_dev, _)| sug_dev == device)
                .map(|(_, sug)| sug)
        } else {
            None
        };
        if let Some(suggestion) = suggestion {
            let label = suggestion.action_label();
            *LAST_SUGGESTION.lock().unwrap_or_else(|e| e.into_inner()) = Some((*device, suggestion));
            show_message_with_action(tr!("Clipboard", "Copied from %1.", name), label);
            crate::platform::toast::show(crate::platform::toast::Toast {
                device: TOAST_GROUP.into(),
                key: "clip_suggestion".into(),
                title: tr!("Clipboard", "Copied from %1", name),
                body: String::new(),
                attribution: String::new(),
                icon: None,
                image: None,
                actions: vec![(ACTION_CLIP_SUGGESTION.into(), label.into())],
                reply: None,
                silent: true,
                progress: None,
                call: false,
                persistent: false,
            });
        } else {
            *LAST_SUGGESTION.lock().unwrap_or_else(|e| e.into_inner()) = None;
            show_message(tr!("Clipboard", "Copied from %1.", name));
        }
    }
}

/// Runs the action for the most recently offered clipboard suggestion (from
/// the in-app toast chip or the Windows toast action button).
pub fn run_last_suggestion() {
    let Some((device, suggestion)) = LAST_SUGGESTION.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return;
    };
    crate::platform::toast::remove(TOAST_GROUP, "clip_suggestion");
    let result = match suggestion.kind {
        ClipKind::WebLink => crate::platform::shell::open_url(&suggestion.target),
        ClipKind::StreetAddress => crate::platform::shell::open_maps(&suggestion.target),
        ClipKind::PhoneNumber => {
            open_dialer(Some(device), &suggestion.target);
            Ok(())
        }
        ClipKind::TrackingNumber => {
            crate::platform::shell::open_url(&nectarlink_core::tracking_search_url(&suggestion.target))
        }
        ClipKind::Email => crate::platform::shell::open_mailto(&suggestion.target),
    };
    if let Err(e) = result {
        tracing::debug!(kind = ?suggestion.kind, error = %e, "clipboard suggestion action failed");
    }
}

#[cfg(test)]
mod tests {
    use nectarlink_core::ClipboardHistoryEntry;

    use super::*;

    fn entry(
        id: &str,
        kind: ClipboardItemKind,
        text: &str,
        incoming: bool,
        pinned: bool,
    ) -> ClipboardHistoryEntry {
        ClipboardHistoryEntry {
            id: id.into(),
            kind,
            text: text.into(),
            mime: (kind == ClipboardItemKind::Image).then(|| "image/png".into()),
            device_name: "Pixel 9".into(),
            device_id: None,
            incoming,
            timestamp: 1_700_000_000,
            pinned,
        }
    }

    // What Home's clipboard card and the history sheet read from
    // AppController.clipboardHistory: field names and types stay put, while
    // images reference `image://clipthumb/<id>` instead of inline base64.
    #[test]
    fn history_items_keep_the_shape_qml_reads() {
        assert_eq!(
            history_item_json(entry("c1", ClipboardItemKind::Text, "hello\n  world", true, true)),
            json!({
                "id": "c1",
                "kind": "text",
                "clipType": "text",
                "text": "hello\n  world",
                "preview": "hello world",
                "truncated": false,
                "thumbUrl": "",
                "imageDataUrl": "",
                "deviceName": "Pixel 9",
                "incoming": true,
                "timestamp": 1_700_000_000,
                "pinned": true,
            })
        );
        assert_eq!(
            history_item_json(entry("c2", ClipboardItemKind::Image, "", false, false)),
            json!({
                "id": "c2",
                "kind": "image",
                "clipType": "images",
                "text": "",
                "preview": "",
                "truncated": false,
                "thumbUrl": "image://clipthumb/c2",
                "imageDataUrl": "",
                "deviceName": "Pixel 9",
                "incoming": false,
                "timestamp": 1_700_000_000,
                "pinned": false,
            })
        );
    }

    #[test]
    fn history_json_for_500_mixed_clips_has_no_image_bytes_and_stays_bounded() {
        let mut entries = Vec::with_capacity(500);
        for i in 0..500usize {
            let e = match i % 5 {
                0 => entry(&format!("clip_{i:04}"), ClipboardItemKind::Image, "", i % 2 == 0, i < 10),
                1 => {
                    // 64 KiB long text clip (100 of these = 6.4 MiB raw text).
                    let long_text = format!("Long clip #{i}\n{}", "x".repeat(65_536));
                    entry(&format!("clip_{i:04}"), ClipboardItemKind::Text, &long_text, true, false)
                }
                2 => {
                    // Long URL (> MAX_PREVIEW_CHARS) must still classify as "links".
                    let url = format!("https://example.com/item/{i}?q={}", "a".repeat(MAX_PREVIEW_CHARS));
                    entry(&format!("clip_{i:04}"), ClipboardItemKind::Text, &url, false, false)
                }
                _ => entry(
                    &format!("clip_{i:04}"),
                    ClipboardItemKind::Text,
                    &format!("Short note #{i}"),
                    true,
                    false,
                ),
            };
            entries.push(e);
        }

        let start = std::time::Instant::now();
        let json = history_json_from_entries(entries);
        let elapsed = start.elapsed();

        assert!(!json.contains("data:image/"), "clipboardHistory JSON must never inline base64 image data");
        assert!(
            json.len() < 400 * 1024,
            "500 mixed clips serialized to {} bytes (expected < 400 KiB); elapsed={elapsed:?}",
            json.len()
        );

        let parsed: Vec<serde_json::Value> = serde_json::from_str(&json).expect("valid JSON array");
        assert_eq!(parsed.len(), 500);
        assert_eq!(parsed[0]["thumbUrl"], "image://clipthumb/clip_0000");
        assert_eq!(parsed[0]["imageDataUrl"], "");
        assert_eq!(parsed[0]["clipType"], "images");
        assert_eq!(parsed[1]["truncated"], true);
        assert!(parsed[1]["text"].as_str().unwrap().chars().count() <= MAX_PREVIEW_CHARS);
        assert!(parsed[1]["preview"].as_str().unwrap().chars().count() <= MAX_SINGLE_LINE_CHARS);
        assert_eq!(parsed[2]["clipType"], "links");
        assert_eq!(parsed[2]["truncated"], true);
    }

    #[test]
    fn history_is_an_empty_list_without_a_node() {
        assert_eq!(history_json(), "[]");
    }

    #[test]
    fn display_name_strips_exe_and_handles_unicode() {
        assert_eq!(display_name_from_exe("KeePassXC.exe"), "KeePassXC");
        assert_eq!(display_name_from_exe("NOTEPAD.EXE"), "NOTEPAD");
        assert_eq!(display_name_from_exe(".exe"), ".exe");
        assert_eq!(display_name_from_exe("アプリ.exe"), "アプリ");
        assert_eq!(display_name_from_exe("アプリa"), "アプリa");
    }
}
