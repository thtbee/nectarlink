// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
/// Toast button action that opens System Settings where the user allows it.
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
    use nectarlink_desktop_logic::mac_permission::InputPane;
    let body = match platform::input_pane() {
        InputPane::Accessibility => tr!(
            "Remote",
            "Another device tried to use this Mac's mouse or keyboard. Turn on NectarLink in System Settings › Privacy & Security › Accessibility."
        ),
        InputPane::DeviceControl => tr!(
            "Remote",
            "Another device tried to use this Mac's mouse or keyboard. Turn on NectarLink in System Settings › Privacy & Security › Device Control and Data Access."
        ),
        InputPane::ProtectionOverride => tr!(
            "Remote",
            "Another device tried to use this Mac's mouse or keyboard. In System Settings › Privacy & Security › System & App Protection Override, add NectarLink with + and choose Override System Protections."
        ),
    };
    platform::toast::Toast {
        device: TOAST_GROUP.into(),
        key: "accessibility".into(),
        title: tr!("Remote", "Let NectarLink use this Mac's mouse and keyboard"),
        body,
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

pub(crate) const KNOWN_BUTTONS_MASK: u8 = 1 | 2 | 4;

/// Which input path holds a mouse button for a peer. Tracking all three in one
/// map ensures a peer leaving one path never releases a button still held by
/// another peer on any path (`remote.input`, reverse-mirror touch, or `pointer_in`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ButtonSource {
    Remote,
    MirrorTouch,
    PointerIn,
    /// `hold` input, which [`crate::held_down`] looks after.
    Hold,
}

#[derive(Debug, Default)]
pub(crate) struct HeldButtons {
    held: HashMap<(DeviceId, ButtonSource), u8>,
}

impl HeldButtons {
    pub(crate) fn set_mask(&mut self, peer: DeviceId, source: ButtonSource, mask: u8) {
        let masked = mask & KNOWN_BUTTONS_MASK;
        if masked == 0 {
            self.held.remove(&(peer, source));
        } else {
            self.held.insert((peer, source), masked);
        }
    }

    pub(crate) fn set_bit(&mut self, peer: DeviceId, source: ButtonSource, bit: u8) {
        let bit = bit & KNOWN_BUTTONS_MASK;
        if bit != 0 {
            *self.held.entry((peer, source)).or_insert(0) |= bit;
        }
    }

    pub(crate) fn clear_bit(&mut self, peer: DeviceId, source: ButtonSource, bit: u8) {
        if let Some(bits) = self.held.get_mut(&(peer, source)) {
            *bits &= !bit;
            if *bits == 0 {
                self.held.remove(&(peer, source));
            }
        }
    }

    /// What `peer` holds through `source`.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    fn mask(&self, peer: DeviceId, source: ButtonSource) -> u8 {
        self.held.get(&(peer, source)).copied().unwrap_or(0)
    }

    /// What anyone holds, not counting `peer` through `source`.
    fn others_mask(&self, peer: DeviceId, source: ButtonSource) -> u8 {
        self.held.iter().filter(|(who, _)| **who != (peer, source)).fold(0, |all, (_, &bits)| all | bits)
    }

    /// What phones hold down with `hold` input.
    fn hold_mask(&self) -> u8 {
        self.held
            .iter()
            .filter(|((_, source), _)| *source == ButtonSource::Hold)
            .fold(0, |all, (_, &b)| all | b)
    }

    pub(crate) fn any_held_mask(&self) -> u8 {
        self.held.values().fold(0u8, |acc, &b| acc | b)
    }

    pub(crate) fn release_source(&mut self, peer: DeviceId, source: ButtonSource) -> u8 {
        let removed = self.held.remove(&(peer, source)).unwrap_or(0);
        removed & !self.any_held_mask()
    }

    pub(crate) fn release_peer(&mut self, peer: DeviceId) -> u8 {
        let mut removed = 0u8;
        for source in [ButtonSource::Remote, ButtonSource::MirrorTouch, ButtonSource::PointerIn] {
            removed |= self.held.remove(&(peer, source)).unwrap_or(0);
        }
        removed & !self.any_held_mask()
    }

    pub(crate) fn stale_down_mask(&self, down_mask: u8) -> u8 {
        (down_mask & KNOWN_BUTTONS_MASK) & !self.any_held_mask()
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn clear_all(&mut self) {
        self.held.clear();
    }
}

static HELD_BUTTONS: LazyLock<Mutex<HeldButtons>> = LazyLock::new(|| Mutex::new(HeldButtons::default()));

/// The devices that stepped the OS Alt+Tab switcher since it opened. Any of
/// them can finish it, so one device's swipe never strands another's Alt.
/// Never held across OS or Wayland portal I/O so slow dialogs cannot freeze Qt
/// or event dispatch.
static SWITCHER_DRIVERS: Mutex<Vec<DeviceId>> = Mutex::new(Vec::new());

/// The device whose pointer input came last. When another device takes over,
/// or this one leaves, the platform's click count and sub-pixel remainders
/// are reset so one device's click never pairs with another's.
static POINTER_PEER: Mutex<Option<DeviceId>> = Mutex::new(None);

fn button_bit(button: MouseButton) -> u8 {
    match button {
        MouseButton::Left => 1,
        MouseButton::Right => 2,
        MouseButton::Middle => 4,
    }
}

pub(crate) fn release_button_mask(mask: u8, mut release_button: impl FnMut(MouseButton)) {
    for (bit, btn) in [(1, MouseButton::Left), (2, MouseButton::Right), (4, MouseButton::Middle)] {
        if mask & bit != 0 {
            release_button(btn);
        }
    }
}

pub(crate) fn record_pointer_buttons(peer: DeviceId, mask: u8) {
    HELD_BUTTONS.lock().unwrap_or_else(|e| e.into_inner()).set_mask(peer, ButtonSource::PointerIn, mask);
}

pub(crate) fn take_pointer_buttons_to_release(peer: DeviceId) -> u8 {
    HELD_BUTTONS.lock().unwrap_or_else(|e| e.into_inner()).release_source(peer, ButtonSource::PointerIn)
}

/// Whether `HELD_BUTTONS` is free, for tests that check no lock is held across I/O.
#[cfg(test)]
pub(crate) fn held_buttons_unlocked() -> bool {
    HELD_BUTTONS.try_lock().is_ok()
}

pub(crate) fn stale_down_buttons(down_mask: u8) -> u8 {
    HELD_BUTTONS.lock().unwrap_or_else(|e| e.into_inner()).stale_down_mask(down_mask)
}

/// Presses, lets go of or clicks a button for any other way of using the mouse than
/// `hold` input, which keeps what it has down.
pub(crate) fn mouse_button(button: MouseButton, action: ButtonAction) {
    if action == ButtonAction::Down || !is_button_held(button) {
        platform::input::mouse_button(button, action);
    }
}

/// Whether a phone holds `button` down with `hold` input.
pub(crate) fn is_button_held(button: MouseButton) -> bool {
    HELD_BUTTONS.lock().unwrap_or_else(|e| e.into_inner()).hold_mask() & button_bit(button) != 0
}

fn apply_hold(
    owned: &Mutex<HeldButtons>,
    peer: DeviceId,
    before: u8,
    now: u8,
    press: impl FnMut(MouseButton),
    release: impl FnMut(MouseButton),
) {
    let others = {
        let mut guard = owned.lock().unwrap_or_else(|e| e.into_inner());
        guard.set_mask(peer, ButtonSource::Hold, now);
        guard.others_mask(peer, ButtonSource::Hold)
    };
    // Never hold `HELD_BUTTONS` across OS/portal I/O. What someone else has down is
    // down already, and theirs to let go of.
    release_button_mask(before & !now & !others, release);
    release_button_mask(now & !before & !others, press);
}

/// `peer` had the buttons `before` down with `hold` input, and has `now`.
pub(crate) fn hold_buttons(peer: DeviceId, before: u8, now: u8) {
    if now & !before != 0 {
        note_pointer_peer(peer);
    }
    apply_hold(
        &HELD_BUTTONS,
        peer,
        before,
        now,
        |button| platform::input::mouse_button(button, ButtonAction::Down),
        platform::input::release_button,
    );
}

/// What each phone had down in its last `hold`, and in which session.
static HELD_BEFORE: LazyLock<Mutex<HashMap<DeviceId, nectarlink_core::RemoteHold>>> =
    LazyLock::new(Mutex::default);

/// Whether `hold` has something down that wasn't in `before`. A phone says it all again every
/// 100 ms, and only a press takes the mouse.
fn presses_anew(before: Option<&nectarlink_core::RemoteHold>, hold: &nectarlink_core::RemoteHold) -> bool {
    let before = before.filter(|before| before.session == hold.session);
    hold.keys.iter().any(|key| before.is_none_or(|b| !b.keys.contains(key)))
        || hold.buttons.iter().any(|button| before.is_none_or(|b| !b.buttons.contains(button)))
}

/// A phone said everything it has down on this PC now.
pub fn hold(peer: &DeviceId, hold: nectarlink_core::RemoteHold) -> Result<(), String> {
    let anew = {
        let mut before = HELD_BEFORE.lock().unwrap_or_else(|e| e.into_inner());
        let anew = presses_anew(before.get(peer), &hold);
        if hold.keys.is_empty() && hold.buttons.is_empty() {
            before.remove(peer);
        } else {
            before.insert(*peer, hold.clone());
        }
        anew
    };
    if !hold.keys.is_empty() || !hold.buttons.is_empty() {
        #[cfg(target_os = "macos")]
        if !input_permission_ready() {
            nectarlink_core::input_drops::dropped(peer, DROP_KIND, "no_accessibility");
            notify_accessibility_needed_once();
            return Err(nectarlink_core::ACCESSIBILITY_REQUIRED.into());
        }
        if anew {
            crate::pointer_out::bring_back();
        }
        let _ = crate::input_share::enter_remote(*peer);
        #[cfg(windows)]
        platform::hidden_admin::input_comes();
    }
    crate::held_down::set(*peer, hold)
}

fn apply_button(
    owned: &Mutex<HeldButtons>,
    peer: DeviceId,
    button: MouseButton,
    action: ButtonAction,
    inject: impl FnOnce(MouseButton, ButtonAction),
    release_button: impl FnMut(MouseButton),
) {
    let bit = button_bit(button);
    {
        let mut guard = owned.lock().unwrap_or_else(|e| e.into_inner());
        match action {
            ButtonAction::Down => guard.set_bit(peer, ButtonSource::Remote, bit),
            ButtonAction::Up | ButtonAction::Click => guard.clear_bit(peer, ButtonSource::Remote, bit),
        }
    }
    // Never hold `HELD_BUTTONS` across OS/portal I/O or CLICK_GAP sleep.
    inject(button, action);
    if action == ButtonAction::Down {
        // If `release_peer` or `clear_held_ownership` ran while `inject` was
        // in flight and no other peer holds this button, release it now.
        let stale = owned.lock().unwrap_or_else(|e| e.into_inner()).stale_down_mask(bit);
        release_button_mask(stale, release_button);
    }
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn apply_mirror_touch(
    owned: &Mutex<HeldButtons>,
    peer: DeviceId,
    action: TouchAction,
    inject: impl FnOnce(),
    release_button: impl FnMut(MouseButton),
) {
    let bit = button_bit(MouseButton::Left);
    match action {
        TouchAction::Down => {
            owned.lock().unwrap_or_else(|e| e.into_inner()).set_bit(peer, ButtonSource::MirrorTouch, bit);
            inject();
            let stale = owned.lock().unwrap_or_else(|e| e.into_inner()).stale_down_mask(bit);
            release_button_mask(stale, release_button);
        }
        TouchAction::Up => {
            let held = {
                let mut guard = owned.lock().unwrap_or_else(|e| e.into_inner());
                guard.clear_bit(peer, ButtonSource::MirrorTouch, bit);
                guard.hold_mask() & bit != 0
            };
            // A phone keeps the button down with `hold` input.
            if !held {
                inject();
            }
        }
        TouchAction::Move => inject(),
    }
}

/// Tracks reverse-mirror touch ownership for `peer` in the unified button map
/// without holding any lock across OS/portal I/O or Qt geometry queries.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn handle_mirror_touch(peer: DeviceId, action: TouchAction, inject: impl FnOnce()) {
    note_pointer_peer(peer);
    apply_mirror_touch(&HELD_BUTTONS, peer, action, inject, platform::input::release_button);
}

/// Presses and lets go of what changed since `peer`'s last mouse message on
/// this PC's screen, whose buttons held are `held` (`MirrorMouse::buttons`).
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn apply_mirror_mouse(
    owned: &Mutex<HeldButtons>,
    peer: DeviceId,
    held: u8,
    mut inject: impl FnMut(MouseButton, ButtonAction),
    release_button: impl FnMut(MouseButton),
) {
    let held = held & KNOWN_BUTTONS_MASK;
    let changed = {
        let mut guard = owned.lock().unwrap_or_else(|e| e.into_inner());
        let before = guard.mask(peer, ButtonSource::MirrorTouch);
        guard.set_mask(peer, ButtonSource::MirrorTouch, held);
        before ^ held
    };
    // Never hold `HELD_BUTTONS` across OS/portal I/O.
    for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
        let bit = button_bit(button);
        if changed & bit != 0 {
            inject(button, if held & bit != 0 { ButtonAction::Down } else { ButtonAction::Up });
        }
    }
    // Let go meanwhile (the view ended, control was turned off): it doesn't stay down.
    let down = changed & held;
    if down != 0 {
        let stale = owned.lock().unwrap_or_else(|e| e.into_inner()).stale_down_mask(down);
        release_button_mask(stale, release_button);
    }
}

/// Another PC's mouse on this PC's screen: `place` puts the pointer there
/// first, so a press lands where it is. When it can't, which this returns,
/// buttons are only let go, and one held since isn't pressed later elsewhere.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn handle_mirror_mouse(peer: DeviceId, held: u8, place: impl FnOnce() -> bool) -> bool {
    note_pointer_peer(peer);
    let placed = place();
    let inject = |button: MouseButton, action: ButtonAction| {
        if placed || action != ButtonAction::Down {
            mouse_button(button, action);
        }
    };
    apply_mirror_mouse(&HELD_BUTTONS, peer, held, inject, platform::input::release_button);
    placed
}

/// The side buttons of another PC's mouse, by device, as last heard.
static SIDE_BUTTONS: Mutex<Option<(DeviceId, u8)>> = Mutex::new(None);

/// The key a side button that just went down stands for, with Alt: Back and
/// Forward, as from a PC beside this one.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn side_button_key(last: &Mutex<Option<(DeviceId, u8)>>, peer: DeviceId, held: u8) -> Option<&'static str> {
    use nectarlink_core::MirrorMouse;
    let held = held & (MirrorMouse::BACK | MirrorMouse::FORWARD);
    let before = last.lock().unwrap_or_else(|e| e.into_inner()).replace((peer, held));
    let pressed = held & !before.filter(|(p, _)| *p == peer).map_or(0, |(_, b)| b);
    if pressed & MirrorMouse::BACK != 0 {
        Some("left")
    } else if pressed & MirrorMouse::FORWARD != 0 {
        Some("right")
    } else {
        None
    }
}

/// Presses Back or Forward when a side button of another PC's mouse went down.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn handle_side_buttons(peer: DeviceId, held: u8) {
    if let Some(key) = side_button_key(&SIDE_BUTTONS, peer, held) {
        platform::input::press_key(key, &[nectarlink_core::KeyMod::Alt]);
    }
}

/// Releases any reverse-mirror touch button owned by `peer` if no other peer
/// still holds it, without touching another device's active drag.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn release_mirror_touch_for(peer: DeviceId) {
    let to_release = HELD_BUTTONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .release_source(peer, ButtonSource::MirrorTouch);
    release_button_mask(to_release, platform::input::release_button);
}

fn apply_gesture(
    switcher: &Mutex<Vec<DeviceId>>,
    peer: DeviceId,
    gesture: TouchGesture,
    inject: impl FnOnce(TouchGesture),
    close_switcher: impl FnOnce(),
) {
    match gesture {
        TouchGesture::SwitcherNext | TouchGesture::SwitcherPrevious => {
            {
                let mut drivers = switcher.lock().unwrap_or_else(|e| e.into_inner());
                if !drivers.contains(&peer) {
                    drivers.push(peer);
                }
            }
            // Never hold `SWITCHER_DRIVERS` across OS/portal I/O.
            inject(gesture);
            // If `release_peer` or `SwitcherDone` ended the switcher while a
            // portal dialog or OS call was in flight and nobody stepped it
            // since, make sure Alt isn't left held.
            if switcher.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
                close_switcher();
            }
        }
        TouchGesture::SwitcherDone => {
            let should_close = {
                let mut drivers = switcher.lock().unwrap_or_else(|e| e.into_inner());
                if drivers.contains(&peer) {
                    drivers.clear();
                    true
                } else {
                    false
                }
            };
            if should_close {
                inject(gesture);
            }
        }
        _ => inject(gesture),
    }
}

fn release_peer(
    owned: &Mutex<HeldButtons>,
    switcher: &Mutex<Vec<DeviceId>>,
    peer: DeviceId,
    release_button: impl FnMut(MouseButton),
    close_switcher: impl FnOnce(),
) {
    let to_release = owned.lock().unwrap_or_else(|e| e.into_inner()).release_peer(peer);
    // Close the switcher only when the last device stepping it leaves.
    let close = {
        let mut drivers = switcher.lock().unwrap_or_else(|e| e.into_inner());
        let before = drivers.len();
        drivers.retain(|p| *p != peer);
        drivers.len() < before && drivers.is_empty()
    };
    release_button_mask(to_release, release_button);
    if close {
        close_switcher();
    }
}

/// Records `peer` as the device driving the pointer. `true` when a different
/// device drove it last, so its click and remainder state must be reset.
fn take_pointer_turn(last: &Mutex<Option<DeviceId>>, peer: DeviceId) -> bool {
    last.lock().unwrap_or_else(|e| e.into_inner()).replace(peer).is_some_and(|prev| prev != peer)
}

/// Forgets `peer` as the pointer's driver. `true` when it was, so its click
/// and remainder state must be reset.
fn end_pointer_turn(last: &Mutex<Option<DeviceId>>, peer: DeviceId) -> bool {
    let mut guard = last.lock().unwrap_or_else(|e| e.into_inner());
    if *guard == Some(peer) {
        *guard = None;
        true
    } else {
        false
    }
}

/// Call before injecting `peer`'s pointer input: resets click and sub-pixel
/// state when another device drove the pointer last.
pub(crate) fn note_pointer_peer(peer: DeviceId) {
    if take_pointer_turn(&POINTER_PEER, peer) {
        platform::input::reset_pointer_state();
    }
}

/// Call when `peer` leaves: resets click and sub-pixel state if it drove the
/// pointer last, so the next device's first click isn't read as a double-click.
pub(crate) fn forget_pointer_peer(peer: DeviceId) {
    if end_pointer_turn(&POINTER_PEER, peer) {
        platform::input::reset_pointer_state();
    }
}

/// Clears recorded button and switcher ownership after Windows secure-desktop
/// recovery releases both globally.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn clear_held_ownership() {
    crate::pointer_in::clear_held_buttons();
    HELD_BUTTONS.lock().unwrap_or_else(|e| e.into_inner()).clear_all();
    SWITCHER_DRIVERS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// What `nectarlink_core::input_drops` calls a phone's touchpad, keys and remote.
pub(crate) const DROP_KIND: &str = "control";

/// Starts the helper that shows `peer` the administrator prompt that's up, if
/// that phone was let in for it. Cheap when it wasn't: it's called for every input.
/// `true` while that helper's relay runs.
#[cfg(windows)]
pub fn show_prompt_on(peer: &DeviceId) -> bool {
    core_host::node().is_some_and(|node| {
        platform::secure_desktop_service::relay::start_if_allowed(
            *peer,
            node,
            core_host::host().runtime.handle().clone(),
        )
    })
}

/// An allowed phone opened its touchpad (`remote.check`), maybe with an
/// administrator prompt already up.
#[cfg(windows)]
pub fn on_checked(peer: &DeviceId) {
    if !platform::input::desktop_ready() {
        let _ = show_prompt_on(peer);
    }
}

pub fn handle_input(peer: &DeviceId, input: RemoteInput) -> Result<(), String> {
    // Nothing from here reaches Windows' secure desktop (a UAC prompt, the
    // lock screen, #1110): input waits, and carries on once it's gone.
    #[cfg(windows)]
    if !matches!(input, RemoteInput::Laser { on: false, .. } | RemoteInput::Pad { .. } | RemoteInput::PadOff)
    {
        if !platform::input::desktop_ready() {
            // A phone let in to answer administrator prompts sees this one instead.
            let _ = show_prompt_on(peer);
            nectarlink_core::input_drops::dropped(peer, DROP_KIND, "secure_desktop");
            return Ok(());
        }
        platform::secure_desktop_service::relay::desktop_is_back();
    }
    #[cfg(target_os = "macos")]
    if needs_input_permission(&input) && !input_permission_ready() {
        nectarlink_core::input_drops::dropped(peer, DROP_KIND, "no_accessibility");
        notify_accessibility_needed_once();
        return Err(nectarlink_core::ACCESSIBILITY_REQUIRED.into());
    }
    let mouse_or_keys = !matches!(
        input,
        RemoteInput::Laser { .. }
            | RemoteInput::Pad { .. }
            | RemoteInput::PadOff
            | RemoteInput::Magnify { .. }
    );
    if matches!(input, RemoteInput::Move { .. } | RemoteInput::Scroll { .. }) {
        // On the phone's connection itself, which mustn't wait: these are lost until it's back.
        if crate::pointer_out::asked_back() {
            return Ok(());
        }
    } else if mouse_or_keys {
        crate::pointer_out::bring_back();
    }
    let _ = crate::input_share::enter_remote(*peer);
    #[cfg(windows)]
    if mouse_or_keys {
        platform::hidden_admin::input_comes();
    }
    if matches!(input, RemoteInput::Move { .. } | RemoteInput::Button { .. } | RemoteInput::Scroll { .. }) {
        note_pointer_peer(*peer);
    }
    match input {
        RemoteInput::Move { dx, dy } => platform::input::move_relative(dx, dy),
        RemoteInput::Button { button, action } => {
            apply_button(&HELD_BUTTONS, *peer, button, action, mouse_button, platform::input::release_button);
        }
        RemoteInput::Scroll { dx, dy } => platform::input::scroll(dx, dy),
        RemoteInput::Text { text } => platform::input::type_text(&text),
        RemoteInput::Key { key, mods } => platform::input::press_key(&key, &mods),
        #[cfg(any(windows, target_os = "linux"))]
        RemoteInput::Press { at, mods, altgr, caps } => press_position(*peer, at, &mods, altgr, caps),
        // Not offered (`input.positions`): it comes as text.
        #[cfg(not(any(windows, target_os = "linux")))]
        RemoteInput::Press { .. } => {}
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
            apply_gesture(
                &SWITCHER_DRIVERS,
                *peer,
                gesture,
                platform::input::gesture,
                platform::input::close_switcher,
            );
        }
        // These go to `gamepad` through the platform's `remote_pad`, and
        // the magnifier through `magnify`, which answers whether it could.
        RemoteInput::Pad { .. } | RemoteInput::PadOff => {}
        // Through the platform's `remote_hold`, with its session.
        RemoteInput::Hold { .. } => {}
        RemoteInput::Magnify { action } => {
            let _ = magnify(peer, action);
        }
    }
    Ok(())
}

/// How Caps Lock is on the keyboard of the PC that types here by position.
///
/// `CAPS_IO` serializes OS Caps Lock reads/toggles across [`press_position`],
/// [`forget_caps`], and the async `"caps-lock-back"` worker so a leave restore
/// can never run out of order against a key press or quick re-entry.
/// `CAPS_STATE` is held only to read/update in-memory ownership (never across
/// OS I/O or `desktop_ready()`), so [`forget_caps_soon`] never blocks the event
/// loop or Qt thread. Lock order: `CAPS_IO` -> `CAPS_STATE`.
#[cfg(any(windows, target_os = "linux"))]
#[derive(Default)]
struct CapsState {
    /// Idle peer's Caps Lock record and whether [`forget_caps_soon`] asked to
    /// put it back.
    idle: Option<(DeviceId, crate::pointer_flow::CapsThere, bool)>,
    /// Peer whose key press is currently in flight and whether a leave asked to
    /// restore Caps Lock as soon as that press finishes.
    in_flight: Option<(DeviceId, bool)>,
}

#[cfg(any(windows, target_os = "linux"))]
static CAPS_IO: Mutex<()> = Mutex::new(());

#[cfg(any(windows, target_os = "linux"))]
static CAPS_STATE: Mutex<CapsState> = Mutex::new(CapsState { idle: None, in_flight: None });

#[cfg(any(windows, target_os = "linux"))]
fn caps_desktop_ready() -> bool {
    #[cfg(windows)]
    {
        platform::input::desktop_ready()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn put_caps_back_with(
    there: &crate::pointer_flow::CapsThere,
    is_on: impl FnOnce() -> Option<bool>,
    turn_over: impl FnOnce(),
) {
    if there.to_put_back(is_on) {
        turn_over();
    }
}

#[cfg(any(windows, target_os = "linux"))]
#[allow(clippy::too_many_arguments)]
fn apply_press_position(
    io: &Mutex<()>,
    state: &Mutex<CapsState>,
    peer: DeviceId,
    at: u16,
    caps: bool,
    is_on: impl Fn() -> Option<bool>,
    press: impl FnOnce(),
    turn_over: impl Fn(),
    desktop_ready: impl FnOnce() -> bool,
) {
    use nectarlink_core::key_positions;
    let _io = io.lock().unwrap_or_else(|e| e.into_inner());
    let (mut there, prev_to_restore) = {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        let (there, prev) = match guard.idle.take() {
            Some((from, there, false)) if from == peer => (there, None),
            Some((_, other, _)) => (Default::default(), Some(other)),
            None => (Default::default(), None),
        };
        guard.in_flight = Some((peer, false));
        (there, prev)
    };
    if let Some(other) = prev_to_restore {
        put_caps_back_with(&other, &is_on, &turn_over);
    }
    if at == key_positions::CAPS_LOCK {
        there.pressed(caps, &is_on, press, &turn_over);
    } else {
        there.before(caps, &is_on, &turn_over);
        press();
    }
    let forgotten = {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        let forgotten = guard.in_flight.take().is_some_and(|(from, flag)| from == peer && flag);
        if !forgotten {
            guard.idle = Some((peer, there, false));
            return;
        }
        forgotten
    };
    if forgotten {
        if desktop_ready() {
            put_caps_back_with(&there, &is_on, &turn_over);
        } else {
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            if guard.idle.is_none() {
                guard.idle = Some((peer, there, false));
            }
        }
    }
}

/// Schedules Caps Lock restoration for `peer` without blocking on OS I/O.
/// Returns `true` when the caller should spawn a worker to run
/// [`finish_pending_caps_restore`]; returns `false` if a press is in flight
/// (which will restore on exit) or `peer` had no tracked Caps Lock state.
#[cfg(any(windows, target_os = "linux"))]
fn request_caps_forget(state: &Mutex<CapsState>, peer: DeviceId) -> bool {
    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((from, forgotten)) = guard.in_flight.as_mut()
        && *from == peer
    {
        *forgotten = true;
        return false;
    }
    if let Some((from, _, pending)) = guard.idle.as_mut()
        && *from == peer
        && !*pending
    {
        *pending = true;
        return true;
    }
    false
}

/// Finishes an async restore requested by [`request_caps_forget`], serialized
/// on `io` so it cannot interleave with [`apply_press_position`].
#[cfg(any(windows, target_os = "linux"))]
fn finish_pending_caps_restore(
    io: &Mutex<()>,
    state: &Mutex<CapsState>,
    peer: DeviceId,
    only_if_pending: bool,
    desktop_ready: impl FnOnce() -> bool,
    is_on: impl FnOnce() -> Option<bool>,
    turn_over: impl FnOnce(),
) {
    let _io = io.lock().unwrap_or_else(|e| e.into_inner());
    let taken = {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        guard.idle.take_if(|(from, _, pending)| *from == peer && (!only_if_pending || *pending))
    };
    let Some((from, there, _)) = taken else { return };
    if !desktop_ready() {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.idle.is_none() {
            guard.idle = Some((from, there, false));
        }
        return;
    }
    put_caps_back_with(&there, is_on, turn_over);
}

/// A key of another PC's keyboard, by where it is on it (#1450): this PC's
/// own keyboard language says what it does.
#[cfg(any(windows, target_os = "linux"))]
fn press_position(peer: DeviceId, at: u16, mods: &[nectarlink_core::KeyMod], altgr: bool, caps: bool) {
    use nectarlink_core::key_positions;
    use platform::input;
    if key_positions::is_modifier(at) {
        return input::press_alone(at, mods);
    }
    apply_press_position(
        &CAPS_IO,
        &CAPS_STATE,
        peer,
        at,
        caps,
        input::caps_lock_on,
        || input::press_position(at, mods, altgr),
        input::press_caps_lock,
        caps_desktop_ready,
    );
}

/// The mouse of `peer` comes: this PC's Caps Lock is as it was again, and that
/// keyboard's is asked anew.
pub(crate) fn forget_caps(peer: DeviceId) {
    #[cfg(any(windows, target_os = "linux"))]
    finish_pending_caps_restore(
        &CAPS_IO,
        &CAPS_STATE,
        peer,
        false,
        caps_desktop_ready,
        platform::input::caps_lock_on,
        platform::input::press_caps_lock,
    );
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = peer;
}

/// The same as it goes, which the thread every event waits for can say, or the
/// window's: Caps Lock takes a moment, so not on that one.
pub(crate) fn forget_caps_soon(peer: DeviceId) {
    #[cfg(any(windows, target_os = "linux"))]
    if request_caps_forget(&CAPS_STATE, peer) {
        nectarlink_core::threads::spawn("caps-lock-back", move || {
            finish_pending_caps_restore(
                &CAPS_IO,
                &CAPS_STATE,
                peer,
                true,
                caps_desktop_ready,
                platform::input::caps_lock_on,
                platform::input::press_caps_lock,
            );
        });
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = peer;
}

/// A phone's step for this PC's screen magnifier (`crate::magnifier`).
/// Waits like other input while Windows' secure desktop is up; `Err` (sent
/// back as `unsupported`) when this PC can't zoom right now.
pub fn magnify(peer: &DeviceId, action: nectarlink_core::MagnifyAction) -> Result<(), String> {
    #[cfg(windows)]
    if !platform::input::desktop_ready() {
        nectarlink_core::input_drops::dropped(peer, DROP_KIND, "secure_desktop");
        return Ok(());
    }
    tracing::debug!(peer = %peer.short(), kind = ?action, "magnifier step from the phone");
    crate::magnifier::apply(Some(*peer), action)
}

/// Clears any active remote-input state owned by `peer` (e.g. when
/// `remote_input` is turned off).
pub fn stop_all(peer: DeviceId) {
    crate::held_down::not_allowed(peer);
    crate::magnifier::reset_for(peer);
    crate::pointer_in::leave(&peer);
    let _ = crate::input_share::leave_remote_for(peer);
    release_peer(
        &HELD_BUTTONS,
        &SWITCHER_DRIVERS,
        peer,
        platform::input::release_button,
        platform::input::close_switcher,
    );
    forget_pointer_peer(peer);
    crate::gamepad::off(peer);
    hide_laser_for(peer);
    #[cfg(windows)]
    platform::secure_desktop_service::relay::on_peer_gone(&peer);
}

pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::LinkChanged { link: LinkState::Offline { .. }, device, .. }
        | NodeEvent::DeviceRemoved(device) => {
            crate::held_down::gone(*device);
            crate::magnifier::reset_for(*device);
            crate::pointer_in::leave(device);
            let _ = crate::input_share::leave_remote_for(*device);
            release_peer(
                &HELD_BUTTONS,
                &SWITCHER_DRIVERS,
                *device,
                platform::input::release_button,
                platform::input::close_switcher,
            );
            forget_pointer_peer(*device);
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
    fn a_hold_said_again_takes_the_mouse_only_once() {
        let hold = |session, keys: &[&'static str], buttons: &[MouseButton]| nectarlink_core::RemoteHold {
            session,
            n: 1,
            keys: keys.to_vec(),
            buttons: buttons.to_vec(),
        };
        let shift = hold(1, &["shift"], &[]);
        assert!(presses_anew(None, &shift));
        assert!(!presses_anew(Some(&shift), &shift), "every 100 ms, while it stays on");
        assert!(presses_anew(Some(&shift), &hold(1, &["shift", "a"], &[])));
        assert!(presses_anew(Some(&shift), &hold(1, &["shift"], &[MouseButton::Left])));
        assert!(!presses_anew(Some(&hold(1, &["shift", "a"], &[])), &shift), "one that's let go");
        assert!(!presses_anew(Some(&shift), &hold(1, &[], &[])));
        assert!(presses_anew(Some(&shift), &hold(2, &["shift"], &[])), "another connection");
    }

    #[test]
    fn release_peer_only_clears_buttons_and_switcher_owned_by_that_peer() {
        let owned = Mutex::new(HeldButtons::default());
        let switcher = Mutex::new(Vec::new());
        let peer_a = DeviceId([0x11; 32]);
        let peer_b = DeviceId([0x22; 32]);

        apply_button(&owned, peer_a, MouseButton::Left, ButtonAction::Down, |_, _| {}, |_| {});
        apply_button(&owned, peer_a, MouseButton::Right, ButtonAction::Down, |_, _| {}, |_| {});
        apply_gesture(&switcher, peer_a, TouchGesture::SwitcherNext, |_| {}, || {});

        // Unrelated peer B sending SwitcherDone must not close peer A's switcher.
        let mut switcher_done_injected = 0;
        apply_gesture(&switcher, peer_b, TouchGesture::SwitcherDone, |_| switcher_done_injected += 1, || {});
        assert_eq!(switcher_done_injected, 0);

        // Unrelated peer B disconnecting must not touch peer A's buttons or switcher.
        let mut released = Vec::new();
        let mut closed = 0;
        release_peer(&owned, &switcher, peer_b, |btn| released.push(btn), || closed += 1);
        assert!(released.is_empty());
        assert_eq!(closed, 0);

        // If peer B holds Left via pointer_in, disconnecting peer A releases only
        // Right (keeping Left held for peer B) and closes peer A's switcher.
        owned.lock().unwrap().set_mask(peer_b, ButtonSource::PointerIn, 1);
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
        apply_button(&owned, peer_a, MouseButton::Middle, ButtonAction::Down, |_, _| {}, |_| {});
        apply_button(&owned, peer_a, MouseButton::Middle, ButtonAction::Up, |_, _| {}, |_| {});
        apply_gesture(&switcher, peer_a, TouchGesture::SwitcherPrevious, |_| {}, || {});
        apply_gesture(&switcher, peer_a, TouchGesture::SwitcherDone, |_| switcher_done_injected += 1, || {});
        assert_eq!(switcher_done_injected, 1);
        release_peer(&owned, &switcher, peer_a, |btn| released.push(btn), || closed += 1);
        assert_eq!(released, vec![MouseButton::Right, MouseButton::Left]);
        assert_eq!(closed, 1);
    }

    #[test]
    fn mirror_touch_and_global_reset_synchronize_button_ownership() {
        let owned = Mutex::new(HeldButtons::default());
        let switcher = Mutex::new(Vec::new());
        let peer_a = DeviceId([0x33; 32]);
        let peer_b = DeviceId([0x44; 32]);

        // Reverse-mirror touch down is tracked as Left and released on peer stop.
        apply_mirror_touch(&owned, peer_a, TouchAction::Down, || {}, |_| {});
        let mut released = Vec::new();
        release_peer(&owned, &switcher, peer_a, |btn| released.push(btn), || {});
        assert_eq!(released, vec![MouseButton::Left]);

        // Touch up clears ownership so later stop is a no-op.
        apply_mirror_touch(&owned, peer_a, TouchAction::Down, || {}, |_| {});
        apply_mirror_touch(&owned, peer_a, TouchAction::Up, || {}, |_| {});
        released.clear();
        release_peer(&owned, &switcher, peer_a, |btn| released.push(btn), || {});
        assert!(released.is_empty());

        // After a global OS reset (e.g. secure-desktop recovery), stale peer A
        // ownership is cleared so peer B's later release is not suppressed.
        apply_button(&owned, peer_a, MouseButton::Left, ButtonAction::Down, |_, _| {}, |_| {});
        owned.lock().unwrap().clear_all();
        apply_button(&owned, peer_b, MouseButton::Left, ButtonAction::Down, |_, _| {}, |_| {});
        release_peer(&owned, &switcher, peer_b, |btn| released.push(btn), || {});
        assert_eq!(released, vec![MouseButton::Left]);
    }

    #[test]
    fn button_and_switcher_io_never_hold_locks_and_reconcile_concurrent_release() {
        let owned = Mutex::new(HeldButtons::default());
        let switcher = Mutex::new(Vec::new());
        let peer_a = DeviceId([0x55; 32]);

        // While `inject(Down)` is running, the lock must be free so `release_peer`
        // can run immediately without blocking; post-I/O reconciliation then releases Left.
        let mut released_after_down = Vec::new();
        apply_button(
            &owned,
            peer_a,
            MouseButton::Left,
            ButtonAction::Down,
            |_, _| {
                assert!(owned.try_lock().is_ok(), "HELD_BUTTONS must not be held across OS/portal I/O");
                release_peer(&owned, &switcher, peer_a, |_| {}, || {});
            },
            |btn| released_after_down.push(btn),
        );
        assert_eq!(released_after_down, vec![MouseButton::Left]);

        // Same for SwitcherNext: lock is free during portal I/O, and if peer A
        // disconnected while the dialog was open, post-I/O recheck closes the switcher.
        let mut closed_after_io = 0;
        apply_gesture(
            &switcher,
            peer_a,
            TouchGesture::SwitcherNext,
            |_| {
                assert!(
                    switcher.try_lock().is_ok(),
                    "SWITCHER_DRIVERS must not be held across OS/portal I/O"
                );
                release_peer(&owned, &switcher, peer_a, |_| {}, || {});
            },
            || closed_after_io += 1,
        );
        assert_eq!(closed_after_io, 1);

        // SwitcherDone's inject and a mirror touch's inject also run unlocked.
        apply_gesture(&switcher, peer_a, TouchGesture::SwitcherNext, |_| {}, || {});
        let mut done_injected = 0;
        apply_gesture(
            &switcher,
            peer_a,
            TouchGesture::SwitcherDone,
            |_| {
                assert!(switcher.try_lock().is_ok(), "SWITCHER_DRIVERS must not be held across SwitcherDone");
                done_injected += 1;
            },
            || {},
        );
        assert_eq!(done_injected, 1);
        for action in [TouchAction::Down, TouchAction::Move, TouchAction::Up] {
            apply_mirror_touch(
                &owned,
                peer_a,
                action,
                || assert!(owned.try_lock().is_ok(), "HELD_BUTTONS must not be held across mirror touch I/O"),
                |_| {},
            );
        }

        // `release_peer` lets go of both locks before releasing buttons or closing the switcher.
        apply_button(&owned, peer_a, MouseButton::Left, ButtonAction::Down, |_, _| {}, |_| {});
        apply_gesture(&switcher, peer_a, TouchGesture::SwitcherNext, |_| {}, || {});
        let (mut released, mut closed) = (0, 0);
        release_peer(
            &owned,
            &switcher,
            peer_a,
            |_| {
                assert!(owned.try_lock().is_ok() && switcher.try_lock().is_ok());
                released += 1;
            },
            || {
                assert!(owned.try_lock().is_ok() && switcher.try_lock().is_ok());
                closed += 1;
            },
        );
        assert_eq!((released, closed), (1, 1));
    }

    #[test]
    fn a_button_held_by_one_is_never_let_go_by_another() {
        let owned = Mutex::new(HeldButtons::default());
        let (one, two) = (DeviceId([0x61; 32]), DeviceId([0x62; 32]));
        let done = std::cell::RefCell::new(Vec::new());
        let hold = |peer, before, now| {
            let free = || assert!(owned.try_lock().is_ok(), "no lock is held across I/O");
            apply_hold(
                &owned,
                peer,
                before,
                now,
                |button| {
                    free();
                    done.borrow_mut().push((button, true));
                },
                |button| {
                    free();
                    done.borrow_mut().push((button, false));
                },
            );
        };
        let left = (MouseButton::Left, true);
        hold(one, 0, 1);
        hold(two, 0, 1);
        hold(one, 1, 0);
        assert_eq!(done.take(), [left], "the second phone still has it");
        hold(two, 1, 0);
        assert_eq!(done.take(), [(MouseButton::Left, false)]);

        // Another PC's mouse drags with it: that PC's to let go of.
        owned.lock().unwrap().set_mask(two, ButtonSource::PointerIn, 1);
        hold(one, 0, 3);
        hold(one, 3, 0);
        assert_eq!(done.take(), [(MouseButton::Right, true), (MouseButton::Right, false)]);
        owned.lock().unwrap().clear_all();

        // A phone's touch and a leaving phone don't let go of a held one either.
        hold(one, 0, 1);
        apply_mirror_touch(&owned, two, TouchAction::Up, || panic!("lets go of it"), |_| {});
        let switcher = Mutex::new(Vec::new());
        release_peer(&owned, &switcher, one, |_| panic!("it isn't `release_peer`'s"), || {});
        assert_eq!(owned.lock().unwrap().hold_mask(), 1);
        // Owed from the lock screen, where the ownership was cleared: sent again.
        owned.lock().unwrap().clear_all();
        done.take();
        hold(one, 1, 0);
        assert_eq!(done.take(), [(MouseButton::Left, false)]);
    }

    #[test]
    fn another_pcs_mouse_presses_only_what_changed() {
        let owned = Mutex::new(HeldButtons::default());
        let (pc, phone) = (DeviceId([0x11; 32]), DeviceId([0x22; 32]));
        let mut done = Vec::new();
        let mut mouse = |held: u8| {
            apply_mirror_mouse(
                &owned,
                pc,
                held,
                |button, action| {
                    assert!(owned.try_lock().is_ok(), "HELD_BUTTONS must not be held across OS/portal I/O");
                    done.push((button, action));
                },
                |_| panic!("nothing was let go meanwhile"),
            );
        };
        // Moves, a right click, a drag with the left while the middle is pressed.
        for held in [0, 2, 2, 0, 1, 5, 4, 0] {
            mouse(held);
        }
        assert_eq!(
            done,
            [
                (MouseButton::Right, ButtonAction::Down),
                (MouseButton::Right, ButtonAction::Up),
                (MouseButton::Left, ButtonAction::Down),
                (MouseButton::Middle, ButtonAction::Down),
                (MouseButton::Left, ButtonAction::Up),
                (MouseButton::Middle, ButtonAction::Up),
            ]
        );

        // The view ends while a press is on its way: it's let go again, unless
        // another device holds that button too.
        let mut released = 0;
        apply_mirror_mouse(
            &owned,
            pc,
            1,
            |_, _| {
                owned.lock().unwrap().release_source(pc, ButtonSource::MirrorTouch);
            },
            |_| released += 1,
        );
        assert_eq!(released, 1);
        owned.lock().unwrap().set_bit(phone, ButtonSource::Remote, 1);
        apply_mirror_mouse(&owned, pc, 1, |_, _| {}, |_| {});
        assert_eq!(owned.lock().unwrap().release_source(pc, ButtonSource::MirrorTouch), 0);
    }

    #[test]
    fn a_side_button_is_one_key_for_each_press() {
        use nectarlink_core::MirrorMouse;
        let last = Mutex::new(None);
        let (pc, other) = (DeviceId([0x11; 32]), DeviceId([0x22; 32]));
        assert_eq!(side_button_key(&last, pc, MirrorMouse::BACK | 1), Some("left"));
        assert_eq!(side_button_key(&last, pc, MirrorMouse::BACK), None, "still held");
        assert_eq!(side_button_key(&last, pc, 0), None);
        assert_eq!(side_button_key(&last, pc, MirrorMouse::FORWARD), Some("right"));
        // Another PC's press isn't taken for the first one's.
        assert_eq!(side_button_key(&last, other, MirrorMouse::FORWARD), Some("right"));
    }

    #[test]
    fn any_device_that_stepped_the_switcher_can_finish_it() {
        let switcher = Mutex::new(Vec::new());
        let peer_a = DeviceId([0x61; 32]);
        let peer_b = DeviceId([0x62; 32]);
        let peer_c = DeviceId([0x63; 32]);
        let mut done = 0;

        // B opens the switcher and A swipes once: B's Done still lets go of Alt.
        apply_gesture(&switcher, peer_b, TouchGesture::SwitcherNext, |_| {}, || {});
        apply_gesture(&switcher, peer_a, TouchGesture::SwitcherNext, |_| {}, || {});
        apply_gesture(&switcher, peer_b, TouchGesture::SwitcherDone, |_| done += 1, || {});
        assert_eq!(done, 1);
        assert!(switcher.lock().unwrap().is_empty());

        // A's late Done for the switcher that's already closed is ignored.
        apply_gesture(&switcher, peer_a, TouchGesture::SwitcherDone, |_| done += 1, || {});
        assert_eq!(done, 1);

        // A device that never stepped it can't close someone else's switcher.
        apply_gesture(&switcher, peer_a, TouchGesture::SwitcherNext, |_| {}, || {});
        apply_gesture(&switcher, peer_c, TouchGesture::SwitcherDone, |_| done += 1, || {});
        assert_eq!(done, 1);
        apply_gesture(&switcher, peer_a, TouchGesture::SwitcherDone, |_| done += 1, || {});
        assert_eq!(done, 2);

        // With two devices stepping it, the switcher closes when the last one leaves.
        let owned = Mutex::new(HeldButtons::default());
        let mut closed = 0;
        apply_gesture(&switcher, peer_a, TouchGesture::SwitcherNext, |_| {}, || {});
        apply_gesture(&switcher, peer_b, TouchGesture::SwitcherPrevious, |_| {}, || {});
        release_peer(&owned, &switcher, peer_b, |_| {}, || closed += 1);
        assert_eq!(closed, 0);
        release_peer(&owned, &switcher, peer_c, |_| {}, || closed += 1);
        assert_eq!(closed, 0);
        release_peer(&owned, &switcher, peer_a, |_| {}, || closed += 1);
        assert_eq!(closed, 1);
    }

    #[test]
    fn click_state_resets_when_another_device_takes_the_pointer_or_its_driver_leaves() {
        let last = Mutex::new(None);
        let peer_a = DeviceId([0x71; 32]);
        let peer_b = DeviceId([0x72; 32]);

        // The first device, and the same device again, keep their state.
        assert!(!take_pointer_turn(&last, peer_a));
        assert!(!take_pointer_turn(&last, peer_a));
        // Another device taking over resets it.
        assert!(take_pointer_turn(&last, peer_b));
        // A device that isn't driving the pointer leaving changes nothing.
        assert!(!end_pointer_turn(&last, peer_a));
        assert_eq!(*last.lock().unwrap(), Some(peer_b));
        // The driver leaving resets it, and the next device starts clean.
        assert!(end_pointer_turn(&last, peer_b));
        assert!(!take_pointer_turn(&last, peer_a));
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn caps_forget_during_press_restores_without_blocking_caller() {
        let io = Mutex::new(());
        let state = Mutex::new(CapsState::default());
        let peer = DeviceId([0x81; 32]);
        let caps_on = AtomicBool::new(false);
        let toggle = || {
            caps_on.fetch_xor(true, Ordering::SeqCst);
        };
        let is_on = || Some(caps_on.load(Ordering::SeqCst));

        // While `press_position` is mid-key with Caps Lock toggled ON, a leave
        // arrives (`request_caps_forget`). `CAPS_STATE` must be free so the
        // leave never blocks, and `apply_press_position` restores Caps Lock
        // before returning instead of leaving it flipped ON.
        apply_press_position(
            &io,
            &state,
            peer,
            0x1E, // A
            true,
            is_on,
            || {
                assert!(state.try_lock().is_ok(), "CAPS_STATE must not be held across key I/O");
                assert!(caps_on.load(Ordering::SeqCst), "Caps Lock was synced ON for the key");
                assert!(!request_caps_forget(&state, peer), "in-flight press owns the restore");
            },
            toggle,
            || true,
        );
        assert!(!caps_on.load(Ordering::SeqCst), "Caps Lock must be restored to OFF after mid-press leave");
        assert!(state.lock().unwrap().idle.is_none());
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn caps_reentry_before_async_restore_does_not_invert_caps_lock() {
        let io = Mutex::new(());
        let state = Mutex::new(CapsState::default());
        let peer = DeviceId([0x82; 32]);
        let caps_on = AtomicBool::new(false);
        let toggle = || {
            caps_on.fetch_xor(true, Ordering::SeqCst);
        };
        let is_on = || Some(caps_on.load(Ordering::SeqCst));

        // Peer types with Caps Lock ON, then leaves (queues async restore).
        apply_press_position(&io, &state, peer, 0x1E, true, is_on, || {}, toggle, || true);
        assert!(caps_on.load(Ordering::SeqCst));
        assert!(request_caps_forget(&state, peer));

        // Before the async restore worker acquires `io`, the peer re-enters and
        // types a key with Caps Lock ON. The press restores the old visit first,
        // syncs Caps Lock ON for the new visit, and the late worker is a no-op
        // instead of toggling Caps Lock back OFF mid-visit.
        apply_press_position(&io, &state, peer, 0x1E, true, is_on, || {}, toggle, || true);
        assert!(caps_on.load(Ordering::SeqCst));
        finish_pending_caps_restore(&io, &state, peer, true, || true, is_on, toggle);
        assert!(caps_on.load(Ordering::SeqCst), "stale async restore must not invert active visit");

        // When the peer finally leaves cleanly, Caps Lock goes back OFF.
        assert!(request_caps_forget(&state, peer));
        finish_pending_caps_restore(&io, &state, peer, true, || true, is_on, toggle);
        assert!(!caps_on.load(Ordering::SeqCst));
    }
}
