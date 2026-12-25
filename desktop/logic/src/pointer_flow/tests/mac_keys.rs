// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use nectarlink_core::KeyMod;

use super::*;

const NONE: Held = Held { ctrl: false, alt: false, shift: false, win: false };
const CTRL: Held = Held { ctrl: true, ..NONE };
const WIN: Held = Held { win: true, ..NONE };
const ALT: Held = Held { alt: true, ..NONE };

/// The keys a Mac presses for what's sent to it.
fn pressed(keys: MacKeys, held: Held) -> Vec<&'static str> {
    keys.there(held)
        .mods()
        .into_iter()
        .map(|m| match crate::mac_input::mod_flag(m) {
            crate::mac_input::FLAG_COMMAND => "command",
            crate::mac_input::FLAG_CONTROL => "control",
            crate::mac_input::FLAG_ALTERNATE => "option",
            _ => "shift",
        })
        .collect()
}

#[test]
fn each_choice_presses_its_keys_on_the_mac() {
    for held in [NONE, CTRL, WIN, ALT, Held { ctrl: true, shift: true, ..NONE }] {
        assert_eq!(MacKeys::AS_ON_WINDOWS.there(held), held, "sent as it always was");
    }
    let windows = MacKeys::AS_ON_WINDOWS;
    assert_eq!(
        [pressed(windows, CTRL), pressed(windows, WIN), pressed(windows, ALT)],
        [["command"], ["control"], ["option"]]
    );
    let mac = MacKeys::AS_ON_A_MAC;
    assert_eq!(
        [pressed(mac, CTRL), pressed(mac, WIN), pressed(mac, ALT)],
        [["control"], ["option"], ["command"]]
    );
    assert_eq!(pressed(mac, Held { shift: true, ..ALT }), ["command", "shift"]);
}

#[test]
fn two_keys_that_are_the_same_one_there_are_pressed_once() {
    let own = MacKeys { ctrl: MacKey::Command, win: MacKey::Option, alt: MacKey::Command };
    let both = Held { ctrl: true, alt: true, ..NONE };
    assert_eq!(own.there(both).mods(), [KeyMod::Ctrl]);
    assert_eq!(own.there(Held { win: true, ..both }).mods(), [KeyMod::Ctrl, KeyMod::Alt]);
}

#[test]
fn ctrl_and_alt_together_are_a_shortcut_there() {
    let both = Held { ctrl: true, alt: true, ..NONE };
    assert_eq!(mac_key(0x46, both), PcKey::Key("f"));
    assert_eq!(mac_key(vk::ESCAPE, both), PcKey::Leave, "the way back stays");
    assert_eq!(mac_key(0x43, ALT), PcKey::Key("c"));
    assert_eq!(mac_key(0x43, NONE), PcKey::Text);
    assert_eq!(mac_key(vk::LMENU, ALT), PcKey::Ignore);
}

#[test]
fn keys_are_saved_by_name() {
    for key in MacKey::ALL {
        assert_eq!(MacKey::parse(key.as_str()), Some(key));
    }
    assert_eq!(MacKey::parse("fn"), None);
}
