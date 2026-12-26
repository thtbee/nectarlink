// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Tells when the phone's connection brings a video slower than it plays.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use super::Phase;

/// It's too slow when the video waits this long...
const AFTER: Duration = Duration::from_secs(8);
/// ... or stops for more this often within [`WITHIN`].
pub(super) const TIMES: usize = 3;
const WITHIN: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub(crate) struct Slow {
    last: Option<Phase>,
    waits_since: Option<Instant>,
    stops: VecDeque<Instant>,
    /// The wait for a place the user went to is no sign of anything.
    jumped: bool,
}

impl Slow {
    pub(crate) fn jumped(&mut self) {
        self.jumped = true;
        self.waits_since = None;
    }

    /// The player's phase now; whether the connection is too slow for it.
    pub(crate) fn tell(&mut self, phase: Phase, now: Instant) -> bool {
        if phase == Phase::Waiting && self.last == Some(Phase::Playing) && !self.jumped {
            self.stops.push_back(now);
        }
        match phase {
            Phase::Opening | Phase::Waiting => {
                self.waits_since.get_or_insert(now);
            }
            _ => self.waits_since = None,
        }
        if phase == Phase::Playing {
            self.jumped = false;
        }
        self.last = Some(phase);
        self.stops.retain(|at| now.duration_since(*at) < WITHIN);
        let waits = self.waits_since.is_some_and(|since| now.duration_since(since) >= AFTER);
        matches!(phase, Phase::Waiting | Phase::Playing) && (waits || self.stops.len() >= TIMES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_waits_and_many_stops_mean_a_slow_connection() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut slow = Slow::default();
        assert!(!slow.tell(Phase::Waiting, at(0)));
        assert!(!slow.tell(Phase::Waiting, at(7)));
        assert!(slow.tell(Phase::Waiting, at(8)));
        assert!(!slow.tell(Phase::Playing, at(9)), "one long wait is over");

        for (i, second) in [10, 20, 30].into_iter().enumerate() {
            assert_eq!(slow.tell(Phase::Waiting, at(second)), i == 2);
            assert_eq!(slow.tell(Phase::Playing, at(second + 1)), i == 2);
        }
        assert!(!slow.tell(Phase::Playing, at(75)), "a minute later it's forgotten");
        assert!(!slow.tell(Phase::Paused, at(200)));
    }

    #[test]
    fn going_to_another_place_isnt_the_connections_fault() {
        let start = Instant::now();
        let mut slow = Slow::default();
        for second in 0..20 {
            let now = start + Duration::from_secs(second);
            slow.tell(Phase::Playing, now);
            slow.jumped();
            assert!(!slow.tell(Phase::Waiting, now));
        }
    }
}
