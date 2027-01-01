// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The Bluetooth link's status and pacing (#313), shared by the platforms
//! that carry it (`platform::bluetooth_link` on Windows and Linux).
//!
//! Settings shows one line under the switch: off, what's missing (no
//! Bluetooth, Bluetooth off, no phone paired), waiting for the phone, ready,
//! or connected. Each change goes to the log at info level, so a report
//! shows what happened.
//!
//! The platform loop ticks every [`LOOK_EVERY`]. When a phone goes missing it
//! tries at once, then after a few seconds, then longer ([`RETRY_SCHEDULE`]),
//! and starts over from a few seconds when Bluetooth turns back on, when the
//! switch is turned on, or when Settings asks it to look again ([`poke`]).

use std::{
    sync::{Condvar, Mutex},
    time::{Duration, Instant},
};

use crate::{core_host, state::Changes};

/// How often the loop looks at whether a phone needs the link: cheap, it's
/// the core's own state.
pub const LOOK_EVERY: Duration = Duration::from_secs(3);
/// How often the radio and the paired phones are read again while nothing
/// else asks for it: reading them takes a moment.
pub const RECHECK_EVERY: Duration = Duration::from_secs(30);
/// The waits after tries that didn't work, in order; the last one repeats.
pub const RETRY_SCHEDULE: [Duration; 8] = [
    Duration::from_secs(3),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(20),
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(120),
    Duration::from_secs(300),
];

/// Where the Bluetooth link stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkStatus {
    /// The switch is off.
    Off,
    /// This PC has no Bluetooth.
    NoAdapter,
    /// Bluetooth is off on this PC.
    BluetoothOff,
    /// No phone is paired with this PC in its Bluetooth settings.
    NotPaired,
    /// Every phone is connected another way: the link is there when that drops.
    Ready,
    /// A phone is offline: this PC keeps trying to reach it over Bluetooth.
    Waiting,
    /// A phone is connected over Bluetooth.
    Connected,
}

impl LinkStatus {
    /// Whether the link can be used: it only waits for a phone, or has one.
    pub fn works(self) -> bool {
        matches!(self, LinkStatus::Ready | LinkStatus::Waiting | LinkStatus::Connected)
    }

    /// The word QML and the log use.
    pub fn as_str(self) -> &'static str {
        match self {
            LinkStatus::Off => "off",
            LinkStatus::NoAdapter => "no_adapter",
            LinkStatus::BluetoothOff => "bt_off",
            LinkStatus::NotPaired => "not_paired",
            LinkStatus::Ready => "ready",
            LinkStatus::Waiting => "waiting",
            LinkStatus::Connected => "connected",
        }
    }
}

/// What decides the status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    /// The switch.
    pub enabled: bool,
    /// Whether Bluetooth is on: `None` when this PC has no Bluetooth radio, or
    /// one whose state the system doesn't say.
    pub radio_on: Option<bool>,
    /// Phones paired with this PC in its Bluetooth settings.
    pub paired_phones: usize,
    /// A NectarLink phone is connected over Bluetooth now.
    pub connected: bool,
    /// A NectarLink phone the link would help is offline now.
    pub phone_offline: bool,
}

/// The status for `facts`.
pub fn status_of(facts: &Facts) -> LinkStatus {
    if !facts.enabled {
        return LinkStatus::Off;
    }
    if facts.connected {
        return LinkStatus::Connected;
    }
    match facts.radio_on {
        Some(false) => return LinkStatus::BluetoothOff,
        // A radio the system doesn't report, but phones paired over it:
        // Bluetooth is there, so go on and try.
        None if facts.paired_phones == 0 => return LinkStatus::NoAdapter,
        _ => {}
    }
    if facts.paired_phones == 0 {
        LinkStatus::NotPaired
    } else if facts.phone_offline {
        LinkStatus::Waiting
    } else {
        LinkStatus::Ready
    }
}

/// The waits between tries that don't work: a few seconds at first, then
/// longer, up to the last of [`RETRY_SCHEDULE`].
#[derive(Debug, Default)]
pub struct Backoff {
    failures: usize,
}

impl Backoff {
    /// A try didn't work: how long to wait before the next one.
    pub fn failed(&mut self) -> Duration {
        let wait = RETRY_SCHEDULE[self.failures.min(RETRY_SCHEDULE.len() - 1)];
        self.failures = self.failures.saturating_add(1);
        wait
    }

    /// Starts over from the first wait.
    pub fn reset(&mut self) {
        self.failures = 0;
    }
}

/// Decides, tick by tick, when the platform loop reads the radio and the
/// paired phones again, and when it tries to reach a phone.
#[derive(Debug, Default)]
pub struct Pacer {
    backoff: Backoff,
    /// When the next try may start (`None`: now).
    next_try: Option<Instant>,
    looked_at: Option<Instant>,
    radio: Option<bool>,
    last: Option<LinkStatus>,
}

impl Pacer {
    fn due(&self, now: Instant) -> bool {
        self.next_try.is_none_or(|at| now >= at)
    }

    /// Whether to read the radio and the paired phones again on this tick:
    /// when asked to, before a try, while Bluetooth is off (to notice it
    /// coming back), and every [`RECHECK_EVERY`] otherwise.
    pub fn should_look(&self, now: Instant, poked: bool, wanted: bool) -> bool {
        poked
            || self.looked_at.is_none_or(|at| now.duration_since(at) >= RECHECK_EVERY)
            || self.last == Some(LinkStatus::BluetoothOff)
            || (wanted && self.due(now))
    }

    /// The radio was just read: Bluetooth coming back on starts the waits over.
    pub fn looked(&mut self, now: Instant, radio: Option<bool>) {
        if self.radio == Some(false) && radio == Some(true) {
            tracing::info!("Bluetooth turned on: trying the Bluetooth link again");
            self.backoff.reset();
            self.next_try = None;
        }
        self.radio = radio;
        self.looked_at = Some(now);
    }

    /// The radio as last read.
    pub fn radio(&self) -> Option<bool> {
        self.radio
    }

    /// This tick's status: whether to try reaching a phone now. A phone that
    /// just went missing, or a poke, is tried at once.
    pub fn should_try(&mut self, now: Instant, status: LinkStatus, poked: bool) -> bool {
        let was_waiting = self.last == Some(LinkStatus::Waiting);
        self.last = Some(status);
        if status != LinkStatus::Waiting {
            self.backoff.reset();
            self.next_try = None;
            return false;
        }
        if poked || !was_waiting {
            self.next_try = None;
        }
        self.due(now)
    }

    /// A try ended. Without a link, the wait before the next one.
    pub fn tried(&mut self, now: Instant, linked: bool) -> Option<Duration> {
        if linked {
            self.backoff.reset();
            self.next_try = None;
            return None;
        }
        let wait = self.backoff.failed();
        self.next_try = Some(now + wait);
        Some(wait)
    }

    /// The switch is off: everything starts over when it's on again.
    pub fn off(&mut self) {
        *self = Pacer { last: Some(LinkStatus::Off), ..Pacer::default() };
    }
}

static POKED: Mutex<bool> = Mutex::new(false);
static WAKE: Condvar = Condvar::new();

/// Asks the loop to look again now: the switch was turned on, or Settings
/// came back to the front (the phone may have been paired meanwhile).
pub fn poke() {
    *POKED.lock().unwrap_or_else(|e| e.into_inner()) = true;
    WAKE.notify_all();
}

/// Waits up to `wait`, less if [`poke`]d. Whether it was poked. Blocks.
pub fn sleep(wait: Duration) -> bool {
    let poked = POKED.lock().unwrap_or_else(|e| e.into_inner());
    let (mut poked, _) = WAKE.wait_timeout_while(poked, wait, |p| !*p).unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *poked)
}

/// Whether a NectarLink phone is connected over Bluetooth now.
pub fn connected() -> bool {
    core_host::host().hub.read(|s| {
        s.devices.iter().any(|d| {
            matches!(
                d.link,
                nectarlink_core::LinkState::Online { path: nectarlink_core::ConnectionPath::Bluetooth, .. }
            )
        })
    })
}

/// Tells the core whether the link works, and through it the phones: only then can one be
/// reached over nothing else. `told` is what it heard last.
pub fn tell_core(node: &nectarlink_core::Node, status: LinkStatus, told: &mut bool) {
    if *told == status.works() {
        return;
    }
    *told = status.works();
    let (node, works) = (node.clone(), *told);
    core_host::spawn(async move { node.set_bluetooth_link(works).await });
}

/// How "Bluetooth only" stands for each phone it's about, by its ID, for Settings. Another PC
/// and an iPhone have no such link.
pub fn only_json(state: &crate::state::AppState) -> String {
    let phones: std::collections::BTreeMap<String, crate::state::BluetoothOnly> = state
        .devices
        .iter()
        .filter(|d| !d.is_pc() && !d.is_iphone())
        .map(|d| (d.id.to_string(), d.bluetooth_only))
        .collect();
    serde_json::to_string(&phones).unwrap_or_default()
}

/// Shows `status` in Settings, and logs it when it changed.
pub fn report(status: LinkStatus) {
    let mut changed = false;
    core_host::host().hub.update(|s| {
        if s.bluetooth_link == Some(status) {
            return Changes::NONE;
        }
        s.bluetooth_link = Some(status);
        changed = true;
        Changes::STATUS
    });
    if changed {
        tracing::info!(state = status.as_str(), "Bluetooth link");
    }
}

/// The switch was turned on, or Settings' "Turn on Bluetooth": turns this
/// PC's Bluetooth on when it's off, then looks again.
pub fn turn_on() {
    let spawned = std::thread::Builder::new().name("bt-link-on".into()).spawn(|| {
        if crate::platform::radios::read().1 == Some(false) {
            tracing::info!("turning Bluetooth on for the Bluetooth link");
            if let Err(e) = crate::platform::radios::set(None, Some(true)) {
                tracing::warn!(error = %e, "couldn't turn Bluetooth on");
            }
        }
        poke();
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "couldn't turn Bluetooth on");
    }
}

/// Settings' "Pair over Bluetooth": opens the system's Bluetooth settings,
/// where the phone is added. Apps can't start pairing with a phone that
/// hasn't been found yet, and the system shows the code to compare.
pub fn pair() {
    tracing::info!("opening Bluetooth settings to pair a phone");
    crate::calls::open_bluetooth_settings();
    poke();
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_SET: Facts = Facts {
        enabled: true,
        radio_on: Some(true),
        paired_phones: 1,
        connected: false,
        phone_offline: true,
    };

    #[test]
    fn the_status_says_whats_missing_first() {
        assert_eq!(status_of(&Facts { enabled: false, ..ALL_SET }), LinkStatus::Off);
        assert_eq!(status_of(&Facts { radio_on: None, paired_phones: 0, ..ALL_SET }), LinkStatus::NoAdapter);
        assert_eq!(
            status_of(&Facts { radio_on: Some(false), paired_phones: 0, ..ALL_SET }),
            LinkStatus::BluetoothOff
        );
        assert_eq!(status_of(&Facts { paired_phones: 0, ..ALL_SET }), LinkStatus::NotPaired);
        assert_eq!(status_of(&ALL_SET), LinkStatus::Waiting);
        assert_eq!(status_of(&Facts { phone_offline: false, ..ALL_SET }), LinkStatus::Ready);
    }

    #[test]
    fn a_phone_on_the_link_is_connected_whatever_else_was_read() {
        let on_link = Facts { connected: true, phone_offline: false, ..ALL_SET };
        assert_eq!(status_of(&on_link), LinkStatus::Connected);
        assert_eq!(status_of(&Facts { radio_on: None, paired_phones: 0, ..on_link }), LinkStatus::Connected);
        assert_eq!(status_of(&Facts { enabled: false, ..on_link }), LinkStatus::Off);
    }

    #[test]
    fn a_radio_the_system_doesnt_report_still_tries_paired_phones() {
        assert_eq!(status_of(&Facts { radio_on: None, ..ALL_SET }), LinkStatus::Waiting);
    }

    #[test]
    fn the_words_are_distinct() {
        let all = [
            LinkStatus::Off,
            LinkStatus::NoAdapter,
            LinkStatus::BluetoothOff,
            LinkStatus::NotPaired,
            LinkStatus::Ready,
            LinkStatus::Waiting,
            LinkStatus::Connected,
        ];
        let words: std::collections::HashSet<_> = all.iter().map(|s| s.as_str()).collect();
        assert_eq!(words.len(), all.len());
    }

    #[test]
    fn a_phone_is_only_reached_this_way_where_the_link_works() {
        let works = [LinkStatus::Ready, LinkStatus::Waiting, LinkStatus::Connected];
        let missing =
            [LinkStatus::Off, LinkStatus::NoAdapter, LinkStatus::BluetoothOff, LinkStatus::NotPaired];
        assert!(works.iter().all(|s| s.works()) && !missing.iter().any(|s| s.works()));
    }

    #[test]
    fn retries_start_within_seconds_and_level_off() {
        let mut backoff = Backoff::default();
        let waits: Vec<u64> = (0..10).map(|_| backoff.failed().as_secs()).collect();
        assert_eq!(waits, vec![3, 5, 10, 20, 30, 60, 120, 300, 300, 300]);
        backoff.reset();
        assert_eq!(backoff.failed(), Duration::from_secs(3));
    }

    #[test]
    fn a_phone_that_goes_missing_is_tried_at_once_then_after_the_waits() {
        let start = Instant::now();
        let mut pacer = Pacer::default();
        assert!(!pacer.should_try(start, LinkStatus::Connected, false));
        // The link dropped: try on this tick.
        assert!(pacer.should_try(start, LinkStatus::Waiting, false));
        assert_eq!(pacer.tried(start, false), Some(Duration::from_secs(3)));
        assert!(!pacer.should_try(start + Duration::from_secs(2), LinkStatus::Waiting, false));
        let second = start + Duration::from_secs(3);
        assert!(pacer.should_try(second, LinkStatus::Waiting, false));
        assert_eq!(pacer.tried(second, false), Some(Duration::from_secs(5)));
        // Settings asked: at once, whatever the wait.
        assert!(pacer.should_try(second + Duration::from_secs(1), LinkStatus::Waiting, true));
    }

    #[test]
    fn bluetooth_coming_back_on_starts_the_waits_over() {
        let start = Instant::now();
        let mut pacer = Pacer::default();
        pacer.looked(start, Some(true));
        for _ in 0..6 {
            assert!(pacer.should_try(start, LinkStatus::Waiting, true));
            pacer.tried(start, false);
        }
        assert!(!pacer.should_try(start + Duration::from_secs(10), LinkStatus::Waiting, false));
        // Off, then on: the radio is read on every tick while it's off.
        pacer.looked(start, Some(false));
        assert!(!pacer.should_try(start, LinkStatus::BluetoothOff, false));
        assert!(pacer.should_look(start + LOOK_EVERY, false, true));
        pacer.looked(start + LOOK_EVERY, Some(true));
        assert!(pacer.should_try(start + LOOK_EVERY, LinkStatus::Waiting, false));
        assert_eq!(pacer.tried(start + LOOK_EVERY, false), Some(Duration::from_secs(3)));
    }

    #[test]
    fn the_radio_is_read_before_a_try_and_now_and_then_otherwise() {
        let start = Instant::now();
        let mut pacer = Pacer::default();
        assert!(pacer.should_look(start, false, false), "the first tick reads it");
        pacer.looked(start, Some(true));
        assert!(!pacer.should_try(start, LinkStatus::Ready, false));
        assert!(!pacer.should_look(start + LOOK_EVERY, false, false));
        assert!(pacer.should_look(start + LOOK_EVERY, true, false), "a poke reads it");
        assert!(pacer.should_look(start + LOOK_EVERY, false, true), "a try is due");
        assert!(pacer.should_look(start + RECHECK_EVERY, false, false));
    }

    #[test]
    fn a_link_resets_the_waits() {
        let start = Instant::now();
        let mut pacer = Pacer::default();
        assert!(pacer.should_try(start, LinkStatus::Waiting, false));
        pacer.tried(start, false);
        assert_eq!(pacer.tried(start, true), None);
        assert!(pacer.should_try(start, LinkStatus::Waiting, false));
        assert_eq!(pacer.tried(start, false), Some(Duration::from_secs(3)));
    }

    #[test]
    fn turning_off_forgets_everything() {
        let start = Instant::now();
        let mut pacer = Pacer::default();
        pacer.looked(start, Some(false));
        pacer.off();
        assert_eq!(pacer.radio(), None);
        assert!(pacer.should_look(start, false, false));
    }

    #[test]
    fn a_poke_wakes_the_sleep() {
        let waiter = std::thread::spawn(|| {
            let started = Instant::now();
            let poked = sleep(Duration::from_secs(30));
            (poked, started.elapsed())
        });
        // Pokes until the sleeper has taken one: it may not be waiting yet.
        while !waiter.is_finished() {
            poke();
            std::thread::sleep(Duration::from_millis(20));
        }
        let (poked, took) = waiter.join().unwrap();
        assert!(poked);
        assert!(took < Duration::from_secs(10));
    }
}
