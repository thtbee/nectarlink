// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Keys that stay down for a phone (`crate::held_down`). `SendInput` leaves a
//! key down until something lets go of it, this process or another, and doesn't
//! repeat it.

use std::sync::OnceLock;

use nectarlink_desktop_logic::held_input::{WindowsKey, windows_repeats};
use windows::Win32::UI::{
    Input::KeyboardAndMouse::{VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_SNAPSHOT},
    WindowsAndMessaging::{
        SPI_GETKEYBOARDDELAY, SPI_GETKEYBOARDSPEED, SYSTEM_PARAMETERS_INFO_ACTION,
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    },
};

use super::*;

/// The keys phones have down now. Nothing else here presses or lets go of one.
static DOWN: Mutex<Vec<WindowsKey>> = Mutex::new(Vec::new());

fn down() -> std::sync::MutexGuard<'static, Vec<WindowsKey>> {
    DOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// `inputs` without the events of keys phones have down: Ctrl of a shortcut mustn't
/// let go of the Ctrl a phone holds, which does for the shortcut too.
pub(super) fn without_held(inputs: &[INPUT]) -> Vec<INPUT> {
    let down = down();
    inputs
        .iter()
        .filter(|input| {
            if input.r#type != INPUT_KEYBOARD {
                return true;
            }
            // SAFETY: `ki` is the field of a keyboard event.
            let key = unsafe { input.Anonymous.ki };
            let has = |flag: KEYBD_EVENT_FLAGS| key.dwFlags.0 & flag.0 != 0;
            if has(KEYEVENTF_UNICODE) {
                return true;
            }
            let by_scan = has(KEYEVENTF_SCANCODE);
            !down.iter().any(|held| {
                if by_scan {
                    held.is_at(key.wScan, has(KEYEVENTF_EXTENDEDKEY))
                } else {
                    held.is_vk(key.wVk.0)
                }
            })
        })
        .copied()
        .collect()
}

/// A key as it's held: what it was on the keyboard language in use at that time.
#[derive(Clone, Copy, Debug)]
pub struct HeldKey {
    key: WindowsKey,
    /// Shift and AltGr that a sign needs here. Down only for the moment it's
    /// pressed, so other keys don't get them.
    shift: bool,
    altgr: bool,
}

/// The key called `name` (`nectarlink_core::held_keys`) on the keyboard of the
/// window typed into.
pub fn held_key(name: &str) -> Option<HeldKey> {
    let layout = foreground_layout();
    let mut chars = name.chars();
    let (vk, extended, shift, altgr) = match (name, chars.next(), chars.next()) {
        ("ctrl", ..) => (VK_LCONTROL, false, false, false),
        ("alt", ..) => (VK_LMENU, false, false, false),
        ("shift", ..) => (VK_LSHIFT, false, false, false),
        (_, Some(sign), None) if !sign.is_ascii_alphanumeric() => {
            let (vk, shift, altgr) = sign_key(sign, layout)?;
            (vk, false, shift, altgr)
        }
        _ => match resolve_key(name)? {
            (vk, extended, []) => (vk, extended, false, false),
            // A shortcut, not a key.
            _ => return None,
        },
    };
    // Games read the scan code. Print Screen's isn't the one Windows gives for it.
    let scan = if vk == VK_SNAPSHOT {
        0x37
    } else {
        // SAFETY: a plain query about a keyboard layout.
        (unsafe { MapVirtualKeyExW(u32::from(vk.0), MAPVK_VK_TO_VSC, Some(layout)) } & 0xFF) as u16
    };
    Some(HeldKey { key: WindowsKey { vk: vk.0, scan, extended }, shift, altgr })
}

/// The key that types `sign` on `layout`, and whether with Shift or AltGr. A
/// keyboard that can't type it gets the key in its place on a US one, which is
/// what shortcuts go by.
pub(super) fn sign_key(sign: char, layout: HKL) -> Option<(VIRTUAL_KEY, bool, bool)> {
    let unit = u16::try_from(u32::from(sign)).ok()?;
    // SAFETY: a plain query about a keyboard layout.
    let found = unsafe { VkKeyScanExW(unit, layout) };
    if found == -1 {
        return WindowsKey::us_sign(sign).map(|vk| (VIRTUAL_KEY(vk), false, false));
    }
    let [vk, mods] = (found as u16).to_le_bytes();
    Some((VIRTUAL_KEY(u16::from(vk)), mods & 1 != 0, mods & 6 == 6))
}

impl HeldKey {
    /// For the second copy.
    pub fn code(&self) -> Option<u32> {
        Some(self.key.code())
    }

    pub fn of_code(code: u32) -> Option<Self> {
        WindowsKey::of_code(code).map(|key| Self { key, shift: false, altgr: false })
    }

    fn event(&self, up: bool) -> INPUT {
        let mut input = layout_key_input(VIRTUAL_KEY(self.key.vk), self.key.scan, up);
        if self.key.extended {
            // SAFETY: `layout_key_input` makes a keyboard event.
            unsafe { input.Anonymous.ki.dwFlags |= KEYEVENTF_EXTENDEDKEY };
        }
        input
    }

    /// The key going down, with what it needs around it.
    pub(super) fn press(&self) -> Vec<INPUT> {
        let mut around = Vec::new();
        if self.shift {
            around.push(key_positions::LEFT_SHIFT);
        }
        if self.altgr {
            around.push(key_positions::RIGHT_ALT);
        }
        let mut inputs: Vec<INPUT> = around.iter().map(|&at| position_input(at, false, false)).collect();
        inputs.push(self.event(false));
        inputs.extend(around.iter().rev().map(|&at| position_input(at, true, false)));
        inputs
    }

    pub(super) fn release(&self) -> INPUT {
        self.event(true)
    }
}

/// Presses `held`, which stays down.
pub fn hold_key(held: &HeldKey) -> bool {
    // Not Shift, when a phone has it down itself.
    let inputs = without_held(&held.press());
    down().push(held.key);
    send_raw(&inputs)
}

/// Presses `held` once more while it's down.
pub fn repeat_held_key(held: &HeldKey) {
    // Without its own event being left out: it's one of those that are down.
    let inputs = held.press();
    let own = inputs.len() / 2;
    let mut around = without_held(&inputs[..own]);
    around.push(held.event(false));
    around.extend(without_held(&inputs[own + 1..]));
    send_raw(&around);
}

/// Lets go of `held`. `false` when Windows didn't take it.
pub fn let_go_of_key(held: &HeldKey) -> bool {
    // First, so that a shortcut in between lets go of its own Ctrl.
    down().retain(|key| *key != held.key);
    send_raw(&[held.release()])
}

/// Lets go of a button that another copy of NectarLink pressed.
pub fn release_button_of_another_copy(button: MouseButton) {
    // Notes which physical button that is with the user's setting.
    let _ = press_flag(button);
    release_button(button);
}

/// Whether what's sent now reaches the program in front: not at the lock screen or
/// an administrator prompt (which are looked for anew), nor while another user is
/// in front or Remote Desktop is disconnected, nor while an
/// administrator's window has the focus, which Windows keeps input from, releases
/// too, without an error.
pub fn held_input_reaches() -> bool {
    static ELEVATED: OnceLock<bool> = OnceLock::new();
    if !look_at_desktop() || crate::platform::secure_desktop::no_input_desktop() {
        return false;
    }
    // SAFETY: a plain query.
    let front = unsafe { GetForegroundWindow() };
    *ELEVATED.get_or_init(super::super::elevated::is_elevated)
        || super::super::stuck_pointer::elevated(front) != Some(true)
}

/// Buttons stay down too when the program that pressed them ends.
pub fn held_buttons_outlive_us() -> bool {
    true
}

/// The user's keyboard settings.
pub fn held_key_repeats() -> Option<(Duration, Duration)> {
    let read = |what: SYSTEM_PARAMETERS_INFO_ACTION, usual: u32| {
        let mut value = usual;
        // SAFETY: both settings write one 32-bit number.
        let read = unsafe {
            SystemParametersInfoW(
                what,
                0,
                Some((&raw mut value).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        if read.is_ok() { value } else { usual }
    };
    Some(windows_repeats(read(SPI_GETKEYBOARDDELAY, 1), read(SPI_GETKEYBOARDSPEED, 31)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each event's key, scan code, and whether it goes up.
    fn events(inputs: &[INPUT]) -> Vec<(u16, u16, bool)> {
        inputs
            .iter()
            .map(|input| {
                // SAFETY: only keyboard events here.
                let key = unsafe { input.Anonymous.ki };
                (key.wVk.0, key.wScan, key.dwFlags.0 & KEYEVENTF_KEYUP.0 != 0)
            })
            .collect()
    }

    #[test]
    fn a_shortcut_leaves_a_held_ctrl_alone() {
        let ctrl = WindowsKey { vk: VK_LCONTROL.0, scan: 0x1D, extended: false };
        let copy = [
            vk_input(VK_CONTROL, false, false),
            vk_input(VK_C, false, false),
            vk_input(VK_C, false, true),
            vk_input(VK_CONTROL, false, true),
            position_input(key_positions::LEFT_CTRL, true, false),
            mouse_input(0, 0, 0, MOUSEEVENTF_WHEEL),
        ];
        assert_eq!(without_held(&copy).len(), 6);
        down().push(ctrl);
        let left = without_held(&copy);
        down().retain(|key| *key != ctrl);
        assert_eq!(events(&left[..2]), [(VK_C.0, 0, false), (VK_C.0, 0, true)]);
        assert_eq!(left.len(), 3, "and the wheel");
    }

    #[test]
    fn a_held_key_has_its_scan_code_and_only_its_own_release() {
        let print = held_key("print_screen").expect("Print Screen");
        assert_eq!((print.key.vk, print.key.scan, print.key.extended), (VK_SNAPSHOT.0, 0x37, true));
        let shift = held_key("shift").expect("Shift");
        assert_eq!(events(&shift.press()), [(VK_LSHIFT.0, 0x2A, false)]);
        assert_eq!(events(&[shift.release()]), [(VK_LSHIFT.0, 0x2A, true)]);
        for name in
            nectarlink_core::remote_keys::NAMED.iter().chain(nectarlink_core::remote_keys::NAMED_WITH_HOLD)
        {
            assert!(held_key(name).is_some(), "{name}");
        }
        assert!(held_key("copy").is_none());
        // Shift of a German "/" goes down and up around it.
        let slash =
            HeldKey { key: WindowsKey { vk: 0x37, scan: 0x08, extended: false }, shift: true, altgr: false };
        let ups: Vec<bool> = events(&slash.press()).iter().map(|event| event.2).collect();
        assert_eq!(ups, [false, false, true]);
    }
}
