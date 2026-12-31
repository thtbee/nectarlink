// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::{cell::RefCell, collections::BTreeSet, io, rc::Rc};

use super::{guard::*, *};

const ONE: DeviceId = DeviceId([1; 32]);
const TWO: DeviceId = DeviceId([2; 32]);
const LEFT: u8 = 1;
const RIGHT: u8 = 2;

/// A PC's keyboard and mouse as its programs see them.
#[derive(Default)]
struct Pc {
    /// Everything done, in order: `+w`, `-w`, `=w` for a repeat.
    done: Vec<String>,
    keys: BTreeSet<&'static str>,
    buttons: u8,
    /// The lock screen or an administrator prompt is up.
    away: bool,
    /// It comes up right as the next release is sent.
    away_at_release: bool,
    /// It doesn't take a release, though its desktop seems to be there.
    refuses: bool,
    repeats: bool,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Pc>>);

impl Hands for Fake {
    type Pressed = &'static str;

    fn reaches(&mut self) -> bool {
        !self.0.borrow().away
    }

    fn press(&mut self, key: &'static str) -> Option<&'static str> {
        // A keyboard without this key.
        if key == "insert" {
            self.0.borrow_mut().done.push("?insert".into());
            return None;
        }
        let mut pc = self.0.borrow_mut();
        pc.done.push(format!("+{key}"));
        if !pc.away {
            pc.keys.insert(key);
        }
        Some(key)
    }

    fn repeat(&mut self, key: &&'static str) {
        self.0.borrow_mut().done.push(format!("={key}"));
    }

    fn release(&mut self, key: &&'static str) -> bool {
        let mut pc = self.0.borrow_mut();
        if std::mem::take(&mut pc.away_at_release) {
            pc.away = true;
        }
        if pc.away || pc.refuses {
            return false;
        }
        pc.done.push(format!("-{key}"));
        pc.keys.remove(key);
        true
    }

    fn buttons(&mut self, _phone: DeviceId, before: u8, now: u8) -> bool {
        let mut pc = self.0.borrow_mut();
        if pc.away {
            return false;
        }
        pc.buttons = pc.buttons & !(before & !now) | now;
        true
    }

    fn repeats(&mut self) -> Option<(Duration, Duration)> {
        self.0.borrow().repeats.then_some((Duration::from_millis(250), Duration::from_millis(40)))
    }
}

/// A PC and its phones, with a clock that only moves when told.
struct World {
    held: Held<Fake>,
    pc: Fake,
    now: Instant,
    n: u32,
}

impl World {
    fn new() -> Self {
        let pc = Fake::default();
        Self { held: Held::new(pc.clone()), pc, now: Instant::now(), n: 0 }
    }

    /// `phone` says it has these down, in the first session.
    fn holds(&mut self, phone: DeviceId, keys: &[&'static str], buttons: u8) {
        self.n += 1;
        self.says(phone, 1, self.n, keys, buttons);
    }

    fn says(&mut self, phone: DeviceId, session: u64, n: u32, keys: &[&'static str], buttons: u8) {
        self.held.set(phone, Hold { session, n, keys: keys.to_vec(), buttons }, self.now, self.now);
    }

    /// Time passes, with a look whenever one is due.
    fn wait(&mut self, ms: u64) {
        let until = self.now + Duration::from_millis(ms);
        while let Some(due) = self.held.next_look(self.now).filter(|due| self.now + *due <= until) {
            self.now += due.max(Duration::from_millis(1));
            self.held.look(self.now);
        }
        self.now = until;
    }

    fn down(&self) -> Vec<&'static str> {
        self.pc.0.borrow().keys.iter().copied().collect()
    }

    fn buttons(&self) -> u8 {
        self.pc.0.borrow().buttons
    }

    fn done(&self) -> Vec<String> {
        std::mem::take(&mut self.pc.0.borrow_mut().done)
    }
}

#[test]
fn a_key_is_down_from_the_first_word_to_the_last() {
    let mut w = World::new();
    w.holds(ONE, &["w"], LEFT);
    for _ in 0..30 {
        w.wait(100);
        w.holds(ONE, &["w"], LEFT);
    }
    assert_eq!((w.down(), w.buttons()), (vec!["w"], LEFT));
    w.holds(ONE, &[], 0);
    assert_eq!((w.down(), w.buttons()), (vec![], 0));
    assert_eq!(w.done(), ["+w", "-w"], "pressed and let go once, however often it's said");
    assert_eq!(w.held.next_look(w.now), None, "nothing to look after any more");
}

#[test]
fn a_phone_that_goes_quiet_is_let_go_after_a_second() {
    let mut w = World::new();
    w.holds(ONE, &["ctrl", "w"], RIGHT);
    w.wait(999);
    assert_eq!((w.down(), w.buttons()), (vec!["ctrl", "w"], RIGHT));
    w.wait(101);
    assert_eq!((w.down(), w.buttons()), (vec![], 0));
    // The Wi-Fi is back, and the finger never left: down again with the next word.
    w.holds(ONE, &["w"], 0);
    assert_eq!(w.down(), Vec::<&str>::new());
    w.wait(100);
    w.holds(ONE, &["w"], 0);
    assert_eq!(w.down(), ["w"]);
}

#[test]
fn what_a_stall_held_up_presses_nothing_again() {
    let mut w = World::new();
    w.holds(ONE, &["space"], LEFT);
    w.wait(2_000);
    assert_eq!(w.done(), ["+space", "-space"]);
    // All of it at once, and the finger was gone before the end.
    for _ in 0..19 {
        w.holds(ONE, &["space"], LEFT);
        assert_eq!(w.buttons(), 0);
    }
    w.holds(ONE, &[], 0);
    assert_eq!((w.done(), w.buttons()), (vec![], 0));
    // Later presses count at once.
    w.wait(500);
    w.holds(ONE, &["space"], LEFT);
    assert_eq!((w.down(), w.buttons()), (vec!["space"], LEFT));
}

#[test]
fn a_new_session_after_a_silence_counts_from_its_first_word() {
    let mut w = World::new();
    w.says(ONE, 1, 1, &["w"], 0);
    w.wait(1_100);
    w.says(ONE, 2, 1, &["a"], 0);
    assert_eq!(w.down(), ["a"]);
}

/// Windows with another user in front: the release is refused, not lost.
#[test]
fn a_release_that_was_refused_is_tried_until_it_arrives() {
    let mut w = World::new();
    w.holds(ONE, &["w"], 0);
    w.pc.0.borrow_mut().refuses = true;
    w.holds(ONE, &[], 0);
    w.wait(60_000);
    assert_eq!(w.down(), ["w"]);
    w.pc.0.borrow_mut().refuses = false;
    w.wait(100);
    assert_eq!(w.down(), Vec::<&str>::new());
    assert_eq!(w.held.next_look(w.now), None);
}

#[test]
fn a_phone_that_leaves_or_may_not_any_more_is_let_go_at_once() {
    for (why, gone) in [(Leave::Gone { now: None }, true), (Leave::NotAllowed, false)] {
        let mut w = World::new();
        w.holds(ONE, &["w"], LEFT);
        w.held.leave(ONE, why, w.now);
        assert_eq!((w.down(), w.buttons()), (vec![], 0));
        // One that was still on its way as the connection ended.
        w.holds(ONE, &["w"], LEFT);
        assert_eq!(w.down().is_empty(), gone);
        // It connects again.
        w.says(ONE, 2, 1, &["a"], 0);
        assert_eq!(w.down(), ["a"]);
    }
}

#[test]
fn late_word_of_an_old_connections_end_leaves_the_new_one_alone() {
    let mut w = World::new();
    w.says(ONE, 1, 1, &["w"], 0);
    // Back through session 2, which holds something before the end of 1 is told.
    w.says(ONE, 2, 1, &["a"], 0);
    w.held.leave(ONE, Leave::Gone { now: Some(2) }, w.now);
    assert_eq!(w.down(), ["a"]);
    w.says(ONE, 1, 2, &["w"], 0);
    w.says(ONE, 2, 2, &["a", "b"], 0);
    assert_eq!(w.down(), ["a", "b"], "the new one counts, the old one doesn't");
    // And before the new one held anything.
    w.held.leave(ONE, Leave::Gone { now: Some(3) }, w.now);
    assert_eq!(w.down(), Vec::<&str>::new());
}

#[test]
fn an_old_message_presses_nothing_again() {
    let mut w = World::new();
    w.says(ONE, 5, 1, &["w"], LEFT);
    w.says(ONE, 5, 3, &[], 0);
    for (session, n) in [(5, 2), (5, 3), (4, 900)] {
        w.says(ONE, session, n, &["w"], LEFT);
        assert_eq!((w.down(), w.buttons()), (vec![], 0), "{session} {n}");
    }
    w.says(ONE, 6, 1, &["w"], 0);
    assert_eq!(w.down(), ["w"], "a new session counts from the start");
}

#[test]
fn a_message_that_waited_here_for_a_second_presses_nothing() {
    let mut w = World::new();
    let came = w.now;
    w.now += Duration::from_secs(1);
    w.held.set(ONE, Hold { session: 1, n: 1, keys: vec!["w"], buttons: LEFT }, came, w.now);
    assert_eq!((w.down(), w.buttons()), (vec![], 0));
}

#[test]
fn two_phones_never_let_go_of_each_others_keys() {
    let mut w = World::new();
    w.holds(ONE, &["shift", "w"], 0);
    w.holds(TWO, &["shift", "d"], 0);
    w.holds(ONE, &[], 0);
    assert_eq!(w.down(), ["d", "shift"]);
    assert_eq!(w.done(), ["+shift", "+w", "+d", "-w"], "Shift was never let go in between");
    // The first phone's silence isn't the second one's.
    w.wait(900);
    w.holds(TWO, &["shift"], 0);
    w.wait(900);
    assert_eq!(w.down(), ["shift"]);
    w.held.leave(TWO, Leave::Gone { now: None }, w.now);
    assert_eq!(w.down(), Vec::<&str>::new());
}

#[test]
fn at_the_lock_screen_everything_is_let_go_and_stays_so() {
    let mut w = World::new();
    w.holds(ONE, &["w"], LEFT);
    w.pc.0.borrow_mut().away = true;
    for _ in 0..20 {
        w.wait(100);
        w.holds(ONE, &["w", "a"], LEFT);
    }
    // No release arrives there. It's sent as soon as the desktop is back.
    assert_eq!(w.down(), ["w"]);
    w.pc.0.borrow_mut().away = false;
    w.wait(100);
    assert_eq!((w.down(), w.buttons()), (vec![], 0));
    // The phone still holds them: nothing starts typing into what's open now.
    w.holds(ONE, &["w", "a"], LEFT);
    assert_eq!((w.down(), w.buttons()), (vec![], 0));
    // Let go of there and pressed again, it counts.
    w.holds(ONE, &["a"], 0);
    w.holds(ONE, &["a", "w"], LEFT);
    assert_eq!((w.down(), w.buttons()), (vec!["w"], LEFT));
}

#[test]
fn a_release_the_lock_screen_swallowed_is_made_up_for() {
    let mut w = World::new();
    w.holds(ONE, &["w"], 0);
    w.pc.0.borrow_mut().away_at_release = true;
    w.holds(ONE, &[], 0);
    assert_eq!(w.down(), ["w"], "the prompt came up in that very moment");
    // The phone leaves for good, an hour passes: it's still not forgotten.
    w.held.leave(ONE, Leave::Gone { now: None }, w.now);
    w.wait(3_600_000);
    w.pc.0.borrow_mut().away = false;
    w.wait(100);
    assert_eq!(w.down(), Vec::<&str>::new());
}

#[test]
fn a_key_pressed_anew_after_the_lock_screen_goes_up_first() {
    let mut w = World::new();
    w.holds(ONE, &["w"], 0);
    w.pc.0.borrow_mut().away = true;
    w.holds(ONE, &[], 0);
    w.pc.0.borrow_mut().away = false;
    w.holds(ONE, &["w"], 0);
    assert_eq!(w.done(), ["+w", "-w", "+w"]);
}

#[test]
fn quitting_lets_go_of_everything_and_presses_nothing_more() {
    let mut w = World::new();
    w.holds(ONE, &["ctrl", "w"], LEFT);
    w.holds(TWO, &["d"], 0);
    assert!(w.held.end(w.now));
    assert_eq!((w.down(), w.buttons()), (vec![], 0));
    w.holds(ONE, &["w"], LEFT);
    assert_eq!((w.down(), w.buttons()), (vec![], 0));
}

#[test]
fn quitting_at_the_lock_screen_says_that_something_is_left() {
    let mut w = World::new();
    w.holds(ONE, &["w"], 0);
    w.pc.0.borrow_mut().away = true;
    assert!(!w.held.end(w.now), "the second copy has to do it");
}

#[test]
fn a_panic_in_its_thread_lets_go_too() {
    let w = World::new();
    let pc = w.pc.clone();
    let died = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let mut w = w;
        w.holds(ONE, &["w"], LEFT);
        panic!("a bug");
    }));
    assert!(died.is_err());
    assert_eq!((pc.0.borrow().keys.len(), pc.0.borrow().buttons), (0, 0));
}

#[test]
fn modifiers_go_down_first_and_come_up_last() {
    let mut w = World::new();
    w.holds(ONE, &["c", "ctrl"], 0);
    w.holds(ONE, &[], 0);
    assert_eq!(w.done(), ["+ctrl", "+c", "-c", "-ctrl"]);
}

#[test]
fn a_key_this_pc_doesnt_have_is_tried_once_and_the_rest_counts() {
    let mut w = World::new();
    for _ in 0..5 {
        w.holds(ONE, &["insert", "w"], 0);
        w.wait(100);
    }
    assert_eq!(w.down(), ["w"]);
    w.holds(ONE, &["w"], 0);
    w.holds(ONE, &["insert", "w"], 0);
    let tried = w.done().iter().filter(|done| *done == "?insert").count();
    assert_eq!(tried, 2, "once for each press");
}

#[test]
fn the_key_pressed_last_repeats_at_the_pcs_own_rate() {
    let mut w = World::new();
    w.pc.0.borrow_mut().repeats = true;
    let hold = |w: &mut World, keys: &[&'static str], times: u32| {
        for _ in 0..times {
            w.holds(ONE, keys, 0);
            w.wait(50);
        }
    };
    hold(&mut w, &["a"], 5);
    assert_eq!(w.done(), ["+a", "=a"], "not before 250 ms");
    hold(&mut w, &["a"], 4);
    assert_eq!(w.done(), ["=a"; 5], "every 40 ms after that");
    // Another one takes over, and the first doesn't go on when that comes up.
    hold(&mut w, &["a", "b"], 6);
    assert_eq!(w.done(), ["+b", "=b", "=b"]);
    hold(&mut w, &["a"], 10);
    assert_eq!(w.done(), ["-b"]);
}

#[test]
fn a_repeat_ends_with_its_key_whatever_ends_it() {
    let mut w = World::new();
    w.pc.0.borrow_mut().repeats = true;
    w.holds(ONE, &["a"], 0);
    w.wait(5_000);
    let done = w.done();
    let end = done.iter().position(|d| d == "-a").expect("let go of after a second");
    assert_eq!(end, done.len() - 1, "nothing after it");
    assert!((15..=20).contains(&(end - 1)), "a second of repeats at most: {end}");
}

#[test]
fn what_switches_something_doesnt_repeat() {
    for key in ["ctrl", "win", "print_screen", "volume_mute", "media_play_pause", "media_next"] {
        assert!(!repeats(key), "{key}");
    }
    for key in ["a", "/", "left", "backspace", "volume_up"] {
        assert!(repeats(key), "{key}");
    }
}

#[test]
fn the_keyboard_settings_of_windows_and_macos_as_times() {
    let ms = |(delay, every): (Duration, Duration)| (delay.as_millis(), every.as_millis());
    assert_eq!(ms(windows_repeats(0, 31)), (250, 33));
    assert_eq!(ms(windows_repeats(3, 0)), (1000, 400));
    assert_eq!(ms(windows_repeats(99, 99)), (1000, 33), "never faster than a keyboard");
    assert_eq!(ms(mac_repeats(Some(15), Some(2))), (225, 30));
    assert_eq!(ms(mac_repeats(None, None)), (375, 90));
    assert_eq!(ms(mac_repeats(Some(0), Some(-3))), (375, 90));
}

#[test]
fn a_windows_key_is_known_by_either_name_and_survives_the_pipe() {
    let ctrl = WindowsKey { vk: 0xA2, scan: 0x1D, extended: false };
    assert!(ctrl.is_vk(0x11) && ctrl.is_vk(0xA2) && ctrl.is_at(0x1D, false));
    // Not the right one.
    assert!(!ctrl.is_vk(0xA3) && !ctrl.is_at(0x1D, true));
    let left = WindowsKey { vk: 0x25, scan: 0x4B, extended: true };
    for key in [ctrl, left] {
        assert_eq!(WindowsKey::of_code(key.code()), Some(key));
    }
    assert_eq!(WindowsKey::of_code(0), None);
    assert_eq!(WindowsKey::of_code(u32::MAX), None);
    for sign in remote_keys::SIGNS {
        assert!(WindowsKey::us_sign(sign.chars().next().unwrap()).is_some(), "{sign}");
    }
}

#[test]
fn a_us_keyboard_has_each_letter_digit_and_sign() {
    for (ch, code) in [('1', 2), ('=', 13), ('q', 16), (']', 27), ('a', 30), ('`', 41), ('\\', 43), ('/', 53)]
    {
        assert_eq!(us_key(ch), Some(code), "{ch}");
    }
    assert_eq!(us_key('ß'), None);
    for ch in ('a'..='z').chain('0'..='9').chain(remote_keys::SIGNS.iter().filter_map(|s| s.chars().next())) {
        assert!(us_key(ch).is_some(), "{ch}");
    }
}

/// The pipe to the second copy, which can be broken.
#[derive(Clone, Default)]
struct Pipe {
    written: Rc<RefCell<Vec<u8>>>,
    broken: Rc<RefCell<bool>>,
}

impl io::Write for Pipe {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if *self.broken.borrow() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        self.written.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Pipe {
    /// What the second copy lets go of when the app dies now.
    fn left(&self) -> Vec<u32> {
        left_down(self.written.borrow().as_slice()).into_iter().collect()
    }
}

#[test]
fn the_second_copy_knows_what_is_down_whenever_the_app_dies() {
    let pipe = Pipe::default();
    let mut guard = Guard::new(|| Ok(pipe.clone()));
    let now = Instant::now();
    assert!(guard.about_to_press(17));
    assert_eq!(pipe.left(), [17], "told before the press");
    assert!(guard.about_to_press(65));
    guard.let_go(17, now);
    assert_eq!(pipe.left(), [65]);
    guard.let_go(65, now);
    assert_eq!(pipe.left(), Vec::<u32>::new());
}

#[test]
fn without_a_second_copy_nothing_is_pressed() {
    let mut guard = Guard::<Pipe, _>::new(|| Err(io::ErrorKind::NotFound.into()));
    assert!(!guard.about_to_press(17));
}

#[test]
fn a_second_copy_that_died_is_replaced_and_told_everything() {
    let pipes = Rc::new(RefCell::new(Vec::<Pipe>::new()));
    let started = pipes.clone();
    let mut guard = Guard::new(move || {
        started.borrow_mut().push(Pipe::default());
        Ok(started.borrow().last().unwrap().clone())
    });
    assert!(guard.about_to_press(17));
    *pipes.borrow()[0].broken.borrow_mut() = true;
    assert!(guard.about_to_press(65));
    assert_eq!(pipes.borrow().len(), 2);
    assert_eq!(pipes.borrow()[1].left(), [17, 65]);
}

#[test]
fn the_second_copy_ends_a_minute_after_the_last_key() {
    let count = Rc::new(RefCell::new(0));
    let started = count.clone();
    let mut guard = Guard::new(move || {
        *started.borrow_mut() += 1;
        Ok(Pipe::default())
    });
    let now = Instant::now();
    assert_eq!(guard.rest(now), None);
    assert!(guard.about_to_press(17));
    assert_eq!(guard.rest(now + REST_AFTER * 5), None, "never while a key is down");
    guard.let_go(17, now);
    assert_eq!(guard.rest(now), Some(REST_AFTER));
    assert_eq!(guard.rest(now + REST_AFTER), None);
    assert!(guard.about_to_press(17));
    assert_eq!(*count.borrow(), 2);
}

#[test]
fn a_line_cut_off_as_the_app_died_was_never_pressed() {
    let left = |said: &str| left_down(said.as_bytes()).into_iter().collect::<Vec<_>>();
    assert_eq!(left("+17\n+6"), [17]);
    assert_eq!(left("+17\n-1"), [17], "let go of twice rather than not at all");
    assert_eq!(left("+17\nnonsense\n-99\n+65\n"), [17, 65]);
    assert_eq!(left(""), Vec::<u32>::new());
}
