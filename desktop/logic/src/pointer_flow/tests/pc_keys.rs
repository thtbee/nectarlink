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
