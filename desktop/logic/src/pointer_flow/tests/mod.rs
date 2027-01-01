// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

mod accents;
mod keys;
mod known;
mod lag;
mod mac_keys;
mod motion;
mod owner;
mod pace;
mod paging;
mod pc_keys;
mod places;
mod positions;
mod smooth;
mod watch;
mod zone;

#[test]
fn keys_for_another_pc() {
    use nectarlink_core::{KeyMod, remote_keys};
    let none = Held::default();
    let ctrl = Held { ctrl: true, ..none };
    let shift = Held { shift: true, ..none };
    assert_eq!(pc_key(vk::RETURN, none), PcKey::Key("enter"));
    assert_eq!(pc_key(vk::LEFT, shift), PcKey::Key("left"));
    assert_eq!(pc_key(0x73, Held { alt: true, ..none }), PcKey::Key("f4"));
    assert_eq!(pc_key(0x43, ctrl), PcKey::Key("c"));
    assert_eq!(pc_key(0x35, Held { win: true, ..none }), PcKey::Key("5"));
    // Plain letters and AltGr type.
    assert_eq!(pc_key(0x43, none), PcKey::Text);
    assert_eq!(pc_key(0x45, Held { ctrl: true, alt: true, ..none }), PcKey::Text);
    assert_eq!(pc_key(vk::SPACE, none), PcKey::Text);
    assert_eq!(pc_key(vk::SPACE, ctrl), PcKey::Key("space"));
    assert_eq!(pc_key(vk::ESCAPE, Held { ctrl: true, alt: true, ..none }), PcKey::Leave);
    assert_eq!(pc_key(vk::LSHIFT, shift), PcKey::Ignore);
    assert_eq!(pc_key(vk::LWIN, none), PcKey::Ignore);
    // Every key it sends is one remote.input takes, with the modifiers held.
    for code in 0x08..=0x7Bu16 {
        for held in [none, ctrl, shift, Held { alt: true, win: true, ..none }] {
            if let PcKey::Key(key) = pc_key(code, held) {
                assert!(remote_keys::is_valid(key, &held.mods()), "{key} {:?}", held.mods());
            }
        }
    }
    assert_eq!(Held { ctrl: true, shift: true, ..none }.mods(), vec![KeyMod::Ctrl, KeyMod::Shift]);
}

#[test]
fn small_wheel_steps_add_up_to_notches() {
    let mut rest = 0;
    assert_eq!(wheel_notches(&mut rest, 40), 0);
    assert_eq!(wheel_notches(&mut rest, 40), 0);
    assert_eq!(wheel_notches(&mut rest, 40), 1, "three touchpad steps make a notch");
    assert_eq!(rest, 0);
    assert_eq!(wheel_notches(&mut rest, 360), 3, "a mouse's notches go through as they are");
    assert_eq!(wheel_notches(&mut rest, -240), -2);
    assert_eq!(wheel_notches(&mut rest, 100), 0);
    assert_eq!(wheel_notches(&mut rest, -100), 0, "turning back drops what was left");
    assert_eq!(rest, -100);
    assert_eq!(wheel_notches(&mut rest, -20), -1);
}

#[test]
fn keys_do_on_the_phone_what_they_do_in_a_mirror_window() {
    use nectarlink_core::mirror_keys as keys;
    assert_eq!(key_action(vk::RETURN, false, false), KeyAction::Key(keys::ENTER));
    assert_eq!(key_action(vk::ESCAPE, false, false), KeyAction::Key(keys::BACK));
    assert_eq!(key_action(vk::LWIN, false, false), KeyAction::Key(keys::HOME));
    assert_eq!(key_action(vk::C, true, false), KeyAction::Key(keys::COPY));
    assert_eq!(key_action(vk::V, true, false), KeyAction::Paste);
    assert_eq!(key_action(0x51, true, false), KeyAction::Ignore, "Ctrl+Q isn't text");
    assert_eq!(key_action(0x51, false, false), KeyAction::Text);
    assert_eq!(key_action(0x51, true, true), KeyAction::Text, "AltGr types");
    assert_eq!(key_action(0x51, false, true), KeyAction::Ignore, "Alt+Q is a shortcut");
    assert_eq!(key_action(vk::LSHIFT, false, false), KeyAction::Ignore);
    assert_eq!(key_action(vk::ESCAPE, true, true), KeyAction::Leave, "the way back, always");
}

#[test]
fn page_keys_scroll_the_phone_by_a_page() {
    assert_eq!(key_action(vk::NEXT, false, false), KeyAction::Page { down: true });
    assert_eq!(key_action(vk::PRIOR, false, false), KeyAction::Page { down: false });
    assert_eq!(key_action(vk::NEXT, true, false), KeyAction::Ignore, "Ctrl+Page Down is another tab");
    assert_eq!(phone_key_action(vk::PRIOR, false, false, false, true), KeyAction::Page { down: false });
}

#[test]
fn enter_sends_presses_send_and_a_modifier_makes_a_new_line() {
    use nectarlink_core::mirror_keys as keys;
    let on = |code, ctrl, alt, shift| phone_key_action(code, ctrl, alt, shift, true);
    assert_eq!(on(vk::RETURN, false, false, false), KeyAction::Key(keys::SEND));
    assert_eq!(on(vk::RETURN, false, false, true), KeyAction::NewLine, "Shift+Enter");
    assert_eq!(on(vk::RETURN, true, false, false), KeyAction::NewLine, "Ctrl+Enter");
    assert_eq!(on(vk::RETURN, false, true, false), KeyAction::Ignore, "Alt+Enter is the PC's");
    assert_eq!(on(0x51, false, false, false), KeyAction::Text, "other keys as before");
    assert_eq!(on(vk::ESCAPE, true, true, false), KeyAction::Leave);
    let off = |code, ctrl, alt, shift| phone_key_action(code, ctrl, alt, shift, false);
    assert_eq!(off(vk::RETURN, false, false, false), KeyAction::Key(keys::ENTER));
    assert_eq!(off(vk::RETURN, false, false, true), KeyAction::Key(keys::ENTER), "off, Enter is Enter");
    assert_eq!(off(vk::RETURN, true, false, false), KeyAction::Key(keys::ENTER));
}
