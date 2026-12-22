// SPDX-License-Identifier: MPL-2.0
//! How much a connection keeps on its way to the other device.
//!
//! A connection between a phone and a PC lives for hours, carries next to
//! nothing most of the time, and then a file. The usual loss-based
//! controllers do badly at that: a single packet lost while it's quiet
//! leaves the window tiny, and it grows back by about one packet a round trip,
//! so the next file takes many seconds to get up to speed. Every loss during a
//! transfer costs seconds the same way, and Wi-Fi always loses some.
//!
//! [`Steady`] goes by the round trip as well, much as TCP-Illinois does
//! (Liu, Başar and Srikant, 2006). While packets barely wait anywhere there is
//! room, so the window grows by an eighth each round trip and a loss takes an eighth
//! off it. The longer they wait, the less it grows and the more a loss takes, until
//! it grows by a thirty-second and a loss takes half. Growing slower still, it would
//! give way to another device's download until little was left.
//!
//! That's for the network at home. Where even the shortest round trip is long (a
//! relay, mobile data), the way is shared with others, and it does as NewReno does
//! (RFC 9002): one packet more each round trip, and half on a loss.

use std::{
    any::Any,
    sync::Arc,
    time::{Duration, Instant},
};

use noq_proto::{
    RttEstimator,
    congestion::{Controller, ControllerFactory, ControllerMetrics},
};

/// Packets waiting this long, above the shortest round trip, count as a full queue:
/// less slows files on a weak signal, more delays everything else there.
const FULL_AT: Duration = Duration::from_millis(20);
/// The most the window grows in a round trip, and shrinks on a loss, while nothing
/// waits: one part in this many.
const STEP: u64 = 8;
/// The least it grows in a round trip, however long packets wait: one part in this many.
const LEAST_STEP: u64 = 32;
/// A shortest round trip longer than this isn't the home network.
const NEAR: Duration = Duration::from_millis(20);
/// The shortest round trip is the shortest of the last one to two of these: a device
/// that moved to another access point isn't measured by the old one for long.
const BASE_FOR: Duration = Duration::from_secs(300);
/// What may be sent before anything is known (RFC 9002, 7.2).
const INITIAL_WINDOW: u64 = 14720;

/// Unfinished: settings of the short-queue rule, read from the environment to try values.
fn knob(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

#[derive(Debug, Clone, Copy)]
struct Window {
    bytes: u64,
    /// Doubles each round trip below this.
    slow_start_until: u64,
}

/// The shortest round trip lately.
#[derive(Debug, Clone, Copy)]
struct Base {
    since: Instant,
    now: Duration,
    before: Duration,
}

impl Base {
    fn update(&mut self, now: Instant, rtt: Duration) {
        if now.saturating_duration_since(self.since) >= BASE_FOR {
            *self = Base { since: now, now: rtt, before: self.now };
        }
        self.now = self.now.min(rtt);
    }

    fn get(&self) -> Duration {
        self.now.min(self.before)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Steady {
    window: Window,
    /// To go back to, if the last loss turns out not to be one.
    before_loss: Option<Window>,
    mtu: u64,
    /// Losses of packets sent before this belong to one already answered.
    recovery_start: Option<Instant>,
    /// Growth not yet added to the window, in bytes times the window.
    grown: u128,
    base: Base,
    /// How full the queue is: 0 when nothing waits, 1 at [`FULL_AT`] and more.
    full: f64,
    waiting: Duration,
    longest: Duration,
    /// Lost since the last cut, the window before it and the wait then.
    lost: u64,
    peak: u64,
    waited: Duration,
    judged: bool,
    slow_until: u64,
    k: [u64; 4],
    /// KB: the least window, and up to where waiting isn't its doing.
    small: [u64; 2],
}

impl Steady {
    fn new(now: Instant, mtu: u16) -> Steady {
        Steady {
            window: Window { bytes: INITIAL_WINDOW, slow_start_until: u64::MAX },
            before_loss: None,
            mtu: mtu.into(),
            recovery_start: None,
            grown: 0,
            base: Base { since: now, now: Duration::MAX, before: Duration::MAX },
            full: 0.0,
            waiting: Duration::ZERO,
            longest: Duration::ZERO,
            lost: 0,
            peak: 0,
            waited: Duration::ZERO,
            judged: true,
            slow_until: 0,
            // Lost, per mille of a window; the wait, percent of the longest; what's kept, percent;
            // slow until this percent of the peak.
            k: [knob("S_OVER", 0), knob("S_WAIT", 50), knob("S_KEEP", 60), knob("S_PAST", 125)],
            small: [knob("S_LEAST", 0), knob("S_SMALL", 0)],
        }
    }

    fn least(&self) -> u64 {
        if self.near() { (self.small[0] << 10).max(2 * self.mtu) } else { 2 * self.mtu }
    }

    /// Whether the other device is on this network, by the round trip.
    fn near(&self) -> bool {
        self.base.get() <= NEAR
    }

    /// `bytes`, sent at `sent`, arrived; the round trip is `rtt` now.
    fn arrived(&mut self, now: Instant, sent: Instant, bytes: u64, app_limited: bool, rtt: Duration) {
        self.base.update(now, rtt);
        let waiting = rtt.saturating_sub(self.base.get());
        self.waiting = waiting;
        self.longest = self.longest.max(waiting);
        self.full = (waiting.as_secs_f64() / FULL_AT.as_secs_f64()).min(1.0);
        if self.near() {
            self.window.bytes = self.window.bytes.max(self.least());
            if self.window.bytes <= self.small[1] << 10 {
                self.full = 0.0;
            }
        }
        if app_limited || self.recovery_start.is_some_and(|start| sent <= start) {
            return;
        }
        let [over, wait, keep, past] = self.k;
        if !self.judged {
            self.judged = true;
            if over > 0
                && self.near()
                && self.lost * 1000 >= self.peak * over
                && self.waited * 100 >= self.longest * wait as u32
            {
                self.window.bytes = self.window.bytes.min(self.peak * keep / 100).max(self.least());
                self.window.slow_start_until = self.window.bytes;
                self.slow_until = self.peak * past / 100;
            }
        }
        if self.window.bytes < self.window.slow_start_until {
            if self.full < 1.0 || !self.near() {
                self.window.bytes += bytes;
                return;
            }
            // Fast enough: the queue is filling, and nothing has to be lost to know.
            self.window.slow_start_until = self.window.bytes;
        }
        let each_round = if self.near() {
            let by_room = (self.window.bytes / STEP) as f64 * (1.0 - self.full);
            let by_room = if self.window.bytes < self.slow_until { 0.0 } else { by_room };
            (by_room as u64).max(self.window.bytes / LEAST_STEP).max(self.mtu)
        } else {
            self.mtu
        };
        self.grown += u128::from(bytes) * u128::from(each_round);
        let whole = self.grown / u128::from(self.window.bytes);
        self.grown -= whole * u128::from(self.window.bytes);
        self.window.bytes += whole as u64;
    }
}

impl Controller for Steady {
    fn on_ack(
        &mut self,
        now: Instant,
        sent: Instant,
        bytes: u64,
        _pn: u64,
        app_limited: bool,
        rtt: &RttEstimator,
    ) {
        self.arrived(now, sent, bytes, app_limited, rtt.get());
    }

    fn on_congestion_event(
        &mut self,
        now: Instant,
        sent: Instant,
        is_persistent_congestion: bool,
        is_ecn: bool,
        lost_bytes: u64,
        _largest_lost_pn: u64,
    ) {
        if self.recovery_start.is_some_and(|start| sent <= start) {
            self.lost += lost_bytes;
            return;
        }
        (self.lost, self.peak, self.waited, self.judged) =
            (lost_bytes, self.window.bytes, self.waiting, false);
        self.before_loss = (!is_ecn).then_some(self.window);
        self.recovery_start = Some(now);
        self.grown = 0;
        let least_cut = 1.0 / STEP as f64;
        let cut = if self.near() { least_cut + (0.5 - least_cut) * self.full } else { 0.5 };
        self.window.bytes = ((self.window.bytes as f64 * (1.0 - cut)) as u64).max(self.least());
        self.window.slow_start_until = self.window.bytes;
        if is_persistent_congestion {
            self.window.bytes = self.least();
        }
    }

    fn on_spurious_congestion_event(&mut self) {
        if let Some(before) = self.before_loss.take()
            && self.window.bytes < before.bytes
        {
            self.window = before;
        }
    }

    fn on_mtu_update(&mut self, new_mtu: u16) {
        self.mtu = new_mtu.into();
        self.window.bytes = self.window.bytes.max(self.least());
    }

    fn window(&self) -> u64 {
        self.window.bytes
    }

    fn metrics(&self) -> ControllerMetrics {
        let mut metrics = ControllerMetrics::default();
        metrics.congestion_window = self.window.bytes;
        metrics.ssthresh = Some(self.window.slow_start_until);
        metrics
    }

    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(self.clone())
    }

    fn initial_window(&self) -> u64 {
        INITIAL_WINDOW
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
}

#[derive(Debug)]
pub(crate) struct SteadyConfig;

impl ControllerFactory for SteadyConfig {
    fn build(self: Arc<Self>, now: Instant, current_mtu: u16) -> Box<dyn Controller> {
        Box::new(Steady::new(now, current_mtu))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MTU: u64 = 1452;

    /// A connection in software: whole windows, one per round trip.
    struct Link {
        now: Instant,
        steady: Steady,
    }

    impl Link {
        fn new() -> Link {
            let now = Instant::now();
            Link { now, steady: Steady::new(now, MTU as u16) }
        }

        /// A full window that took `ms` to be acknowledged.
        fn round(&mut self, ms: u64) {
            let sent = self.now;
            self.now += Duration::from_millis(ms);
            let mut left = self.steady.window();
            while left > 0 {
                let bytes = left.min(MTU);
                self.steady.arrived(self.now, sent, bytes, false, Duration::from_millis(ms));
                left -= bytes;
            }
        }

        fn lose(&mut self, persistent: bool) {
            let sent = self.now;
            self.now += Duration::from_millis(1);
            self.steady.on_congestion_event(self.now, sent, persistent, false, MTU, 0);
        }

        /// Round trips of `ms` until the window reaches `bytes`.
        fn rounds_to(&mut self, bytes: u64, ms: u64) -> u32 {
            let mut rounds = 0;
            while self.steady.window() < bytes {
                self.round(ms);
                rounds += 1;
                assert!(rounds < 10_000, "stuck at {}", self.steady.window());
            }
            rounds
        }
    }

    /// The bug this is for: NewReno takes over 600 round trips here.
    #[test]
    fn a_loss_while_quiet_does_not_slow_the_next_file() {
        let mut link = Link::new();
        link.round(5);
        link.lose(false);
        assert!(link.steady.window() < 40_000);
        let rounds = link.rounds_to(1_000_000, 5);
        assert!(rounds < 60, "{rounds} round trips to 1 MB");
    }

    #[test]
    fn a_loss_costs_little_while_nothing_waits_and_half_when_the_queue_is_full() {
        let mut link = Link::new();
        link.rounds_to(1_000_000, 5);
        let before = link.steady.window();
        link.lose(false);
        assert_eq!(link.steady.window(), before / 8 * 7 + before % 8 * 7 / 8);

        link.round(25);
        let before = link.steady.window();
        link.lose(false);
        assert_eq!(link.steady.window(), before / 2);
    }

    #[test]
    fn losses_of_one_round_trip_count_once() {
        let mut link = Link::new();
        link.rounds_to(1_000_000, 5);
        let sent = link.now;
        link.lose(false);
        let after = link.steady.window();
        link.steady.on_congestion_event(link.now, sent, false, false, MTU, 1);
        assert_eq!(link.steady.window(), after);
    }

    #[test]
    fn a_filling_queue_ends_the_doubling_and_slows_growth() {
        let mut link = Link::new();
        link.rounds_to(500_000, 5);
        link.round(30);
        let before = link.steady.window();
        link.round(30);
        let grown = link.steady.window() - before;
        assert!((before / 33..=before / 30).contains(&grown), "grew {grown} of {before}");
        // And the doubling doesn't come back once there's room again.
        let before = link.steady.window();
        link.round(5);
        assert!(link.steady.window() <= before + before / 8 + MTU);
    }

    #[test]
    fn a_loss_that_was_not_one_is_undone() {
        let mut link = Link::new();
        link.rounds_to(1_000_000, 5);
        let before = link.steady.window();
        link.lose(false);
        link.steady.on_spurious_congestion_event();
        assert_eq!(link.steady.window(), before);
        // Once only.
        link.lose(false);
        link.steady.on_spurious_congestion_event();
        link.steady.on_spurious_congestion_event();
        assert_eq!(link.steady.window(), before);
    }

    #[test]
    fn a_dead_network_starts_over_from_two_packets_and_comes_back_quickly() {
        let mut link = Link::new();
        link.rounds_to(1_000_000, 5);
        link.lose(true);
        assert_eq!(link.steady.window(), 2 * MTU);
        assert!(link.rounds_to(800_000, 5) < 12);
    }

    #[test]
    fn nothing_grows_while_there_is_little_to_send() {
        let mut link = Link::new();
        let before = link.steady.window();
        for _ in 0..100 {
            let sent = link.now;
            link.now += Duration::from_millis(5);
            link.steady.arrived(link.now, sent, 100, true, Duration::from_millis(5));
        }
        assert_eq!(link.steady.window(), before);
    }

    /// Another access point, or a phone that saves power, has a longer round trip
    /// that isn't a queue.
    #[test]
    fn a_shortest_round_trip_of_long_ago_is_forgotten() {
        let mut link = Link::new();
        link.round(2);
        link.round(17);
        assert_eq!(link.steady.full, 0.75);
        for _ in 0..3 {
            link.now += BASE_FOR;
            link.round(17);
        }
        assert_eq!(link.steady.full, 0.0);
    }

    /// Over a relay or mobile data: what others there have always got from this app.
    #[test]
    fn a_far_device_gets_what_newreno_does() {
        let mut link = Link::new();
        link.rounds_to(500_000, 60);
        // A long wait doesn't end the doubling, a loss does.
        let before = link.steady.window();
        link.round(120);
        assert!(link.steady.window() >= before * 2);
        let before = link.steady.window();
        link.lose(false);
        assert_eq!(link.steady.window(), before / 2);
        link.round(60);
        let before = link.steady.window();
        link.round(60);
        let grown = link.steady.window() - before;
        assert!((MTU - 2..=MTU + 2).contains(&grown), "grew {grown}");
    }
}
