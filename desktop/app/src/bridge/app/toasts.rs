// SPDX-License-Identifier: GPL-3.0-or-later
//! The app's toasts, with the action chip the last one offers.

use super::*;

#[derive(Debug, Clone)]
pub(super) enum ToastAction {
    ClipSuggestion,
    UndoQueuedSend { device: DeviceId, item_id: Option<String> },
}

pub(super) static LAST_TOAST_ACTION: OnceLock<Mutex<Option<ToastAction>>> = OnceLock::new();

pub(super) fn set_last_toast_action(action: Option<ToastAction>) {
    *LAST_TOAST_ACTION.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()) = action;
}

/// Shows a short message in the app (from any thread).
pub(crate) fn show_message(message: impl Into<String>) {
    let message = message.into();
    set_last_toast_action(None);
    if let Some(qt) = controller() {
        let _ = qt.queue(move |object| object.toast(QString::from(&message)));
    }
}

/// Shows a short message in the app (from any thread) for a toast of
/// another singleton, leaving the last toast's action chip as it is.
pub(crate) fn emit_toast(message: impl Into<String>) {
    let message = message.into();
    if let Some(qt) = controller() {
        let _ = qt.queue(move |object| object.toast(QString::from(&message)));
    }
}

/// Shows a short message with a context action chip in the app (from any thread).
pub(crate) fn show_message_with_action(message: impl Into<String>, action_label: impl Into<String>) {
    let message = message.into();
    let action_label = action_label.into();
    set_last_toast_action(Some(ToastAction::ClipSuggestion));
    if let Some(qt) = controller() {
        let _ = qt.queue(move |object| {
            object.toast_with_action(QString::from(&message), QString::from(&action_label));
        });
    }
}

/// When `device` is currently offline, shows `"{device_name} is offline. Will send when it's back."`
/// with an `"Undo"` button that cancels the queued item, and returns `true`.
/// Returns `false` if `device` is currently online.
pub(crate) fn show_offline_queued_toast(device: DeviceId, item_id: Option<String>) -> bool {
    let (online, device_name) = core_host::host().hub.read(|s| {
        let online = s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. }));
        let name = s.name_of(&device).unwrap_or_else(|| tr!("App", "Your phone"));
        (online, name)
    });
    // A LocalSend device isn't a paired one, so it's never in the list as
    // online, but a send to it goes out at once rather than waiting.
    let localsend = || core_host::node().is_some_and(|n| n.localsend_peers().iter().any(|p| p.id == device));
    if online || localsend() {
        return false;
    }
    let resolved_item_id = item_id.or_else(|| {
        core_host::node().and_then(|n| n.latest_queued_id_for_peer(device)).or_else(|| {
            core_host::host().hub.read(|s| {
                s.send_queue
                    .iter()
                    .rev()
                    .find(|i| {
                        i.peer == device
                            && matches!(
                                i.status,
                                nectarlink_core::QueueStatus::Waiting | nectarlink_core::QueueStatus::Sending
                            )
                    })
                    .map(|i| i.id.clone())
            })
        })
    });
    set_last_toast_action(Some(ToastAction::UndoQueuedSend { device, item_id: resolved_item_id }));
    let message = tr!("SendTo", "%1 is offline. Will send when it's back.", device_name);
    let undo = tr!("App", "Undo");
    if let Some(qt) = controller() {
        let _ = qt.queue(move |object| {
            object.toast_with_action(QString::from(&message), QString::from(&undo));
        });
    }
    true
}
