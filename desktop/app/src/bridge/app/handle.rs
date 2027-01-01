// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Reaching `AppController` from any thread: its handle, quitting, and the
//! page, device and dialer the main window shows.

use super::*;

/// The controller's thread handle, so other threads (second launch) can
/// reach it.
pub(super) static CONTROLLER: OnceLock<Mutex<Option<CxxQtThread<qobject::AppController>>>> = OnceLock::new();
pub(super) static QUIT_REQUESTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The main window's device (`current_device`), for the other singletons.
pub(super) static CURRENT_DEVICE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
/// The main window shows Settings (`current_page`), for what only runs then.
pub(super) static SETTINGS_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Nectar Island is hidden now (for the Command Palette).
pub(super) static ISLAND_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The row of the device the main window shows (any thread).
pub(crate) fn current_device() -> i32 {
    CURRENT_DEVICE.load(Ordering::Relaxed)
}

/// Whether the main window shows Settings now (any thread).
pub(crate) fn settings_page_shown() -> bool {
    SETTINGS_SHOWN.load(Ordering::Relaxed)
}

/// Whether Nectar Island is hidden now (any thread).
pub(crate) fn is_island_hidden() -> bool {
    ISLAND_HIDDEN.load(Ordering::Acquire)
}

/// Brings a hidden Nectar Island back (any thread, e.g. the Command Palette).
pub(crate) fn request_show_island() {
    if let Some(qt) = controller() {
        let _ = qt.queue(|object| object.island_show_requested());
    }
}

pub(super) fn controller() -> Option<CxxQtThread<qobject::AppController>> {
    CONTROLLER.get()?.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Quits the app (from any thread) without asking: for `--quit`, signals,
/// the updater and the quit sheet's own Quit.
pub fn request_quit() {
    QUIT_REQUESTED.store(true, Ordering::Release);
    if let Some(qt) = controller() {
        let _ = qt.queue(|object| object.quit_requested());
    }
}

/// Asks to quit (from any thread), as the user's Quit does everywhere: it
/// quits at once unless something live would stop, then the main window
/// asks first. Before the controller is up there's nothing to ask about.
pub fn ask_to_quit() {
    match controller() {
        Some(qt) => {
            if qt.queue(|object| object.quit_asked()).is_err() {
                request_quit();
            }
        }
        None => request_quit(),
    }
}

/// Whether [`request_quit`] has already been called (for example by a signal
/// arriving while the QML engine is still loading).
pub fn is_quit_requested() -> bool {
    QUIT_REQUESTED.load(Ordering::Acquire)
}

/// Asks the UI to show the main window (from any thread).
pub fn request_activation() {
    if let Some(qt) = controller() {
        let _ = qt.queue(|object| object.activate_requested());
    }
}

/// Shows the main window, or closes it to the tray when it's showing (from any
/// thread), as a tray click set to that does.
pub(crate) fn toggle_main_window() {
    if let Some(qt) = controller() {
        let _ = qt.queue(|object| object.toggle_main_requested());
    }
}

/// Opens a page of the main window (from any thread), as the rail would.
/// False while the main window isn't up yet.
pub(crate) fn show_page(page: &str) -> bool {
    let Some(qt) = controller() else { return false };
    let page = QString::from(page);
    qt.queue(move |mut object| object.as_mut().set_current_page(page)).is_ok()
}

/// Brings up a notification with its reply field ready (from any thread), as a desktop
/// widget's Reply does. Sending it is up to the user.
pub(crate) fn ask_for_reply(device: DeviceId, key: String) {
    // It can be inside its app's closed group.
    core_host::host().hub.update(|s| {
        let app = s
            .notifications
            .iter()
            .find(|n| n.device == device && n.notification.key == key)
            .map(|n| n.notification.app.clone());
        app.map_or(crate::state::Changes::NONE, |app| s.set_app_expanded(&app, true))
    });
    if let Some(qt) = controller() {
        let asked = QString::from(&format!("{device}|{key}"));
        let _ = qt.queue(move |mut object| {
            object.as_mut().set_reply_asked(asked);
            object.as_mut().set_current_page(QString::from("notifications"));
            object.activate_requested();
        });
    }
}

/// Brings up the Messages page for `device` (from any thread). The
/// conversation is opened by the caller.
pub(crate) fn show_messages(device: DeviceId) {
    if let Some(qt) = controller() {
        let _ = qt.queue(move |mut object| {
            if let Some(idx) = core_host::host().hub.read(|s| s.devices.iter().position(|d| d.id == device)) {
                object.as_mut().set_current_device(idx as i32);
            }
            object.as_mut().set_current_page(QString::from("messages"));
            object.activate_requested();
        });
    }
}

/// Brings up the Calls page for `device` (from any thread).
pub(crate) fn show_calls(device: DeviceId) {
    if let Some(qt) = controller() {
        let _ = qt.queue(move |mut object| {
            if let Some(idx) = core_host::host().hub.read(|s| s.devices.iter().position(|d| d.id == device)) {
                object.as_mut().set_current_device(idx as i32);
            }
            object.as_mut().set_current_page(QString::from("calls"));
            object.activate_requested();
        });
    }
}

/// Brings up the chat with `device` (from any thread).
pub(crate) fn show_chat(device: DeviceId) {
    if let Some(qt) = controller() {
        let _ = qt.queue(move |mut object| {
            if let Some(idx) = core_host::host().hub.read(|s| s.devices.iter().position(|d| d.id == device)) {
                object.as_mut().set_current_device(idx as i32);
            }
            object.as_mut().set_current_page(QString::from("chat"));
            object.activate_requested();
        });
    }
}

/// Brings up the adb page for `device` (from any thread).
pub(crate) fn show_adb(device: DeviceId) {
    if let Some(qt) = controller() {
        let _ = qt.queue(move |mut object| {
            if let Some(idx) = core_host::host().hub.read(|s| s.devices.iter().position(|d| d.id == device)) {
                object.as_mut().set_current_device(idx as i32);
            }
            object.as_mut().set_current_page(QString::from("adb"));
            object.activate_requested();
        });
    }
}

/// Pauses or resumes pop-ups for phone notifications (from any thread).
pub(crate) fn toggle_notifications_pause() {
    if let Some(qt) = controller() {
        let _ = qt.queue(|object| object.toggle_notifications_paused());
    }
}

/// Opens the Calls page dialer with `number` filled in (without placing the call).
pub(crate) fn open_dialer(device: Option<DeviceId>, number: &str) {
    let number = number.trim().to_owned();
    if number.is_empty() {
        return;
    }
    let idx = device.and_then(|device| {
        core_host::host().hub.read(|s| {
            s.devices
                .iter()
                .position(|d| d.id == device && matches!(d.link, LinkState::Online { .. }))
                .or_else(|| s.devices.iter().position(|d| matches!(d.link, LinkState::Online { .. })))
                .or_else(|| s.devices.iter().position(|d| d.id == device))
        })
    });
    if let Some(qt) = controller() {
        let _ = qt.queue(move |mut object| {
            // No device given (a telephone link): the selected one, unless
            // it's offline and another isn't.
            let idx = idx.or_else(|| online_instead_of(*object.current_device()));
            if let Some(idx) = idx {
                object.as_mut().set_current_device(idx as i32);
            }
            object.as_mut().set_pending_dial(QString::from(&number));
            object.as_mut().set_current_page(QString::from("calls"));
            object.activate_requested();
        });
    }
}

/// Starts a text from a clicked `sms:` link (#1057) in Messages, on the phone
/// [`crate::messages::link_phone`] picks. With none that can text from here,
/// the window comes up and says so.
pub(crate) fn open_text_link(to: Vec<String>, body: Option<String>) {
    let Some(qt) = controller() else { return };
    let _ = qt.queue(move |mut object| match crate::messages::link_phone(*object.current_device()) {
        Some((idx, device)) => {
            object.as_mut().set_current_device(idx as i32);
            crate::messages::start_from_link(device, to, body);
            object.as_mut().set_current_page(QString::from("messages"));
            object.activate_requested();
        }
        None => {
            object.as_mut().activate_requested();
            object.toast(QString::from(&tr!("Messages", "No phone can send texts from this PC right now.")));
        }
    });
}

/// The first online device, when the one at `current` isn't online.
pub(super) fn online_instead_of(current: i32) -> Option<usize> {
    core_host::host().hub.read(|s| {
        let selected = s.devices.get(current.max(0) as usize);
        if selected.is_some_and(|d| matches!(d.link, LinkState::Online { .. })) {
            return None;
        }
        s.devices.iter().position(|d| matches!(d.link, LinkState::Online { .. }))
    })
}
