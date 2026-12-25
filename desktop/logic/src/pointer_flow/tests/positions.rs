// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::cell::{Cell, RefCell};

use nectarlink_core::{KeyMod, key_positions as at};

use super::*;

#[test]
fn a_key_with_a_language_has_a_position() {
    // Q, whatever it types here: the same key with a French or a Greek layout.
    assert_eq!(key_position(0x51, 0x10, false), Some(0x10));
    assert_eq!(key_position(0x41, 0x10, false), Some(0x10));
    assert_eq!(key_position(vk::SPACE, 0x39, false), Some(0x39));
    // The number pad's 7 and slash.
    assert_eq!(key_position(0x67, 0x47, false), Some(0x47));
    assert_eq!(key_position(0x6F, 0x35, true), Some(0xE035));
    // Hangul on a Korean keyboard is where the right Alt is.
    assert_eq!(key_position(0x15, 0x38, true), Some(at::RIGHT_ALT));
    assert_eq!(key_position(vk::RMENU, 0x38, true), Some(at::RIGHT_ALT));
    assert_eq!(key_position(vk::RSHIFT, 0x36, true), Some(at::RIGHT_SHIFT), "not extended, whatever it says");
    // Volume, the browser's Back, Home, Win: not a language's.
    for (code, scan) in [(0xAF, 0x30), (0xA6, 0x6A), (vk::HOME, 0x47), (vk::LWIN, 0x5B)] {
        assert_eq!(key_position(code, scan, true), None, "{code:#x}");
    }
    // What a program types comes without a key.
    assert_eq!(key_position(vk::PACKET, 0x10, false), None);
    assert_eq!(key_position(0x41, 0, false), None);
}

#[test]
fn the_ctrl_of_altgr_is_not_one_someone_pressed() {
    assert!(is_altgr_ctrl(vk::LCONTROL, 0x21D));
    assert!(!is_altgr_ctrl(vk::LCONTROL, 0x1D));
    assert_eq!(key_position(vk::LCONTROL, 0x21D, false), None);
}

/// Presses and releases of modifiers, `(position, down)`, and what's sent.
fn lone(keys: &[(u16, bool)]) -> Vec<(u16, Vec<KeyMod>)> {
    let mut lone = Lone::default();
    let mut down: Vec<u16> = Vec::new();
    let mut sent = Vec::new();
    for &(key, goes_down) in keys {
        if !at::is_modifier(key) {
            lone.spoil();
            continue;
        }
        down.retain(|&k| k != key);
        if goes_down {
            down.push(key);
        }
        let any = |keys: [u16; 2]| down.iter().any(|k| keys.contains(k));
        let held = Held {
            ctrl: any([at::LEFT_CTRL, at::RIGHT_CTRL]),
            alt: any([at::LEFT_ALT, at::RIGHT_ALT]),
            shift: any([at::LEFT_SHIFT, at::RIGHT_SHIFT]),
            win: false,
        };
        sent.extend(lone.key(key, goes_down, held));
    }
    sent
}

#[test]
fn modifiers_on_their_own_switch_the_other_pcs_language() {
    use at::{LEFT_ALT, LEFT_CTRL, LEFT_SHIFT, RIGHT_ALT, RIGHT_SHIFT};
    let (down, up) = (true, false);
    let alt_shift = vec![(LEFT_SHIFT, vec![KeyMod::Alt])];
    assert_eq!(lone(&[(LEFT_ALT, down), (LEFT_SHIFT, down), (LEFT_SHIFT, up), (LEFT_ALT, up)]), alt_shift);
    assert_eq!(lone(&[(LEFT_ALT, down), (LEFT_SHIFT, down), (LEFT_ALT, up), (LEFT_SHIFT, up)]), alt_shift);
    // A key held repeats.
    let held = [(LEFT_ALT, down), (LEFT_SHIFT, down), (LEFT_SHIFT, down), (LEFT_SHIFT, up), (LEFT_ALT, up)];
    assert_eq!(lone(&held), alt_shift);
    // Alt held on and Shift again: the next language, each time.
    let shift = [(LEFT_SHIFT, down), (LEFT_SHIFT, up)];
    let next = [&[(LEFT_ALT, down)][..], &shift, &shift, &shift, &[(LEFT_ALT, up)]].concat();
    assert_eq!(lone(&next), [&alt_shift[..], &alt_shift, &alt_shift].concat());
    // Ctrl let go last isn't one on its own.
    let ctrl = [&[(LEFT_CTRL, down)][..], &shift, &[(LEFT_CTRL, up)]].concat();
    assert_eq!(lone(&ctrl), [(LEFT_SHIFT, vec![KeyMod::Ctrl])]);
    assert_eq!(
        lone(&[(RIGHT_SHIFT, down), (LEFT_CTRL, down), (LEFT_CTRL, up), (RIGHT_SHIFT, up)]),
        [(LEFT_CTRL, vec![KeyMod::Shift])]
    );
    // One alone.
    for key in [LEFT_SHIFT, RIGHT_SHIFT, LEFT_CTRL, RIGHT_ALT] {
        assert_eq!(lone(&[(key, down), (key, down), (key, up)]), [(key, vec![])]);
    }
}

#[test]
fn modifiers_that_were_for_something_else_are_not_sent() {
    use at::{LEFT_ALT, LEFT_CTRL, LEFT_SHIFT, RIGHT_ALT};
    let (down, up) = (true, false);
    const A: u16 = 0x1E;
    for keys in [
        &[(LEFT_SHIFT, down), (A, down), (LEFT_SHIFT, up)][..],
        &[(LEFT_ALT, down), (LEFT_SHIFT, down), (A, down), (LEFT_SHIFT, up), (LEFT_ALT, up)],
        // The menu's key, and AltGr of a sort.
        &[(LEFT_ALT, down), (LEFT_ALT, up)],
        &[(LEFT_CTRL, down), (LEFT_ALT, down), (LEFT_ALT, up), (LEFT_CTRL, up)],
        &[(LEFT_CTRL, down), (LEFT_ALT, down), (LEFT_SHIFT, down), (LEFT_SHIFT, up), (LEFT_ALT, up)],
        // Let go with nothing seen going down: it was held as the mouse came over.
        &[(RIGHT_ALT, up)],
    ] {
        assert!(lone(keys).is_empty(), "{keys:x?}");
    }
    // Ctrl held since before that, with Shift pressed here: Ctrl isn't let go over there.
    let mut lone = Lone::default();
    let held = |shift| Held { ctrl: true, shift, ..Held::default() };
    assert_eq!(lone.key(LEFT_SHIFT, true, held(true)), None);
    assert_eq!(lone.key(LEFT_SHIFT, false, held(false)), None);
}

/// A PC whose Caps Lock toggles, unless something there takes the key.
struct Here {
    on: Cell<bool>,
    takes: bool,
    presses: RefCell<u32>,
}

impl Here {
    fn new(on: bool, takes: bool) -> Self {
        Here { on: Cell::new(on), takes, presses: RefCell::default() }
    }

    fn press(&self) {
        *self.presses.borrow_mut() += 1;
        if self.takes {
            self.on.set(!self.on.get());
        }
    }

    /// Typed there with Caps Lock `on`.
    fn types(&self, caps: &mut CapsThere, on: bool) {
        caps.before(on, || Some(self.on.get()), || self.press());
    }

    fn caps_lock(&self, caps: &mut CapsThere, on: bool) {
        caps.pressed(on, || Some(self.on.get()), || self.press(), || self.press());
    }

    fn leaves(&self, caps: &CapsThere) {
        if caps.to_put_back(|| Some(self.on.get())) {
            self.press();
        }
    }
}

#[test]
fn caps_lock_goes_by_the_keyboard_in_use() {
    for here_before in [false, true] {
        for there in [false, true] {
            let (here, mut caps) = (Here::new(here_before, true), CapsThere::default());
            here.types(&mut caps, there);
            assert_eq!(here.on.get(), there);
            for on in [!there, there, !there] {
                here.caps_lock(&mut caps, on);
                assert_eq!(here.on.get(), on);
                here.types(&mut caps, on);
                assert_eq!(here.on.get(), on);
            }
            // The first key is Caps Lock.
            let (here, mut caps) = (Here::new(here_before, true), CapsThere::default());
            here.caps_lock(&mut caps, there);
            assert_eq!(here.on.get(), there);
        }
    }
}

#[test]
fn a_caps_lock_that_is_not_ours_to_set_is_pressed_once() {
    // An input method takes it to switch languages: one press there, one here.
    let (here, mut caps) = (Here::new(false, false), CapsThere::default());
    for (presses, on) in [(1, true), (2, false), (3, true)] {
        here.caps_lock(&mut caps, on);
        for _ in 0..5 {
            here.types(&mut caps, on);
        }
        assert_eq!(*here.presses.borrow(), presses);
    }
    // Changed here meanwhile: that's this PC's user's doing.
    let (here, mut caps) = (Here::new(false, true), CapsThere::default());
    here.types(&mut caps, false);
    here.on.set(true);
    here.types(&mut caps, false);
    assert!(here.on.get());
    // It can't be known: Caps Lock itself still goes over, and nothing else is pressed.
    let mut caps = CapsThere::default();
    caps.before(true, || None, || panic!("nothing says it's off"));
    let pressed = Cell::new(false);
    caps.pressed(false, || None, || pressed.set(true), || panic!("once is all there is to go by"));
    assert!(pressed.get());
    assert!(!caps.to_put_back(|| None));
}

#[test]
fn caps_lock_goes_back_to_how_it_was_when_the_mouse_leaves() {
    for before in [false, true] {
        for there in [false, true] {
            // By a letter, by Caps Lock itself, and by both, more than once.
            for presses in 0..4 {
                let (here, mut caps) = (Here::new(before, true), CapsThere::default());
                let mut on = there;
                here.types(&mut caps, on);
                for _ in 0..presses {
                    on = !on;
                    here.caps_lock(&mut caps, on);
                    here.types(&mut caps, on);
                }
                here.leaves(&caps);
                assert_eq!(here.on.get(), before, "{there}, {presses}");
            }
        }
    }
    // Nothing was typed.
    let here = Here::new(true, true);
    here.leaves(&CapsThere::default());
    assert_eq!((here.on.get(), *here.presses.borrow()), (true, 0));
}

#[test]
fn caps_lock_changed_by_someone_here_stays_as_they_put_it() {
    // Turned on by a key from there, and off again by hand here.
    let (here, mut caps) = (Here::new(false, true), CapsThere::default());
    here.types(&mut caps, true);
    here.on.set(false);
    here.leaves(&caps);
    assert!(!here.on.get());
    // Turned on by hand in between: from then on, that's how it was.
    let (here, mut caps) = (Here::new(true, true), CapsThere::default());
    here.types(&mut caps, false);
    here.on.set(true);
    here.caps_lock(&mut caps, true);
    here.caps_lock(&mut caps, false);
    assert!(!here.on.get());
    here.leaves(&caps);
    assert!(here.on.get());
    // An input method took the key: there's nothing to put back.
    let (here, mut caps) = (Here::new(false, false), CapsThere::default());
    here.caps_lock(&mut caps, true);
    here.leaves(&caps);
    assert_eq!(*here.presses.borrow(), 1);
}

#[test]
fn a_press_of_caps_lock_gets_its_time_to_show_and_no_more() {
    // How it shows after `late` looks, and how often it was waited for, 8 times at most.
    let look = |was: bool, late: Option<u32>| {
        let (looks, waits) = (Cell::new(0), Cell::new(0));
        let is_on = || {
            looks.set(looks.get() + 1);
            Some(if late.is_some_and(|late| looks.get() > late) { !was } else { was })
        };
        let now = settled(Some(was), is_on, || {
            let more = waits.get() < 8;
            waits.set(waits.get() + u32::from(more));
            more
        });
        (now, waits.get())
    };
    for was in [false, true] {
        assert_eq!(look(was, Some(0)), (Some(!was), 0), "there already: no wait");
        assert_eq!(look(was, Some(3)), (Some(!was), 3), "no longer than it takes");
        assert_eq!(look(was, Some(8)), (Some(!was), 8), "looked at once more at the end");
        assert_eq!(look(was, None), (Some(was), 8), "an input method took it");
    }
    assert_eq!(settled(None, || None, || false), None);
}

/// A state that shows late isn't taken for a press that did nothing: the PC
/// would press again, or the two would stay the wrong way round.
#[test]
fn a_late_caps_lock_is_pressed_as_often_as_one_that_shows_at_once() {
    for before in [false, true] {
        for on in [false, true] {
            let (shown, real) = (Cell::new(before), Cell::new(before));
            let presses = Cell::new(0);
            let press = || {
                presses.set(presses.get() + 1);
                let was = Some(shown.get());
                real.set(!real.get());
                // It shows on the second look after this.
                let looks = Cell::new(0);
                let is_on = || {
                    looks.set(looks.get() + 1);
                    if looks.get() > 2 {
                        shown.set(real.get());
                    }
                    Some(shown.get())
                };
                settled(was, is_on, || looks.get() < 8);
            };
            let mut caps = CapsThere::default();
            caps.pressed(on, || Some(shown.get()), press, press);
            assert_eq!(real.get(), on, "{before} {on}");
            assert_eq!(presses.get(), if before == on { 2 } else { 1 });
        }
    }
}
