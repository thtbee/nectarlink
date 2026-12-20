// SPDX-License-Identifier: MPL-2.0
//! Whether a phone is near a PC, worked out on the phone from what it can
//! check: the path the session takes, and how strongly it hears the PC's
//! beacon. No radios here: the phone's scanner feeds readings in, and the
//! [`Judge`] answers the same way for the same inputs, so it's tested
//! without hardware.
//!
//! BLE signal strength can't give metres. A pocket, a body in the way or the
//! phone's orientation swing it by 8 to 20 dB. What holds up: strong and
//! steady means the same room; weak or silent for a while means gone. So the
//! judge becomes near quickly and away slowly.

use std::collections::VecDeque;

use super::tuning;

/// The phone's verdict for one PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    Near,
    Away,
    /// The level needs Bluetooth and the phone can't check right now. It
    /// counts as away for every gate (they're limits the user asked for),
    /// and never fires a "moved away" or "comes back" rule.
    Unknown,
}

/// Why the phone gave its verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// On the USB cable: always near.
    Usb,
    /// The beacon is heard strongly enough.
    Ble,
    /// On the same network, for the "On the same network" level.
    Network,
    /// Only a relay, a tailnet or the internet reaches the PC, for
    /// [`tuning::REMOTE_DELAY_MS`].
    Relay,
    /// The beacon hasn't been heard for the away delay.
    NotHeard,
    /// The beacon is heard, but weaker than the level allows.
    Far,
    /// Bluetooth is off on this phone.
    BtOff,
    /// Nearby devices isn't allowed, or this Android can't scan without location.
    NoPermission,
    /// The PC says it can't send its beacon.
    PcNoBeacon,
    /// "I'm at <PC>": counts as near for an hour.
    Override,
}

/// How near counts (the issue's "sensitivity").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Level {
    /// The beacon heard at "same room" strength.
    #[default]
    Room,
    /// A direct path on the same network; no Bluetooth needed.
    Network,
    /// The beacon heard at the strength measured where the user sits.
    Desk,
}

/// The path a session takes, as far as nearness goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Path {
    /// The USB cable.
    Usb,
    /// A direct path to an address on this network (or the Bluetooth link).
    Local,
    /// A relay, a tailnet or an internet address, or no connection at all.
    Remote,
}

/// Whether this phone can listen for beacons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Radio {
    #[default]
    On,
    Off,
    /// Nearby devices isn't allowed (or Android is older than 12, where
    /// scanning needs location, which NectarLink doesn't ask for).
    NoPermission,
}

/// What the PC says about its beacon (`pc.beacon_state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcBeacon {
    /// It can broadcast; nobody has asked yet.
    Ready,
    Broadcasting,
    NoAdapter,
    BtOff,
    /// The adapter can't advertise, or Windows stopped it.
    CantAdvertise,
}

impl PcBeacon {
    /// Whether the PC says it can't be heard.
    #[must_use]
    pub fn silent(self) -> bool {
        matches!(self, PcBeacon::NoAdapter | PcBeacon::BtOff | PcBeacon::CantAdvertise)
    }
}

/// The signal levels for one level: near at `enter` or stronger, and once
/// near, away only below `leave` (a Schmitt trigger, so readings in between
/// never flap).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thresholds {
    pub enter: i16,
    pub leave: i16,
}

impl Thresholds {
    /// "In the same room".
    #[must_use]
    pub const fn room() -> Self {
        Self { enter: tuning::ROOM_ENTER_DBM, leave: tuning::ROOM_ENTER_DBM - tuning::HYSTERESIS_DB }
    }

    /// "At the desk", from the median reading measured where the user sits.
    #[must_use]
    pub fn desk(median: i16) -> Self {
        let enter =
            median.saturating_sub(tuning::DESK_MARGIN_DB).clamp(tuning::DESK_MIN_DBM, tuning::DESK_MAX_DBM);
        Self { enter, leave: enter - tuning::HYSTERESIS_DB }
    }

    /// For `level`, with the desk's measured enter level if there is one.
    /// "At the desk" without a measurement falls back to the room's levels
    /// (the phone doesn't offer it then).
    #[must_use]
    pub fn for_level(level: Level, desk_enter: Option<i16>) -> Self {
        match (level, desk_enter) {
            (Level::Desk, Some(enter)) => {
                let enter = enter.clamp(tuning::DESK_MIN_DBM, tuning::DESK_MAX_DBM);
                Self { enter, leave: enter - tuning::HYSTERESIS_DB }
            }
            _ => Self::room(),
        }
    }
}

/// What the judge needs besides the readings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Inputs {
    pub path: Path,
    pub level: Level,
    pub thresholds: Thresholds,
    pub radio: Radio,
    /// `None` until the PC says (an older PC never does).
    pub pc_beacon: Option<PcBeacon>,
}

/// The verdict, and until when the override counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    pub state: State,
    pub reason: Reason,
    /// Unix milliseconds the override lasts until, while it does.
    pub override_until_ms: Option<u64>,
}

/// One PC's judge. Feed it readings with [`Judge::heard`]; ask with
/// [`Judge::verdict`], which also moves its timers on, so ask after every
/// change and at [`Judge::next_deadline`].
#[derive(Debug, Clone)]
pub struct Judge {
    /// `(unix ms, dBm)`, oldest first, at most [`tuning::MAX_READINGS`]
    /// within [`tuning::READINGS_WINDOW_MS`].
    readings: VecDeque<(u64, i16)>,
    last_heard_ms: Option<u64>,
    /// When judging started, for "nothing heard yet".
    started_ms: u64,
    /// The Bluetooth verdict on its own, kept under the override too, so a
    /// real near-then-away still ends the override.
    bt_near: bool,
    /// Since when the readings have been below `leave` (or absent) while near.
    low_since_ms: Option<u64>,
    override_until_ms: Option<u64>,
    /// The beacon was heard at near strength while the override ran: the
    /// next confirmed away ends it. Weak readings that were already there
    /// when the user tapped "I'm at <PC>" don't.
    override_saw_near: bool,
    /// Since when the path has been [`Path::Remote`] without a break.
    remote_since_ms: Option<u64>,
    /// The verdict last given, held while a remote path may yet turn back.
    last: Option<(State, Reason)>,
}

impl Judge {
    #[must_use]
    pub fn new(now_ms: u64) -> Self {
        Self {
            readings: VecDeque::with_capacity(tuning::MAX_READINGS + 1),
            last_heard_ms: None,
            started_ms: now_ms,
            bt_near: false,
            low_since_ms: None,
            override_until_ms: None,
            override_saw_near: false,
            remote_since_ms: None,
            last: None,
        }
    }

    /// The beacon heard at `rssi` dBm.
    pub fn heard(&mut self, rssi: i16, now_ms: u64) {
        let rssi = rssi.clamp(-127, 20);
        self.readings.push_back((now_ms, rssi));
        while self.readings.len() > tuning::MAX_READINGS {
            self.readings.pop_front();
        }
        self.last_heard_ms = Some(self.last_heard_ms.map_or(now_ms, |t| t.max(now_ms)));
    }

    /// "I'm at <PC>": near for [`tuning::OVERRIDE_MS`].
    pub fn set_override(&mut self, now_ms: u64) {
        self.override_until_ms = Some(now_ms.saturating_add(tuning::OVERRIDE_MS));
        self.override_saw_near = false;
    }

    pub fn clear_override(&mut self) {
        self.override_until_ms = None;
        self.override_saw_near = false;
    }

    /// The median of the recent readings, for "Measure where I sit" and a
    /// calibrating PC.
    #[must_use]
    pub fn median(&self, now_ms: u64) -> Option<i16> {
        let mut recent: Vec<i16> = self.recent(now_ms).map(|(_, r)| r).collect();
        if recent.is_empty() {
            return None;
        }
        recent.sort_unstable();
        Some(recent[recent.len() / 2])
    }

    fn recent(&self, now_ms: u64) -> impl Iterator<Item = (u64, i16)> + '_ {
        self.readings
            .iter()
            .copied()
            .filter(move |(at, _)| now_ms.saturating_sub(*at) <= tuning::READINGS_WINDOW_MS)
    }

    /// Moves the Bluetooth verdict on: near quickly, away slowly.
    fn judge_bt(&mut self, thresholds: Thresholds, now_ms: u64) {
        let recent: Vec<i16> = self.recent(now_ms).map(|(_, r)| r).collect();
        if !self.bt_near {
            let last3 = &recent[recent.len().saturating_sub(3)..];
            let strong = last3.iter().filter(|r| **r >= thresholds.enter).count();
            let very_strong = last3.iter().any(|r| *r >= thresholds.enter + tuning::STRONG_MARGIN_DB);
            if strong >= 2 || very_strong {
                self.bt_near = true;
                self.low_since_ms = None;
                if self.override_until_ms.is_some() {
                    self.override_saw_near = true;
                }
            }
            return;
        }
        if self.override_until_ms.is_some() {
            self.override_saw_near = true;
        }
        let low = match self.median(now_ms) {
            Some(median) => (median < thresholds.leave).then_some(now_ms),
            // Nothing heard lately: low since it was last heard, so a phone
            // that hears nothing at all goes away after the delay.
            None => Some(self.last_heard_ms.unwrap_or(self.started_ms)),
        };
        match low {
            None => self.low_since_ms = None,
            Some(since) => {
                let since = self.low_since_ms.map_or(since, |s| s.min(since));
                self.low_since_ms = Some(since);
                if now_ms.saturating_sub(since) >= tuning::AWAY_DELAY_MS {
                    self.bt_near = false;
                    self.low_since_ms = None;
                    if self.override_saw_near {
                        // A real near-then-away while the override ran.
                        self.clear_override();
                    }
                }
            }
        }
    }

    /// Why the Bluetooth verdict is away.
    fn away_reason(&self, now_ms: u64) -> Reason {
        if self.recent(now_ms).next().is_some() { Reason::Far } else { Reason::NotHeard }
    }

    /// The verdict now.
    pub fn verdict(&mut self, inputs: Inputs, now_ms: u64) -> Verdict {
        if self.override_until_ms.is_some_and(|until| now_ms >= until) {
            self.clear_override();
        }
        if inputs.path != Path::Remote {
            self.remote_since_ms = None;
        }
        let (state, reason) = match inputs.path {
            Path::Usb => (State::Near, Reason::Usb),
            Path::Remote => {
                let since = *self.remote_since_ms.get_or_insert(now_ms);
                let held = self
                    .last
                    .filter(|(_, reason)| *reason != Reason::Override || self.override_until_ms.is_some());
                match held {
                    // A roam or a path being picked again: what it was until then.
                    Some(held) if now_ms.saturating_sub(since) < tuning::REMOTE_DELAY_MS => held,
                    _ => {
                        // Leaving the local network (a relay, or no connection) ends it.
                        self.clear_override();
                        self.bt_near = false;
                        self.low_since_ms = None;
                        self.readings.clear();
                        (State::Away, Reason::Relay)
                    }
                }
            }
            Path::Local if inputs.level == Level::Network => (State::Near, Reason::Network),
            Path::Local => {
                self.judge_bt(inputs.thresholds, now_ms);
                if self.override_until_ms.is_some() {
                    (State::Near, Reason::Override)
                } else if inputs.radio == Radio::Off {
                    (State::Unknown, Reason::BtOff)
                } else if inputs.radio == Radio::NoPermission {
                    (State::Unknown, Reason::NoPermission)
                } else if self.bt_near {
                    (State::Near, Reason::Ble)
                } else if inputs.pc_beacon.is_some_and(PcBeacon::silent)
                    && self.recent(now_ms).next().is_none()
                {
                    (State::Unknown, Reason::PcNoBeacon)
                } else {
                    (State::Away, self.away_reason(now_ms))
                }
            }
        };
        self.last = Some((state, reason));
        let override_until_ms = (reason == Reason::Override).then_some(self.override_until_ms).flatten();
        Verdict { state, reason, override_until_ms }
    }

    /// When the verdict may change with no new input: the away delay
    /// running out, recent readings ageing out, or the override ending.
    #[must_use]
    pub fn next_deadline(&self, now_ms: u64) -> Option<u64> {
        let mut next: Option<u64> = None;
        let mut consider = |at: u64| {
            if at > now_ms {
                next = Some(next.map_or(at, |n| n.min(at)));
            }
        };
        if let Some(since) = self.low_since_ms {
            consider(since.saturating_add(tuning::AWAY_DELAY_MS));
        }
        // A reading ageing out can change the reason (or a silent-PC verdict)
        // even when the phone isn't near.
        if let Some(last) = self.last_heard_ms {
            consider(last.saturating_add(tuning::READINGS_WINDOW_MS + 1));
        }
        if self.bt_near {
            if let Some(last) = self.last_heard_ms {
                consider(last.saturating_add(tuning::AWAY_DELAY_MS));
            } else {
                consider(self.started_ms.saturating_add(tuning::AWAY_DELAY_MS));
            }
        }
        if let Some(until) = self.override_until_ms {
            consider(until);
        }
        if let Some(since) = self.remote_since_ms {
            consider(since.saturating_add(tuning::REMOTE_DELAY_MS));
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u64 = 1000;

    fn room() -> Inputs {
        Inputs {
            path: Path::Local,
            level: Level::Room,
            thresholds: Thresholds::room(),
            radio: Radio::On,
            pc_beacon: Some(PcBeacon::Broadcasting),
        }
    }

    /// A judge that has heard the PC strongly and is near at `t`.
    fn near_at(t: u64) -> Judge {
        let mut judge = Judge::new(t);
        judge.heard(-60, t);
        assert_eq!(judge.verdict(room(), t).state, State::Near);
        judge
    }

    /// Feeds `rssi` every 3 s from `from` to `to` (exclusive), asking each time.
    fn feed(judge: &mut Judge, rssi: i16, from: u64, to: u64) -> Vec<State> {
        (from..to)
            .step_by(3000)
            .map(|t| {
                judge.heard(rssi, t);
                judge.verdict(room(), t).state
            })
            .collect()
    }

    #[test]
    fn the_thresholds_start_where_the_spec_says_and_live_in_one_place() {
        assert_eq!(Thresholds::room(), Thresholds { enter: -80, leave: -90 });
        assert_eq!(tuning::AWAY_DELAY_MS, 30 * S);
        // "At the desk": enter = clamp(median - 6, -85, -55), leave = enter - 10.
        assert_eq!(Thresholds::desk(-50), Thresholds { enter: -56, leave: -66 });
        assert_eq!(Thresholds::desk(-30), Thresholds { enter: -55, leave: -65 });
        assert_eq!(Thresholds::desk(-100), Thresholds { enter: -85, leave: -95 });
        assert_eq!(Thresholds::for_level(Level::Desk, Some(-60)), Thresholds { enter: -60, leave: -70 });
        assert_eq!(Thresholds::for_level(Level::Desk, None), Thresholds::room());
        assert_eq!(Thresholds::for_level(Level::Room, Some(-60)), Thresholds::room());
    }

    #[test]
    fn a_short_dip_stays_near() {
        let mut judge = near_at(0);
        feed(&mut judge, -62, 3 * S, 15 * S);
        // One or two readings in a pocket at -95.
        judge.heard(-95, 15 * S);
        assert_eq!(judge.verdict(room(), 15 * S).state, State::Near);
        judge.heard(-95, 18 * S);
        assert_eq!(judge.verdict(room(), 18 * S).state, State::Near);
        let states = feed(&mut judge, -62, 21 * S, 120 * S);
        assert!(states.iter().all(|s| *s == State::Near), "{states:?}");
    }

    #[test]
    fn readings_between_the_thresholds_never_flap() {
        // Coming from away: -85 is under "enter", so it stays away.
        let mut judge = Judge::new(0);
        let states = feed(&mut judge, -85, 0, 120 * S);
        assert!(states.iter().all(|s| *s == State::Away), "{states:?}");
        // Coming from near: -85 is over "leave", so it stays near.
        let mut judge = near_at(0);
        let states = feed(&mut judge, -85, 3 * S, 300 * S);
        assert!(states.iter().all(|s| *s == State::Near), "{states:?}");
    }

    #[test]
    fn nothing_heard_for_the_away_delay_goes_away() {
        let mut judge = near_at(0);
        // The last reading at 0: still near at 29 s.
        assert_eq!(judge.verdict(room(), 29 * S).state, State::Near);
        let deadline = judge.next_deadline(29 * S).unwrap();
        assert_eq!(deadline, 30 * S);
        let verdict = judge.verdict(room(), 30 * S);
        assert_eq!((verdict.state, verdict.reason), (State::Away, Reason::NotHeard));
        assert_eq!(judge.next_deadline(31 * S), None, "nothing more to wait for");
    }

    #[test]
    fn weak_readings_for_the_away_delay_go_away_as_far() {
        let mut judge = near_at(0);
        let states = feed(&mut judge, -95, 3 * S, 60 * S);
        let away_at = states.iter().position(|s| *s == State::Away).expect("goes away");
        // The median turns at the 2nd weak reading (6 s); away 30 s after that.
        assert_eq!(3 * S + away_at as u64 * 3 * S, 36 * S, "{states:?}");
        let verdict = judge.verdict(room(), 60 * S);
        assert_eq!(verdict.reason, Reason::Far);
    }

    #[test]
    fn stale_readings_age_out_even_when_already_away() {
        let mut judge = Judge::new(0);
        judge.heard(-95, 0);
        let v = judge.verdict(room(), 0);
        assert_eq!((v.state, v.reason), (State::Away, Reason::Far));
        let deadline = judge.next_deadline(0);
        assert_eq!(deadline, Some(tuning::READINGS_WINDOW_MS + 1));
        let v = judge.verdict(room(), deadline.unwrap());
        assert_eq!((v.state, v.reason), (State::Away, Reason::NotHeard));

        let mut judge = Judge::new(0);
        judge.heard(-95, 0);
        let silent = Inputs { pc_beacon: Some(PcBeacon::CantAdvertise), ..room() };
        assert_eq!(judge.verdict(silent, 0).reason, Reason::Far);
        let deadline = judge.next_deadline(0).unwrap();
        let v = judge.verdict(silent, deadline);
        assert_eq!((v.state, v.reason), (State::Unknown, Reason::PcNoBeacon));
    }

    #[test]
    fn two_strong_readings_or_one_very_strong_come_back_near() {
        let mut judge = Judge::new(0);
        judge.heard(-78, S);
        assert_eq!(judge.verdict(room(), S).state, State::Away, "one at the level isn't enough");
        judge.heard(-79, 2 * S);
        assert_eq!(judge.verdict(room(), 2 * S).state, State::Near, "two of the last three are");

        let mut judge = Judge::new(0);
        judge.heard(-74, S);
        assert_eq!(judge.verdict(room(), S).state, State::Near, "6 dB over the level is enough alone");

        let mut judge = Judge::new(0);
        judge.heard(-78, S);
        judge.heard(-95, 2 * S);
        judge.heard(-95, 3 * S);
        judge.heard(-79, 4 * S);
        assert_eq!(judge.verdict(room(), 4 * S).state, State::Away, "only one of the last three");
    }

    #[test]
    fn usb_is_near_and_a_relay_that_stays_is_away() {
        let mut judge = Judge::new(0);
        let usb = judge.verdict(Inputs { path: Path::Usb, ..room() }, 0);
        assert_eq!((usb.state, usb.reason), (State::Near, Reason::Usb));
        let mut judge = near_at(0);
        let remote = Inputs { path: Path::Remote, ..room() };
        assert_eq!(judge.verdict(remote, S).state, State::Near, "not yet: it may be a roam");
        assert_eq!(judge.next_deadline(S), Some(S + tuning::REMOTE_DELAY_MS));
        let relay = judge.verdict(remote, S + tuning::REMOTE_DELAY_MS);
        assert_eq!((relay.state, relay.reason), (State::Away, Reason::Relay));
        // Back on the network, it has to hear the PC again.
        assert_eq!(judge.verdict(room(), 12 * S).state, State::Away);
    }

    #[test]
    fn a_short_path_flap_keeps_the_verdict_and_the_readings() {
        // A Wi-Fi roam next to the PC: two seconds on a relay (or with no
        // path picked) while the beacon keeps coming in.
        let mut judge = near_at(0);
        feed(&mut judge, -62, 3 * S, 12 * S);
        let remote = Inputs { path: Path::Remote, ..room() };
        for t in [12 * S, 13 * S, 14 * S] {
            judge.heard(-62, t);
            let v = judge.verdict(remote, t);
            assert_eq!((v.state, v.reason), (State::Near, Reason::Ble), "at {t} ms");
        }
        let states = feed(&mut judge, -62, 15 * S, 60 * S);
        assert!(states.iter().all(|s| *s == State::Near), "{states:?}");
        // A later flap gets its own delay, not what's left of the first.
        assert_eq!(judge.verdict(remote, 100 * S).state, State::Near);
        assert_eq!(judge.verdict(remote, 109 * S).state, State::Near);
        assert_eq!(judge.verdict(remote, 110 * S).reason, Reason::Relay);
    }

    #[test]
    fn the_network_level_needs_only_the_path() {
        let network = Inputs { level: Level::Network, radio: Radio::Off, pc_beacon: None, ..room() };
        let mut judge = Judge::new(0);
        let v = judge.verdict(network, 0);
        assert_eq!((v.state, v.reason), (State::Near, Reason::Network));
        let v = judge.verdict(Inputs { path: Path::Remote, ..network }, S);
        assert_eq!((v.state, v.reason), (State::Near, Reason::Network), "held through a roam");
        let v = judge.verdict(Inputs { path: Path::Remote, ..network }, S + tuning::REMOTE_DELAY_MS);
        assert_eq!((v.state, v.reason), (State::Away, Reason::Relay));
    }

    #[test]
    fn bluetooth_off_no_permission_and_a_silent_pc_cant_tell() {
        let mut judge = near_at(0);
        let v = judge.verdict(Inputs { radio: Radio::Off, ..room() }, S);
        assert_eq!((v.state, v.reason), (State::Unknown, Reason::BtOff));
        let v = judge.verdict(Inputs { radio: Radio::NoPermission, ..room() }, S);
        assert_eq!((v.state, v.reason), (State::Unknown, Reason::NoPermission));

        let mut judge = Judge::new(0);
        for beacon in [PcBeacon::NoAdapter, PcBeacon::BtOff, PcBeacon::CantAdvertise] {
            let v = judge.verdict(Inputs { pc_beacon: Some(beacon), ..room() }, S);
            assert_eq!((v.state, v.reason), (State::Unknown, Reason::PcNoBeacon), "{beacon:?}");
        }
        // A PC that's ready, or hasn't said, is just not heard yet.
        for beacon in [Some(PcBeacon::Ready), None] {
            let v = judge.verdict(Inputs { pc_beacon: beacon, ..room() }, S);
            assert_eq!((v.state, v.reason), (State::Away, Reason::NotHeard));
        }
        // Heard anyway: the PC's word was out of date.
        let mut judge = Judge::new(0);
        judge.heard(-60, S);
        let v = judge.verdict(Inputs { pc_beacon: Some(PcBeacon::CantAdvertise), ..room() }, S);
        assert_eq!(v.state, State::Near);
    }

    #[test]
    fn the_override_counts_as_near_for_an_hour() {
        let mut judge = Judge::new(0);
        judge.set_override(0);
        let v = judge.verdict(Inputs { radio: Radio::Off, ..room() }, S);
        assert_eq!((v.state, v.reason), (State::Near, Reason::Override));
        assert_eq!(v.override_until_ms, Some(tuning::OVERRIDE_MS));
        assert_eq!(judge.next_deadline(S), Some(tuning::OVERRIDE_MS));
        let v = judge.verdict(room(), tuning::OVERRIDE_MS);
        assert_eq!((v.state, v.reason), (State::Away, Reason::NotHeard), "expired");
        assert_eq!(v.override_until_ms, None);
    }

    #[test]
    fn the_override_ends_on_leaving_the_network() {
        let mut judge = Judge::new(0);
        judge.set_override(0);
        judge.verdict(Inputs { path: Path::Remote, ..room() }, S);
        assert_eq!(judge.verdict(room(), 2 * S).reason, Reason::NotHeard);

        let mut judge = Judge::new(0);
        judge.set_override(0);
        assert_eq!(judge.verdict(room(), 0).reason, Reason::Override);
        let remote = Inputs { path: Path::Remote, ..room() };
        assert_eq!(judge.verdict(remote, S).reason, Reason::Override, "a roam doesn't end it");
        assert_eq!(judge.verdict(room(), 2 * S).reason, Reason::Override);
        judge.verdict(remote, 3 * S);
        assert_eq!(judge.verdict(remote, 3 * S + tuning::REMOTE_DELAY_MS).reason, Reason::Relay);
        assert_eq!(judge.verdict(room(), 14 * S).reason, Reason::NotHeard, "leaving for good does");
    }

    #[test]
    fn the_override_ends_on_a_new_near_then_away_but_not_on_weak_readings_already_there() {
        // Tapped because an under-desk dongle reads weak: those readings go on.
        let mut judge = Judge::new(0);
        judge.set_override(0);
        let states = feed(&mut judge, -95, S, 600 * S);
        assert!(states.iter().all(|s| *s == State::Near), "weak readings don't end it");
        // Then heard properly, and then gone for the away delay.
        judge.heard(-60, 600 * S);
        assert_eq!(judge.verdict(room(), 600 * S).reason, Reason::Override);
        assert_eq!(judge.verdict(room(), 629 * S).reason, Reason::Override);
        let v = judge.verdict(room(), 630 * S);
        assert_eq!((v.state, v.reason), (State::Away, Reason::NotHeard));
    }

    #[test]
    fn a_cancelled_override_is_gone() {
        let mut judge = Judge::new(0);
        judge.set_override(0);
        judge.clear_override();
        assert_eq!(judge.verdict(room(), S).state, State::Away);
    }

    #[test]
    fn the_median_is_of_recent_readings_only() {
        let mut judge = Judge::new(0);
        assert_eq!(judge.median(0), None);
        for (t, r) in [(0, -70), (S, -60), (2 * S, -65), (3 * S, -90), (4 * S, -62)] {
            judge.heard(r, t);
        }
        assert_eq!(judge.median(4 * S), Some(-65));
        judge.heard(-50, 30 * S);
        assert_eq!(judge.median(30 * S), Some(-50), "the older ones aged out");
        // At most five are kept.
        for t in 0..10 {
            judge.heard(-40, 31 * S + t);
        }
        assert_eq!(judge.readings.len(), tuning::MAX_READINGS);
    }

    #[test]
    fn the_clock_going_back_doesnt_panic_or_go_away() {
        let mut judge = near_at(100 * S);
        judge.heard(-60, 90 * S);
        assert_eq!(judge.verdict(room(), 90 * S).state, State::Near);
        assert_eq!(judge.verdict(room(), 110 * S).state, State::Near);
    }
}
