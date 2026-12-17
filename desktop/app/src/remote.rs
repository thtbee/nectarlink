// SPDX-License-Identifier: GPL-3.0-or-later
//! Dispatches remote touchpad, keyboard and presentation input from a paired
//! phone to `win::input` and updates the laser pointer overlay state.

use std::{
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Duration,
};

use nectarlink_core::{DeviceId, LinkState, NodeEvent, RemoteInput};

use crate::{core_host, platform, state::Changes};

/// Toast group for the one-time macOS Accessibility permission notice.
pub const TOAST_GROUP: &str = "remote_accessibility";
/// Toast button action that opens System Settings › Privacy & Security › Accessibility.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const ACTION_OPEN_SETTINGS: &str = "open_accessibility";

/// Ensures the missing-Accessibility notice is shown at most once per app run.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
static ACCESSIBILITY_NOTIFIED: AtomicBool = AtomicBool::new(false);

/// Whether the OS currently allows synthetic mouse and keyboard injection.
pub fn input_permission_ready() -> bool {
    #[cfg(target_os = "macos")]
    {
        platform::input::accessibility_granted()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// Shows the macOS Accessibility permission notice at most once per app run.
pub fn notify_accessibility_needed_once() {
    #[cfg(target_os = "macos")]
    {
        if should_notify_once(&ACCESSIBILITY_NOTIFIED) {
            platform::toast::show(build_accessibility_toast());
        }
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn should_notify_once(flag: &AtomicBool) -> bool {
    !flag.swap(true, Ordering::AcqRel)
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn needs_input_permission(input: &RemoteInput) -> bool {
    !matches!(
        input,
        RemoteInput::Laser { .. }
            | RemoteInput::Pad { .. }
            | RemoteInput::PadOff
            | RemoteInput::Magnify { .. }
    )
}

#[cfg(target_os = "macos")]
fn build_accessibility_toast() -> platform::toast::Toast {
    use crate::i18n::tr;
    platform::toast::Toast {
        device: TOAST_GROUP.into(),
        key: "accessibility".into(),
        title: tr!("Remote", "Allow NectarLink in Accessibility"),
        body: tr!(
            "Remote",
            "Another device tried to use this Mac's mouse or keyboard. Turn on NectarLink in System Settings › Privacy & Security › Accessibility."
        ),
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: vec![(ACTION_OPEN_SETTINGS.into(), tr!("Remote", "Open System Settings"))],
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    }
}

/// When the laser pointer last heard from its phone (ms since the Unix
/// epoch; 0 when it's off). The phone repeats it every second while held,
/// so a dot that stops hearing (the phone left) is hidden.
static LASER_SEEN: AtomicU64 = AtomicU64::new(0);
const LASER_TIMEOUT: Duration = Duration::from_secs(4);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn hide_laser() {
    core_host::host().hub.update(|s| {
        LASER_SEEN.store(0, Ordering::SeqCst);
        if s.laser.take().is_some() { Changes::LASER } else { Changes::NONE }
    });
}

/// Clears the laser only when `peer` owns it (or drops the watchdog timestamp
/// if `AppState::apply` already cleared it). Another presenter's laser stays up.
fn hide_laser_for(peer: DeviceId) {
    core_host::host().hub.update(|s| {
        if s.laser.is_some_and(|(d, _, _)| d == peer) {
            s.laser = None;
            LASER_SEEN.store(0, Ordering::SeqCst);
            Changes::LASER
        } else {
            if s.laser.is_none() {
                LASER_SEEN.store(0, Ordering::SeqCst);
            }
            Changes::NONE
        }
    });
}

pub fn handle_input(peer: &DeviceId, input: RemoteInput) -> Result<(), String> {
    // Nothing from here reaches Windows' secure desktop (a UAC prompt, the
    // lock screen, #1110): input waits, and carries on once it's gone.
    #[cfg(windows)]
    if !matches!(input, RemoteInput::Laser { on: false, .. } | RemoteInput::Pad { .. } | RemoteInput::PadOff)
        && !platform::input::desktop_ready()
    {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    if needs_input_permission(&input) && !input_permission_ready() {
        notify_accessibility_needed_once();
        return Err(nectarlink_core::ACCESSIBILITY_REQUIRED.into());
    }
    let _ = crate::input_share::enter_remote(*peer);
    match input {
        RemoteInput::Move { dx, dy } => platform::input::move_relative(dx, dy),
        RemoteInput::Button { button, action } => platform::input::mouse_button(button, action),
        RemoteInput::Scroll { dx, dy } => platform::input::scroll(dx, dy),
        RemoteInput::Text { text } => platform::input::type_text(&text),
        RemoteInput::Key { key, mods } => platform::input::press_key(&key, &mods),
        RemoteInput::Slide { action } => platform::input::slide(action),
        RemoteInput::Laser { on: true, x, y } => {
            let x = x.clamp(0.0, 1.0);
            let y = y.clamp(0.0, 1.0);
            let peer = *peer;
            let mut start_watchdog = false;
            core_host::host().hub.update(|s| {
                start_watchdog = LASER_SEEN.swap(now_ms(), Ordering::SeqCst) == 0;
                let next = Some((peer, x, y));
                if s.laser == next {
                    return Changes::NONE;
                }
                s.laser = next;
                Changes::LASER
            });
            // One watchdog while it's shown.
            if start_watchdog {
                core_host::spawn(async {
                    loop {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        let seen = LASER_SEEN.load(Ordering::SeqCst);
                        if seen == 0 {
                            return;
                        }
                        if now_ms().saturating_sub(seen) > LASER_TIMEOUT.as_millis() as u64 {
                            hide_laser();
                            return;
                        }
                    }
                });
            }
        }
        RemoteInput::Laser { on: false, .. } => hide_laser_for(*peer),
        RemoteInput::Gesture { gesture } => platform::input::gesture(gesture),
        // These go to `gamepad` through the platform's `remote_pad`, and
        // the magnifier through `magnify`, which answers whether it could.
        RemoteInput::Pad { .. } | RemoteInput::PadOff => {}
        RemoteInput::Magnify { action } => {
            let _ = magnify(peer, action);
        }
    }
    Ok(())
}

/// A phone's step for this PC's screen magnifier (`crate::magnifier`).
/// Waits like other input while Windows' secure desktop is up; `Err` (sent
/// back as `unsupported`) when this PC can't zoom right now.
pub fn magnify(peer: &DeviceId, action: nectarlink_core::MagnifyAction) -> Result<(), String> {
    #[cfg(windows)]
    if !platform::input::desktop_ready() {
        return Ok(());
    }
    tracing::debug!(peer = %peer.short(), kind = ?action, "magnifier step from the phone");
    crate::magnifier::apply(Some(*peer), action)
}

/// Clears any active laser pointer and releases held mouse buttons (e.g. when
/// `remote_input` is turned off).
pub fn stop_all(peer: DeviceId) {
    #[cfg(windows)]
    platform::magnifier::reset_for(peer);
    crate::pointer_in::leave(&peer);
    let _ = crate::input_share::leave_remote();
    platform::input::release_held_buttons();
    platform::input::close_switcher();
    crate::gamepad::stop_all();
    hide_laser();
}

pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::LinkChanged { link: LinkState::Offline { .. }, device, .. }
        | NodeEvent::DeviceRemoved(device) => {
            #[cfg(windows)]
            platform::magnifier::reset_for(*device);
            crate::pointer_in::leave(device);
            let _ = crate::input_share::leave_remote();
            platform::input::release_held_buttons();
            crate::gamepad::off(*device);
            hide_laser_for(*device);
        }
        NodeEvent::RemoteInputRequested { .. } => {
            core_host::host().hub.update(|s| s.apply(event));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessibility_notice_fires_once_per_flag() {
        let flag = AtomicBool::new(false);
        assert!(should_notify_once(&flag));
        assert!(!should_notify_once(&flag));
        assert!(!should_notify_once(&flag));
    }

    #[test]
    fn needs_input_permission_gates_mouse_and_keyboard_not_laser_or_pad() {
        assert!(needs_input_permission(&RemoteInput::Key { key: "a".into(), mods: Vec::new() }));
        assert!(needs_input_permission(&RemoteInput::Text { text: "hi".into() }));
        assert!(needs_input_permission(&RemoteInput::Move { dx: 1.0, dy: 2.0 }));
        assert!(!needs_input_permission(&RemoteInput::Laser { on: true, x: 0.5, y: 0.5 }));
        assert!(!needs_input_permission(&RemoteInput::PadOff));
    }
}
