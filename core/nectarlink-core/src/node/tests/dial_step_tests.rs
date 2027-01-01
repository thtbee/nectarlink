// SPDX-License-Identifier: MPL-2.0

use super::*;

/// A peer with no session that this device may dial: reconnecting on,
/// a network up, no cable, the lower ID, and a fresh backoff.
fn offline() -> DialView {
    DialView {
        reconnects: true,
        nothing_to_dial: false,
        usb_inbound: false,
        waited_for_usb: false,
        usb_outbound: false,
        higher_id: false,
        backoff_at_min: true,
        own_change: false,
        peer_sleeps: false,
    }
}

#[test]
fn the_lower_id_dials_at_once() {
    assert_eq!(dial_step(offline()), DialStep::Dial);
    assert_eq!(dial_step(DialView { backoff_at_min: false, ..offline() }), DialStep::Dial);
}

#[test]
fn nothing_is_dialed_with_reconnecting_off_or_no_network() {
    assert_eq!(dial_step(DialView { reconnects: false, ..offline() }), DialStep::Idle);
    assert_eq!(dial_step(DialView { nothing_to_dial: true, ..offline() }), DialStep::Idle);
    // Not even through a cable, or as the device that would defer.
    let plugged = DialView { usb_inbound: true, usb_outbound: true, higher_id: true, ..offline() };
    assert_eq!(dial_step(DialView { reconnects: false, ..plugged }), DialStep::Idle);
}

#[test]
fn a_plugged_in_phone_lets_the_pc_dial_first_once_per_plug_in() {
    let plugged = DialView { usb_inbound: true, ..offline() };
    assert_eq!(dial_step(plugged), DialStep::AwaitUsbDial);
    assert_eq!(dial_step(DialView { higher_id: true, ..plugged }), DialStep::AwaitUsbDial);
    // The PC didn't dial in its grace: this phone dials itself.
    assert_eq!(dial_step(DialView { waited_for_usb: true, ..plugged }), DialStep::Dial);
}

#[test]
fn of_two_devices_coming_up_together_the_higher_id_defers() {
    let higher = DialView { higher_id: true, ..offline() };
    assert_eq!(dial_step(higher), DialStep::DeferThenDial);
    // Only on a first dial: after a failed one it dials on its backoff.
    assert_eq!(dial_step(DialView { backoff_at_min: false, ..higher }), DialStep::Dial);
    // A USB tunnel it can dial through is ready: no reason to wait.
    assert_eq!(dial_step(DialView { usb_outbound: true, ..higher }), DialStep::Dial);
}

#[test]
fn the_higher_id_dials_at_once_after_a_change_on_its_own_side() {
    // Its network came back, or Reconnect was turned on: the other device
    // is waiting out its backoff, not dialing.
    let higher = DialView { higher_id: true, own_change: true, ..offline() };
    assert_eq!(dial_step(higher), DialStep::Dial);
    // Still nothing while there's nothing it may dial.
    assert_eq!(dial_step(DialView { nothing_to_dial: true, ..higher }), DialStep::Idle);
    assert_eq!(dial_step(DialView { reconnects: false, ..higher }), DialStep::Idle);
}

#[test]
fn a_device_that_sleeps_is_dialed_only_after_a_change_here() {
    let asleep = DialView { peer_sleeps: true, ..offline() };
    assert_eq!(dial_step(asleep), DialStep::Idle);
    assert_eq!(dial_step(DialView { backoff_at_min: false, ..asleep }), DialStep::Idle);
    assert_eq!(dial_step(DialView { higher_id: true, ..asleep }), DialStep::Idle);
    // This PC woke up or came onto a network: once, in case the app is open.
    assert_eq!(dial_step(DialView { own_change: true, ..asleep }), DialStep::Dial);
    assert_eq!(dial_step(DialView { own_change: true, nothing_to_dial: true, ..asleep }), DialStep::Idle);
    assert_eq!(dial_step(DialView { own_change: true, reconnects: false, ..asleep }), DialStep::Idle);
}

#[test]
fn a_session_that_lasted_or_was_replaced_redials_at_once() {
    assert_eq!(session_ended(STABLE_SESSION, Duration::from_secs(64), false), SessionEnded::Redial);
    // Replaced by a newer session: nothing to wait out, however short it was.
    assert_eq!(session_ended(Duration::from_secs(2), Duration::from_secs(8), true), SessionEnded::Redial);
    assert_eq!(session_ended(Duration::from_secs(150), BACKOFF_MIN, true), SessionEnded::Redial);
}

#[test]
fn a_session_that_ended_early_waits_and_forgets_non_lan_paths_only_if_very_short() {
    assert_eq!(
        session_ended(Duration::from_secs(150), Duration::from_secs(8), false),
        SessionEnded::Wait {
            wait: Duration::from_secs(8),
            next: Duration::from_secs(16),
            purge_non_lan: false
        }
    );
    assert_eq!(
        session_ended(SHORT_SESSION, BACKOFF_MIN, false),
        SessionEnded::Wait { wait: BACKOFF_MIN, next: Duration::from_secs(2), purge_non_lan: false }
    );
    assert_eq!(
        session_ended(Duration::from_secs(2), BACKOFF_MAX, false),
        SessionEnded::Wait { wait: BACKOFF_MAX, next: BACKOFF_MAX, purge_non_lan: true }
    );
}

/// What [`maintain`] does around a dial that failed and a wait nothing cut
/// short, with the screen on or off: how long it waited, in seconds.
fn wait_after_failed_dial(backoff: &mut Duration, screen_on: bool) -> u64 {
    let wait = redial_wait(*backoff, screen_on);
    let next = backoff_after_failed_dial(wait, false, false, std::time::Instant::now(), &mut None);
    *backoff = screen_off_backoff(wait, next, screen_on);
    wait.as_secs()
}

#[test]
fn an_absent_device_is_dialed_less_with_the_screen_off() {
    let waits = |screen_on: bool| -> Vec<u64> {
        let mut backoff = BACKOFF_MIN;
        (0..12).map(|_| wait_after_failed_dial(&mut backoff, screen_on)).collect()
    };
    assert_eq!(waits(true), [1, 2, 4, 8, 16, 32, 64, 120, 120, 120, 120, 120]);
    // The first tries come as soon as ever.
    assert_eq!(waits(false), [1, 2, 4, 8, 16, 32, 64, 120, 240, 480, 500, 500]);
    // Ten minutes at most, with the jitter of up to a fifth.
    assert!(BACKOFF_MAX_SCREEN_OFF.mul_f64(1.2) <= Duration::from_secs(600));
}

#[test]
fn the_long_waits_start_over_once_the_screen_was_on() {
    let mut backoff = BACKOFF_MAX_SCREEN_OFF;
    let waits = [true, false, false, false].map(|on| wait_after_failed_dial(&mut backoff, on));
    assert_eq!(waits, [120, 120, 240, 480]);
}

#[test]
fn the_long_waits_start_over_once_the_device_was_here() {
    // Away for hours with the screen off, then here for a few minutes.
    let mut backoff = BACKOFF_MAX_SCREEN_OFF;
    let SessionEnded::Wait { wait, next, .. } = session_ended(Duration::from_secs(150), backoff, false)
    else {
        panic!("a session of a few minutes waits before the next dial");
    };
    assert_eq!(wait, BACKOFF_MAX);
    backoff = next;
    let waits = [false; 3].map(|on| wait_after_failed_dial(&mut backoff, on));
    assert_eq!(waits, [120, 240, 480], "not 500 s from the first one");
}

#[test]
fn a_wake_inside_the_cooldown_leaves_the_long_waits_as_they_are() {
    let now = std::time::Instant::now();
    let after = |wait, last: Option<std::time::Instant>| {
        let next = backoff_after_failed_dial(wait, true, false, now, &mut last.clone());
        screen_off_backoff(wait, next, false)
    };
    assert_eq!(after(BACKOFF_MAX * 2, Some(now)), BACKOFF_MAX * 4);
    assert_eq!(after(BACKOFF_MAX * 2, None), BACKOFF_MIN, "the first one starts them over");
}
