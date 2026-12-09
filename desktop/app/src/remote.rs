// SPDX-License-Identifier: GPL-3.0-or-later
//! Dispatches remote touchpad, keyboard and presentation input from a paired
//! phone to `win::input` and updates the laser pointer overlay state.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use nectarlink_core::{DeviceId, LinkState, NodeEvent, RemoteInput};

use crate::{core_host, platform, state::Changes};

/// When the laser pointer last heard from its phone (ms since the Unix
/// epoch; 0 when it's off). The phone repeats it every second while held,
/// so a dot that stops hearing (the phone left) is hidden.
static LASER_SEEN: AtomicU64 = AtomicU64::new(0);
const LASER_TIMEOUT: Duration = Duration::from_secs(4);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn hide_laser() {
    LASER_SEEN.store(0, Ordering::SeqCst);
    core_host::host().hub.update(|s| if s.laser.take().is_some() { Changes::REMOTE } else { Changes::NONE });
}

pub fn handle_input(peer: &DeviceId, input: RemoteInput) {
    // Nothing from here reaches Windows' secure desktop (a UAC prompt, the
    // lock screen, #1110): if this phone opted in to secure-desktop control,
    // wake the SYSTEM helper so it runs the authenticated Winlogon session;
    // otherwise input waits and carries on once the normal desktop is back.
    #[cfg(windows)]
    if !matches!(input, RemoteInput::Laser { on: false, .. } | RemoteInput::Pad { .. } | RemoteInput::PadOff)
        && !platform::input::desktop_ready()
    {
        if let Some(node) = core_host::node() {
            let _ = platform::secure_desktop_service::relay::start_if_allowed(
                *peer,
                node,
                core_host::host().runtime.handle().clone(),
            );
        }
        return;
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
            core_host::host().hub.update(|s| {
                let next = Some((peer, x, y));
                if s.laser == next {
                    return Changes::NONE;
                }
                s.laser = next;
                Changes::REMOTE
            });
            // One watchdog while it's shown.
            if LASER_SEEN.swap(now_ms(), Ordering::SeqCst) == 0 {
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
        RemoteInput::Laser { on: false, .. } => hide_laser(),
        RemoteInput::Gesture { gesture } => platform::input::gesture(gesture),
        // These go to `gamepad` through the platform's `remote_pad`.
        RemoteInput::Pad { .. } | RemoteInput::PadOff => {}
    }
}

/// Called when an allowed phone opens or checks remote control (`remote.check`).
/// On Windows, wakes the authenticated secure-desktop helper if Winlogon is up.
pub fn on_checked(peer: &DeviceId) {
    #[cfg(windows)]
    if !platform::input::desktop_ready()
        && let Some(node) = core_host::node()
    {
        let _ = platform::secure_desktop_service::relay::start_if_allowed(
            *peer,
            node,
            core_host::host().runtime.handle().clone(),
        );
    }
    #[cfg(not(windows))]
    let _ = peer;
}

/// Clears any active laser pointer and releases held mouse buttons (e.g. when
/// `remote_input` is turned off).
pub fn stop_all() {
    #[cfg(windows)]
    platform::secure_desktop_service::relay::stop_all();
    let _ = crate::input_share::leave_remote();
    platform::input::release_held_buttons();
    platform::input::close_switcher();
    crate::gamepad::stop_all();
    hide_laser();
}

pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::LinkChanged { link: LinkState::Offline { .. }, device, .. } => {
            let _ = crate::input_share::leave_remote();
            platform::input::release_held_buttons();
            crate::gamepad::off(*device);
        }
        NodeEvent::DeviceRemoved(device) => {
            let _ = crate::input_share::leave_remote();
            platform::input::release_held_buttons();
            crate::gamepad::off(*device);
        }
        NodeEvent::RemoteInputRequested { .. } => {
            core_host::host().hub.update(|s| s.apply(event));
        }
        _ => {}
    }
}
