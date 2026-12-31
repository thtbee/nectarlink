// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A Mac's mouse and keyboard on their way to a device beside it (#1807): what
//! `mac/pointer_hooks.rs` works out from the events macOS shows it. Kept free of
//! CoreGraphics, so it's tested on every system.
//!
//! The flow (`pointer_out`) knows keys as Windows does, by virtual-key code and
//! scan code. Command goes as Ctrl, Control as the Windows key and Option as
//! Alt, so Command+C copies on a PC too. To another Mac they turn back into
//! what they were.

use std::time::Duration;

use crate::{
    mac_input as mac,
    pointer_flow::{Bounds, Edges, Side, vk},
};

/// A key as the flow knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapKey {
    pub code: u16,
    /// Where it is on a PC's keyboard (scan code set 1), and whether that comes after an `E0`.
    pub scan: u16,
    pub extended: bool,
}

const VK_ISO_SECTION: u16 = 0x0A;
const VK_ANSI_GRAVE: u16 = 0x32;
pub const VK_COMMAND: u16 = 0x37;
pub const VK_RIGHT_COMMAND: u16 = 0x36;
pub const VK_SHIFT: u16 = 0x38;
pub const VK_CAPS_LOCK: u16 = 0x39;
pub const VK_OPTION: u16 = 0x3A;
pub const VK_CONTROL: u16 = 0x3B;
pub const VK_RIGHT_SHIFT: u16 = 0x3C;
pub const VK_RIGHT_OPTION: u16 = 0x3D;
pub const VK_RIGHT_CONTROL: u16 = 0x3E;

/// The Mac's virtual keycode, the PC's code on a US keyboard and its scan code
/// (with `0xE000` for one after an `E0`).
const KEYS: &[(u16, u16, u16)] = &[
    (mac::VK_ANSI_A, 0x41, 0x1E),
    (mac::VK_ANSI_S, 0x53, 0x1F),
    (mac::VK_ANSI_D, 0x44, 0x20),
    (mac::VK_ANSI_F, 0x46, 0x21),
    (mac::VK_ANSI_H, 0x48, 0x23),
    (mac::VK_ANSI_G, 0x47, 0x22),
    (mac::VK_ANSI_Z, 0x5A, 0x2C),
    (mac::VK_ANSI_X, 0x58, 0x2D),
    (mac::VK_ANSI_C, 0x43, 0x2E),
    (mac::VK_ANSI_V, 0x56, 0x2F),
    (mac::VK_ANSI_B, 0x42, 0x30),
    (mac::VK_ANSI_Q, 0x51, 0x10),
    (mac::VK_ANSI_W, 0x57, 0x11),
    (mac::VK_ANSI_E, 0x45, 0x12),
    (mac::VK_ANSI_R, 0x52, 0x13),
    (mac::VK_ANSI_Y, 0x59, 0x15),
    (mac::VK_ANSI_T, 0x54, 0x14),
    (mac::VK_ANSI_1, 0x31, 0x02),
    (mac::VK_ANSI_2, 0x32, 0x03),
    (mac::VK_ANSI_3, 0x33, 0x04),
    (mac::VK_ANSI_4, 0x34, 0x05),
    (mac::VK_ANSI_5, 0x35, 0x06),
    (mac::VK_ANSI_6, 0x36, 0x07),
    (mac::VK_ANSI_7, 0x37, 0x08),
    (mac::VK_ANSI_8, 0x38, 0x09),
    (mac::VK_ANSI_9, 0x39, 0x0A),
    (mac::VK_ANSI_0, 0x30, 0x0B),
    (0x1B, 0xBD, 0x0C), // -
    (0x18, 0xBB, 0x0D), // =
    (0x21, 0xDB, 0x1A), // [
    (0x1E, 0xDD, 0x1B), // ]
    (0x29, 0xBA, 0x27), // ;
    (0x27, 0xDE, 0x28), // '
    (0x2A, 0xDC, 0x2B), // \
    (0x2B, 0xBC, 0x33), // ,
    (0x2F, 0xBE, 0x34), // .
    (0x2C, 0xBF, 0x35), // /
    (mac::VK_ANSI_O, 0x4F, 0x18),
    (mac::VK_ANSI_U, 0x55, 0x16),
    (mac::VK_ANSI_I, 0x49, 0x17),
    (mac::VK_ANSI_P, 0x50, 0x19),
    (mac::VK_ANSI_L, 0x4C, 0x26),
    (mac::VK_ANSI_J, 0x4A, 0x24),
    (mac::VK_ANSI_K, 0x4B, 0x25),
    (mac::VK_ANSI_N, 0x4E, 0x31),
    (mac::VK_ANSI_M, 0x4D, 0x32),
    (mac::VK_RETURN, vk::RETURN, 0x1C),
    (mac::VK_TAB, vk::TAB, 0x0F),
    (mac::VK_SPACE, vk::SPACE, 0x39),
    (mac::VK_DELETE, vk::BACK, 0x0E),
    (mac::VK_ESCAPE, vk::ESCAPE, 0x01),
    (VK_COMMAND, vk::LCONTROL, 0x1D),
    (VK_RIGHT_COMMAND, vk::RCONTROL, 0xE01D),
    (VK_SHIFT, vk::LSHIFT, 0x2A),
    (VK_RIGHT_SHIFT, vk::RSHIFT, 0x36),
    (VK_CAPS_LOCK, vk::CAPITAL, 0x3A),
    (VK_OPTION, vk::LMENU, 0x38),
    (VK_RIGHT_OPTION, vk::RMENU, 0xE038),
    (VK_CONTROL, vk::LWIN, 0xE05B),
    (VK_RIGHT_CONTROL, vk::RWIN, 0xE05C),
    // The number pad, which always types digits on a Mac.
    (0x52, 0x60, 0x52),
    (0x53, 0x61, 0x4F),
    (0x54, 0x62, 0x50),
    (0x55, 0x63, 0x51),
    (0x56, 0x64, 0x4B),
    (0x57, 0x65, 0x4C),
    (0x58, 0x66, 0x4D),
    (0x59, 0x67, 0x47),
    (0x5B, 0x68, 0x48),
    (0x5C, 0x69, 0x49),
    (0x41, 0x6E, 0x53),         // .
    (0x43, 0x6A, 0x37),         // *
    (0x45, 0x6B, 0x4E),         // +
    (0x4B, 0x6F, 0xE035),       // /
    (0x4E, 0x6D, 0x4A),         // -
    (0x51, 0x92, 0x59),         // =
    (0x4C, vk::RETURN, 0xE01C), // Enter
    // Japanese keyboards: Yen, Ro, Eisu and Kana.
    (0x5D, 0xDC, 0x7D),
    (0x5E, 0xE2, 0x73),
    (0x66, 0x1D, 0x7B),
    (0x68, 0x1C, 0x79),
    (mac::VK_F1, 0x70, 0x3B),
    (mac::VK_F2, 0x71, 0x3C),
    (mac::VK_F3, 0x72, 0x3D),
    (mac::VK_F4, 0x73, 0x3E),
    (mac::VK_F5, 0x74, 0x3F),
    (mac::VK_F6, 0x75, 0x40),
    (mac::VK_F7, 0x76, 0x41),
    (mac::VK_F8, 0x77, 0x42),
    (mac::VK_F9, 0x78, 0x43),
    (mac::VK_F10, 0x79, 0x44),
    (mac::VK_F11, 0x7A, 0x57),
    (mac::VK_F12, 0x7B, 0x58),
    (mac::VK_HOME, vk::HOME, 0xE047),
    (mac::VK_PAGE_UP, vk::PRIOR, 0xE049),
    (mac::VK_FORWARD_DELETE, vk::DELETE, 0xE053),
    (mac::VK_END, vk::END, 0xE04F),
    (mac::VK_PAGE_DOWN, vk::NEXT, 0xE051),
    (mac::VK_LEFT_ARROW, vk::LEFT, 0xE04B),
    (mac::VK_RIGHT_ARROW, vk::RIGHT, 0xE04D),
    (mac::VK_DOWN_ARROW, vk::DOWN, 0xE050),
    (mac::VK_UP_ARROW, vk::UP, 0xE048),
];

/// The key with the Mac's `keycode`, which types `typed` with what's held.
/// `iso`: the keyboard is a European one, with a key more beside the left Shift.
///
/// A shortcut goes by its letter, which the Mac's language may have elsewhere
/// than a US keyboard: `typed` says which it is there.
pub fn key(keycode: u16, typed: &str, iso: bool) -> Option<TapKey> {
    let (code, scan) = match (keycode, iso) {
        // macOS gives these two each other's code on a European keyboard.
        (VK_ISO_SECTION, _) | (VK_ANSI_GRAVE, false) => (0xC0, 0x29),
        (VK_ANSI_GRAVE, true) => (0xE2, 0x56),
        _ => KEYS.iter().find(|(key, ..)| *key == keycode).map(|&(_, code, scan)| (code, scan))?,
    };
    let mut chars = typed.chars();
    let letter = match (chars.next(), chars.next()) {
        // The number pad's digits are keys of their own.
        (Some(c), None) if c.is_ascii_alphanumeric() && !(0x60..=0x6F).contains(&code) && code >= 0x30 => {
            Some(c.to_ascii_uppercase() as u16)
        }
        _ => None,
    };
    let extended = scan & 0xE000 != 0;
    // Digits stay where they are: a French keyboard types them with Shift, on a PC too.
    let code = letter.filter(|c| (0x41..=0x5A).contains(c)).unwrap_or(code);
    Some(TapKey { code, scan: scan & 0xFF, extended })
}

/// Whether the modifier `keycode` is down, from the flags of the event that
/// says one changed: they tell left from right (`NX_DEVICE*KEYMASK`). `None`
/// for a key that isn't one; Caps Lock says each press once, as down.
pub fn modifier_down(keycode: u16, flags: u64) -> Option<bool> {
    let bit = match keycode {
        VK_CONTROL => 0x0001,
        VK_SHIFT => 0x0002,
        VK_RIGHT_SHIFT => 0x0004,
        VK_COMMAND => 0x0008,
        VK_RIGHT_COMMAND => 0x0010,
        VK_OPTION => 0x0020,
        VK_RIGHT_OPTION => 0x0040,
        VK_RIGHT_CONTROL => 0x2000,
        VK_CAPS_LOCK => return Some(true),
        _ => return None,
    };
    Some(flags & bit != 0)
}

/// `kCGEventFlagMaskAlphaShift`: Caps Lock is on.
pub const FLAG_CAPS: u64 = 1 << 16;

/// The modifiers in `flags` as the flow knows them (`MOD_*` bits).
pub fn modifiers(flags: u64) -> u32 {
    use crate::pointer_flow::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};
    [
        (mac::FLAG_COMMAND, MOD_CONTROL),
        (mac::FLAG_CONTROL, MOD_WIN),
        (mac::FLAG_ALTERNATE, MOD_ALT),
        (mac::FLAG_SHIFT, MOD_SHIFT),
    ]
    .into_iter()
    .filter(|(flag, _)| flags & flag != 0)
    .fold(0, |mods, (_, bit)| mods | bit)
}

/// Control+Option+Esc: the way back that works whatever else happens.
pub fn is_way_back(keycode: u16, flags: u64) -> bool {
    let both = mac::FLAG_CONTROL | mac::FLAG_ALTERNATE;
    keycode == mac::VK_ESCAPE && flags & both == both
}

/// Where a move that left the cursor at (`x`, `y`) would have gone: macOS stops
/// it at the edge of the screen and says how far the hand moved (`dx`, `dy`).
/// Windows' hook sees the point past the edge, which is what the flow reads a
/// push from. Only at an edge that sends the mouse over.
pub fn pushed_to(edges: &Edges, (x, y): (i32, i32), (dx, dy): (i32, i32)) -> (i32, i32) {
    let at = |side: Side| edges.list.iter().any(|e| e.side == side && edges.distance(e, x, y) == 0);
    let mut to = (x, y);
    if dx < 0 && at(Side::Left) || dx > 0 && at(Side::Right) {
        to.0 += dx;
    }
    if dy < 0 && at(Side::Top) || dy > 0 && at(Side::Bottom) {
        to.1 += dy;
    }
    to
}

/// Whether the cursor at `at` left `stays`, where it's held.
pub fn strayed(at: (f64, f64), stays: (f64, f64)) -> bool {
    (at.0 - stays.0).abs() > 1.0 || (at.1 - stays.1).abs() > 1.0
}

/// Where the cursor waits, all but out of sight, while the mouse is on another device: at the
/// right edge of a display, with its tip on the last column. There's no way to hide it that
/// macOS surely ends with a hang, so it isn't hidden: any move brings it into view. `None`
/// where a display is beside that edge, which would show it: then it stays where it was.
pub fn tucked(screens: &[Bounds], (x, y): (f64, f64)) -> Option<(f64, f64)> {
    /// As far down as the cursor reaches, at its largest.
    const REACH: i32 = 64;
    /// Corners can do something of their own (Hot Corners).
    const OFF_THE_CORNER: i32 = 32;
    let (at_x, at_y) = (x.floor() as i32, y.floor() as i32);
    let on = |s: &Bounds| (s.left..s.right).contains(&at_x) && (s.top..s.bottom).contains(&at_y);
    let screen = screens.iter().find(|s| on(s))?;
    let low = (screen.top + OFF_THE_CORNER).min(screen.bottom - 1);
    let row = at_y.clamp(low, (screen.bottom - OFF_THE_CORNER).max(low));
    let beside = |s: &Bounds| {
        s.left < screen.right + REACH
            && s.right > screen.right
            && s.top < row + REACH
            && s.bottom > row - REACH
    };
    (!screens.iter().any(beside)).then(|| (f64::from(screen.right - 1), f64::from(row)))
}

/// A scroll in Windows' units, 120 a notch: a trackpad says points, a wheel
/// lines, of which macOS makes more the faster it turns.
pub fn wheel_delta(continuous: bool, points: i64, lines: i64) -> i32 {
    /// As many points as a notch scrolls, about.
    const NOTCH_POINTS: i64 = 40;
    let delta = if continuous { points * 120 / NOTCH_POINTS } else { lines * 120 };
    delta.clamp(-1200, 1200) as i32
}

/// What the watchdog looks at while the mouse is on another device and macOS
/// shows nobody else what the mouse and keyboard do.
#[derive(Debug, Clone, Copy, Default)]
pub struct Health {
    /// macOS still lets this app do it.
    pub allowed: bool,
    /// macOS turned the tap off (it does when one is slow to answer).
    pub tap_off: bool,
    /// The screen is locked, or another user's is shown.
    pub locked: bool,
    /// The Mac slept since the last look: nobody expects the mouse elsewhere then.
    pub slept: bool,
    /// The display is off.
    pub dark: bool,
    /// A password field has the keyboard to itself, so Control+Option+Esc doesn't get here.
    pub keys_kept: bool,
    /// How long ago the tap's thread last went round.
    pub tap_silent: Duration,
    /// How long the flow has had something to do without doing any of it.
    pub flow_stuck: Duration,
}

/// The longest either may take.
const STUCK: Duration = Duration::from_millis(1_500);

/// Why the mouse and keyboard have to be let go of now, whatever the rest of
/// the app does; `None` while all is well.
pub fn must_let_go(health: Health) -> Option<&'static str> {
    if !health.allowed {
        Some("the permission is gone")
    } else if health.tap_off {
        Some("macOS turned it off")
    } else if health.locked {
        Some("the screen is locked")
    } else if health.slept {
        Some("the Mac slept")
    } else if health.dark {
        Some("the display is off")
    } else if health.keys_kept {
        Some("a password field has the keyboard")
    } else if health.tap_silent > STUCK {
        Some("the tap hangs")
    } else if health.flow_stuck > STUCK {
        Some("the flow hangs")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use nectarlink_core::{DeviceId, key_positions};

    use super::*;
    use crate::pointer_flow::{self, Bounds, Held, Monitor, PcKey, Place};

    /// Wherever it's put, it's on the display it was on: any move shows it.
    #[test]
    fn the_cursor_waits_at_the_right_edge_and_never_off_a_display() {
        let main = Bounds { left: 0, top: 0, right: 1440, bottom: 900 };
        assert_eq!(tucked(&[main], (0.0, 450.5)), Some((1439.0, 450.0)));
        // Off the corners.
        assert_eq!(tucked(&[main], (700.0, 0.0)), Some((1439.0, 32.0)));
        assert_eq!(tucked(&[main], (700.0, 899.0)), Some((1439.0, 868.0)));
        // Beside the upper half of that edge only: the cursor would show there.
        let right = Bounds { left: 1440, top: -500, right: 3000, bottom: 400 };
        assert_eq!(tucked(&[main, right], (0.0, 300.0)), None);
        assert_eq!(tucked(&[main, right], (0.0, 440.0)), None, "it reaches down from there");
        assert_eq!(tucked(&[main, right], (0.0, 600.0)), Some((1439.0, 600.0)));
        assert_eq!(tucked(&[main, right], (1500.0, 100.0)), Some((2999.0, 100.0)));
        // No display there any more.
        assert_eq!(tucked(&[main], (-5.0, 100.0)), None);
        assert_eq!(tucked(&[], (5.0, 100.0)), None);
        for (x, y) in [(0, 0), (3, 899), (1439, 0), (2999, -500), (1440, 399)] {
            if let Some(at) = tucked(&[main, right], (f64::from(x), f64::from(y))) {
                let on = |s: &Bounds| {
                    at.0 >= f64::from(s.left)
                        && at.0 < f64::from(s.right)
                        && at.1 >= f64::from(s.top)
                        && at.1 < f64::from(s.bottom)
                };
                assert!([main, right].iter().any(on), "{x}, {y}: {at:?}");
            }
        }
    }

    #[test]
    fn every_key_is_known_once_and_types_where_it_is() {
        for (i, (key, code, scan)) in KEYS.iter().enumerate() {
            assert!(!KEYS[..i].iter().any(|(k, _, s)| k == key || s == scan), "{key:#x} {scan:#x}");
            assert!(*code < 0x100, "{key:#x}");
        }
        // Each letter goes by its place to a PC that types it in its own language.
        for (keycode, typed, at) in
            [(0x00, "a", 0x1E), (0x0C, "q", 0x10), (0x2E, "m", 0x32), (0x1D, "0", 0x0B)]
        {
            let key = key(keycode, typed, false).unwrap();
            assert_eq!(pointer_flow::key_position(key.code, key.scan, key.extended), Some(at));
            assert!(key_positions::is_valid(at));
        }
        assert_eq!(key(0x3F, "", false), None, "Fn is the Mac's own");
    }

    #[test]
    fn a_shortcut_goes_by_its_letter_in_the_macs_language() {
        // On a French Mac the key at Q's place types an A.
        let a = key(0x0C, "a", true).unwrap();
        assert_eq!((a.code, a.scan), (0x41, 0x10));
        let held = Held { ctrl: true, ..Held::default() };
        assert_eq!(pointer_flow::pc_key(a.code, held), PcKey::Key("a"));
        // Its digits' row types signs, and its digits with Shift.
        assert_eq!(key(0x12, "&", true).unwrap().code, 0x31);
        assert_eq!(key(0x12, "1", true).unwrap().code, 0x31);
        // The number pad stays the number pad, and Enter Enter.
        assert_eq!(key(0x53, "1", false).unwrap().code, 0x61);
        assert_eq!(key(0x24, "\r", false).unwrap().code, vk::RETURN);
    }

    #[test]
    fn a_european_keyboard_has_a_key_more() {
        let scan = |keycode, iso| key(keycode, "", iso).unwrap().scan;
        assert_eq!((scan(0x32, false), scan(0x0A, true), scan(0x32, true)), (0x29, 0x29, 0x56));
    }

    #[test]
    fn command_is_ctrl_on_a_pc_and_command_again_on_a_mac() {
        use crate::pointer_flow::{MOD_CONTROL, MOD_SHIFT, MOD_WIN, MacKey, MacKeys};
        assert_eq!(key(VK_COMMAND, "", false).unwrap().code, vk::LCONTROL);
        assert_eq!(key(VK_CONTROL, "", false).unwrap().code, vk::LWIN);
        assert_eq!(MacKeys::AS_ON_WINDOWS.ctrl, MacKey::Command);
        assert_eq!(MacKeys::AS_ON_WINDOWS.win, MacKey::Control);
        assert_eq!(MacKeys::AS_ON_WINDOWS.alt, MacKey::Option);
        assert_eq!(modifiers(mac::FLAG_COMMAND | mac::FLAG_SHIFT), MOD_CONTROL | MOD_SHIFT);
        assert_eq!(modifiers(mac::FLAG_CONTROL | FLAG_CAPS), MOD_WIN);
    }

    #[test]
    fn left_and_right_modifiers_are_told_apart() {
        assert_eq!(modifier_down(VK_COMMAND, 0x0008 | mac::FLAG_COMMAND), Some(true));
        // The right one still held as the left one comes up.
        assert_eq!(modifier_down(VK_COMMAND, 0x0010 | mac::FLAG_COMMAND), Some(false));
        assert_eq!(modifier_down(VK_RIGHT_COMMAND, 0x0010), Some(true));
        assert_eq!(modifier_down(VK_CAPS_LOCK, 0), Some(true));
        assert_eq!(modifier_down(0x3F, 0), None);
    }

    #[test]
    fn the_way_back_is_control_option_escape() {
        let both = mac::FLAG_CONTROL | mac::FLAG_ALTERNATE;
        assert!(is_way_back(mac::VK_ESCAPE, both) && is_way_back(mac::VK_ESCAPE, both | FLAG_CAPS));
        assert!(!is_way_back(mac::VK_ESCAPE, mac::FLAG_CONTROL) && !is_way_back(mac::VK_TAB, both));
    }

    #[test]
    fn a_move_held_by_the_edge_goes_on_past_it() {
        let bounds = Bounds { left: 0, top: 0, right: 1440, bottom: 900 };
        let monitor = Monitor {
            id: "a".into(),
            name: String::new(),
            number: 1,
            bounds,
            dpi: 96,
            main: true,
            left_out: false,
        };
        let at = |n, side| Place { device: DeviceId([n; 32]), side, monitor: None, on: true };
        let edges = Edges::of(&[at(1, Side::Right), at(2, Side::Top)], &[monitor], |_| true);
        assert_eq!(pushed_to(&edges, (1439, 400), (12, 3)), (1451, 400));
        assert_eq!(pushed_to(&edges, (1439, 400), (-2, 3)), (1439, 400), "away from it");
        assert_eq!(pushed_to(&edges, (1430, 400), (12, 0)), (1430, 400), "not there yet");
        assert_eq!(pushed_to(&edges, (700, 0), (1, -8)), (700, -8));
        assert_eq!(pushed_to(&edges, (0, 400), (-9, 0)), (0, 400), "nobody on that side");
        assert_eq!(pushed_to(&edges, (1439, 0), (5, -8)), (1444, -8));
        assert_eq!(pushed_to(&edges, (700, 899), (0, 9)), (700, 899), "nor below");
    }

    #[test]
    fn a_held_cursor_strays_by_more_than_a_rounding() {
        assert!(!strayed((1439.99, 400.2), (1439.5, 400.0)));
        assert!(strayed((1436.0, 400.0), (1439.5, 400.0)) && strayed((1439.5, 402.0), (1439.5, 400.0)));
    }

    #[test]
    fn a_trackpad_and_a_wheel_scroll_notches() {
        assert_eq!(wheel_delta(false, 10, 1), 120);
        assert_eq!(wheel_delta(false, -10, -2), -240);
        assert_eq!(wheel_delta(true, 20, 2), 60);
        assert_eq!(wheel_delta(true, i64::from(i32::MAX), 0), 1200);
    }

    #[test]
    fn whatever_hangs_the_mouse_is_let_go_of() {
        let well = Health { allowed: true, ..Health::default() };
        assert_eq!(must_let_go(well), None);
        let short = Duration::from_millis(400);
        assert_eq!(must_let_go(Health { tap_silent: short, flow_stuck: short, ..well }), None);
        let long = Duration::from_secs(2);
        for sick in [
            Health { allowed: false, ..well },
            Health { tap_off: true, ..well },
            Health { locked: true, ..well },
            Health { slept: true, ..well },
            Health { dark: true, ..well },
            Health { keys_kept: true, ..well },
            Health { tap_silent: long, ..well },
            Health { flow_stuck: long, ..well },
        ] {
            assert!(must_let_go(sick).is_some(), "{sick:?}");
        }
    }
}
