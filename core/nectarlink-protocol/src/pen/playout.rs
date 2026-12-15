// SPDX-License-Identifier: MPL-2.0
//! Playing a phone's pen samples back at the pace the pen moved.
//!
//! Wi-Fi delivers packets in bursts: nothing for 10 ms, then several at
//! once. Written out as they arrive, a stroke's samples would bunch the same
//! way, so the cursor would stutter and any brush that reads the pen's speed
//! would see it jump. [`PenPlayout`] schedules each sample instead at the
//! moment the phone measured it ([`PenSample::time_us`]), on the PC's clock,
//! shifted by one delay: the quickest the network has carried a sample lately,
//! plus enough to cover how much later most samples come. The stroke on the
//! PC is then the stroke on the phone, later by that delay, with the same
//! spacing.
//!
//! The delay follows the network. Within a stroke it changes only gradually,
//! stretching or squeezing the pen's time by a few percent at most; while the
//! pen pauses it moves straight to where it should be. A sample that comes
//! after its time anyway goes out at once, in order.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use super::PenSample;

/// Jitter is measured over the samples of this much of the pen's time, so
/// the delay tracks the network as it is now, and the two clocks' drift.
const WINDOW_US: u64 = 2_000_000;
/// The share of samples, in thousandths, that the delay leaves time for; the
/// rest are late and go out as they come.
const COVERED_PER_MILLE: usize = 990;
/// Added to the jitter measured, for the PC's own wake-up and write.
const HEADROOM_US: i64 = 1_000;
/// The least delay past the quickest samples have come.
pub const MIN_DELAY: Duration = Duration::from_millis(2);
/// The most: a network slower than this gives late samples rather than a
/// pen that trails far behind.
pub const MAX_DELAY: Duration = Duration::from_millis(30);
/// How fast the delay may grow within a stroke, as microseconds per
/// microsecond of the pen's time: a quarter slower for a moment, rather than
/// samples coming late.
const GROW_PER_US: f64 = 0.25;
/// How fast it may shrink within a stroke: the pen's time sped up by 5%,
/// too little to see or to change a brush.
const SHRINK_PER_US: f64 = 0.05;
/// A pause between samples this long (the pen held still, or away) lets the
/// delay move straight to where it should be.
const PAUSE_US: u64 = 40_000;
/// A sample this far from where the clocks put it means the phone's clock
/// started over (the phone or its app restarted): the clocks are matched
/// again.
const CLOCK_JUMP_US: u64 = 10_000_000;
/// A sample timed this little before the one ahead of it (a clock read in
/// coarser steps) counts as measured with it; further back, the phone's clock
/// started over.
const STEP_BACK_US: u64 = 100_000;
/// The most samples the jitter is measured over, whatever the window's time
/// holds: 2 s of a fast pen is about 1000, and a phone sending far more
/// mustn't make each sample cost more.
const MAX_TRANSITS: usize = 2_048;

/// A sample, and when it should reach the PC's pen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scheduled {
    pub sample: PenSample,
    pub due: Instant,
}

/// The phone's clock matched to the PC's: the first sample, and when it came.
#[derive(Debug, Clone, Copy)]
struct Clocks {
    time_us: u64,
    arrived: Instant,
}

/// How a sample travelled: when it came, less when it was measured, both
/// counted from [`Clocks`]. Constant for a steady network; its spread is the
/// jitter.
#[derive(Debug, Clone, Copy)]
struct Transit {
    time_us: u64,
    transit_us: i64,
}

/// The samples of one phone's pen, each scheduled at the pace it was
/// measured. Push them as they arrive, oldest first ([`PenPlayout::push`]),
/// and write each when it's due ([`PenPlayout::pop_due`]).
#[derive(Debug, Default)]
pub struct PenPlayout {
    clocks: Option<Clocks>,
    transits: VecDeque<Transit>,
    /// Reused to find the jitter quantile without allocating.
    scratch: Vec<i64>,
    /// When samples are played: their time plus this, from [`Clocks`].
    offset_us: i64,
    newest_time_us: Option<u64>,
    newest_due: Option<Instant>,
    queue: VecDeque<Scheduled>,
}

impl PenPlayout {
    /// Schedules `sample`, which reached the PC at `arrived`. Samples come in
    /// the order the phone measured them.
    pub fn push(&mut self, sample: PenSample, arrived: Instant) {
        let stepped_back_us = self.newest_time_us.map_or(0, |newest| newest.saturating_sub(sample.time_us));
        if stepped_back_us > STEP_BACK_US {
            self.clocks = None;
            self.newest_time_us = None;
        }
        let time_us = self.newest_time_us.map_or(sample.time_us, |newest| sample.time_us.max(newest));
        let transit_us = match self.transit_us(time_us, arrived) {
            Some(transit_us) => transit_us,
            None => {
                self.match_clocks(time_us, arrived);
                0
            }
        };
        self.transits.push_back(Transit { time_us, transit_us });
        // Saturating: a sample's time is the phone's to choose, up to `u64::MAX`.
        while self.transits.front().is_some_and(|oldest| time_us.saturating_sub(oldest.time_us) > WINDOW_US)
            || self.transits.len() > MAX_TRANSITS
        {
            self.transits.pop_front();
        }

        let target_us = self.target_offset_us();
        self.offset_us = match self.newest_time_us {
            Some(newest) if time_us - newest < PAUSE_US => {
                let elapsed_us = (time_us - newest) as f64;
                let change_us = ((target_us - self.offset_us) as f64)
                    .clamp(-elapsed_us * SHRINK_PER_US, elapsed_us * GROW_PER_US);
                self.offset_us + change_us.round() as i64
            }
            _ => target_us,
        };
        self.newest_time_us = Some(time_us);

        let clocks = self.clocks.expect("matched above");
        let due_after_us = (time_us.wrapping_sub(clocks.time_us) as i64).saturating_add(self.offset_us);
        // Never held past the most delay, whatever the phone's times say (a
        // clock running fast would otherwise put samples ever further ahead).
        let latest_due = arrived + MAX_DELAY + Duration::from_micros(HEADROOM_US.unsigned_abs());
        let due = shifted(clocks.arrived, due_after_us).min(latest_due);
        // Never before the sample ahead of it, whatever the delay did.
        let due = self.newest_due.map_or(due, |newest| due.max(newest));
        self.newest_due = Some(due);
        self.queue.push_back(Scheduled { sample, due });
    }

    /// When the next sample is due, if one waits.
    pub fn next_due(&self) -> Option<Instant> {
        self.queue.front().map(|next| next.due)
    }

    /// The next sample if it's due by `now`.
    pub fn pop_due(&mut self, now: Instant) -> Option<Scheduled> {
        if self.next_due()? > now {
            return None;
        }
        self.queue.pop_front()
    }

    /// Whether no sample waits.
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// Drops the samples waiting (the pen was lost), keeping what it learnt
    /// of the network and clocks.
    pub fn clear(&mut self) {
        self.queue.clear();
    }

    /// How much later than the quickest samples have come this one is
    /// played: the cost of evening out the network's jitter.
    pub fn delay(&self) -> Duration {
        let quickest_us = self.transits.iter().map(|t| t.transit_us).min().unwrap_or(self.offset_us);
        Duration::from_micros((self.offset_us - quickest_us).max(0) as u64)
    }

    /// How a sample measured at `time_us` and come at `arrived` travelled,
    /// or None when the clocks aren't matched (the first sample, or the
    /// phone's clock jumped).
    fn transit_us(&self, time_us: u64, arrived: Instant) -> Option<i64> {
        let clocks = self.clocks?;
        let since_arrived_us = micros(arrived.saturating_duration_since(clocks.arrived));
        // Signed: a clock that started over is behind where the clocks were matched.
        let since_measured_us = time_us.wrapping_sub(clocks.time_us) as i64;
        let transit_us = since_arrived_us.saturating_sub(since_measured_us);
        let quickest_us = self.transits.iter().map(|t| t.transit_us).min().unwrap_or(transit_us);
        (transit_us.saturating_sub(quickest_us).unsigned_abs() < CLOCK_JUMP_US).then_some(transit_us)
    }

    fn match_clocks(&mut self, time_us: u64, arrived: Instant) {
        self.clocks = Some(Clocks { time_us, arrived });
        self.transits.clear();
        self.newest_time_us = None;
    }

    /// Where the offset should be: the quickest transit lately, plus the
    /// jitter most samples have had over it, within the delay's bounds.
    fn target_offset_us(&mut self) -> i64 {
        self.scratch.clear();
        self.scratch.extend(self.transits.iter().map(|t| t.transit_us));
        let quickest_us = self.scratch.iter().copied().min().unwrap_or(0);
        let covered_index = (self.scratch.len() - 1) * COVERED_PER_MILLE / 1000;
        let (_, &mut covered_us, _) = self.scratch.select_nth_unstable(covered_index);
        let delay_us = (covered_us - quickest_us + HEADROOM_US).clamp(micros(MIN_DELAY), micros(MAX_DELAY));
        quickest_us + delay_us
    }
}

fn micros(duration: Duration) -> i64 {
    i64::try_from(duration.as_micros()).unwrap_or(i64::MAX)
}

fn shifted(instant: Instant, by_us: i64) -> Instant {
    let by = Duration::from_micros(by_us.unsigned_abs());
    if by_us >= 0 {
        instant.checked_add(by).unwrap_or(instant)
    } else {
        instant.checked_sub(by).unwrap_or(instant)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pen::{PenContact, PenTool};

    /// The S Pen's report rate on recent Galaxy tablets and phones.
    const PEN_INTERVAL_US: u64 = 4_167;
    /// The quickest the network carries a sample.
    const BASE_LATENCY_US: u64 = 4_000;
    /// The start of a stroke, before the delay has measured the network.
    const SETTLING_US: u64 = 500_000;
    /// How far apart two written samples may be from the pen's own spacing
    /// and still count as the pen's pace.
    const PACE_TOLERANCE_US: i64 = 250;

    fn sample(time_us: u64) -> PenSample {
        PenSample {
            x: (time_us % 1_000_000) as f32 / 1_000_000.0,
            y: 0.5,
            contact: PenContact::Touch,
            tool: PenTool::Pen,
            pressure: 0.5,
            tilt_x: 0.0,
            tilt_y: 0.0,
            buttons: 0,
            time_us,
        }
    }

    /// A small seeded generator, so every run sees the same network.
    struct Lcg(u64);

    impl Lcg {
        fn next_unit(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// When each sample of a stroke measured every [`PEN_INTERVAL_US`]
    /// reaches the PC over Wi-Fi: most within a millisecond of the quickest,
    /// some held back up to `burst_us` (power saving, airtime), never
    /// overtaking the one before.
    fn wifi_arrivals(count: usize, burst_us: u64, seed: u64) -> Vec<(u64, u64)> {
        let mut random = Lcg(seed);
        let mut previous_arrival_us = 0;
        (0..count as u64)
            .map(|i| {
                let time_us = 10_000_000 + i * PEN_INTERVAL_US;
                let held_us =
                    if random.next_unit() < 0.3 { random.next_unit() * burst_us as f64 } else { 0.0 };
                let noise_us = random.next_unit() * 1_000.0;
                let arrival_us =
                    (time_us + BASE_LATENCY_US + (held_us + noise_us) as u64).max(previous_arrival_us);
                previous_arrival_us = arrival_us;
                (time_us, arrival_us)
            })
            .collect()
    }

    /// When each sample is written by a PC that writes it as soon as it's
    /// due, or as it comes when it's late: `(time_us, written_us)`.
    fn played(arrivals: &[(u64, u64)]) -> Vec<(u64, u64)> {
        let start = Instant::now();
        let at = |us: u64| start + Duration::from_micros(us);
        let mut playout = PenPlayout::default();
        for &(time_us, arrival_us) in arrivals {
            playout.push(sample(time_us), at(arrival_us));
        }
        let end = at(arrivals.last().map_or(0, |&(_, arrival_us)| arrival_us)) + MAX_DELAY * 4;
        arrivals
            .iter()
            .map(|&(time_us, arrival_us)| {
                let next = playout.pop_due(end).expect("every sample is due by the end");
                assert_eq!(next.sample.time_us, time_us, "in the order measured");
                let written = next.due.max(at(arrival_us));
                (time_us, micros(written.duration_since(start)) as u64)
            })
            .collect()
    }

    /// Writing each sample the moment it arrives, as without a playout.
    fn as_arrived(arrivals: &[(u64, u64)]) -> Vec<(u64, u64)> {
        arrivals.to_vec()
    }

    /// How a stroke's samples were written once the delay has settled.
    #[derive(Debug)]
    struct Pace {
        /// The share of samples written the pen's spacing (within
        /// [`PACE_TOLERANCE_US`]) after the one before.
        on_pace: f64,
        /// The 99th percentile gap from the pen's spacing, in microseconds.
        p99_error_us: i64,
        /// How long after the quickest possible the samples were written, on
        /// average, in microseconds.
        mean_latency_us: f64,
        /// The longest, in microseconds.
        max_latency_us: u64,
    }

    fn pace(written: &[(u64, u64)]) -> Pace {
        let first_us = written[0].0;
        let settled: Vec<(u64, u64)> =
            written.iter().copied().filter(|&(time_us, _)| time_us - first_us >= SETTLING_US).collect();
        let mut errors: Vec<i64> = settled
            .windows(2)
            .map(|pair| {
                let measured_us = (pair[1].0 - pair[0].0) as i64;
                let written_us = pair[1].1 as i64 - pair[0].1 as i64;
                (written_us - measured_us).abs()
            })
            .collect();
        errors.sort_unstable();
        let on_pace = errors.iter().filter(|&&e| e <= PACE_TOLERANCE_US).count() as f64 / errors.len() as f64;
        let latencies: Vec<u64> =
            settled.iter().map(|&(time_us, written_us)| written_us - time_us - BASE_LATENCY_US).collect();
        Pace {
            on_pace,
            p99_error_us: errors[(errors.len() - 1) * 99 / 100],
            mean_latency_us: latencies.iter().sum::<u64>() as f64 / latencies.len() as f64,
            max_latency_us: latencies.iter().copied().max().unwrap_or(0),
        }
    }

    #[test]
    fn a_stroke_over_bursty_wifi_keeps_the_pens_pace() {
        // Ten seconds of drawing; 30% of samples held back up to 12 ms.
        let arrivals = wifi_arrivals(2_400, 12_000, 7);
        let paced = pace(&played(&arrivals));
        let raw = pace(&as_arrived(&arrivals));
        println!("as arrived: {raw:?}\nplayed out: {paced:?}");

        assert!(paced.on_pace >= 0.97, "{paced:?}");
        assert!(paced.p99_error_us <= 1_100, "{paced:?}");
        assert!(raw.on_pace < 0.5, "the network alone would stutter: {raw:?}");
        // Evening it out costs no more than the jitter it covers.
        assert!(paced.max_latency_us <= 12_000 + 1_000 + HEADROOM_US as u64, "{paced:?}");
    }

    #[test]
    fn a_steady_network_costs_almost_nothing() {
        let arrivals = wifi_arrivals(1_200, 0, 11);
        let paced = pace(&played(&arrivals));
        println!("played out: {paced:?}");
        assert!(paced.on_pace >= 0.99, "{paced:?}");
        assert!(paced.mean_latency_us <= micros(MIN_DELAY) as f64 + 500.0, "{paced:?}");
    }

    #[test]
    fn a_network_slower_than_the_cap_gives_late_samples_not_a_trailing_pen() {
        let arrivals = wifi_arrivals(1_200, 200_000, 3);
        let written = played(&arrivals);
        let latest_us = written
            .iter()
            .map(|&(time_us, written_us)| written_us - time_us - BASE_LATENCY_US)
            .max()
            .unwrap();
        let held_most_us = arrivals
            .iter()
            .map(|&(time_us, arrival_us)| arrival_us - time_us - BASE_LATENCY_US)
            .max()
            .unwrap();
        // The pen is never held back past the cap beyond what the network itself did.
        assert!(
            latest_us <= held_most_us.max(micros(MAX_DELAY) as u64 + 1_000),
            "{latest_us} vs {held_most_us}"
        );
    }

    #[test]
    fn drifting_clocks_stay_matched() {
        // The phone's clock runs 200 ppm fast: 12 ms a minute.
        let start = Instant::now();
        let mut playout = PenPlayout::default();
        let minute_of_samples = 60_000_000 / PEN_INTERVAL_US;
        let mut last = None;
        for i in 0..minute_of_samples {
            let true_us = i * PEN_INTERVAL_US;
            let time_us = true_us + true_us / 5_000;
            let arrived = start + Duration::from_micros(true_us + BASE_LATENCY_US);
            playout.push(sample(time_us), arrived);
            last = Some((playout.pop_due(arrived + MAX_DELAY).unwrap(), arrived));
        }
        let (newest, arrived) = last.unwrap();
        let held = newest.due.saturating_duration_since(arrived);
        assert!(held <= MIN_DELAY + Duration::from_millis(1), "{held:?} behind after a minute");
        assert!(playout.delay() <= MIN_DELAY + Duration::from_millis(1), "{:?}", playout.delay());
    }

    #[test]
    fn a_pause_lets_the_delay_move_at_once() {
        let start = Instant::now();
        let at = |us: u64| start + Duration::from_micros(us);
        let mut playout = PenPlayout::default();
        // A jittery stroke grows the delay...
        for (time_us, arrival_us) in wifi_arrivals(480, 20_000, 5) {
            playout.push(sample(time_us), at(arrival_us));
        }
        while playout.pop_due(at(60_000_000)).is_some() {}
        let grown = playout.delay();
        assert!(grown > Duration::from_millis(10), "{grown:?}");
        // ...and after a pause a steady network brings it straight down.
        let resume_us = 30_000_000;
        for i in 0..600u64 {
            let time_us = resume_us + i * PEN_INTERVAL_US;
            playout.push(sample(time_us), at(time_us - 10_000_000 + BASE_LATENCY_US));
        }
        assert!(playout.delay() < grown);
    }

    #[test]
    fn a_restarted_phone_clock_is_matched_again() {
        let start = Instant::now();
        let mut playout = PenPlayout::default();
        playout.push(sample(50_000_000_000), start);
        assert_eq!(playout.pop_due(start + MAX_DELAY).map(|s| s.sample.time_us), Some(50_000_000_000));
        // The phone restarted: its clock is near 0 now.
        let later = start + Duration::from_millis(100);
        playout.push(sample(1_000), later);
        let next = playout.pop_due(later + MAX_DELAY).expect("played, not held for hours");
        assert!(next.due <= later + MAX_DELAY);
    }

    #[test]
    fn a_sample_timed_a_hair_early_keeps_its_place() {
        let start = Instant::now();
        let mut playout = PenPlayout::default();
        for i in 0..200u64 {
            playout.push(sample(i * PEN_INTERVAL_US), start + Duration::from_micros(i * PEN_INTERVAL_US));
        }
        let delay = playout.delay();
        // Timed in whole milliseconds, a little before the sample ahead of it.
        let newest_us = 199 * PEN_INTERVAL_US;
        let coarse_us = newest_us / 1_000 * 1_000;
        assert!(coarse_us < newest_us);
        playout.push(sample(coarse_us), start + Duration::from_micros(200 * PEN_INTERVAL_US));
        assert_eq!(playout.delay(), delay, "the clocks stay matched");
        let mut previous = None;
        while let Some(next) = playout.pop_due(start + Duration::from_secs(10)) {
            assert!(previous.is_none_or(|due| next.due >= due));
            previous = Some(next.due);
        }
    }

    #[test]
    fn late_samples_go_at_once_and_in_order() {
        let start = Instant::now();
        let mut playout = PenPlayout::default();
        for i in 0..100u64 {
            playout.push(sample(i * PEN_INTERVAL_US), start + Duration::from_micros(i * PEN_INTERVAL_US));
        }
        // Three samples held up together.
        let held_until = start + Duration::from_micros(103 * PEN_INTERVAL_US + 40_000);
        for i in 100..103u64 {
            playout.push(sample(i * PEN_INTERVAL_US), held_until);
        }
        let mut previous = None;
        while let Some(next) = playout.pop_due(held_until) {
            assert!(previous.is_none_or(|due| next.due >= due));
            previous = Some(next.due);
        }
        assert!(playout.is_empty(), "everything late is due by the time it comes");
    }

    #[test]
    fn a_phone_clock_running_fast_never_holds_samples_past_the_most_delay() {
        let start = Instant::now();
        let mut playout = PenPlayout::default();
        // Each sample claims 39 ms more of the pen's time, every 4 ms.
        let claimed_step_us = PAUSE_US - 1_000;
        let mut latest_hold = Duration::ZERO;
        for i in 0..2_000u64 {
            let arrived = start + Duration::from_micros(i * PEN_INTERVAL_US);
            playout.push(sample(i * claimed_step_us), arrived);
            let newest_due = playout.queue.back().expect("just pushed").due;
            latest_hold = latest_hold.max(newest_due.saturating_duration_since(arrived));
            while playout.pop_due(arrived).is_some() {}
        }
        assert!(latest_hold <= MAX_DELAY + Duration::from_micros(HEADROOM_US as u64), "{latest_hold:?}");
        assert!(playout.queue.len() < 16, "{} waiting", playout.queue.len());
    }

    #[test]
    fn a_flood_of_samples_keeps_the_jitter_window_bounded() {
        let start = Instant::now();
        let mut playout = PenPlayout::default();
        // Half a second of 10 000 samples a second: all inside the window.
        for i in 0..5_000u64 {
            playout.push(sample(i * 100), start + Duration::from_micros(i * 100));
        }
        assert_eq!(playout.transits.len(), MAX_TRANSITS);
    }

    #[test]
    fn any_time_the_phone_sends_is_scheduled() {
        let start = Instant::now();
        let mut playout = PenPlayout::default();
        let times = [u64::MAX, 0, 1 << 63, u64::MAX, 1, (1 << 63) - 1, u64::MAX - 1];
        for (index, &time_us) in times.iter().enumerate() {
            playout.push(sample(time_us), start + Duration::from_millis(index as u64));
        }
        let mut played = 0;
        while playout.pop_due(start + Duration::from_secs(60)).is_some() {
            played += 1;
        }
        assert_eq!(played, times.len());
    }
}
