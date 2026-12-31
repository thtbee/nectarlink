// SPDX-License-Identifier: MPL-2.0

use super::*;

fn view(state: State, reason: Reason) -> View {
    View {
        state,
        reason: Some(reason),
        level: Level::Room,
        gates: Gates { notify: true, control: false, clipboard: false },
        override_until_ms: None,
        rssi_dbm: None,
        pc_beacon: None,
        scanning: false,
    }
}

fn report(state: State, reason: Reason, since_ms: u64) -> Report {
    Report { view: view(state, reason), since_ms }
}

#[test]
fn words_round_trip() {
    for state in [State::Near, State::Away, State::Unknown] {
        assert_eq!(State::parse(state.as_str()), state);
    }
    assert_eq!(State::parse("nearish"), State::Unknown, "a newer state is never near");
    for reason in [
        Reason::Usb,
        Reason::Ble,
        Reason::Network,
        Reason::Relay,
        Reason::NotHeard,
        Reason::Far,
        Reason::BtOff,
        Reason::NoPermission,
        Reason::PcNoBeacon,
        Reason::Override,
    ] {
        assert_eq!(Reason::parse(reason.as_str()), Some(reason));
    }
    for level in [Level::Room, Level::Network, Level::Desk] {
        assert_eq!(Level::parse(level.as_str()), Some(level));
    }
    for beacon in [
        PcBeacon::Ready,
        PcBeacon::Broadcasting,
        PcBeacon::NoAdapter,
        PcBeacon::BtOff,
        PcBeacon::CantAdvertise,
    ] {
        assert_eq!(PcBeacon::parse(beacon.as_str()), Some(beacon));
    }
}

#[test]
fn settings_keep_and_are_off_by_default() {
    assert_eq!(Settings::from_json(""), Settings::default());
    assert!(!Settings::default().any_gate());
    assert_eq!(Settings::default().level, Level::Room);
    let settings =
        Settings { notify: true, control: false, clipboard: true, level: Level::Desk, desk_enter: Some(-61) };
    assert_eq!(Settings::from_json(&settings.to_json()), settings);
    // A stored level from a newer app, or a desk level out of range.
    let odd = Settings::from_json(r#"{"notify":true,"level":"closer","desk_enter":-20}"#);
    assert_eq!(odd.level, Level::Room);
    assert_eq!(odd.desk_enter, Some(tuning::DESK_MAX_DBM));
    assert!(odd.notify);
    // "At the desk" before measuring judges as the room.
    let unmeasured = Settings { level: Level::Desk, desk_enter: None, ..settings };
    assert_eq!(unmeasured.effective_level(), Level::Room);
}

#[test]
fn only_confirmed_moves_fire_rules() {
    let near = view(State::Near, Reason::Ble);
    let away = view(State::Away, Reason::NotHeard);
    let unknown = view(State::Unknown, Reason::BtOff);
    let s = 1000;
    // Near to away.
    assert_eq!(walked(Some(&report(State::Near, Reason::Ble, 0)), &away, s), Some(true));
    // Away (a while) to near.
    assert_eq!(walked(Some(&report(State::Away, Reason::NotHeard, 0)), &near, 31 * s), Some(false));
    // Away for a moment, as right after connecting: not "comes back".
    assert_eq!(walked(Some(&report(State::Away, Reason::NotHeard, 0)), &near, 5 * s), None);
    // The first word on a session.
    assert_eq!(walked(None, &away, s), None);
    // Never through unknown, either way.
    assert_eq!(walked(Some(&report(State::Near, Reason::Ble, 0)), &unknown, s), None);
    assert_eq!(walked(Some(&report(State::Unknown, Reason::BtOff, 0)), &away, s), None);
    assert_eq!(walked(Some(&report(State::Unknown, Reason::BtOff, 0)), &near, 60 * s), None);
    // The override isn't evidence.
    assert_eq!(
        walked(Some(&report(State::Away, Reason::NotHeard, 0)), &view(State::Near, Reason::Override), 60 * s),
        None
    );
    assert_eq!(walked(Some(&report(State::Near, Reason::Override, 0)), &away, s), None);
    // A relay is a real move.
    assert_eq!(
        walked(Some(&report(State::Near, Reason::Usb, 0)), &view(State::Away, Reason::Relay), s),
        Some(true)
    );
}

#[test]
fn a_pc_reads_an_unknown_state_as_not_near() {
    let message = ProximityState {
        state: "closer".into(),
        reason: Some("lidar".into()),
        level: "hallway".into(),
        gates: Gates { notify: true, control: true, clipboard: false },
        rssi_dbm: None,
    };
    let v = view_of(&message);
    assert_eq!(v.state, State::Unknown);
    assert_eq!(v.reason, None);
    assert_eq!(v.level, Level::Room);
    assert!(v.notifications_held());
}

fn entry(settings: Settings) -> PcEntry {
    let mut entry = PcEntry::new(settings, 0);
    entry.connected = true;
    entry.path = Path::Local;
    entry
}

#[test]
fn notifications_are_held_only_while_not_near_with_the_limit_on() {
    let mut e = entry(Settings { notify: true, ..Settings::default() });
    let out = e.evaluate(Radio::On, 0);
    assert!(out.hold, "nothing heard yet");
    assert!(out.send.is_some() && out.emit.is_some());
    e.judge.heard(-60, 1000);
    let out = e.evaluate(Radio::On, 1000);
    assert!(!out.hold);
    assert_eq!(out.send.as_ref().unwrap().state, wire::NEAR);
    // Nothing changed: nothing to send.
    let out = e.evaluate(Radio::On, 1500);
    assert!(out.send.is_none() && out.emit.is_none());

    let mut off = entry(Settings::default());
    assert!(!off.evaluate(Radio::On, 0).hold, "the limit is off");
    assert!(!off.scanning(), "nothing to listen for");
}

#[test]
fn trusted_sessions_end_once_away_and_after_the_delay_when_it_cant_tell() {
    let mut e = entry(Settings { control: true, ..Settings::default() });
    e.judge.heard(-60, 0);
    assert!(!e.evaluate(Radio::On, 0).stop);
    // Away (after the delay the judge applies): ended once.
    assert!(e.evaluate(Radio::On, 30_000).stop);
    assert!(!e.evaluate(Radio::On, 31_000).stop, "only once for this time away");
    // Back near, then Bluetooth off: can't tell, ended after the delay.
    e.judge.heard(-60, 40_000);
    assert!(!e.evaluate(Radio::On, 40_000).stop);
    assert!(!e.evaluate(Radio::Off, 41_000).stop);
    assert!(e.deadline(41_000).is_some_and(|at| at <= 71_000));
    assert!(!e.evaluate(Radio::Off, 70_000).stop);
    assert_eq!(e.deadline(70_500), Some(71_000), "the evaluator wakes for it");
    assert!(e.evaluate(Radio::Off, 71_000).stop);
    // Allowed once while it can't tell: not ended.
    let mut e = entry(Settings { control: true, ..Settings::default() });
    e.judge.heard(-60, 0);
    e.evaluate(Radio::On, 0);
    e.evaluate(Radio::Off, 1000);
    e.allowed_once = true;
    assert!(!e.evaluate(Radio::Off, 60_000).stop);
    // Until the verdict changes.
    e.judge.heard(-60, 61_000);
    e.evaluate(Radio::On, 61_000);
    assert!(!e.allowed_once);
}

#[test]
fn what_was_allowed_once_ends_when_the_phone_is_away() {
    // Away from the start: ended at once, with nothing running yet.
    let mut e = entry(Settings { control: true, ..Settings::default() });
    e.judge.heard(-95, 0);
    assert!(e.evaluate(Radio::On, 0).stop);
    // Bluetooth off: can't tell; the owner allows a mirroring once.
    assert!(!e.evaluate(Radio::Off, 31_000).stop);
    e.allow_once();
    assert!(!e.evaluate(Radio::Off, 90_000).stop, "allowed while it can't tell");
    // Bluetooth back on, still out of range: away, so it ends.
    e.judge.heard(-95, 91_000);
    let out = e.evaluate(Radio::On, 121_000);
    assert_eq!(out.emit.map(|v| v.state), Some(State::Away));
    assert!(out.stop);
    assert!(!e.allowed_once);
}

/// Bluetooth off from the start: the phone can't tell from 0.
fn unsure(settings: Settings) -> PcEntry {
    let mut e = entry(settings);
    assert_eq!(e.evaluate(Radio::Off, 0).emit.map(|v| v.state), Some(State::Unknown));
    e
}

#[test]
fn allow_once_stays_quiet_for_a_while_after_not_now() {
    let quiet = tuning::ALLOW_ONCE_QUIET_MS;
    let mut e = unsure(Settings { control: true, ..Settings::default() });
    assert!(!e.quiet_after_refusal(1000), "nothing refused yet");
    e.answered(false, 1000);
    assert!(!e.allowed_once);
    assert!(e.quiet_after_refusal(1000));
    assert!(e.quiet_after_refusal(1000 + quiet - 1), "still within the quiet time");
    assert!(!e.quiet_after_refusal(1000 + quiet), "asks again after it");
    assert!(!e.quiet_after_refusal(500), "a clock that went back doesn't keep it quiet");
    // Still unsure after reconnecting: the PC can't clear it that way.
    e.evaluate(Radio::Off, 2000);
    e.disconnected(2000);
    e.connected = true;
    e.path = Path::Local;
    e.evaluate(Radio::Off, 2500);
    assert!(e.quiet_after_refusal(3000), "kept when the session ends");
    // Allowed later on (by a question asked after the quiet time).
    e.answered(true, 1000 + quiet);
    assert!(e.allowed_once && !e.quiet_after_refusal(1000 + quiet));
}

#[test]
fn a_question_stays_open_when_the_pc_goes_and_comes_back() {
    let mut e = unsure(Settings { control: true, ..Settings::default() });
    let open = Arc::new(watch::Sender::new(None));
    e.asking = Some(open.clone());
    e.disconnected(1000);
    assert!(e.asking.as_ref().is_some_and(|asking| Arc::ptr_eq(asking, &open)), "not a second one");
    // Not now, while the PC is gone or once it's back: quiet either way.
    e.answered(false, 2000);
    assert!(e.asking.is_none() && e.quiet_after_refusal(2000));
    // Allowed while it's gone: there's nothing to allow then.
    e.asking = Some(open);
    e.answered(true, 3000);
    assert!(!e.allowed_once);
}

#[test]
fn the_phone_coming_near_ends_the_quiet_after_not_now() {
    let mut e = unsure(Settings { control: true, ..Settings::default() });
    e.answered(false, 1000);
    e.judge.heard(-60, 2000);
    assert_eq!(e.evaluate(Radio::On, 2000).emit.map(|v| v.state), Some(State::Near));
    assert!(!e.quiet_after_refusal(2000));
    // Away instead (Bluetooth on, nothing heard) keeps it.
    let mut e = unsure(Settings { control: true, ..Settings::default() });
    e.answered(false, 1000);
    let out = e.evaluate(Radio::On, 40_000);
    assert_eq!(out.emit.map(|v| v.state), Some(State::Away));
    assert!(e.quiet_after_refusal(40_000));
}

#[test]
fn an_answer_counts_only_for_the_stretch_it_was_asked_in() {
    // Allowed after the phone went near: nothing to allow once.
    let mut e = unsure(Settings { control: true, ..Settings::default() });
    e.judge.heard(-60, 1000);
    e.evaluate(Radio::On, 1000);
    e.answered(true, 1500);
    assert!(!e.allowed_once);
    // Refused while near: no quiet time for later.
    e.answered(false, 1500);
    assert!(!e.quiet_after_refusal(1500));
    // Either way the question is closed.
    e.asking = Some(Arc::new(watch::Sender::new(None)));
    e.answered(false, 2000);
    assert!(e.asking.is_none());
}

#[test]
fn a_timer_that_ran_out_judges_its_pc_again() {
    // Heard once, then nothing (out of beacon range, still on Wi-Fi).
    let mut e = entry(Settings { control: true, ..Settings::default() });
    e.judge.heard(-60, 0);
    assert_eq!(e.evaluate(Radio::On, 0).emit.unwrap().state, State::Near);
    let pc = DeviceId([3; 32]);
    let pcs = HashMap::from([(pc, e)]);
    let mut timers = Timers::default();
    let mut dirty = Vec::new();
    let at = timers.due(&pcs, 0, &mut dirty).expect("a timer for the reading ageing out");
    assert!(dirty.is_empty());
    // Woken at that time, the entry no longer names it, but it's due.
    assert!(pcs[&pc].deadline(at).is_none_or(|next| next > at));
    timers.due(&pcs, at, &mut dirty);
    assert_eq!(dirty, vec![pc]);
    // A PC that's gone isn't judged.
    let mut dirty = Vec::new();
    let mut timers = Timers { armed: HashMap::from([(DeviceId([4; 32]), 10)]) };
    timers.due(&pcs, 20, &mut dirty);
    assert!(dirty.is_empty());
}

#[test]
fn the_phone_listens_only_on_this_network_with_a_bluetooth_level() {
    let notify = Settings { notify: true, ..Settings::default() };
    let mut e = entry(notify);
    assert!(e.scanning());
    e.path = Path::Usb;
    assert!(!e.scanning(), "on the cable it's near anyway");
    e.path = Path::Remote;
    assert!(!e.scanning(), "not on this network");
    e.path = Path::Local;
    e.connected = false;
    assert!(!e.scanning(), "not connected");
    let mut network = entry(Settings { level: Level::Network, ..notify });
    assert!(!network.scanning(), "the network level needs no Bluetooth");
    network.watch.calibrate = true;
    assert!(network.scanning(), "a calibrating PC wants the reading");
    let mut asked = entry(Settings::default());
    asked.watch.walk_away = true;
    assert!(asked.scanning(), "a PC with a moves-away rule");
}

#[test]
fn a_calibrating_pc_gets_the_reading_and_nobody_else_does() {
    let mut e = entry(Settings { notify: true, ..Settings::default() });
    e.judge.heard(-63, 0);
    let out = e.evaluate(Radio::On, 0);
    assert_eq!(out.send.unwrap().rssi_dbm, None);
    assert_eq!(out.emit.unwrap().rssi_dbm, Some(-63), "the phone's own screen shows it");
    e.watch.calibrate = true;
    let out = e.evaluate(Radio::On, 500);
    assert_eq!(out.send.unwrap().rssi_dbm, Some(-63));
}

#[test]
fn a_roam_next_to_the_pc_ends_nothing_but_leaving_for_good_does() {
    let s = 1000;
    let mut e = entry(Settings { control: true, ..Settings::default() });
    e.watch.walk_away = true;
    e.judge.heard(-60, 0);
    let out = e.evaluate(Radio::On, 0);
    assert_eq!(out.send.unwrap().state, State::Near.as_str());

    // Two seconds without the local path while the beacon keeps coming.
    for t in [s, 2 * s] {
        e.path = Path::Remote;
        e.judge.heard(-60, t);
        let out = e.evaluate(Radio::On, t);
        assert!(out.send.is_none(), "nothing new told to the PC at {t} ms");
        assert!(!out.stop, "trusted sessions kept at {t} ms");
    }
    e.path = Path::Local;
    e.judge.heard(-60, 3 * s);
    let out = e.evaluate(Radio::On, 3 * s);
    assert!(out.send.is_none() && !out.stop);

    // Off the network for good: away once the delay is up, and the PC hears it.
    e.path = Path::Remote;
    let out = e.evaluate(Radio::On, 4 * s);
    assert!(out.send.is_none() && !out.stop, "not yet");
    let at = e.deadline(4 * s).expect("judged again when the delay is up");
    assert_eq!(at, 4 * s + tuning::REMOTE_DELAY_MS);
    let out = e.evaluate(Radio::On, at);
    let sent = out.send.expect("the PC is told");
    assert_eq!(
        (sent.state.as_str(), sent.reason.as_deref()),
        (State::Away.as_str(), Some(wire::REASON_RELAY))
    );
    assert!(out.stop, "trusted sessions end");
    let before = Report { view: view(State::Near, Reason::Ble), since_ms: 0 };
    assert_eq!(walked(Some(&before), &view_of(&sent), at), Some(true), "a moves-away rule runs");
}

#[test]
fn a_near_from_before_the_phone_slept_doesnt_count() {
    let mut e = entry(Settings { notify: true, control: true, ..Settings::default() });
    assert_eq!(e.state_now(Radio::On, 0), None, "not judged yet");
    e.judge.heard(-60, 0);
    e.evaluate(Radio::On, 0);
    assert_eq!(e.state_now(Radio::On, 10_000), Some(State::Near));
    assert_eq!(e.held_since(Radio::On, 10_000), None);
    // An hour later, with the evaluator's timer still to come.
    let hour = 60 * 60 * 1000;
    assert_eq!(e.state_now(Radio::On, hour), Some(State::Away));
    let since = e.held_since(Radio::On, hour).expect("held");
    assert!(since <= tuning::AWAY_DELAY_MS, "from when it ran out, not from now: {since}");
    // The evaluator then keeps the same moment, also past a lost connection.
    e.evaluate(Radio::On, hour);
    assert_eq!(e.away_since_ms, Some(since));
    e.disconnected(2 * hour);
    assert_eq!(e.held_since(Radio::On, 3 * hour), Some(since));
    // Strong readings alone don't make it near again before it's judged.
    e.connected = true;
    e.path = Path::Local;
    e.evaluate(Radio::On, 3 * hour);
    e.judge.heard(-60, 3 * hour + 1);
    assert_eq!(e.state_now(Radio::On, 3 * hour + 1), Some(State::Away));
    assert!(e.evaluate(Radio::On, 3 * hour + 1).back);
    assert_eq!(e.held_since(Radio::On, 3 * hour + 1), None);
}

#[test]
fn a_disconnect_starts_over_and_ends_the_override() {
    let mut e = entry(Settings { notify: true, ..Settings::default() });
    e.judge.set_override(0);
    assert_eq!(e.evaluate(Radio::On, 0).emit.unwrap().reason, Some(Reason::Override));
    let view = e.disconnected(1000).unwrap();
    assert_eq!(view.state, State::Away);
    assert!(!e.connected);
    e.connected = true;
    e.path = Path::Local;
    assert_eq!(e.evaluate(Radio::On, 2000).emit.unwrap().reason, Some(Reason::NotHeard));
}
