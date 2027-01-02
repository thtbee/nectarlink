// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
use crate::mac_tap;

/// From the key on the Mac's keyboard to the one on the PC, as the hooks and the flow do it.
fn there(keys: PcKeys, keycode: u16) -> (u16, u16, bool) {
    let key = mac_tap::key(keycode, "", false).unwrap();
    keys.there(key.code, key.scan, key.extended)
}

#[test]
fn a_macs_modifiers_can_sit_where_a_pc_has_them() {
    use mac_tap::*;
    let pc = PcKeys::AsOnAPc;
    assert_eq!(there(pc, VK_CONTROL).0, vk::LCONTROL);
    assert_eq!(there(pc, VK_OPTION).0, vk::LWIN);
    assert_eq!(there(pc, VK_COMMAND).0, vk::LMENU);
    assert_eq!(there(pc, VK_RIGHT_COMMAND).0, vk::RMENU);
    assert_eq!(there(pc, VK_RIGHT_OPTION).0, vk::RWIN);
    assert_eq!(there(pc, VK_RIGHT_CONTROL).0, vk::RCONTROL);
    let keys = [VK_CONTROL, VK_OPTION, VK_COMMAND, VK_RIGHT_COMMAND, VK_RIGHT_OPTION, VK_RIGHT_CONTROL];
    // The same six keys, only elsewhere, each with the place a PC takes it by. The Windows keys
    // have none and go by name.
    let places = |keys_as: PcKeys| {
        let place = |keycode| {
            let (code, scan, extended) = there(keys_as, keycode);
            let at = key_position(code, scan, extended);
            assert_eq!(at.is_none(), matches!(code, vk::LWIN | vk::RWIN), "{code:#x}");
            (code, at)
        };
        let mut all = keys.map(place);
        all.sort_unstable();
        all
    };
    assert_eq!(places(pc), places(PcKeys::AsOnAMac));
    // Everything else stays, Shift and Caps Lock too.
    for keycode in 0..0x7F {
        let Some(key) = mac_tap::key(keycode, "", false).filter(|_| !keys.contains(&keycode)) else {
            continue;
        };
        let same = (key.code, key.scan, key.extended);
        assert_eq!((there(pc, keycode), there(PcKeys::AsOnAMac, keycode)), (same, same));
    }
}

/// Those held as the mouse goes over are the ones that are let go of over there.
#[test]
fn what_is_held_and_what_is_pressed_are_the_same_keys() {
    for keys in [PcKeys::AsOnAMac, PcKeys::AsOnAPc] {
        for code in [vk::LCONTROL, vk::LMENU, vk::LWIN, vk::LSHIFT] {
            assert_eq!(keys.mods(modifier_bit(code)), modifier_bit(keys.there(code, 0, false).0));
        }
        assert_eq!(PcKeys::parse(keys.as_str()), keys);
    }
    assert_eq!(PcKeys::parse("linux"), PcKeys::AsOnAMac);
}

/// The key that's the Windows key there, tapped with nothing else: macOS only says that the
/// modifiers changed, twice, and the other PC hears both (#1807).
#[test]
fn the_windows_key_tapped_alone_goes_down_and_up_there() {
    use crate::mac_input::{FLAG_ALTERNATE, FLAG_CONTROL};
    for (keys, keycode, flags) in [
        (PcKeys::AsOnAMac, mac_tap::VK_CONTROL, FLAG_CONTROL | 0x0001),
        (PcKeys::AsOnAMac, mac_tap::VK_RIGHT_CONTROL, FLAG_CONTROL | 0x2000),
        (PcKeys::AsOnAPc, mac_tap::VK_OPTION, FLAG_ALTERNATE | 0x0020),
        (PcKeys::AsOnAPc, mac_tap::VK_RIGHT_OPTION, FLAG_ALTERNATE | 0x0040),
    ] {
        let mut owners = KeyOwners::default();
        // Twice, the second held for longer than a key takes to repeat.
        for (ms, flags, goes_down) in
            [(1_000, flags, true), (1_080, 0, false), (2_000, flags, true), (9_000, 0, false)]
        {
            let down = mac_tap::modifier_down(keycode, flags);
            assert_eq!(down, Some(goes_down), "{keycode:#x}");
            let code = mac_tap::key(keycode, "", false).unwrap().code;
            let event = KeyEvent { code, down: goes_down, ms, on_phone: true, held_here: false, pc_mods: 0 };
            assert_eq!(owners.key(event, &[]), KeyTo::Phone, "{keycode:#x}");
            assert!(matches!(there(keys, keycode), (vk::LWIN | vk::RWIN, _, true)), "{keycode:#x}");
        }
        assert!(!owners.any_held());
    }
}
