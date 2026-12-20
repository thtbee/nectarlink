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
