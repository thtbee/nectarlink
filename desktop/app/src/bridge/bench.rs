// SPDX-License-Identifier: GPL-3.0-or-later
//! Helpers for the `#[ignore]`d H5 measurement tests: what one change to a
//! bridge's JSON property costs, replayed from a tape. Run one with
//! `cargo test -p nectarlink-desktop --release <name> -- --ignored --nocapture`.

use std::time::Instant;

/// `name` from the environment as a number, else `default`: the tapes' sizes.
pub(crate) fn env_or(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// A small deterministic generator, so a tape is the same on every run.
pub(crate) struct Lcg(pub(crate) u64);

impl Lcg {
    /// A number below `n` (0 when `n` is 0).
    pub(crate) fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % n.max(1)
    }
}

/// Runs `f` and returns what it gave with the nanoseconds it took.
pub(crate) fn timed<T>(f: impl FnOnce() -> T) -> (T, u128) {
    let start = Instant::now();
    let out = f();
    (out, start.elapsed().as_nanos())
}

/// Median, min and max of `samples` (nanoseconds) in microseconds, for
/// printing. Small samples get no percentiles (§7.1).
pub(crate) fn spread(samples: &mut [u128]) -> String {
    if samples.is_empty() {
        return "no samples".to_owned();
    }
    samples.sort_unstable();
    let us = |ns: u128| ns as f64 / 1000.0;
    format!(
        "median {:.1} us, range {:.1}-{:.1} us",
        us(samples[samples.len() / 2]),
        us(samples[0]),
        us(samples[samples.len() - 1])
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spread_reports_the_median_and_range() {
        let mut samples = [3_000, 1_000, 2_000];
        assert_eq!(spread(&mut samples), "median 2.0 us, range 1.0-3.0 us");
        assert_eq!(spread(&mut []), "no samples");
    }

    #[test]
    fn the_generator_replays_and_stays_in_range() {
        let (mut a, mut b) = (Lcg(7), Lcg(7));
        for _ in 0..100 {
            let n = a.below(10);
            assert!(n < 10);
            assert_eq!(n, b.below(10));
        }
        assert_eq!(Lcg(1).below(0), 0);
    }
}
