// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The clipboard between this PC and paired phones
//! (docs/protocol/clipboard.md): what the user copies (text or an image)
//! goes to connected phones (unless turned off in Settings), "Send
//! clipboard" sends it on demand, and what a phone sends lands on the
//! Windows clipboard.

use crate::i18n::tr;
use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use data_encoding::BASE64;
use nectarlink_core::{
    CLIP_MAX_IMAGE_BYTES, ClipKind, ClipSuggestion, ClipboardItemKind, Copied, DeviceId, Error, FeatureState,
    LinkState, Node, NodeEvent,
};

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

/// Small PNG previews of history images as data URLs, by entry ID. Made
/// off the UI thread and kept only in memory, so nothing decrypted is
/// written to disk.
static THUMBS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
static MAKING_THUMBS: AtomicBool = AtomicBool::new(false);
/// A preview was asked for while one was being made: the worker refreshes when
/// it's done, so it's asked for again.
static THUMBS_ASKED: AtomicBool = AtomicBool::new(false);
/// Images whose preview couldn't be made this session: not tried again (#730).
/// Kept apart from the previews, which forget images that leave the history,
/// while the Timeline can still point at one.
static NO_THUMB: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);

fn no_thumb<T>(f: impl FnOnce(&mut std::collections::HashSet<String>) -> T) -> T {
    f(NO_THUMB.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default))
}
/// The longest side of a preview, in pixels (the sheet shows them at most
/// 180 × 80, so this stays sharp at 150% scaling).
const THUMB_SIZE: u32 = 240;

fn thumbs<T>(f: impl FnOnce(&mut HashMap<String, String>) -> T) -> T {
    f(THUMBS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// Returns the cached scaled PNG data URL for a clipboard history image ID, or
/// schedules background generation if not yet cached.
pub fn thumb_for_clip(id: &str) -> Option<String> {
    if !HISTORY_ENABLED.load(Ordering::Relaxed) {
        return None;
    }
    let cached = thumbs(|t| t.get(id).cloned());
    if let Some(url) = cached {
        return (!url.is_empty()).then_some(url);
    }
    if no_thumb(|n| n.contains(id)) {
        return None;
    }
    if let Some(node) = core_host::node() {
        make_thumbs(node, vec![id.to_owned()]);
    }
    None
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
    core_host::host().hub.changed(Changes::CLIPBOARD);
}

/// The encrypted local clipboard history for QML's `ClipboardHistory`
/// model, newest first, each clip with its image preview (a PNG data URL,
/// or empty while it's made or when it can't be). Cheap enough for the UI
/// thread: previews come from memory, and missing ones are made in the
/// background (which refreshes the list).
pub fn history_items() -> Vec<(nectarlink_core::ClipboardHistoryEntry, String)> {
    if !HISTORY_ENABLED.load(Ordering::Relaxed) {
        thumbs(HashMap::clear);
        return Vec::new();
    }
    let Some(node) = core_host::node() else {
        return Vec::new();
    };
    let entries = node.clipboard_history(None);
    let (urls, missing) = thumbs(|t| {
        t.retain(|id, _| entries.iter().any(|e| &e.id == id));
        let missing: Vec<String> = entries
            .iter()
            .filter(|e| e.kind == ClipboardItemKind::Image && !t.contains_key(&e.id))
            .filter(|e| !no_thumb(|n| n.contains(&e.id)))
            .map(|e| e.id.clone())
            .collect();
        let urls: Vec<String> = entries.iter().map(|e| t.get(&e.id).cloned().unwrap_or_default()).collect();
        (urls, missing)
    });
    if !missing.is_empty() {
        make_thumbs(node, missing);
    }
    entries.into_iter().zip(urls).collect()
}

/// Decrypts and shrinks the given history images on a worker thread, then
/// refreshes the list. An image that can't be read gets an empty preview
/// (the sheet shows a plain image tile) so it isn't retried every refresh.
fn make_thumbs(node: Node, ids: Vec<String>) {
    if MAKING_THUMBS.swap(true, Ordering::AcqRel) {
        // The running worker refreshes the list when it's done, which asks again.
        THUMBS_ASKED.store(true, Ordering::Release);
        return;
    }
    let spawned = nectarlink_core::threads::spawn("clipboard-thumbs", move || {
        let mut made = false;
        for id in ids {
            let url = node
                .clipboard_history_image(&id)
                .and_then(|(_, bytes)| crate::platform::image::decode(&bytes).ok())
                .and_then(|bitmap| {
                    crate::platform::image::encode_png(&crate::platform::image::scale_to(&bitmap, THUMB_SIZE))
                        .ok()
                })
                .map(|png| format!("data:image/png;base64,{}", BASE64.encode(&png)))
                .unwrap_or_default();
            if url.is_empty() {
                no_thumb(|n| n.insert(id.clone()));
            } else {
                made = true;
            }
            thumbs(|t| t.insert(id, url));
        }
        MAKING_THUMBS.store(false, Ordering::Release);
        // Only when there's a new preview to show: refreshing after one that
        // couldn't be made asked for it again, over and over (#730).
        if made || THUMBS_ASKED.swap(false, Ordering::AcqRel) {
            core_host::host().hub.changed(Changes::CLIPBOARD | Changes::TIMELINE);
        }
    });
    if spawned.is_none() {
        // The next refresh asks again.
        MAKING_THUMBS.store(false, Ordering::Release);
    }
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
    let previous = if is_live {
        crate::paste::resolve_previous_clip(clipboard::sequence_number(), || None)
    } else {
        crate::paste::resolve_previous_clip(clipboard::sequence_number(), clipboard::snapshot_for_restore)
    };
    if !is_live {
        let Some(node) = core_host::node() else { return "" };
        if let Err(e) = node.copy_clipboard_history(id) {
            show_message(describe(&e));
            return "";
        }
    }
    let copied_mark = clipboard::sequence_number();
    // What was copied, so the paste can tell it's still there if something
    // touches the clipboard first (text only).
    let copied = clipboard::snapshot_for_restore();
    if crate::paste::spawn_shelf_paste(true, previous, copied_mark, copied) {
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
        let _ = node.pin_clipboard_history(id, pinned);
    }
}

pub fn move_pinned_history_item(id: &str, before_id: Option<&str>) {
    let Some(node) = core_host::node() else { return };
    if let Err(error) = node.move_pinned_clipboard_history(id, before_id) {
        show_message(describe(&error));
    }
}

pub fn edit_history_text(id: &str, text: &str) {
    let Some(node) = core_host::node() else { return };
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
    if let Err(error) = node.clear_clipboard_history_since(Some(cutoff)) {
        show_message(describe(&error));
    }
}

pub fn delete_history_item(id: &str) {
    let Some(node) = core_host::node() else { return };
    match node.delete_clipboard_history(id) {
        Ok(()) | Err(Error::NotFound) => {}
        Err(e) => {
            tracing::warn!(error = %e, "can't delete a clip");
            show_message(tr!("Clipboard", "That clip couldn't be deleted. Try again."));
        }
    }
}

pub fn clear_history() {
    crate::drag_files::clean_up();
    if let Some(node) = core_host::node() {
        if let Err(error) = node.clear_clipboard_history() {
            show_message(describe(&error));
        }
        // One that couldn't be read starts afresh, and may not know what's chosen here.
        apply_history_setting(&node);
    }
}

/// Clears clipboard history but keeps pinned clips: what every Clear history
/// does (Home, the Shelf, Settings). Pins go only when the Shelf's Clear all
/// history is told to remove them too (#1303).
pub fn clear_unpinned_history() {
    crate::drag_files::clean_up();
    if let Some(node) = core_host::node()
        && let Err(error) = node.clear_recent_clipboard_history()
    {
        show_message(describe(&error));
    }
}

/// Starts watching the clipboard.
pub fn start() {
    // Windows and the Mac read a copy only when it will be sent (#688). On Linux one that
    // won't be isn't taken for sent, so it goes when it's copied again.
    clipboard::set_wanted(|| {
        AUTO_SEND.load(Ordering::Relaxed) && core_host::try_host().is_some() && !receivers().is_empty()
    });
    clipboard::start(on_copy);
}

/// Connected phones and PCs (#432) that take this PC's clipboard (capable
/// and allowed). A PC never sends back what it got from one: it ignores
/// clipboard changes it made itself, and the core knows a picture that another
/// app put there again (#1765).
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
        let copied = node.copied(true, true);
        core_host::spawn(async move {
            for device in devices {
                if let Err(e) = node.send_copied_private(device, text.clone(), copied).await {
                    tracing::debug!(device = %device.short(), error = %e, "private clip not sent");
                }
            }
        });
        return;
    }
    // Timed incognito that's over doesn't keep this copy out (#1611).
    crate::bridge::clipboard_overlays::end_incognito_if_due(&node);
    // Here, on the watcher's thread: a large image is ready to go only after a text that was
    // copied later.
    let copied = node.copied(node.clipboard_history_policy().0, no_history);
    core_host::spawn(async move {
        let Some(content) = Content::from_clip(clip).await else { return };
        for (device, content) in one_each(devices, content) {
            // Automatic: nothing to tell the user if a phone can't take it.
            if let Err(e) = content.send_copied(&node, device, copied).await {
                tracing::debug!(device = %device.short(), error = %e, "clipboard not sent");
            }
        }
    });
}

/// Pairs each device with its own copy of `value`: earlier devices get clones,
/// made one at a time as the loop reaches them, and the last gets `value`
/// itself, so a single recipient never copies a large image.
fn one_each<D, T: Clone>(devices: Vec<D>, value: T) -> impl Iterator<Item = (D, T)> {
    let last = devices.len().saturating_sub(1);
    let mut value = Some(value);
    devices.into_iter().enumerate().filter_map(move |(i, device)| {
        let copy = if i == last { value.take() } else { value.clone() };
        copy.map(|copy| (device, copy))
    })
}

/// What goes to a phone.
#[derive(Clone)]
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

    /// Sends it to `device` because it was copied.
    async fn send_copied(self, node: &Node, device: DeviceId, copied: Copied) -> Result<(), Error> {
        match self {
            Content::Text { text, html, rtf } => node.send_copied_text(device, text, html, rtf, copied).await,
            Content::Png(png) if png.len() as u64 > CLIP_MAX_IMAGE_BYTES => Err(Error::TooLarge),
            Content::Png(png) => node.send_copied_image(device, "image/png".to_owned(), png, copied).await,
        }
    }

    /// Sends it to `device` because the user asked for it.
    async fn send(
        self,
        node: &Node,
        device: DeviceId,
        skip_history: bool,
        no_history: bool,
    ) -> Result<(), Error> {
        match self {
            Content::Text { text, html, rtf } => {
                node.send_clipboard_rich_with_options(device, text, html, rtf, skip_history, no_history).await
            }
            Content::Png(png) if png.len() as u64 > CLIP_MAX_IMAGE_BYTES => Err(Error::TooLarge),
            Content::Png(png) => {
                let mime = "image/png".to_owned();
                node.send_clipboard_image_with_options(device, mime, png, skip_history, no_history).await
            }
        }
    }
}

/// Why a copied picture can't be sent.
pub fn unreadable_image() -> String {
    tr!("Clipboard", "That image can't be read.")
}

/// "Send clipboard": sends what's copied to one device, and says how it went.
pub fn send_now(device: DeviceId) {
    let Some(node) = core_host::node() else { return };
    let (name, is_online) = core_host::host().hub.read(|s| {
        let name = s.name_of(&device).unwrap_or_else(|| tr!("App", "your phone"));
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
    // Timed incognito that's over doesn't keep this copy out (#1611).
    crate::bridge::clipboard_overlays::end_incognito_if_due(&node);
    let skip_history = node.clipboard_history_policy().0;
    core_host::spawn(async move {
        let Some(content) = Content::from_clip(clip).await else {
            return show_message(unreadable_image());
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
    let name = core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_else(|| tr!("App", "your phone"));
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
    crate::transfers::while_opening_on_linux(move || run_suggestion(device, &suggestion));
}

fn run_suggestion(device: DeviceId, suggestion: &ClipSuggestion) {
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
    use super::*;

    #[test]
    fn history_is_empty_without_a_node() {
        assert!(history_items().is_empty());
    }

    // An image sent to several devices is copied for each one but the last,
    // which gets the original buffer; every device gets the same bytes.
    #[test]
    fn the_last_device_gets_the_original_buffer() {
        let png: Vec<u8> = (0..=255).cycle().take(64 * 1024).collect();
        let (bytes, original) = (png.clone(), png.as_ptr());
        let sent: Vec<(u8, Vec<u8>)> = one_each(vec![1, 2, 3], png).collect();
        assert_eq!(sent.iter().map(|(device, _)| *device).collect::<Vec<_>>(), [1, 2, 3]);
        assert!(sent.iter().all(|(_, copy)| *copy == bytes));
        assert_ne!(sent[0].1.as_ptr(), original);
        assert_ne!(sent[1].1.as_ptr(), original);
        assert_eq!(sent[2].1.as_ptr(), original);

        let png = bytes.clone();
        let original = png.as_ptr();
        let sent: Vec<(u8, Vec<u8>)> = one_each(vec![7], png).collect();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.as_ptr(), original);
        assert_eq!(sent[0].1, bytes);

        assert_eq!(one_each(Vec::<u8>::new(), bytes).count(), 0);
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
