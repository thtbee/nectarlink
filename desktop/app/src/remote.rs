// SPDX-License-Identifier: GPL-3.0-or-later
//! Dispatches remote touchpad, keyboard and presentation input from a paired
//! phone to `win::input` and updates the laser pointer overlay state.

use std::{
    collections::HashMap,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use nectarlink_core::{
    ButtonAction, DeviceId, LinkState, MouseButton, NodeEvent, RemoteInput, TouchAction, TouchGesture,
};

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

/// Tracks which peers currently hold a mouse button via `remote.input` or
/// reverse-mirror touch, so disconnecting or disabling one peer never tears
/// down another peer's active drag.
#[derive(Debug, Default)]
struct RemoteOwned {
    held_buttons: HashMap<DeviceId, u8>,
}

static REMOTE_OWNED: LazyLock<Mutex<RemoteOwned>> = LazyLock::new(|| Mutex::new(RemoteOwned::default()));

/// Serializes Alt+Tab switcher ownership and OS injection independently from
/// mouse-button ownership so a peer's `close_switcher` cannot race ahead of
/// another peer's `SwitcherNext`.
static SWITCHER_OWNED: Mutex<Option<DeviceId>> = Mutex::new(None);

fn button_bit(button: MouseButton) -> u8 {
    match button {
        MouseButton::Left => 1,
        MouseButton::Right => 2,
        MouseButton::Middle => 4,
    }
}

fn apply_button(
    owned: &Mutex<RemoteOwned>,
    peer: DeviceId,
    button: MouseButton,
    action: ButtonAction,
    inject: impl FnOnce(MouseButton, ButtonAction),
) {
    let bit = button_bit(button);
    let mut guard = owned.lock().unwrap_or_else(|e| e.into_inner());
    match action {
        ButtonAction::Down => {
            *guard.held_buttons.entry(peer).or_insert(0) |= bit;
            inject(button, action);
        }
        ButtonAction::Up => {
            if let Some(bits) = guard.held_buttons.get_mut(&peer) {
                *bits &= !bit;
                if *bits == 0 {
                    guard.held_buttons.remove(&peer);
                }
            }
            inject(button, action);
        }
        ButtonAction::Click => {
            if let Some(bits) = guard.held_buttons.get_mut(&peer) {
                *bits &= !bit;
                if *bits == 0 {
                    guard.held_buttons.remove(&peer);
                }
            }
            // Release lock before sleeping through CLICK_GAP inside mouse_button.
            drop(guard);
            inject(button, action);
        }
    }
}

fn apply_mirror_touch(
    owned: &Mutex<RemoteOwned>,
    peer: DeviceId,
    action: TouchAction,
    inject: impl FnOnce(),
) {
    let bit = button_bit(MouseButton::Left);
    match action {
        TouchAction::Down => {
            let mut guard = owned.lock().unwrap_or_else(|e| e.into_inner());
            *guard.held_buttons.entry(peer).or_insert(0) |= bit;
            inject();
        }
        TouchAction::Up => {
            {
                let mut guard = owned.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(bits) = guard.held_buttons.get_mut(&peer) {
                    *bits &= !bit;
                    if *bits == 0 {
                        guard.held_buttons.remove(&peer);
                    }
                }
            }
            inject();
        }
        TouchAction::Move => inject(),
    }
}

/// Tracks reverse-mirror touch ownership for `peer` so disabling `remote_input`
/// or disconnecting mid-drag releases Left for that peer without affecting others.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn handle_mirror_touch(peer: DeviceId, action: TouchAction, inject: impl FnOnce()) {
    apply_mirror_touch(&REMOTE_OWNED, peer, action, inject);
}

fn apply_gesture(
    switcher: &Mutex<Option<DeviceId>>,
    peer: DeviceId,
    gesture: TouchGesture,
    inject: impl FnOnce(TouchGesture),
) {
    match gesture {
        TouchGesture::SwitcherNext | TouchGesture::SwitcherPrevious => {
            let mut guard = switcher.lock().unwrap_or_else(|e| e.into_inner());
            *guard = Some(peer);
            inject(gesture);
        }
        TouchGesture::SwitcherDone => {
            let mut guard = switcher.lock().unwrap_or_else(|e| e.into_inner());
            if *guard == Some(peer) {
                *guard = None;
                inject(gesture);
            }
        }
        _ => inject(gesture),
    }
}

fn release_peer(
    owned: &Mutex<RemoteOwned>,
    switcher: &Mutex<Option<DeviceId>>,
    peer: DeviceId,
    mut release_button: impl FnMut(MouseButton),
    close_switcher: impl FnOnce(),
) {
    {
        let mut guard = owned.lock().unwrap_or_else(|e| e.into_inner());
        let bits = guard.held_buttons.remove(&peer).unwrap_or(0);
        let still_held_by_others = guard.held_buttons.values().fold(0u8, |acc, &b| acc | b);
        let to_release = bits & !still_held_by_others;
        for (bit, btn) in [(1, MouseButton::Left), (2, MouseButton::Right), (4, MouseButton::Middle)] {
            if to_release & bit != 0 {
                release_button(btn);
            }
        }
    }
    let mut guard = switcher.lock().unwrap_or_else(|e| e.into_inner());
    if *guard == Some(peer) {
        *guard = None;
        close_switcher();
    }
}

fn clear_held_buttons_in(owned: &Mutex<RemoteOwned>) {
    owned.lock().unwrap_or_else(|e| e.into_inner()).held_buttons.clear();
}

/// Clears recorded button ownership after a global OS button release (e.g.
/// PC mirror stop or Wayland capture restart).
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn clear_held_buttons() {
    clear_held_buttons_in(&REMOTE_OWNED);
}

/// Clears recorded button and switcher ownership after Windows secure-desktop
/// recovery releases both globally.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn clear_held_ownership() {
    clear_held_buttons_in(&REMOTE_OWNED);
    *SWITCHER_OWNED.lock().unwrap_or_else(|e| e.into_inner()) = None;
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
        RemoteInput::Button { button, action } => {
            apply_button(&REMOTE_OWNED, *peer, button, action, platform::input::mouse_button);
        }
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
        RemoteInput::Gesture { gesture } => {
            apply_gesture(&SWITCHER_OWNED, *peer, gesture, platform::input::gesture);
        }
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

/// Clears any active remote-input state owned by `peer` (e.g. when
/// `remote_input` is turned off).
pub fn stop_all(peer: DeviceId) {
    #[cfg(windows)]
    platform::magnifier::reset_for(peer);
    crate::pointer_in::leave(&peer);
    let _ = crate::input_share::leave_remote_for(peer);
    release_peer(
        &REMOTE_OWNED,
        &SWITCHER_OWNED,
        peer,
        |btn| platform::input::mouse_button(btn, ButtonAction::Up),
        platform::input::close_switcher,
    );
    crate::gamepad::off(peer);
    hide_laser_for(peer);
}

pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::LinkChanged { link: LinkState::Offline { .. }, device, .. }
        | NodeEvent::DeviceRemoved(device) => {
            #[cfg(windows)]
            platform::magnifier::reset_for(*device);
            crate::pointer_in::leave(device);
            let _ = crate::input_share::leave_remote_for(*device);
            release_peer(
                &REMOTE_OWNED,
                &SWITCHER_OWNED,
                *device,
                |btn| platform::input::mouse_button(btn, ButtonAction::Up),
                platform::input::close_switcher,
            );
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

    #[test]
    fn release_peer_only_clears_buttons_and_switcher_owned_by_that_peer() {
        let owned = Mutex::new(RemoteOwned::default());
        let switcher = Mutex::new(None);
        let peer_a = DeviceId([0x11; 32]);
        let peer_b = DeviceId([0x22; 32]);

        apply_button(&owned, peer_a, MouseButton::Left, ButtonAction::Down, |_, _| {});
        apply_button(&owned, peer_a, MouseButton::Right, ButtonAction::Down, |_, _| {});
        apply_gesture(&switcher, peer_a, TouchGesture::SwitcherNext, |_| {});

        // Unrelated peer B sending SwitcherDone must not close peer A's switcher.
        let mut switcher_done_injected = 0;
        apply_gesture(&switcher, peer_b, TouchGesture::SwitcherDone, |_| switcher_done_injected += 1);
        assert_eq!(switcher_done_injected, 0);

        // Unrelated peer B disconnecting must not touch peer A's buttons or switcher.
        let mut released = Vec::new();
        let mut closed = 0;
        release_peer(&owned, &switcher, peer_b, |btn| released.push(btn), || closed += 1);
        assert!(released.is_empty());
        assert_eq!(closed, 0);

        // If peer B also holds Left, disconnecting peer A releases only Right
        // (keeping Left held for peer B) and closes peer A's switcher.
        apply_button(&owned, peer_b, MouseButton::Left, ButtonAction::Down, |_, _| {});
        release_peer(&owned, &switcher, peer_a, |btn| released.push(btn), || closed += 1);
        assert_eq!(released, vec![MouseButton::Right]);
        assert_eq!(closed, 1);

        // Peer A again is a no-op; disconnecting peer B now releases Left.
        release_peer(&owned, &switcher, peer_a, |btn| released.push(btn), || closed += 1);
        assert_eq!(released, vec![MouseButton::Right]);
        release_peer(&owned, &switcher, peer_b, |btn| released.push(btn), || closed += 1);
        assert_eq!(released, vec![MouseButton::Right, MouseButton::Left]);
        assert_eq!(closed, 1);

        // Releasing a button or ending the switcher normally leaves nothing to tear down.
        apply_button(&owned, peer_a, MouseButton::Middle, ButtonAction::Down, |_, _| {});
        apply_button(&owned, peer_a, MouseButton::Middle, ButtonAction::Up, |_, _| {});
        apply_gesture(&switcher, peer_a, TouchGesture::SwitcherPrevious, |_| {});
        apply_gesture(&switcher, peer_a, TouchGesture::SwitcherDone, |_| switcher_done_injected += 1);
        assert_eq!(switcher_done_injected, 1);
        release_peer(&owned, &switcher, peer_a, |btn| released.push(btn), || closed += 1);
        assert_eq!(released, vec![MouseButton::Right, MouseButton::Left]);
        assert_eq!(closed, 1);
    }

    #[test]
    fn mirror_touch_and_global_reset_synchronize_button_ownership() {
        let owned = Mutex::new(RemoteOwned::default());
        let switcher = Mutex::new(None);
        let peer_a = DeviceId([0x33; 32]);
        let peer_b = DeviceId([0x44; 32]);

        // Reverse-mirror touch down is tracked as Left and released on peer stop.
        apply_mirror_touch(&owned, peer_a, TouchAction::Down, || {});
        let mut released = Vec::new();
        release_peer(&owned, &switcher, peer_a, |btn| released.push(btn), || {});
        assert_eq!(released, vec![MouseButton::Left]);

        // Touch up clears ownership so later stop is a no-op.
        apply_mirror_touch(&owned, peer_a, TouchAction::Down, || {});
        apply_mirror_touch(&owned, peer_a, TouchAction::Up, || {});
        released.clear();
        release_peer(&owned, &switcher, peer_a, |btn| released.push(btn), || {});
        assert!(released.is_empty());

        // After a global OS reset (e.g. secure-desktop recovery), stale peer A
        // ownership is cleared so peer B's later release is not suppressed.
        apply_button(&owned, peer_a, MouseButton::Left, ButtonAction::Down, |_, _| {});
        clear_held_buttons_in(&owned);
        apply_button(&owned, peer_b, MouseButton::Left, ButtonAction::Down, |_, _| {});
        release_peer(&owned, &switcher, peer_b, |btn| released.push(btn), || {});
        assert_eq!(released, vec![MouseButton::Left]);
    }

    #[test]
    fn switcher_release_serializes_before_next_peers_gesture() {
        use std::sync::{Arc, mpsc};

        let owned = Arc::new(Mutex::new(RemoteOwned::default()));
        let switcher = Arc::new(Mutex::new(None));
        let peer_a = DeviceId([0x55; 32]);
        let peer_b = DeviceId([0x66; 32]);

        apply_gesture(&switcher, peer_a, TouchGesture::SwitcherNext, |_| {});

        let log = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let (in_close_tx, in_close_rx) = mpsc::channel();
        let (b_ready_tx, b_ready_rx) = mpsc::channel();

        let owned_a = owned.clone();
        let switcher_a = switcher.clone();
        let log_a = log.clone();
        let releaser = std::thread::spawn(move || {
            release_peer(
                &owned_a,
                &switcher_a,
                peer_a,
                |_| {},
                || {
                    let _ = in_close_tx.send(());
                    let _ = b_ready_rx.recv();
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    log_a.lock().unwrap().push("close_a");
                },
            );
        });

        in_close_rx.recv().unwrap();
        let switcher_b = switcher.clone();
        let log_b = log.clone();
        let next_peer = std::thread::spawn(move || {
            let _ = b_ready_tx.send(());
            apply_gesture(&switcher_b, peer_b, TouchGesture::SwitcherNext, |_| {
                log_b.lock().unwrap().push("open_b");
            });
        });

        releaser.join().unwrap();
        next_peer.join().unwrap();
        assert_eq!(*log.lock().unwrap(), vec!["close_a", "open_b"]);
        assert_eq!(*switcher.lock().unwrap(), Some(peer_b));
    }
}
