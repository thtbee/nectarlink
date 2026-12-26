// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::super::*;

const P: u16 = 0x50;
const L: u16 = 0x4C;
const SWITCH: Shortcut = Shortcut { mods: MOD_CONTROL | MOD_ALT, code: P as u32, id: 7 };
const LOCK: Shortcut = Shortcut { mods: MOD_CONTROL | MOD_ALT, code: L as u32, id: 8 };

/// A PC with the keyboard hook, which keeps what each side believes is held.
#[derive(Default)]
struct Desk {
    owners: KeyOwners,
    on_phone: bool,
    ms: u32,
    /// Down as Windows knows it.
    pc: Vec<u16>,
    /// Down as the phone's side knows it.
    phone: Vec<u16>,
    /// Presses each side saw, repeats too.
    pc_presses: Vec<u16>,
    phone_presses: Vec<u16>,
    fired: Vec<i32>,
}

impl Desk {
    fn event(&mut self, code: u16, down: bool) -> KeyTo {
        self.ms += 30;
        let event = KeyEvent {
            code,
            down,
            ms: self.ms,
            on_phone: self.on_phone,
            held_here: self.pc.contains(&code),
            pc_mods: self.pc.iter().fold(0, |mods, &c| mods | modifier_bit(c)),
        };
        let to = self.owners.key(event, &[SWITCH, LOCK]);
        let apply = |held: &mut Vec<u16>, presses: &mut Vec<u16>| {
            held.retain(|&c| c != code);
            if down {
                held.push(code);
                presses.push(code);
            }
        };
        if matches!(to, KeyTo::Pc | KeyTo::Both) {
            // Windows' own global shortcut keeps its key from the apps.
            let mods = self.pc.iter().fold(0, |mods, &c| mods | modifier_bit(c));
            let own = [SWITCH, LOCK].into_iter().find(|s| s.code == u32::from(code) && s.mods == mods);
            match own.filter(|_| down) {
                Some(own) => {
                    if !self.pc.contains(&code) {
                        self.pc.push(code);
                        self.fired.push(own.id);
                    }
                }
                None => apply(&mut self.pc, &mut self.pc_presses),
            }
        }
        if matches!(to, KeyTo::Phone | KeyTo::Both) {
            apply(&mut self.phone, &mut self.phone_presses);
        }
        if let KeyTo::Shortcut(id) = to {
            self.fired.push(id);
        }
        to
    }

    fn down(&mut self, code: u16) -> KeyTo {
        self.event(code, true)
    }

    fn up(&mut self, code: u16) -> KeyTo {
        self.event(code, false)
    }

    /// The mouse goes over: the phone's side starts from the modifiers held.
    fn go_over(&mut self) {
        self.on_phone = true;
        self.phone = self.pc.iter().copied().filter(|&c| modifier_bit(c) != 0).collect();
    }

    /// The mouse comes back: the phone lets go of everything.
    fn come_back(&mut self) {
        self.on_phone = false;
        self.phone.clear();
    }

    fn nothing_held(&self) {
        assert!(self.pc.is_empty(), "held on the PC: {:x?}", self.pc);
        assert!(self.phone.is_empty(), "held on the phone: {:x?}", self.phone);
        assert!(!self.owners.any_held(), "the hook still waits for a key");
    }
}

#[test]
fn a_key_belongs_to_the_side_it_went_down_on() {
    let mut desk = Desk::default();
    assert_eq!(desk.down(P), KeyTo::Pc);
    desk.go_over();
    assert_eq!(desk.down(P), KeyTo::Nobody, "a repeat of a press on the PC types nothing over there");
    assert_eq!(desk.up(P), KeyTo::Pc, "Windows gets the release of its own press");
    assert_eq!(desk.down(P), KeyTo::Phone);
    assert_eq!(desk.down(P), KeyTo::Phone, "it repeats over there");
    assert_eq!(desk.up(P), KeyTo::Phone);
    assert_eq!(desk.down(P), KeyTo::Phone);
    desk.come_back();
    assert_eq!(desk.down(P), KeyTo::Nobody, "still held: not a press on the PC");
    assert_eq!(desk.up(P), KeyTo::Nobody, "nor a stray release");
    assert_eq!(desk.down(P), KeyTo::Pc);
    assert_eq!(desk.up(P), KeyTo::Pc);
    desk.nothing_held();
    assert_eq!(desk.pc_presses, [P, P]);
}

#[test]
fn a_shortcut_there_and_back_leaves_nothing_held() {
    let mut desk = Desk::default();
    desk.down(vk::LCONTROL);
    desk.down(vk::LMENU);
    desk.down(P);
    assert_eq!(desk.fired, [SWITCH.id], "by Windows");
    desk.go_over();
    assert_eq!(desk.down(P), KeyTo::Nobody, "held on: it doesn't switch back");
    desk.up(P);
    // Pressed again with Ctrl and Alt never let go: back.
    assert_eq!(desk.down(P), KeyTo::Shortcut(SWITCH.id));
    desk.come_back();
    assert_eq!(desk.down(P), KeyTo::Nobody, "its repeat types nothing on the PC");
    assert_eq!(desk.up(P), KeyTo::Nobody);
    assert_eq!(desk.up(vk::LMENU), KeyTo::Pc);
    assert_eq!(desk.up(vk::LCONTROL), KeyTo::Pc);
    desk.nothing_held();
    assert!(!desk.pc_presses.contains(&P) && desk.phone_presses.is_empty());
}

#[test]
fn a_modifier_from_before_the_mouse_went_over_comes_up_on_both_sides() {
    let mut desk = Desk::default();
    desk.down(vk::LCONTROL);
    desk.go_over();
    assert_eq!(desk.phone, [vk::LCONTROL]);
    assert_eq!(desk.up(vk::LCONTROL), KeyTo::Both);
    desk.nothing_held();
}

#[test]
fn a_shortcut_pressed_on_the_phone_works_again_from_the_pc() {
    let mut desk = Desk::default();
    desk.go_over();
    desk.down(vk::LCONTROL);
    desk.down(vk::LMENU);
    assert_eq!(desk.down(P), KeyTo::Shortcut(SWITCH.id));
    desk.come_back();
    desk.up(P);
    // Windows never saw Ctrl and Alt go down, so it can't tell.
    assert_eq!(desk.down(P), KeyTo::Shortcut(SWITCH.id));
    desk.go_over();
    desk.up(P);
    desk.up(vk::LMENU);
    desk.up(vk::LCONTROL);
    desk.come_back();
    desk.nothing_held();
    assert!(desk.pc_presses.is_empty(), "the PC saw none of it");
}

#[test]
fn a_lost_phone_leaves_nothing_held() {
    let mut desk = Desk::default();
    desk.go_over();
    desk.down(vk::LSHIFT);
    desk.down(P);
    desk.come_back();
    for _ in 0..20 {
        assert_eq!(desk.down(P), KeyTo::Nobody, "a held key doesn't start typing on the PC");
    }
    desk.up(P);
    desk.up(vk::LSHIFT);
    desk.nothing_held();
    assert!(desk.pc_presses.is_empty());
}

#[test]
fn a_release_the_hook_missed_costs_no_key_on_the_pc() {
    let mut desk = Desk::default();
    desk.go_over();
    desk.down(vk::LCONTROL);
    desk.down(vk::LMENU);
    desk.down(L);
    // Ctrl+Alt+Del: they come up on a desktop the hook doesn't see.
    desk.come_back();
    desk.ms += 60_000;
    assert_eq!(desk.down(L), KeyTo::Pc, "a new press, and Ctrl and Alt don't count any more");
    assert_eq!(desk.up(L), KeyTo::Pc);
    assert_eq!(desk.down(vk::LCONTROL), KeyTo::Pc);
    assert_eq!(desk.up(vk::LCONTROL), KeyTo::Pc);
    assert_eq!(desk.fired, [LOCK.id]);
}

#[test]
fn only_the_whole_shortcut_fires() {
    let mut desk = Desk::default();
    desk.go_over();
    desk.down(vk::LCONTROL);
    assert_eq!(desk.down(P), KeyTo::Phone, "Ctrl+P");
    desk.up(P);
    desk.down(vk::LMENU);
    desk.down(vk::LSHIFT);
    assert_eq!(desk.down(P), KeyTo::Phone, "Ctrl+Alt+Shift+P");
    desk.up(P);
    desk.up(vk::LSHIFT);
    assert_eq!(desk.down(L), KeyTo::Shortcut(LOCK.id));
    assert_eq!(desk.down(L), KeyTo::Nobody, "once a press");
    assert_eq!(desk.up(L), KeyTo::Nobody);
    assert_eq!(desk.fired, [LOCK.id]);
}
