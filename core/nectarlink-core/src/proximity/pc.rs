// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- PC side ----

impl Shared {
    /// PC side: whether this PC should broadcast its beacon for proximity: a
    /// phone judging by it is connected on this network (not the cable, where
    /// it's near anyway and doesn't listen), with a level that listens and a
    /// limit on, or this PC asked it to judge. `uuid` asks for phones that
    /// recognise the UUID form (macOS).
    pub(crate) fn proximity_beacon_wanted(&self, uuid: bool) -> bool {
        let (walk_away, calibrating, reports): (bool, Option<DeviceId>, HashMap<DeviceId, View>) = {
            let st = self.proximity.lock();
            (st.walk_away, st.calibrating, st.reports.iter().map(|(k, r)| (*k, r.view.clone())).collect())
        };
        self.live_sessions().into_iter().any(|session| {
            let peer = session.peer;
            if !self.offers(&peer, BEACON_CAP).unwrap_or(false)
                || (uuid && !self.offers(&peer, BEACON_UUID_CAP).unwrap_or(false))
            {
                return false;
            }
            if session.path().is_cable() || !crate::unlock::seems_on_local_network(self, &session) {
                return false;
            }
            let asked = walk_away || calibrating == Some(peer);
            let wants = reports.get(&peer).is_some_and(|v| {
                v.level.uses_bluetooth() && (v.gates.notify || v.gates.control || v.gates.clipboard)
            });
            asked || wants
        })
    }

    /// PC side: what this PC's app says about its beacon.
    pub(crate) async fn set_own_beacon(&self, beacon: PcBeacon) {
        let changed = {
            let mut st = self.proximity.lock();
            st.own_beacon.replace(beacon) != Some(beacon)
        };
        if changed {
            for session in self.live_sessions() {
                self.send_own_beacon(&session).await;
            }
        }
    }

    async fn send_own_beacon(&self, session: &Session) {
        let Some(beacon) = self.proximity.lock().own_beacon else { return };
        if self.offers(&session.peer, CAP).unwrap_or(false)
            && let Ok(env) =
                Envelope::new(wire::BEACON_STATE, &PcBeaconState { state: beacon.as_str().to_owned() })
        {
            let _ = session.send(env).await;
        }
    }

    /// PC side: whether this PC has a "moves away" or "comes back" rule, and
    /// which phone its Settings show the reading of.
    pub(crate) async fn set_proximity_watch(&self, walk_away: bool, calibrating: Option<DeviceId>) {
        let before = {
            let mut st = self.proximity.lock();
            let before = (st.walk_away, st.calibrating);
            st.walk_away = walk_away;
            st.calibrating = calibrating;
            before
        };
        if before == (walk_away, calibrating) {
            return;
        }
        for session in self.live_sessions() {
            let was = ProximityWatch { walk_away: before.0, calibrate: before.1 == Some(session.peer) };
            let now = ProximityWatch { walk_away, calibrate: calibrating == Some(session.peer) };
            if was != now {
                self.send_watch(&session, now).await;
            }
        }
    }

    async fn send_watch(&self, session: &Session, watch: ProximityWatch) {
        if self.offers(&session.peer, CAP).unwrap_or(false)
            && let Ok(env) = Envelope::new(wire::WATCH, &watch)
        {
            let _ = session.send(env).await;
        }
    }

    /// PC side: asks `phone` to offer its settings for this PC
    /// (`proximity.ask`). False when it can't: not connected, or too old.
    pub(crate) async fn ask_proximity_on_phone(&self, phone: &DeviceId) -> bool {
        if self.is_phone() || !self.offers(phone, ASK_CAP).unwrap_or(false) {
            return false;
        }
        let Some(session) = self.live_sessions().into_iter().find(|s| s.peer == *phone) else {
            return false;
        };
        match Envelope::new(wire::ASK, &serde_json::json!({})) {
            Ok(env) => session.send(env).await.is_ok(),
            Err(_) => false,
        }
    }

    /// PC side: what a phone that just connected needs to know.
    pub(crate) async fn send_proximity_hello(&self, session: &Session) {
        if self.is_phone() || !self.offers(&session.peer, CAP).unwrap_or(false) {
            return;
        }
        self.send_own_beacon(session).await;
        let watch = {
            let st = self.proximity.lock();
            ProximityWatch { walk_away: st.walk_away, calibrate: st.calibrating == Some(session.peer) }
        };
        if watch != ProximityWatch::default() {
            self.send_watch(session, watch).await;
        }
    }

    /// PC side: what `phone` last said, while it's connected.
    pub(crate) fn proximity_report(&self, phone: &DeviceId) -> Option<View> {
        self.proximity.lock().reports.get(phone).map(|r| r.view.clone())
    }
}

/// PC side: a phone's word, as a view. A state or level this version
/// doesn't know reads as unknown, never near.
pub(super) fn view_of(message: &ProximityState) -> View {
    View {
        state: State::parse(&message.state),
        reason: message.reason.as_deref().and_then(Reason::parse),
        level: Level::parse(&message.level).unwrap_or_default(),
        gates: message.gates,
        override_until_ms: None,
        rssi_dbm: message.rssi_dbm,
        pc_beacon: None,
        scanning: false,
    }
}

/// PC side: whether going from `before` (held since `since_ms`) to `after`
/// is a confirmed move: near to away, or away (for a while) to near. Never
/// through "can't tell", and never by the override, which isn't evidence.
pub(super) fn walked(before: Option<&Report>, after: &View, now: u64) -> Option<bool> {
    let before = before?;
    let evidence = |v: &View| v.reason.is_some_and(|r| r != Reason::Override);
    if !evidence(&before.view) || !evidence(after) {
        return None;
    }
    match (before.view.state, after.state) {
        (State::Near, State::Away) => Some(true),
        (State::Away, State::Near) if now.saturating_sub(before.since_ms) >= tuning::COME_BACK_AFTER_MS => {
            Some(false)
        }
        _ => None,
    }
}

/// Handles `proximity.*` and `pc.beacon_state`. Returns false for other types.
pub(crate) async fn handle(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    env: &Envelope,
) -> crate::Result<bool> {
    let peer = session.peer;
    match env.t.as_str() {
        // ---- On the PC ----
        wire::STATE => {
            let message: ProximityState = env.body()?;
            if !message.is_valid() || shared.is_phone() {
                tracing::debug!(peer = %peer.short(), "ignoring a proximity state");
                return Ok(true);
            }
            let view = view_of(&message);
            let now = now_ms();
            let (walked, changed) = {
                let mut st = shared.proximity.lock();
                let before = st.reports.get(&peer);
                let walked = walked(before, &view, now);
                let changed = before.is_none_or(|b| b.view != view);
                let since_ms = match before {
                    Some(b) if b.view.state == view.state => b.since_ms,
                    _ => now,
                };
                st.reports.insert(peer, Report { view: view.clone(), since_ms });
                (walked, changed)
            };
            if changed {
                shared.emit(NodeEvent::Proximity { device: peer, view: Some(view) });
            }
            if let Some(away) = walked {
                tracing::info!(phone = %peer.short(), away, "the phone moved");
                shared.emit(NodeEvent::PhoneWalked { device: peer, away });
            }
        }
        // ---- On the phone ----
        wire::WATCH => {
            let watch: ProximityWatch = env.body()?;
            if shared.is_phone() {
                {
                    let mut st = shared.proximity.lock();
                    let entry = shared.proximity_entry(&mut st, peer, now_ms());
                    entry.watch = watch;
                }
                shared.proximity.poke(peer);
            }
        }
        wire::ASK => {
            if shared.is_phone() {
                shared.emit(NodeEvent::ProximityAsked { pc: peer });
            }
        }
        wire::BEACON_STATE => {
            let body: PcBeaconState = env.body()?;
            if body.is_valid() && shared.is_phone() {
                let beacon = PcBeacon::parse(&body.state);
                {
                    let mut st = shared.proximity.lock();
                    let entry = shared.proximity_entry(&mut st, peer, now_ms());
                    entry.pc_beacon = beacon;
                }
                shared.proximity.poke(peer);
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}
