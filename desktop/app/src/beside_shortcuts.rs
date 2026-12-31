// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The global shortcuts for a phone beside the PC (#1411, #1633): the mouse to
//! it and back, Beside this PC on or off on each side, and locking the
//! phone. None has keys until the user sets them in Settings › Shortcuts and
//! rules.
//!
//! The platform's tray registers them with the app's other shortcuts and
//! hands them to [`run`]. Linux doesn't move its mouse to a phone
//! (`pointer_out`), so it has only the one that locks the phone,
//! and macOS has no global shortcuts yet.

use nectarlink_core::{DeviceId, Error, FeatureState, LinkState, MirrorInput};

use crate::{core_host, i18n::tr, mirror, settings::Settings};

/// What a shortcut does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// The mouse to the device beside the PC, or back.
    Switch,
    /// Locks the phone, wherever the mouse is.
    Lock,
    /// Beside this PC on the left, or off.
    Left,
    /// The same on the right.
    Right,
    /// The same at the top (#1450).
    Top,
    /// Keeps the mouse on this PC, or lets it go over again.
    Stay,
}

/// The keys of each, as Settings writes them (`"Ctrl+Alt+P"`); empty for none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keys {
    pub switch: String,
    pub lock: String,
    pub left: String,
    pub right: String,
    pub top: String,
    pub stay: String,
}

impl Keys {
    pub fn of(settings: &Settings) -> Self {
        Keys {
            switch: settings.beside_switch_hotkey.clone(),
            lock: settings.lock_phone_hotkey.clone(),
            left: settings.beside_left_hotkey.clone(),
            right: settings.beside_right_hotkey.clone(),
            top: settings.beside_top_hotkey.clone(),
            stay: settings.mouse_stays_hotkey.clone(),
        }
    }
}

/// A shortcut was pressed.
pub fn run(action: Action) {
    match action {
        Action::Lock => lock_phone(),
        #[cfg(windows)]
        Action::Switch => crate::pointer_out::switch(),
        #[cfg(windows)]
        Action::Left => crate::bridge::prefs::toggle_beside("left"),
        #[cfg(windows)]
        Action::Right => crate::bridge::prefs::toggle_beside("right"),
        #[cfg(windows)]
        Action::Top => crate::bridge::prefs::toggle_beside("top"),
        #[cfg(windows)]
        Action::Stay => crate::bridge::prefs::toggle_mouse_stays(),
        #[cfg(not(windows))]
        Action::Switch | Action::Left | Action::Right | Action::Top | Action::Stay => {}
    }
}

/// The device the main window shows.
fn selected() -> Option<DeviceId> {
    let row = usize::try_from(crate::bridge::app::current_device()).ok()?;
    core_host::try_host()?.hub.read(|s| s.devices.get(row).map(|d| d.id))
}

/// The phone the main window shows, or the one there is.
pub fn phone_shown() -> Option<DeviceId> {
    let selected = selected();
    core_host::try_host()?.hub.read(|s| s.the_phone(selected.as_ref()).map(|d| d.id))
}

/// Which device a shortcut puts beside the PC: the last one that was, while
/// it's paired, or else the phone the app shows or the only one there is.
pub fn device_to_put_beside() -> Option<DeviceId> {
    let last = crate::settings::phone_beside_last().parse::<DeviceId>().ok();
    let selected = selected();
    core_host::try_host()?.hub.read(|s| {
        if let Some(last) = s.devices.iter().find(|d| Some(d.id) == last) {
            return Some(last.id);
        }
        let mut phones = s.devices.iter().filter(|d| !d.is_pc());
        s.the_phone(selected.as_ref())
            .or_else(|| phones.next().filter(|_| phones.next().is_none()))
            .map(|d| d.id)
    })
}

/// Locks the phone the mouse is on, or the one beside the PC, or else the one
/// the app shows.
fn lock_phone() {
    #[cfg(any(windows, target_os = "macos"))]
    if crate::pointer_out::lock_phone_there() {
        return;
    }
    #[cfg(any(windows, target_os = "macos"))]
    let beside = crate::pointer_out::beside();
    #[cfg(not(any(windows, target_os = "macos")))]
    let beside: Vec<DeviceId> = Vec::new();
    let selected = selected();
    let phone = core_host::try_host().and_then(|host| {
        host.hub.read(|s| {
            // The one the mouse was on last first.
            let last = crate::settings::phone_beside_last();
            let beside = s
                .devices
                .iter()
                .filter(|d| {
                    beside.contains(&d.id) && !d.is_pc() && matches!(d.link, LinkState::Online { .. })
                })
                .min_by_key(|d| d.id.to_string() != last);
            beside.or_else(|| s.the_phone(selected.as_ref())).map(|d| d.id)
        })
    });
    match phone {
        Some(phone) => lock(phone),
        None => say(crate::bridge::app::describe(&Error::Offline)),
    }
}

/// Why a phone can't be locked from here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CantLock {
    /// It doesn't take this PC's input: no Assist or Elevated, or mirroring
    /// is off for this PC.
    NoControl,
    /// It takes the key only while it's mirrored or has this PC's mouse
    /// (from before `mirror.lock`).
    TooOld,
}

/// Whether a phone takes the lock key now. `hdc`: its input goes through HDC;
/// `controlled`: it takes this PC's input; `offers_lock`: without being
/// mirrored too; `mirrored`: this PC shows its screen.
fn can_lock(hdc: bool, controlled: bool, offers_lock: bool, mirrored: bool) -> Result<(), CantLock> {
    match (controlled, offers_lock || mirrored) {
        _ if hdc => Ok(()),
        (true, true) => Ok(()),
        (true, false) => Err(CantLock::TooOld),
        (false, _) => Err(CantLock::NoControl),
    }
}

/// Locks `phone`, or says why it can't.
pub fn lock(phone: DeviceId) {
    let window = mirror::Window::screen(phone);
    let controlled = core_host::try_host().is_some_and(|host| {
        host.hub.read(|s| {
            let control = s.matrices.get(&phone).and_then(|m| m.state("mirroring.control"));
            control == Some(FeatureState::Available)
        })
    });
    let offers_lock =
        core_host::node().is_some_and(|node| node.peer_offers(phone, nectarlink_core::MIRROR_LOCK));
    let mirrored = mirror::phase(&window) == Some(mirror::Phase::Showing);
    match can_lock(crate::hdc::controls(&window), controlled, offers_lock, mirrored) {
        Ok(()) => mirror::input(window, MirrorInput::Key { key: nectarlink_core::mirror_keys::LOCK.into() }),
        Err(CantLock::NoControl) => say(tr!(
            "Shortcuts",
            "To lock the phone from this PC, turn on Assist or Elevated on it and let this PC mirror it."
        )),
        Err(CantLock::TooOld) => {
            say(tr!("Shortcuts", "Update NectarLink on the phone to lock it from this PC."))
        }
    }
}

/// No device is around the monitors, or none on that side, so there's nowhere
/// for the mouse to go.
pub fn say_beside_is_off() {
    say(tr!("Shortcuts", "No device is beside this PC. Put one there in Settings › Control."));
}

/// Whether the mouse stays on this PC now. A notification: the window is seldom open when
/// the shortcut is pressed, and one takes the place of the last.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn tell_whether_it_stays(stays: bool) {
    crate::platform::toast::show(whether_it_stays_toast(stays, &crate::settings::mouse_stays_keys()));
}

fn whether_it_stays_toast(stays: bool, keys: &str) -> crate::platform::toast::Toast {
    let (title, body) = if !stays {
        (tr!("Shortcuts", "The mouse can go over again"), String::new())
    } else if keys.is_empty() {
        let body = tr!(
            "Shortcuts",
            "Turn off Keep the mouse on this PC in Settings › Control to let it go over again."
        );
        (tr!("Shortcuts", "The mouse stays on this PC"), body)
    } else {
        let body = tr!("Shortcuts", "To let it go over again, press %1.", keys);
        (tr!("Shortcuts", "The mouse stays on this PC"), body)
    };
    toast("stays".into(), title, body)
}

/// The device beside the PC couldn't take the mouse. `too_old`: it takes it at
/// its sides, but is from before it did at its bottom edge.
pub fn say_cant_go_over(error: &Error, too_old: bool, pc: bool) {
    say(match error {
        Error::Unsupported if too_old => {
            tr!("Shortcuts", "Update NectarLink on the other device to use the mouse there from this edge.")
        }
        Error::Unsupported if !pc => {
            tr!("Shortcuts", "The phone can't take the mouse right now. Check that Elevated is on.")
        }
        other => crate::bridge::app::describe(other),
    });
}

/// The toast group of [`tell_asks_first`].
pub const TOAST_GROUP: &str = "beside";

/// The phone keeps this PC's mouse out while it isn't mirrored: "Ask before
/// sharing my screen" is on for this PC. A system notification, as the
/// NectarLink window is seldom open when the mouse is at the edge.
pub fn tell_asks_first(device: DeviceId) {
    let name = core_host::try_host().and_then(|host| host.hub.read(|s| s.name_of(&device)));
    crate::platform::toast::show(asks_first_toast(device, name));
}

/// Another mouse is on the device already, or its own is somewhere else.
pub fn tell_busy(device: DeviceId) {
    let name = core_host::try_host().and_then(|host| host.hub.read(|s| s.name_of(&device)));
    let body = tr!("Shortcuts", "Another mouse is there right now. Bring that one back first.");
    crate::platform::toast::show(cant_go_over_toast(device, name, body));
}

/// The device the shortcut takes the mouse to can't have it now: it's offline,
/// or it's `connected` and its monitor is away, say.
pub fn say_not_there(connected: bool) {
    say(if connected {
        tr!(
            "Shortcuts",
            "That device has no place at the monitors connected now. Put it at one in Settings › Control."
        )
    } else {
        crate::bridge::app::describe(&Error::Offline)
    });
}

/// The device shows this PC's screen, as one more monitor or in a window.
pub fn say_it_shows_this_pc(device: DeviceId) {
    let name = core_host::try_host().and_then(|host| host.hub.read(|s| s.name_of(&device)));
    let name = name.unwrap_or_else(|| tr!("App", "Your phone"));
    say(tr!("Shortcuts", "%1 shows this PC's screen now, so the mouse can't go over to it.", name));
}

/// Another computer's mouse is on this one.
pub fn say_another_mouse_is_here() {
    say(another_mouse_is_here());
}

/// The same for a push at the edge of `device`, when the window is seldom open.
pub fn tell_another_mouse_is_here(device: DeviceId) {
    let name = core_host::try_host().and_then(|host| host.hub.read(|s| s.name_of(&device)));
    crate::platform::toast::show(cant_go_over_toast(device, name, another_mouse_is_here()));
}

/// A push at the edge of `device` while macOS keeps the keyboard for one app.
pub fn tell_keys_are_kept(device: DeviceId) {
    let name = core_host::try_host().and_then(|host| host.hub.read(|s| s.name_of(&device)));
    let body = tr!(
        "Shortcuts",
        "A password field on this Mac has the keyboard. Leave it first, or turn off Secure Keyboard Entry in Terminal."
    );
    crate::platform::toast::show(cant_go_over_toast(device, name, body));
}

fn another_mouse_is_here() -> String {
    tr!("Shortcuts", "Another PC's mouse is on this PC. Bring it back first.")
}

fn asks_first_toast(device: DeviceId, name: Option<String>) -> crate::platform::toast::Toast {
    cant_go_over_toast(device, name, crate::bridge::app::describe(&Error::AsksFirst))
}

fn cant_go_over_toast(device: DeviceId, name: Option<String>, body: String) -> crate::platform::toast::Toast {
    let name = name.unwrap_or_else(|| tr!("App", "Your phone"));
    toast(device.to_string(), tr!("Shortcuts", "The mouse can't go over to %1 yet", name), body)
}

fn toast(key: String, title: String, body: String) -> crate::platform::toast::Toast {
    crate::platform::toast::Toast {
        device: TOAST_GROUP.into(),
        key,
        title,
        body,
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    }
}

fn say(message: String) {
    crate::bridge::app::show_message(message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_is_locked_only_where_it_takes_the_key() {
        assert_eq!(can_lock(false, true, true, false), Ok(()));
        assert_eq!(can_lock(false, true, false, true), Ok(()), "an older phone, while it's mirrored");
        assert_eq!(can_lock(false, true, false, false), Err(CantLock::TooOld));
        assert_eq!(can_lock(false, false, true, true), Err(CantLock::NoControl));
        assert_eq!(can_lock(true, false, false, false), Ok(()), "a HarmonyOS phone through HDC");
    }

    /// The way back is always said.
    #[test]
    fn a_mouse_that_stays_says_how_it_goes_over_again() {
        let toast = whether_it_stays_toast(true, "Ctrl+Alt+L");
        assert!(toast.body.contains("Ctrl+Alt+L"), "{}", toast.body);
        assert!(!whether_it_stays_toast(true, "").body.is_empty());
        let over = whether_it_stays_toast(false, "Ctrl+Alt+L");
        assert_ne!(over.title, toast.title);
        assert_eq!((over.device, over.key), (toast.device, toast.key), "one takes the other's place");
    }

    #[test]
    fn no_shortcut_has_keys_until_the_user_sets_them() {
        assert_eq!(Keys::of(&Settings::default()), Keys::default());
    }
}
