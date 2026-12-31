// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- State kept on both sides ----

#[derive(Default)]
pub(crate) struct Hub {
    state: Mutex<HubState>,
    /// Wakes the phone's evaluator ([`start`]), which waits on it without
    /// keeping the node alive.
    pub(super) wake: Arc<tokio::sync::Notify>,
}

#[derive(Default)]
pub(super) struct HubState {
    // Phone side.
    pub(super) radio: Radio,
    pub(super) pcs: HashMap<DeviceId, PcEntry>,
    /// PCs to evaluate again.
    pub(super) dirty: HashSet<DeviceId>,
    /// Beacon frames and UUIDs by PC, for the window they were made for.
    #[allow(clippy::type_complexity)]
    pub(super) frames: Option<(u64, Vec<([u8; FRAME_LEN], DeviceId)>, Vec<([u8; UUID_LEN], DeviceId)>)>,
    // PC side.
    pub(super) reports: HashMap<DeviceId, Report>,
    /// This PC's beacon, as its app last said.
    pub(super) own_beacon: Option<PcBeacon>,
    /// This PC has a "moves away" or "comes back" rule.
    pub(super) walk_away: bool,
    /// The phone this PC's Settings show the reading of.
    pub(super) calibrating: Option<DeviceId>,
}

/// Phone side: one PC.
pub(super) struct PcEntry {
    pub(super) settings: Settings,
    /// They couldn't be read, so `settings` has every limit on until they can.
    pub(super) settings_unread: bool,
    pub(super) judge: Judge,
    pub(super) pc_beacon: Option<PcBeacon>,
    pub(super) watch: ProximityWatch,
    pub(super) verdict: Option<Verdict>,
    pub(super) view: Option<View>,
    /// The last `proximity.state` sent on this session.
    sent: Option<ProximityState>,
    not_near_since_ms: Option<u64>,
    /// "Allow once" was answered yes while it couldn't tell: allowed until
    /// the verdict changes.
    pub(super) allowed_once: bool,
    /// The "Allow once?" open on the phone now, if any. Trusted requests
    /// from this PC while it's open wait for its answer instead of asking
    /// again, so a burst of them (a folder of photos read at once) puts one
    /// question on the phone, not one each.
    pub(super) asking: Option<Arc<watch::Sender<Option<bool>>>>,
    /// Unix ms "Allow once?" last went unallowed: no new question for this
    /// PC until [`tuning::ALLOW_ONCE_QUIET_MS`] later, or the phone is near
    /// again. Kept when the session ends, so the PC can't clear it by
    /// reconnecting.
    refused_at_ms: Option<u64>,
    /// Since when the phone hasn't been near, while its notifications are held
    /// for that: what came in since stays on the phone. Kept when the session
    /// ends (the phone leaving is often what ends it).
    pub(super) away_since_ms: Option<u64>,
    /// While near: when that may have stopped being true with nothing new
    /// coming in, as of the last look.
    near_until_ms: Option<u64>,
    /// Trusted sessions were ended for this time away.
    stopped: bool,
    /// A session runs with this PC.
    pub(super) connected: bool,
    /// The path last judged.
    pub(super) path: Path,
}

impl PcEntry {
    pub(super) fn new(settings: Settings, now: u64) -> Self {
        Self {
            settings,
            settings_unread: false,
            judge: Judge::new(now),
            pc_beacon: None,
            watch: ProximityWatch::default(),
            verdict: None,
            view: None,
            sent: None,
            not_near_since_ms: None,
            allowed_once: false,
            asking: None,
            refused_at_ms: None,
            away_since_ms: None,
            near_until_ms: None,
            stopped: false,
            connected: false,
            path: Path::Remote,
        }
    }

    /// Whether the phone judges this PC at all: a limit is on, or the PC asked.
    fn active(&self) -> bool {
        self.settings.any_gate() || self.watch.walk_away || self.watch.calibrate
    }

    /// Whether the phone should listen for this PC's beacon now.
    pub(super) fn scanning(&self) -> bool {
        self.connected
            && self.path == Path::Local
            && ((self.active() && self.settings.effective_level().uses_bluetooth()) || self.watch.calibrate)
    }

    pub(super) fn inputs(&self, radio: Radio) -> Inputs {
        let level = self.settings.effective_level();
        Inputs {
            path: self.path,
            level,
            thresholds: Thresholds::for_level(level, self.settings.desk_enter),
            radio,
            pc_beacon: self.pc_beacon,
        }
    }

    pub(super) fn deadline(&self, now: u64) -> Option<u64> {
        if !self.connected {
            return None;
        }
        let judge = self.judge.next_deadline(now);
        let unknown_stop = (self.settings.control
            && !self.stopped
            && !self.allowed_once
            && self.verdict.is_some_and(|v| v.state == State::Unknown))
        .then(|| self.not_near_since_ms.map(|since| since.saturating_add(tuning::AWAY_DELAY_MS)))
        .flatten()
        .filter(|at| *at > now);
        match (judge, unknown_stop) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// "Allow once?" was answered yes: what it allows starts now, so the
    /// next time away ends it, even if trusted sessions were already ended
    /// for this time away.
    pub(super) fn allow_once(&mut self) {
        self.allowed_once = true;
        self.refused_at_ms = None;
        self.stopped = false;
    }

    /// Whether "Allow once?" went unallowed for this PC too recently to ask
    /// again at `now`. A clock that went back counts as long ago.
    pub(super) fn quiet_after_refusal(&self, now: u64) -> bool {
        self.refused_at_ms
            .and_then(|at| now.checked_sub(at))
            .is_some_and(|since| since < tuning::ALLOW_ONCE_QUIET_MS)
    }

    /// The open "Allow once?" ended at `now`: `allowed`, or not (Not now,
    /// swiped away, no answer). An allow counts only while the phone still
    /// can't tell; a refusal counts unless the phone is near by now.
    pub(super) fn answered(&mut self, allowed: bool, now: u64) {
        self.asking = None;
        let state = self.verdict.map(|v| v.state);
        if allowed {
            if state == Some(State::Unknown) {
                self.allow_once();
            }
        } else if state != Some(State::Near) {
            self.refused_at_ms = Some(now);
        }
    }

    /// The state at `now`, for a request that can't wait for the evaluator:
    /// its timer can come late (a phone that slept), so a near from earlier is
    /// checked again. Only [`PcEntry::evaluate`] makes a phone near.
    pub(super) fn state_now(&self, radio: Radio, now: u64) -> Option<State> {
        let judged = self.verdict?.state;
        if judged != State::Near {
            return Some(judged);
        }
        Some(self.judge.clone().verdict(self.inputs(radio), now).state)
    }

    /// Since when what comes in stays on this phone, if it's held for being
    /// away at `now`.
    pub(super) fn held_since(&self, radio: Radio, now: u64) -> Option<u64> {
        if !self.settings.notify || self.state_now(radio, now) == Some(State::Near) {
            return None;
        }
        Some(self.away_since_ms.unwrap_or_else(|| self.left_at(now)))
    }

    /// When the phone stopped being near, seen at `now`.
    fn left_at(&self, now: u64) -> u64 {
        self.near_until_ms.map_or(now, |until| until.min(now))
    }

    /// Judges again; says what to do about it.
    pub(super) fn evaluate(&mut self, radio: Radio, now: u64) -> Outcome {
        let verdict = self.judge.verdict(self.inputs(radio), now);
        let changed = self.verdict.is_none_or(|v| v.state != verdict.state);
        let back = changed && self.verdict.is_some() && verdict.state == State::Near;
        if changed {
            if verdict.state != State::Unknown {
                self.allowed_once = false;
            }
            if verdict.state == State::Near {
                self.stopped = false;
                self.refused_at_ms = None;
            }
        }
        self.verdict = Some(verdict);
        self.not_near_since_ms =
            if verdict.state == State::Near { None } else { Some(self.not_near_since_ms.unwrap_or(now)) };

        let not_near = verdict.state != State::Near;
        let hold = self.settings.notify && not_near;
        self.away_since_ms =
            if hold { Some(self.away_since_ms.unwrap_or_else(|| self.left_at(now))) } else { None };
        self.near_until_ms =
            if not_near { None } else { Some(self.judge.next_deadline(now).unwrap_or(u64::MAX)) };
        let stop = self.settings.control
            && not_near
            && !self.stopped
            && match verdict.state {
                State::Away => true,
                State::Unknown => {
                    !self.allowed_once
                        && self
                            .not_near_since_ms
                            .is_some_and(|s| now.saturating_sub(s) >= tuning::AWAY_DELAY_MS)
                }
                State::Near => false,
            };
        if stop {
            self.stopped = true;
        }
        let scanning = self.scanning();
        let rssi = scanning.then(|| self.judge.median(now)).flatten();
        let level = self.settings.effective_level();
        let message = ProximityState {
            state: verdict.state.as_str().to_owned(),
            reason: Some(verdict.reason.as_str().to_owned()),
            level: level.as_str().to_owned(),
            gates: self.settings.gates(),
            rssi_dbm: rssi.filter(|_| self.watch.calibrate),
        };
        let send = (self.sent.as_ref() != Some(&message)).then(|| message.clone());
        self.sent = Some(message);
        let view = View {
            state: verdict.state,
            reason: Some(verdict.reason),
            level,
            gates: self.settings.gates(),
            override_until_ms: verdict.override_until_ms,
            rssi_dbm: rssi,
            pc_beacon: self.pc_beacon,
            scanning,
        };
        let emit = (self.view.as_ref() != Some(&view)).then(|| view.clone());
        self.view = Some(view);
        Outcome { hold, back, send, stop, emit }
    }

    /// The session ended: start over, the override included, but not a
    /// recent refusal of "Allow once?" nor since when it's away. A question
    /// that's still open on the phone stays this PC's: its answer counts, and
    /// what the PC asks once it's back waits for it.
    pub(super) fn disconnected(&mut self, now: u64) -> Option<View> {
        let settings = self.settings;
        let refused_at_ms = self.refused_at_ms;
        let asking = self.asking.take();
        let away_since_ms = settings.notify.then(|| self.away_since_ms.unwrap_or_else(|| self.left_at(now)));
        *self = PcEntry::new(settings, now);
        self.refused_at_ms = refused_at_ms;
        self.asking = asking;
        self.away_since_ms = away_since_ms;
        let view = View {
            state: State::Away,
            reason: Some(Reason::Relay),
            level: settings.effective_level(),
            gates: settings.gates(),
            override_until_ms: None,
            rssi_dbm: None,
            pc_beacon: None,
            scanning: false,
        };
        self.view = Some(view.clone());
        Some(view)
    }
}

pub(super) struct Outcome {
    pub(super) hold: bool,
    /// Near again after a time it wasn't.
    pub(super) back: bool,
    pub(super) send: Option<ProximityState>,
    pub(super) stop: bool,
    pub(super) emit: Option<View>,
}

/// PC side: one phone's latest word.
pub(super) struct Report {
    pub(super) view: View,
    /// Unix ms the state last changed.
    pub(super) since_ms: u64,
}

impl Hub {
    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, HubState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn poke(&self, pc: DeviceId) {
        self.lock().dirty.insert(pc);
        self.wake.notify_one();
    }

    pub(super) fn poke_all(&self) {
        {
            let mut st = self.lock();
            let all: Vec<DeviceId> = st.pcs.keys().copied().collect();
            st.dirty.extend(all);
        }
        self.wake.notify_one();
    }

    /// `pc` was unpaired: paired again, it starts from what's stored.
    pub(crate) fn forget(&self, pc: &DeviceId) {
        let mut st = self.lock();
        st.pcs.remove(pc);
        st.dirty.remove(pc);
    }

    /// A PC's beacon key changed: make the frames again.
    pub(crate) fn keys_changed(&self) {
        self.lock().frames = None;
    }
}

/// Where a phone keeps since when it's away from a PC (Unix ms), so an app
/// restarted meanwhile still knows.
pub(crate) fn away_since_key(pc: &DeviceId) -> String {
    format!("away_since:{pc}")
}

/// Where a phone keeps its settings for a PC.
pub(crate) fn settings_key(pc: &DeviceId) -> String {
    format!("proximity:{pc}")
}
