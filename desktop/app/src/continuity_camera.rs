// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Continuity Camera coordinator for Windows: initiates "Take photo with phone"
//! and "Scan document with phone" from the tray menu, global hotkeys, or the
//! NectarLink UI, remembers the external foreground window (`HWND`) that was
//! active when the request started, places the captured image onto the Windows
//! clipboard on arrival, and either restores focus + synthesizes `Ctrl+V` into
//! the original target window or prompts the user if that window was closed.

use crate::i18n::tr;
use std::{
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use nectarlink_core::{CameraCaptureMode, DeviceId, Error, LinkState, NodeEvent};

use crate::{core_host, state::Changes};

static REQUEST_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
struct ActiveRequest {
    request_id: String,
    device: DeviceId,
    device_name: String,
    mode: CameraCaptureMode,
    target_hwnd: Option<isize>,
    target_title: String,
    queued_offline: bool,
}

#[derive(Debug, Clone)]
struct PendingPastePrompt {
    title: String,
    body: String,
}

#[derive(Debug, Default)]
struct ContinuityState {
    active: Option<ActiveRequest>,
    prompt: Option<PendingPastePrompt>,
}

static STATE: Mutex<ContinuityState> = Mutex::new(ContinuityState { active: None, prompt: None });

/// Snapshot of Continuity Camera state exposed to QML via `AppController`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContinuityView {
    pub busy: bool,
    pub status: String,
    pub paste_prompt_visible: bool,
    pub paste_prompt_title: String,
    pub paste_prompt_body: String,
}

/// Pure decision for what to do after placing a captured image on the clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
enum DeliveryDecision {
    /// The remembered target window is still alive and visible: focus it and paste.
    AutoPaste { hwnd: isize, toast: String },
    /// A target window was remembered when the request started, but is no longer
    /// alive/visible when the capture arrived. Do not blindly paste elsewhere;
    /// ask the user in NectarLink.
    PromptMissingTarget { title: String, body: String },
    /// No external target window was remembered when the request started.
    ClipboardOnly { toast: String },
}

fn decide_delivery_action(
    mode: CameraCaptureMode,
    device_name: &str,
    target: Option<(isize, &str)>,
    target_still_alive: bool,
) -> DeliveryDecision {
    // Whole sentences for each kind of picture, so a language can order the
    // words its own way.
    let scan = matches!(mode, CameraCaptureMode::Scan);
    if let Some((hwnd, raw_title)) = target
        && hwnd != 0
    {
        let trimmed = raw_title.trim();
        let target_name = if trimmed.is_empty() {
            tr!("ContinuityCamera", "your previous window")
        } else {
            trimmed.to_owned()
        };
        if target_still_alive {
            let toast = if scan {
                tr!("ContinuityCamera", "Scanned document from %1 pasted into %2", device_name, target_name)
            } else {
                tr!("ContinuityCamera", "Photo from %1 pasted into %2", device_name, target_name)
            };
            return DeliveryDecision::AutoPaste { hwnd, toast };
        }
        let (title, body) = if scan {
            (
                tr!("ContinuityCamera", "Scanned document ready on clipboard"),
                tr!(
                    "ContinuityCamera",
                    "\"%1\" is no longer open, so NectarLink didn't paste automatically. Switch to the window where you want your scanned document from %2 and click Paste into active window, or press %3 anywhere.",
                    target_name,
                    device_name,
                    PASTE_KEYS
                ),
            )
        } else {
            (
                tr!("ContinuityCamera", "Photo ready on clipboard"),
                tr!(
                    "ContinuityCamera",
                    "\"%1\" is no longer open, so NectarLink didn't paste automatically. Switch to the window where you want your photo from %2 and click Paste into active window, or press %3 anywhere.",
                    target_name,
                    device_name,
                    PASTE_KEYS
                ),
            )
        };
        return DeliveryDecision::PromptMissingTarget { title, body };
    }
    let toast = if scan {
        tr!("ContinuityCamera", "Scanned document from %1 copied to clipboard", device_name)
    } else {
        tr!("ContinuityCamera", "Photo from %1 copied to clipboard", device_name)
    };
    DeliveryDecision::ClipboardOnly { toast }
}

fn next_request_id() -> String {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let seq = REQUEST_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("cc-{ms}-{seq}")
}

fn notify_continuity() {
    core_host::host().hub.update(|_| Changes::CONTINUITY);
}

/// Returns a snapshot of the current Continuity Camera UI state.
pub fn view() -> ContinuityView {
    let guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let (busy, status) = match &guard.active {
        Some(active) if !active.queued_offline => {
            let status_str = match active.mode {
                CameraCaptureMode::Photo => {
                    tr!("ContinuityCamera", "Take a photo on %1…", active.device_name)
                }
                CameraCaptureMode::Scan => {
                    tr!("ContinuityCamera", "Scan a document on %1…", active.device_name)
                }
            };
            (true, status_str)
        }
        _ => (false, String::new()),
    };
    let (paste_prompt_visible, paste_prompt_title, paste_prompt_body) = if let Some(prompt) = &guard.prompt {
        (true, prompt.title.clone(), prompt.body.clone())
    } else {
        (false, String::new(), String::new())
    };
    ContinuityView { busy, status, paste_prompt_visible, paste_prompt_title, paste_prompt_body }
}

/// Starts a Continuity Camera capture (`"photo"` or `"scan"`) on the active
/// paired phone, remembering the current external foreground window.
pub fn start(mode_raw: &str) {
    start_for_index(0, mode_raw);
}

/// Starts a Continuity Camera capture preferring the paired device at
/// `preferred_index` if it is online, or the first online phone, or the
/// preferred offline paired phone (queueing a 2-minute expiring request).
pub fn start_for_index(preferred_index: usize, mode_raw: &str) {
    start_on(Pick::Preferred(preferred_index), mode_raw);
}

/// Starts a Continuity Camera capture on exactly `device` (queued while it's
/// offline), never another phone. `false` when it isn't paired or the core
/// isn't running.
pub fn start_for_device(device: DeviceId, mode_raw: &str) -> bool {
    core_host::node().is_some() && start_on(Pick::Exact(device), mode_raw)
}

/// Which phone a capture goes to.
#[derive(Debug, Clone, Copy)]
enum Pick {
    /// This one if it's online, else the first online one, else this one.
    Preferred(usize),
    /// This one only.
    Exact(DeviceId),
}

fn start_on(pick: Pick, mode_raw: &str) -> bool {
    let mode = CameraCaptureMode::parse(mode_raw).unwrap_or(CameraCaptureMode::Photo);

    let chosen = core_host::host().hub.read(|s| {
        match pick {
            Pick::Preferred(index) => {
                let shown = s.devices.get(index).map(|d| d.id);
                // Not an iPhone that can't yet, while another phone can.
                let can = |d: &crate::state::DeviceView| !s.rules_out(&d.id, "camera.continuity");
                crate::state::phone_to_use_for(&s.devices, shown, can)
                    .or_else(|| crate::state::phone_to_use(&s.devices, shown))
            }
            Pick::Exact(id) => s.devices.iter().find(|d| d.id == id),
        }
        .map(|d| {
            (
                d.id,
                s.name_of(&d.id).unwrap_or_else(|| d.info.name.clone()),
                matches!(d.link, LinkState::Online { .. }),
            )
        })
    });
    let Some((device_id, device_name, online)) = chosen else {
        if matches!(pick, Pick::Preferred(_)) {
            crate::bridge::app::show_message(tr!(
                "ContinuityCamera",
                "Pair your phone first to take a photo or scan a document."
            ));
        }
        return false;
    };
    let target = crate::platform::tray::snapshot_target_window();

    let request_id = next_request_id();
    let (target_hwnd, target_title) = match target {
        Some((hwnd, title)) => (Some(hwnd), title),
        None => (None, String::new()),
    };

    let previous = {
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        guard.prompt = None;
        guard.active.replace(ActiveRequest {
            request_id: request_id.clone(),
            device: device_id,
            device_name: device_name.clone(),
            mode,
            target_hwnd,
            target_title,
            queued_offline: !online,
        })
    };
    notify_continuity();

    if online {
        let open_msg = match mode {
            CameraCaptureMode::Photo => tr!("ContinuityCamera", "Opening camera on %1…", device_name),
            CameraCaptureMode::Scan => {
                tr!("ContinuityCamera", "Opening document scanner on %1…", device_name)
            }
        };
        crate::bridge::app::show_message(open_msg);
    }

    let Some(node) = core_host::node() else { return true };
    core_host::spawn(async move {
        if let Some(prev) = previous {
            let _ = node.cancel_camera_capture(prev.device, prev.request_id, Some("replaced".into())).await;
        }
        match node.request_camera_capture(device_id, request_id.clone(), mode).await {
            Ok(()) => {
                if !online {
                    let _ = crate::bridge::app::show_offline_queued_toast(device_id, None);
                }
            }
            Err(err) => {
                let should_report = {
                    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
                    if guard.active.as_ref().is_some_and(|a| a.request_id == request_id) {
                        guard.active = None;
                        true
                    } else {
                        false
                    }
                };
                if should_report {
                    notify_continuity();
                    let msg = match err {
                        Error::Denied => tr!(
                            "ContinuityCamera",
                            "Allow Photos access for %1 in Settings first.",
                            device_name
                        ),
                        Error::Unsupported => {
                            tr!(
                                "ContinuityCamera",
                                "%1 can't take photos for this PC yet. Update NectarLink on it.",
                                device_name
                            )
                        }
                        Error::Offline => tr!("ContinuityCamera", "%1 isn't connected.", device_name),
                        other => {
                            tracing::info!(error = %other, "can't open the phone's camera");
                            tr!("ContinuityCamera", "Couldn't open the camera on %1.", device_name)
                        }
                    };
                    crate::bridge::app::show_message(msg);
                }
            }
        }
    });
    true
}

/// Cancels an in-flight Continuity Camera request from the PC side.
pub fn cancel() {
    let active = {
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        guard.active.take()
    };
    let Some(active) = active else { return };
    notify_continuity();
    if let Some(node) = core_host::node() {
        core_host::spawn(async move {
            let _ =
                node.cancel_camera_capture(active.device, active.request_id, Some("cancelled".into())).await;
        });
    }
}

/// Confirms pasting the clipboard image when the original target window had closed.
pub fn confirm_paste() {
    {
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        guard.prompt = None;
    }
    notify_continuity();

    if let Some((hwnd, title)) = crate::platform::tray::snapshot_target_window() {
        paste_into(
            hwnd,
            if title.is_empty() {
                tr!("ContinuityCamera", "Pasted into the active window")
            } else {
                tr!("ContinuityCamera", "Pasted into %1", title)
            },
        );
    } else {
        crate::bridge::app::show_message(on_clipboard());
    }
}

/// Dismisses the missing-window paste confirmation prompt, keeping the image on the clipboard.
pub fn dismiss_paste() {
    {
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        guard.prompt = None;
    }
    notify_continuity();
}

/// What pastes on this computer.
const PASTE_KEYS: &str = if cfg!(target_os = "macos") { "Cmd+V" } else { "Ctrl+V" };

/// What to say when the picture is there to paste, but wasn't pasted.
fn on_clipboard() -> String {
    tr!("ContinuityCamera", "Image is on your clipboard. Press %1 in your target app.", PASTE_KEYS)
}

/// Pastes the picture into `hwnd`, and says `pasted` once that's done.
fn paste_into(hwnd: isize, pasted: String) {
    crate::paste::spawn_focus_and_paste(hwnd, move |done| {
        crate::bridge::app::show_message(if done { pasted } else { on_clipboard() });
    });
}

/// Handles Continuity Camera events from `nectarlink_core`.
pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::CameraCaptureReceived { device, request_id, mode, mime, data, .. } => {
            let matched = {
                let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
                if guard.active.as_ref().is_some_and(|a| a.request_id == *request_id || a.device == *device) {
                    guard.active.take()
                } else {
                    None
                }
            };

            let device_name = matched.as_ref().map(|a| a.device_name.clone()).unwrap_or_else(|| {
                core_host::host().hub.read(|s| s.name_of(device).unwrap_or_else(|| device.short()))
            });

            if let Err(e) = crate::platform::clipboard::write_image(mime, data) {
                tracing::warn!(error = %e, "can't copy continuity camera image to clipboard");
                notify_continuity();
                crate::bridge::app::show_message(tr!(
                    "ContinuityCamera",
                    "The picture couldn't be copied to the clipboard."
                ));
                return;
            }

            let target_ref =
                matched.as_ref().and_then(|a| a.target_hwnd.map(|hwnd| (hwnd, a.target_title.as_str())));
            let alive =
                target_ref.is_some_and(|(hwnd, _)| crate::platform::tray::is_window_alive_and_visible(hwnd));

            match decide_delivery_action(*mode, &device_name, target_ref, alive) {
                DeliveryDecision::AutoPaste { hwnd, toast } => {
                    {
                        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
                        guard.prompt = None;
                    }
                    notify_continuity();
                    paste_into(hwnd, toast);
                }
                DeliveryDecision::PromptMissingTarget { title, body } => {
                    {
                        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
                        guard.prompt = Some(PendingPastePrompt { title, body });
                    }
                    notify_continuity();
                    crate::bridge::app::request_activation();
                }
                DeliveryDecision::ClipboardOnly { toast } => {
                    {
                        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
                        guard.prompt = None;
                    }
                    notify_continuity();
                    crate::bridge::app::show_message(toast);
                }
            }
        }
        NodeEvent::CameraCaptureCancelled { device, request_id, reason } => {
            let removed = {
                let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
                if guard.active.as_ref().is_some_and(|a| {
                    a.request_id == *request_id || (request_id.is_empty() && a.device == *device)
                }) {
                    guard.active.take()
                } else {
                    None
                }
            };
            if let Some(active) = removed {
                notify_continuity();
                let msg = match reason.as_deref() {
                    Some("busy") => tr!("ContinuityCamera", "Camera is busy on %1.", active.device_name),
                    Some("permission_denied") => {
                        tr!("ContinuityCamera", "Camera permission was denied on %1.", active.device_name)
                    }
                    _ => tr!("ContinuityCamera", "Camera capture cancelled on %1.", active.device_name),
                };
                crate::bridge::app::show_message(msg);
            }
        }
        NodeEvent::LinkChanged { device, link } if !matches!(link, LinkState::Online { .. }) => {
            let cleared = {
                let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
                if guard.active.as_ref().is_some_and(|a| a.device == *device && !a.queued_offline) {
                    guard.active = None;
                    true
                } else {
                    false
                }
            };
            if cleared {
                notify_continuity();
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivery_decision_auto_pastes_when_target_window_is_alive() {
        let decision = decide_delivery_action(
            CameraCaptureMode::Photo,
            "Pixel 9",
            Some((0x1234, "Document.docx - Word")),
            true,
        );
        assert_eq!(
            decision,
            DeliveryDecision::AutoPaste {
                hwnd: 0x1234,
                toast: "Photo from Pixel 9 pasted into Document.docx - Word".into(),
            }
        );
    }

    #[test]
    fn delivery_decision_prompts_when_target_window_disappeared() {
        let decision = decide_delivery_action(
            CameraCaptureMode::Scan,
            "Pixel 9",
            Some((0x1234, "Notes - Notion")),
            false,
        );
        match decision {
            DeliveryDecision::PromptMissingTarget { title, body } => {
                assert_eq!(title, "Scanned document ready on clipboard");
                assert!(body.contains("Notes - Notion"));
                assert!(body.contains("no longer open"));
            }
            other => panic!("expected PromptMissingTarget, got {other:?}"),
        }
    }

    #[test]
    fn delivery_decision_copies_only_when_no_external_target_was_recorded() {
        let decision = decide_delivery_action(CameraCaptureMode::Photo, "Pixel 9", None, false);
        assert_eq!(
            decision,
            DeliveryDecision::ClipboardOnly { toast: "Photo from Pixel 9 copied to clipboard".into() }
        );
    }
}
