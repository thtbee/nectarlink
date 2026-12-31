// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// A state with no windows, made without the app's data directory.
fn empty() -> State {
    State {
        windows: HashMap::new(),
        focus_requested: None,
        enter_by_send: None,
        last_focus_clip: None,
        sound: HashSet::new(),
        stay_awake: HashSet::new(),
        screen_off: HashSet::new(),
        kept_off_unsaid: HashSet::new(),
        keyboard_device: None,
        notices: HashMap::new(),
        end_reasons: HashMap::new(),
        lost: HashSet::new(),
        returning: HashMap::new(),
        apps: AppCache::default(),
        all_apps: AppCache::default(),
        app_icons: HashMap::new(),
        icons_version: 0,
        saved: SavedWindows::default(),
    }
}

fn open(s: &mut State, window: Window, phase: Phase) {
    let shown = Shown { phase, app: None, pkg: None, restarting: false, pending_notification: None };
    s.windows.insert(window, shown);
}

#[test]
fn only_a_window_that_waits_for_a_yes_gives_up() {
    let shown =
        |phase, restarting| Shown { phase, app: None, pkg: None, restarting, pending_notification: None };
    assert!(waits_for_a_yes(&shown(Phase::Asking, false)));
    // Starting over at another quality, it's about to ask again.
    assert!(!waits_for_a_yes(&shown(Phase::Asking, true)));
    assert!(!waits_for_a_yes(&shown(Phase::Showing, false)));
    assert!(!waits_for_a_yes(&shown(Phase::Ended(None), false)));
}

#[test]
fn only_a_screen_still_waited_for_was_refused() {
    let phone = DeviceId([7; 32]);
    let screen = Window::screen(phone);
    assert!(never_shared(&screen, Some(&Phase::Asking)));
    assert!(!never_shared(&screen, Some(&Phase::Showing)), "it stopped sharing");
    assert!(!never_shared(&screen, None));
    // An app that never opened says so in its own words.
    assert!(!never_shared(&Window { device: phone, session: 4 }, Some(&Phase::Asking)));
}

#[test]
fn mirror_clicked_again_brings_the_open_window_to_the_front() {
    let phone = DeviceId([7; 32]);
    let window = Window::screen(phone);
    let mut s = empty();
    assert!(!s.bring_to_front(window), "none yet: the phone is asked");
    open(&mut s, window, Phase::Showing);
    assert!(s.bring_to_front(window));
    assert_eq!(s.focus_requested.take(), Some(window));
    // Waiting for a yes, or starting over at another quality: asked again.
    for phase in [Phase::Asking, Phase::Ended(None)] {
        open(&mut s, window, phase);
        assert!(!s.bring_to_front(window));
        assert_eq!(s.focus_requested, None);
    }
    // An app window of the phone isn't its screen.
    open(&mut s, Window { device: phone, session: 4 }, Phase::Showing);
    assert!(!s.bring_to_front(window));
}

#[test]
fn a_screen_lit_on_the_phone_stays_lit_for_the_rest_of_the_mirroring() {
    let phone = DeviceId([7; 32]);
    let mut s = empty();
    // Keep phone screen off is on: the mirroring starts dark.
    s.start_screen_off(&phone, true);
    open(&mut s, Window::screen(phone), Phase::Showing);
    assert!(s.screen_off.contains(&phone));

    // Picked up (#1424): on now, and another window of the phone in the
    // same mirroring doesn't turn it off again.
    assert!(s.lit_on_phone(&phone));
    assert!(!s.screen_off.contains(&phone));
    s.start_screen_off(&phone, true);
    open(&mut s, Window { device: phone, session: 4 }, Phase::Asking);
    assert!(!s.screen_off.contains(&phone), "the setting is only read when a mirroring starts");
    assert!(!s.lit_on_phone(&phone), "already on: nothing to say");

    // The last window closed: the next mirroring starts from the setting again.
    s.windows.clear();
    s.end_screen_off(&phone);
    s.start_screen_off(&phone, true);
    assert!(s.screen_off.contains(&phone));
}

#[test]
fn why_the_screen_is_dark_is_said_once_a_mirroring() {
    let phone = DeviceId([8; 32]);
    let mut s = empty();
    s.start_screen_off(&phone, true);
    open(&mut s, Window::screen(phone), Phase::Showing);
    assert!(s.take_kept_off_notice(&phone), "the first window says it");
    open(&mut s, Window { device: phone, session: 5 }, Phase::Showing);
    assert!(!s.take_kept_off_notice(&phone), "not every window of the phone");

    // A new mirroring says it again.
    s.windows.clear();
    s.end_screen_off(&phone);
    s.start_screen_off(&phone, true);
    assert!(s.take_kept_off_notice(&phone));

    // Not when Settings doesn't keep it off, nor once it was lit before any window showed.
    s.end_screen_off(&phone);
    s.start_screen_off(&phone, false);
    assert!(!s.take_kept_off_notice(&phone));
    s.start_screen_off(&phone, true);
    s.lit_on_phone(&phone);
    assert!(!s.take_kept_off_notice(&phone));
}

#[test]
fn the_screen_setting_ends_with_the_phones_last_window() {
    let phone = DeviceId([9; 32]);
    let mut s = empty();
    s.start_screen_off(&phone, true);
    open(&mut s, Window::screen(phone), Phase::Showing);
    open(&mut s, Window { device: phone, session: 6 }, Phase::Asking);

    // An app window that couldn't start: the screen's window still holds it.
    s.windows.insert(
        Window { device: phone, session: 6 },
        Shown {
            phase: Phase::Ended(None),
            app: None,
            pkg: None,
            restarting: false,
            pending_notification: None,
        },
    );
    s.window_ended(&phone);
    assert!(s.screen_off.contains(&phone));

    // The last one gone: the next mirroring starts from Settings, and says so again.
    s.windows.remove(&Window::screen(phone));
    s.window_ended(&phone);
    assert!(!s.screen_off.contains(&phone));
    assert!(!s.take_kept_off_notice(&phone));
}

#[test]
fn a_restart_keeps_the_screen_as_it_was() {
    // The webcam handed the screen back (#1351): the window waits, opening,
    // for its restart, which then finds a mirroring going and keeps it.
    let phone = DeviceId([10; 32]);
    let mut s = empty();
    s.start_screen_off(&phone, true);
    open(&mut s, Window::screen(phone), Phase::Asking);
    s.lit_on_phone(&phone);
    s.start_screen_off(&phone, true);
    assert!(!s.screen_off.contains(&phone), "lit on the phone, and still the same mirroring");
}

#[test]
fn a_lost_connection_says_what_to_do_about_it() {
    let lost = lost_reason(nectarlink_core::MIRROR_CONNECTION_LOST, "Pixel").unwrap();
    let asleep = lost_reason(nectarlink_core::MIRROR_PHONE_ASLEEP, "Bo's iPhone").unwrap();
    assert!(lost.contains("Pixel") && asleep.contains("Bo's iPhone"));
    assert!(asleep.contains("Open it there"), "{asleep}");
    assert_eq!(lost_reason(nectarlink_core::MIRROR_NOTICE_INPUT_BLOCKED, "Pixel"), None);
}

#[test]
fn only_the_screen_lit_notices_turn_the_screen_on() {
    for code in
        [nectarlink_core::MIRROR_NOTICE_SCREEN_LIT_HERE, nectarlink_core::MIRROR_NOTICE_SCREEN_LIT_ALERT]
    {
        assert!(screen_lit_notice(code).is_some_and(|t| !t.is_empty()), "{code}");
    }
    for code in [
        nectarlink_core::MIRROR_NOTICE_INPUT_BLOCKED,
        nectarlink_core::MIRROR_NOTICE_SEND_NEEDS_ASSIST,
        nectarlink_core::MIRROR_NOTICE_ENTER_BY_SEND,
        nectarlink_core::MIRROR_CONNECTION_LOST,
        nectarlink_core::proximity::NOTICE_PHONE_AWAY,
        "x",
    ] {
        assert!(screen_lit_notice(code).is_none(), "{code}");
    }
    assert_ne!(kept_off_notice(true), kept_off_notice(false));
}

#[test]
fn a_mirroring_that_comes_back_keeps_the_screen_as_it_was() {
    let phone = DeviceId([11; 32]);
    let window = Window::screen(phone);
    let mut s = empty();
    s.screen_off.insert(phone);
    open(&mut s, window, Phase::Showing);
    // The phone went, and the window waits for it: turned off by hand, it stays off.
    s.window_ended(&phone);
    open(&mut s, window, Phase::Asking);
    s.window_ended(&phone);
    assert!(s.screen_off.contains(&phone));
    open(&mut s, window, Phase::Ended(None));
    s.window_ended(&phone);
    assert!(!s.screen_off.contains(&phone), "it didn't come back");
}

#[test]
fn an_app_clicked_while_its_window_waits_is_asked_for_by_hand() {
    let phone = DeviceId([12; 32]);
    let window = Window { device: phone, session: 4 };
    let mut s = empty();
    let waiting = |pkg: &str| Shown {
        phase: Phase::Asking,
        app: Some(pkg.into()),
        pkg: Some(pkg.into()),
        restarting: false,
        pending_notification: None,
    };
    s.windows.insert(window, waiting("chat"));
    s.returning.insert(window, back::Lost::now());
    s.asked_by_hand(&phone, "maps");
    assert!(s.returning.contains_key(&window), "another app");
    s.asked_by_hand(&phone, "chat");
    assert!(s.returning.is_empty());
    assert_eq!(s.windows[&window].phase, Phase::Ended(None));
    // One that opens after a click already goes on opening.
    s.windows.insert(window, waiting("chat"));
    s.asked_by_hand(&phone, "chat");
    assert_eq!(s.windows[&window].phase, Phase::Asking);
}
