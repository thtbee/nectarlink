// SPDX-License-Identifier: MPL-2.0
//! Proximity awareness (#862, docs/protocol/proximity.md).
//!
//! **The phone measures, the phone enforces, the PC follows the phone's
//! word.** The threat is a person at a PC its owner walked away from. If the
//! PC judged nearness, someone standing at it could replay the phone's advert
//! or switch the limit off; with the phone as the judge, fooling it takes a
//! device next to the phone relaying the PC's beacon. So:
//!
//! - On the phone, each PC has its own settings (two limits, plus automatic
//!   clipboard sync, and how near counts), a [`Judge`] fed by the app's
//!   scanner, and the gates: notifications held for that PC while it's away
//!   ([`Session::proximity_held`]), trusted requests refused with
//!   `PHONE_AWAY`, and running mirroring, camera and microphone ended.
//! - The phone tells the PC its verdict (`proximity.state`), never readings.
//!   The PC shows it, clears pop-ups when notifications are held, and runs
//!   its "When phone moves away" and "When phone comes back" rules on
//!   confirmed changes only.
//! - The PC says whether it can broadcast its beacon (`pc.beacon_state`), and
//!   asks for a verdict when it has such rules (`proximity.watch`).
//!
//! Both limits only narrow what's allowed: nothing here grants access.

mod judge;
pub mod tuning;

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::sync::watch;

pub use judge::{Inputs, Judge, Level, Path, PcBeacon, Radio, Reason, State, Thresholds, Verdict};
pub use nectarlink_protocol::messages::ProximityGates as Gates;
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode,
    messages::{PcBeaconState, ProximityState, ProximityWatch, proximity as wire},
};
use serde::{Deserialize, Serialize};

use crate::{
    NodeEvent,
    beacon::{FRAME_LEN, UUID_LEN},
    node::Shared,
    session::Session,
};

pub use wire::{
    ASK_CAP, BEACON as BEACON_CAP, BEACON_UUID as BEACON_UUID_CAP, CAP, NOTICE_PHONE_AWAY, PHONE_AWAY,
};

fn now_ms() -> u64 {
    u64::try_from(crate::now_unix_ms()).unwrap_or(0)
}

// ---- Words on the wire ----

impl State {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            State::Near => wire::NEAR,
            State::Away => wire::AWAY,
            State::Unknown => wire::UNKNOWN,
        }
    }

    /// A state from a newer phone that this version doesn't know reads as
    /// unknown: never near.
    #[must_use]
    pub fn parse(word: &str) -> Self {
        match word {
            wire::NEAR => State::Near,
            wire::AWAY => State::Away,
            _ => State::Unknown,
        }
    }
}

impl Reason {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::Usb => wire::REASON_USB,
            Reason::Ble => wire::REASON_BLE,
            Reason::Network => wire::REASON_NETWORK,
            Reason::Relay => wire::REASON_RELAY,
            Reason::NotHeard => wire::REASON_NOT_HEARD,
            Reason::Far => wire::REASON_FAR,
            Reason::BtOff => wire::REASON_BT_OFF,
            Reason::NoPermission => wire::REASON_NO_PERMISSION,
            Reason::PcNoBeacon => wire::REASON_PC_NO_BEACON,
            Reason::Override => wire::REASON_OVERRIDE,
        }
    }

    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            wire::REASON_USB => Reason::Usb,
            wire::REASON_BLE => Reason::Ble,
            wire::REASON_NETWORK => Reason::Network,
            wire::REASON_RELAY => Reason::Relay,
            wire::REASON_NOT_HEARD => Reason::NotHeard,
            wire::REASON_FAR => Reason::Far,
            wire::REASON_BT_OFF => Reason::BtOff,
            wire::REASON_NO_PERMISSION => Reason::NoPermission,
            wire::REASON_PC_NO_BEACON => Reason::PcNoBeacon,
            wire::REASON_OVERRIDE => Reason::Override,
            _ => return None,
        })
    }
}

impl Level {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Room => wire::LEVEL_ROOM,
            Level::Network => wire::LEVEL_NETWORK,
            Level::Desk => wire::LEVEL_DESK,
        }
    }

    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            wire::LEVEL_ROOM => Level::Room,
            wire::LEVEL_NETWORK => Level::Network,
            wire::LEVEL_DESK => Level::Desk,
            _ => return None,
        })
    }

    /// Whether this level listens for the PC's beacon.
    #[must_use]
    pub fn uses_bluetooth(self) -> bool {
        !matches!(self, Level::Network)
    }
}

impl PcBeacon {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            PcBeacon::Ready => wire::BEACON_READY,
            PcBeacon::Broadcasting => wire::BEACON_BROADCASTING,
            PcBeacon::NoAdapter => wire::BEACON_NO_ADAPTER,
            PcBeacon::BtOff => wire::BEACON_BT_OFF,
            PcBeacon::CantAdvertise => wire::BEACON_CANT_ADVERTISE,
        }
    }

    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            wire::BEACON_READY => PcBeacon::Ready,
            wire::BEACON_BROADCASTING => PcBeacon::Broadcasting,
            wire::BEACON_NO_ADAPTER => PcBeacon::NoAdapter,
            wire::BEACON_BT_OFF => PcBeacon::BtOff,
            wire::BEACON_CANT_ADVERTISE => PcBeacon::CantAdvertise,
            _ => return None,
        })
    }
}

// ---- The phone's settings for one PC ----

/// What the phone limits while it's away from one PC, and how near counts.
/// All off by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Settings {
    /// "Hide notifications while I'm away".
    pub notify: bool,
    /// "Mirroring and control only while I'm near".
    pub control: bool,
    /// "Clipboard sync only while I'm near".
    pub clipboard: bool,
    pub level: Level,
    /// "At the desk": the enter level "Measure where I sit" set.
    pub desk_enter: Option<i16>,
}

impl Settings {
    #[must_use]
    pub fn gates(&self) -> Gates {
        Gates { notify: self.notify, control: self.control, clipboard: self.clipboard }
    }

    fn any_gate(&self) -> bool {
        self.notify || self.control || self.clipboard
    }

    /// "At the desk" needs a measurement; without one it's the room's level.
    fn effective_level(&self) -> Level {
        if self.level == Level::Desk && self.desk_enter.is_none() { Level::Room } else { self.level }
    }
}

#[derive(Serialize, Deserialize, Default)]
struct StoredSettings {
    #[serde(default)]
    notify: bool,
    #[serde(default)]
    control: bool,
    #[serde(default)]
    clipboard: bool,
    #[serde(default)]
    level: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    desk_enter: Option<i16>,
}

impl Settings {
    pub(crate) fn to_json(self) -> String {
        serde_json::to_string(&StoredSettings {
            notify: self.notify,
            control: self.control,
            clipboard: self.clipboard,
            level: self.level.as_str().to_owned(),
            desk_enter: self.desk_enter,
        })
        .unwrap_or_default()
    }

    pub(crate) fn from_json(json: &str) -> Self {
        let stored: StoredSettings = serde_json::from_str(json).unwrap_or_default();
        Settings {
            notify: stored.notify,
            control: stored.control,
            clipboard: stored.clipboard,
            level: Level::parse(&stored.level).unwrap_or_default(),
            desk_enter: stored.desk_enter.map(|e| e.clamp(tuning::DESK_MIN_DBM, tuning::DESK_MAX_DBM)),
        }
    }
}

// ---- What the apps see ----

/// The proximity of one phone and PC, as either app shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub state: State,
    pub reason: Option<Reason>,
    pub level: Level,
    /// The phone's limits for this PC.
    pub gates: Gates,
    /// Phone side: unix milliseconds "I'm at <PC>" lasts until.
    pub override_until_ms: Option<u64>,
    /// The phone's smoothed reading: on the phone while it listens, on the
    /// PC only while it calibrates.
    pub rssi_dbm: Option<i16>,
    /// Phone side: what the PC said about its beacon.
    pub pc_beacon: Option<PcBeacon>,
    /// Phone side: whether the phone is listening for this PC's beacon now.
    pub scanning: bool,
}

impl View {
    /// Whether this PC's notifications are held for this phone being away.
    #[must_use]
    pub fn notifications_held(&self) -> bool {
        self.gates.notify && self.state != State::Near
    }
}

/// A PC whose beacon the phone should listen for now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanTarget {
    pub pc: DeviceId,
    /// The manufacturer-data frames (company `0xFFFF`) around now.
    pub frames: Vec<[u8; FRAME_LEN]>,
    /// The service UUIDs around now, for a PC that broadcasts that form (macOS).
    pub uuids: Vec<[u8; UUID_LEN]>,
}

/// What a trusted request from a PC is, for "Allow once?" on the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trusted {
    Mirror,
    AppWindow,
    Sound,
    Camera,
    Microphone,
    Storage,
    PhotoDelete,
    PhoneToggle,
}

impl Trusted {
    /// The word the phone app gets, to choose its prompt.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Trusted::Mirror => "mirror",
            Trusted::AppWindow => "app_window",
            Trusted::Sound => "sound",
            Trusted::Camera => "camera",
            Trusted::Microphone => "microphone",
            Trusted::Storage => "storage",
            Trusted::PhotoDelete => "photo_delete",
            Trusted::PhoneToggle => "phone_toggle",
        }
    }
}

// ---- State kept on both sides ----

#[derive(Default)]
pub(crate) struct Hub {
    state: Mutex<HubState>,
    /// Wakes the phone's evaluator ([`start`]), which waits on it without
    /// keeping the node alive.
    wake: Arc<tokio::sync::Notify>,
}

#[derive(Default)]
struct HubState {
    // Phone side.
    radio: Radio,
    pcs: HashMap<DeviceId, PcEntry>,
    /// PCs to evaluate again.
    dirty: HashSet<DeviceId>,
    /// Beacon frames and UUIDs by PC, for the window they were made for.
    #[allow(clippy::type_complexity)]
    frames: Option<(u64, Vec<([u8; FRAME_LEN], DeviceId)>, Vec<([u8; UUID_LEN], DeviceId)>)>,
    // PC side.
    reports: HashMap<DeviceId, Report>,
    /// This PC's beacon, as its app last said.
    own_beacon: Option<PcBeacon>,
    /// This PC has a "moves away" or "comes back" rule.
    walk_away: bool,
    /// The phone this PC's Settings show the reading of.
    calibrating: Option<DeviceId>,
}

/// Phone side: one PC.
struct PcEntry {
    settings: Settings,
    judge: Judge,
    pc_beacon: Option<PcBeacon>,
    watch: ProximityWatch,
    verdict: Option<Verdict>,
    view: Option<View>,
    /// The last `proximity.state` sent on this session.
    sent: Option<ProximityState>,
    not_near_since_ms: Option<u64>,
    /// "Allow once" was answered yes while it couldn't tell: allowed until
    /// the verdict changes.
    allowed_once: bool,
    /// The "Allow once?" open on the phone now, if any. Trusted requests
    /// from this PC while it's open wait for its answer instead of asking
    /// again, so a burst of them (a folder of photos read at once) puts one
    /// question on the phone, not one each.
    asking: Option<Arc<watch::Sender<Option<bool>>>>,
    /// Unix ms "Allow once?" last went unallowed: no new question for this
    /// PC until [`tuning::ALLOW_ONCE_QUIET_MS`] later, or the phone is near
    /// again. Kept when the session ends, so the PC can't clear it by
    /// reconnecting.
    refused_at_ms: Option<u64>,
    /// Trusted sessions were ended for this time away.
    stopped: bool,
    /// A session runs with this PC.
    connected: bool,
    /// The path last judged.
    path: Path,
}

impl PcEntry {
    fn new(settings: Settings, now: u64) -> Self {
        Self {
            settings,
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
    fn scanning(&self) -> bool {
        self.connected
            && self.path == Path::Local
            && ((self.active() && self.settings.effective_level().uses_bluetooth()) || self.watch.calibrate)
    }

    fn inputs(&self, radio: Radio) -> Inputs {
        let level = self.settings.effective_level();
        Inputs {
            path: self.path,
            level,
            thresholds: Thresholds::for_level(level, self.settings.desk_enter),
            radio,
            pc_beacon: self.pc_beacon,
        }
    }

    fn deadline(&self, now: u64) -> Option<u64> {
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
    fn allow_once(&mut self) {
        self.allowed_once = true;
        self.refused_at_ms = None;
        self.stopped = false;
    }

    /// Whether "Allow once?" went unallowed for this PC too recently to ask
    /// again at `now`. A clock that went back counts as long ago.
    fn quiet_after_refusal(&self, now: u64) -> bool {
        self.refused_at_ms
            .and_then(|at| now.checked_sub(at))
            .is_some_and(|since| since < tuning::ALLOW_ONCE_QUIET_MS)
    }

    /// The open "Allow once?" ended at `now`: `allowed`, or not (Not now,
    /// swiped away, no answer). An allow counts only while the phone still
    /// can't tell; a refusal counts unless the phone is near by now.
    fn answered(&mut self, allowed: bool, now: u64) {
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

    /// Judges again; says what to do about it.
    fn evaluate(&mut self, radio: Radio, now: u64) -> Outcome {
        let verdict = self.judge.verdict(self.inputs(radio), now);
        let changed = self.verdict.is_none_or(|v| v.state != verdict.state);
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
        Outcome { hold, send, stop, emit }
    }

    /// The session ended: start over, the override included, but not a
    /// recent refusal of "Allow once?".
    fn disconnected(&mut self, now: u64) -> Option<View> {
        let settings = self.settings;
        let refused_at_ms = self.refused_at_ms;
        *self = PcEntry::new(settings, now);
        self.refused_at_ms = refused_at_ms;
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

struct Outcome {
    hold: bool,
    send: Option<ProximityState>,
    stop: bool,
    emit: Option<View>,
}

/// PC side: one phone's latest word.
struct Report {
    view: View,
    /// Unix ms the state last changed.
    since_ms: u64,
}

impl Hub {
    fn lock(&self) -> std::sync::MutexGuard<'_, HubState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn poke(&self, pc: DeviceId) {
        self.lock().dirty.insert(pc);
        self.wake.notify_one();
    }

    fn poke_all(&self) {
        {
            let mut st = self.lock();
            let all: Vec<DeviceId> = st.pcs.keys().copied().collect();
            st.dirty.extend(all);
        }
        self.wake.notify_one();
    }

    /// A PC's beacon key changed: make the frames again.
    pub(crate) fn keys_changed(&self) {
        self.lock().frames = None;
    }
}

/// Where a phone keeps its settings for a PC.
pub(crate) fn settings_key(pc: &DeviceId) -> String {
    format!("proximity:{pc}")
}

// ---- Phone side ----

impl Shared {
    fn is_phone(&self) -> bool {
        let local = self.local.read().unwrap_or_else(|e| e.into_inner());
        matches!(
            local.device.kind,
            nectarlink_protocol::messages::DeviceKind::Phone
                | nectarlink_protocol::messages::DeviceKind::Tablet
        )
    }

    /// Phone side: this phone's settings for `pc`.
    pub(crate) fn proximity_settings(&self, pc: &DeviceId) -> Settings {
        if let Some(entry) = self.proximity.lock().pcs.get(pc) {
            return entry.settings;
        }
        self.store.proximity_settings(pc).unwrap_or_default()
    }

    fn proximity_entry<'a>(&self, st: &'a mut HubState, pc: DeviceId, now: u64) -> &'a mut PcEntry {
        st.pcs
            .entry(pc)
            .or_insert_with(|| PcEntry::new(self.store.proximity_settings(&pc).unwrap_or_default(), now))
    }

    /// The path `session` takes, as far as nearness goes.
    fn proximity_path(&self, session: &Session) -> Path {
        // The phone's USB tethering is the same cable (#726).
        if session.path().is_cable() {
            Path::Usb
        } else if crate::unlock::on_local_network(self, session) {
            Path::Local
        } else {
            Path::Remote
        }
    }

    /// Phone side: right as a session with a PC starts, before anything is
    /// sent on it: holds its notifications if they're held while away, so
    /// nothing slips out before the first verdict (which releases them at
    /// once on the USB cable or the same network).
    pub(crate) fn prime_proximity(&self, session: &Session) {
        if !self.is_phone() || !self.is_desktop(&session.peer) {
            return;
        }
        session.hold_for_proximity(self.holds_while_away(&session.peer));
        self.proximity.poke(session.peer);
    }

    /// Phone side: whether a new session with `pc` starts with its
    /// notifications held, because they're held while away from it.
    pub(crate) fn holds_while_away(&self, pc: &DeviceId) -> bool {
        self.is_phone() && self.is_desktop(pc) && self.proximity_settings(pc).notify
    }

    /// The way `peer` is connected changed.
    pub(crate) fn proximity_link_changed(&self, peer: DeviceId) {
        if self.is_phone() {
            self.proximity.poke(peer);
        }
    }

    /// Phone side: the session with `pc` ended.
    pub(crate) fn proximity_session_ended(&self, pc: &DeviceId) {
        if self.is_phone() {
            let view = {
                let mut st = self.proximity.lock();
                st.pcs.get_mut(pc).and_then(|e| e.disconnected(now_ms()))
            };
            if let Some(view) = view {
                self.emit(NodeEvent::Proximity { device: *pc, view: Some(view) });
            }
        } else {
            let had = self.proximity.lock().reports.remove(pc).is_some();
            if had {
                self.emit(NodeEvent::Proximity { device: *pc, view: None });
            }
        }
    }

    /// Phone side: changes this phone's settings for `pc`.
    pub(crate) fn set_proximity_settings(&self, pc: DeviceId, settings: Settings) -> crate::Result<()> {
        self.store.set_proximity_settings(&pc, &settings)?;
        {
            let mut st = self.proximity.lock();
            let now = now_ms();
            let entry = self.proximity_entry(&mut st, pc, now);
            if entry.settings.effective_level() != settings.effective_level()
                || entry.settings.desk_enter != settings.desk_enter
            {
                // Readings judged at another level don't carry over.
                entry.judge = Judge::new(now);
                entry.verdict = None;
            }
            entry.settings = settings;
        }
        self.proximity.poke(pc);
        Ok(())
    }

    /// Phone side: whether Bluetooth is on and allowed.
    pub(crate) fn set_proximity_radio(&self, radio: Radio) {
        let changed = {
            let mut st = self.proximity.lock();
            std::mem::replace(&mut st.radio, radio) != radio
        };
        if changed {
            self.proximity.poke_all();
        }
    }

    /// Phone side: "I'm at <PC>" on, or cancelled.
    pub(crate) fn set_proximity_override(&self, pc: DeviceId, on: bool) {
        {
            let mut st = self.proximity.lock();
            let now = now_ms();
            let entry = self.proximity_entry(&mut st, pc, now);
            if on {
                entry.judge.set_override(now);
            } else {
                entry.judge.clear_override();
            }
        }
        self.proximity.poke(pc);
    }

    /// Phone side: the app's scanner heard a beacon (manufacturer data for
    /// company `0xFFFF`, or a 16-byte service UUID) at `rssi` dBm. Returns
    /// the PC it belongs to, if any.
    pub(crate) fn proximity_heard(&self, data: &[u8], rssi: i16) -> Option<DeviceId> {
        let window = crate::beacon::current_window();
        let pc = {
            let mut st = self.proximity.lock();
            if st.frames.as_ref().is_none_or(|(w, _, _)| *w != window) {
                st.frames = Some(self.beacon_frames_by_pc(window));
            }
            let (_, frames, uuids) = st.frames.as_ref()?;
            let pc = frames
                .iter()
                .find(|(f, _)| f.as_slice() == data)
                .map(|(_, pc)| *pc)
                .or_else(|| uuids.iter().find(|(u, _)| u.as_slice() == data).map(|(_, pc)| *pc))?;
            let now = now_ms();
            let entry = st.pcs.get_mut(&pc)?;
            if !entry.scanning() {
                return Some(pc);
            }
            entry.judge.heard(rssi, now);
            st.dirty.insert(pc);
            pc
        };
        self.proximity.wake.notify_one();
        Some(pc)
    }

    #[allow(clippy::type_complexity)]
    fn beacon_frames_by_pc(
        &self,
        window: u64,
    ) -> (u64, Vec<([u8; FRAME_LEN], DeviceId)>, Vec<([u8; UUID_LEN], DeviceId)>) {
        let mut frames = Vec::new();
        let mut uuids = Vec::new();
        for peer in self.store.list_peers().unwrap_or_default() {
            if let Ok(Some(key)) = self.store.peer_beacon_key(&peer.id) {
                frames.extend(crate::beacon::frames_around(&key, window).into_iter().map(|f| (f, peer.id)));
                uuids.extend(crate::beacon::uuids_around(&key, window).into_iter().map(|u| (u, peer.id)));
            }
        }
        (window, frames, uuids)
    }

    /// Phone side: the PCs to listen for now, with what to listen for.
    pub(crate) fn proximity_scan_targets(&self) -> Vec<ScanTarget> {
        let wanted: Vec<DeviceId> = {
            let st = self.proximity.lock();
            st.pcs.iter().filter(|(_, e)| e.scanning()).map(|(pc, _)| *pc).collect()
        };
        let window = crate::beacon::current_window();
        wanted
            .into_iter()
            .filter_map(|pc| {
                let key = self.store.peer_beacon_key(&pc).ok().flatten()?;
                let uuids = if self.offers(&pc, BEACON_UUID_CAP).unwrap_or(false) {
                    crate::beacon::uuids_around(&key, window)
                } else {
                    Vec::new()
                };
                Some(ScanTarget { pc, frames: crate::beacon::frames_around(&key, window), uuids })
            })
            .collect()
    }

    /// Phone side: the verdict for `pc`, as the app shows it.
    pub(crate) fn proximity_view(&self, pc: &DeviceId) -> Option<View> {
        self.proximity.lock().pcs.get(pc).and_then(|e| e.view.clone())
    }

    /// Phone side: the smoothed reading of `pc`'s beacon now, for "Measure
    /// where I sit".
    pub(crate) fn proximity_median(&self, pc: &DeviceId) -> Option<i16> {
        self.proximity.lock().pcs.get(pc).and_then(|e| e.judge.median(now_ms()))
    }

    /// Phone side: whether trusted requests from `pc` may run right now with
    /// no prompt: the limit is off, or the phone is near (or it couldn't
    /// tell and the owner allowed it once).
    pub(crate) fn proximity_allows_now(&self, pc: &DeviceId) -> bool {
        let st = self.proximity.lock();
        let Some(entry) = st.pcs.get(pc) else {
            return !self.store.proximity_settings(pc).unwrap_or_default().control;
        };
        if !entry.settings.control {
            return true;
        }
        match entry.verdict.map(|v| v.state) {
            Some(State::Near) => true,
            Some(State::Unknown) => entry.allowed_once,
            _ => false,
        }
    }

    /// Phone side: whether a trusted request from `pc` would wait for its
    /// owner's "Allow once?" now (the phone can't tell if it's near), so the
    /// request mustn't hold up the control stream meanwhile.
    pub(crate) fn proximity_may_ask(&self, pc: &DeviceId) -> bool {
        let st = self.proximity.lock();
        st.pcs.get(pc).is_some_and(|entry| {
            entry.settings.control
                && !entry.allowed_once
                && entry.verdict.is_some_and(|v| v.state == State::Unknown)
                && (entry.asking.is_some() || !entry.quiet_after_refusal(now_ms()))
        })
    }

    /// Whether automatic clipboard sync with `peer` is paused because the
    /// phone is away. On the phone, by its own setting; on the PC, by what
    /// the phone said.
    pub(crate) fn proximity_pauses_clipboard(&self, peer: &DeviceId) -> bool {
        let st = self.proximity.lock();
        if let Some(entry) = st.pcs.get(peer) {
            return entry.settings.clipboard && entry.verdict.is_none_or(|v| v.state != State::Near);
        }
        if let Some(report) = st.reports.get(peer) {
            return report.view.gates.clipboard && report.view.state != State::Near;
        }
        false
    }
}

/// Phone side: a trusted request from `session`'s PC. `Ok` when it may go
/// ahead; otherwise the `PHONE_AWAY` refusal to send. While the phone can't
/// tell, its owner is asked "Allow once?" on the phone: one question per PC
/// at a time, and none for a while after one went unallowed
/// ([`tuning::ALLOW_ONCE_QUIET_MS`]).
pub(crate) async fn check(shared: &Arc<Shared>, session: &Session, what: Trusted) -> Result<(), Envelope> {
    let pc = session.peer;
    if shared.proximity_allows_now(&pc) {
        return Ok(());
    }
    let Some(mut answer) = ask_once(shared, pc, what) else {
        return Err(away());
    };
    let allowed = matches!(answer.wait_for(Option::is_some).await.as_deref(), Ok(Some(true)));
    // The answer was recorded before it was sent; if the verdict changed
    // while the owner answered, judge by that instead.
    if allowed && shared.proximity_allows_now(&pc) { Ok(()) } else { Err(away()) }
}

/// Phone side: the coming answer to "Allow once?" for `pc`, joining the
/// question already open for it rather than asking again. `None` when
/// there's nothing to ask: the phone isn't unsure about `pc`, or the owner
/// didn't allow it a moment ago.
///
/// The question shows the first request's `what`; one that joins it is
/// settled by the same answer, as an allow covers everything from that PC
/// while the phone can't tell anyway. The asking runs on its own task, so
/// the answer is recorded even if every request waiting for it gave up.
fn ask_once(shared: &Arc<Shared>, pc: DeviceId, what: Trusted) -> Option<watch::Receiver<Option<bool>>> {
    let ask = {
        let mut st = shared.proximity.lock();
        let entry = st.pcs.get_mut(&pc)?;
        if !entry.verdict.is_some_and(|v| v.state == State::Unknown) {
            return None;
        }
        if let Some(open) = &entry.asking {
            return Some(open.subscribe());
        }
        if entry.quiet_after_refusal(now_ms()) {
            return None;
        }
        let ask = Arc::new(watch::Sender::new(None));
        entry.asking = Some(ask.clone());
        ask
    };
    let answer = ask.subscribe();
    let platform = shared.platform.clone();
    let name = crate::unlock::shown_name(&shared.peer_name(&pc));
    let node = Arc::downgrade(shared);
    tokio::spawn(async move {
        let asked = tokio::time::timeout(
            Duration::from_millis(tuning::ALLOW_ONCE_TIMEOUT_MS),
            tokio::task::spawn_blocking(move || platform.proximity_allow_once(&pc, &name, what.as_str())),
        )
        .await;
        let allowed = matches!(asked, Ok(Ok(true)));
        if let Some(shared) = node.upgrade() {
            let mut st = shared.proximity.lock();
            // Only this question's entry: one that started over since (the
            // session ended) isn't waiting for it.
            if let Some(entry) = st.pcs.get_mut(&pc)
                && entry.asking.as_ref().is_some_and(|open| Arc::ptr_eq(open, &ask))
            {
                entry.answered(allowed, now_ms());
            }
        }
        ask.send_replace(Some(allowed));
    });
    Some(answer)
}

/// The refusal for a trusted request while the phone is away.
pub(crate) fn away() -> Envelope {
    Envelope::error(ErrorCode::Other(PHONE_AWAY.into()), "this phone is away from the PC")
}

/// Phone side: judges `pc` again and acts on it.
async fn evaluate(shared: &Arc<Shared>, pc: DeviceId) {
    if !shared.is_phone() || !shared.is_desktop(&pc) {
        shared.proximity.lock().pcs.remove(&pc);
        return;
    }
    let session = shared.session(&pc);
    let path = session.as_ref().map_or(Path::Remote, |s| shared.proximity_path(s));
    let outcome = {
        let mut st = shared.proximity.lock();
        let radio = st.radio;
        let now = now_ms();
        let entry = shared.proximity_entry(&mut st, pc, now);
        if session.is_none() {
            return;
        }
        entry.connected = true;
        entry.path = path;
        entry.evaluate(radio, now)
    };
    if let Some(session) = &session {
        {
            let _notify = session.notify_send.lock().await;
            let was_held = session.notifications_held();
            session.hold_for_proximity(outcome.hold);
            if was_held && !session.notifications_held() {
                // Back: one snapshot, which never alerts on the PC.
                shared.send_notification_snapshot_locked(session).await;
            }
            if let Some(message) = outcome.send
                && shared.offers(&pc, CAP).unwrap_or(false)
                && let Ok(env) = Envelope::new(wire::STATE, &message)
            {
                let _ = session.send(env).await;
            }
        }
        if outcome.stop {
            stop_trusted(shared, session).await;
        }
    }
    if let Some(view) = outcome.emit {
        if view.state != State::Near {
            tracing::info!(pc = %pc.short(), state = view.state.as_str(), reason = view.reason.map(Reason::as_str), "proximity");
        } else {
            tracing::debug!(pc = %pc.short(), reason = view.reason.map(Reason::as_str), "near");
        }
        shared.emit(NodeEvent::Proximity { device: pc, view: Some(view) });
    }
}

/// Phone side: ends mirroring, app windows, the pointer, the camera and the
/// microphone with `session`'s PC, as the phone moved away. Each viewer is
/// told why by code (`mirror.notice` `phone_away`), and `mirror.stop` carries
/// no reason: a reason is free text that older PCs show as it is.
async fn stop_trusted(shared: &Arc<Shared>, session: &Session) {
    let pc = session.peer;
    let mirrors = shared.take_outgoing_mirror_sessions(&pc);
    tracing::info!(pc = %pc.short(), mirrors = mirrors.len(), "ending trusted sessions: the phone moved away");
    for mirroring in &mirrors {
        let _ = crate::mirror::notice(session, *mirroring, NOTICE_PHONE_AWAY).await;
        let _ = crate::mirror::stop(session, *mirroring, None).await;
    }
    let platform = shared.platform.clone();
    let pointer = shared.we_offer(crate::MIRROR_POINTER);
    let _ = tokio::task::spawn_blocking(move || {
        for mirroring in mirrors {
            platform.mirror_stop_requested(&pc, mirroring);
        }
        platform.webcam_stop_requested(&pc);
        platform.mic_stop_requested(&pc);
        if pointer {
            platform.pointer_leave(&pc);
        }
    })
    .await;
    let _ = crate::webcam::stop(session).await;
    let _ = crate::mic::stop(session).await;
}

/// Phone side: the timers the evaluator sleeps on. An entry's deadline only
/// names times still ahead (one that passed would stay passed), so the
/// deadlines armed last round say which entries ran out since.
#[derive(Default)]
struct Timers {
    armed: HashMap<DeviceId, u64>,
}

impl Timers {
    /// Adds the PCs whose timer ran out by `now` to `dirty`, arms each PC's
    /// next deadline and returns the earliest.
    fn due(&mut self, pcs: &HashMap<DeviceId, PcEntry>, now: u64, dirty: &mut Vec<DeviceId>) -> Option<u64> {
        for (pc, at) in &self.armed {
            if *at <= now && pcs.contains_key(pc) && !dirty.contains(pc) {
                dirty.push(*pc);
            }
        }
        self.armed = pcs.iter().filter_map(|(pc, e)| Some((*pc, e.deadline(now)?))).collect();
        self.armed.values().min().copied()
    }
}

/// Phone side: the task that judges each PC again when something changed or
/// a timer ran out. One task, so verdicts go out in order.
pub(crate) fn start(shared: &Arc<Shared>) {
    let weak = Arc::downgrade(shared);
    let cancel = shared.cancel.child_token();
    tokio::spawn(async move {
        let mut timers = Timers::default();
        loop {
            let (dirty, deadline) = {
                let Some(shared) = weak.upgrade() else { return };
                let mut st = shared.proximity.lock();
                let now = now_ms();
                let mut dirty: Vec<DeviceId> = st.dirty.drain().collect();
                let deadline = timers.due(&st.pcs, now, &mut dirty);
                (dirty, deadline.map(|at| at.saturating_sub(now)))
            };
            if !dirty.is_empty() {
                let Some(shared) = weak.upgrade() else { return };
                for pc in dirty {
                    evaluate(&shared, pc).await;
                }
                continue;
            }
            let Some(shared) = weak.upgrade() else { return };
            let wake = shared.proximity.wake.clone();
            drop(shared);
            tokio::select! {
                // A poke since the state was read left a permit, so it isn't missed.
                _ = wake.notified() => {}
                _ = async {
                    match deadline {
                        Some(ms) => tokio::time::sleep(Duration::from_millis(ms.max(1))).await,
                        None => std::future::pending().await,
                    }
                } => {}
                _ = cancel.cancelled() => return,
            }
        }
    });
}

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
            if session.path().is_cable() || !crate::unlock::on_local_network(self, &session) {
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
fn view_of(message: &ProximityState) -> View {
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
fn walked(before: Option<&Report>, after: &View, now: u64) -> Option<bool> {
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

#[cfg(test)]
mod tests {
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
        let settings = Settings {
            notify: true,
            control: false,
            clipboard: true,
            level: Level::Desk,
            desk_enter: Some(-61),
        };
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
            walked(
                Some(&report(State::Away, Reason::NotHeard, 0)),
                &view(State::Near, Reason::Override),
                60 * s
            ),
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
}
