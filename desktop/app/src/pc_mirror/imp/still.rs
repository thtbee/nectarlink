// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! How often a picture that doesn't change is sent: a desktop nobody touches
//! was converted and encoded at the full rate, up to 90 times a second.

use std::time::{Duration, Instant};

/// The same picture goes out this often in a row first: an encoder can hold
/// one back until the next, and makes a still one sharper with each.
const REPEATS: u32 = 10;
/// Then this often, so the phone and the encoder see the stream is alive.
const EVERY: Duration = Duration::from_millis(200);

/// Follows one stream's pictures.
#[derive(Debug)]
pub(super) struct Still<T> {
    /// What the last picture sent was, how often it was, and when.
    sent: Option<(T, u32, Instant)>,
}

impl<T: PartialEq> Still<T> {
    pub(super) const fn new() -> Still<T> {
        Still { sent: None }
    }

    /// Whether `picture` goes out `now`: always when it isn't the last one, or
    /// one is `wanted` (the phone asked for a keyframe).
    pub(super) fn send(&mut self, picture: T, wanted: bool, now: Instant) -> bool {
        match &mut self.sent {
            Some((last, times, at)) if *last == picture && !wanted => {
                let due = *times < REPEATS || now.saturating_duration_since(*at) >= EVERY;
                if due {
                    *times = times.saturating_add(1);
                    *at = now;
                }
                due
            }
            sent => {
                *sent = Some((picture, 1, now));
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many of `frames` pictures at 60 a second go out.
    fn sent(still: &mut Still<u64>, start: Instant, frames: u32, picture: impl Fn(u32) -> u64) -> usize {
        (0..frames)
            .filter(|&n| still.send(picture(n), false, start + Duration::from_micros(16_667) * n))
            .count()
    }

    #[test]
    fn an_untouched_desktop_goes_out_a_few_times_a_second() {
        let start = Instant::now();
        let mut still = Still::new();
        // Ten seconds.
        let count = sent(&mut still, start, 600, |_| 7);
        assert!((45..=60).contains(&count), "{count}");
        // It moves again: at once, and every picture.
        let later = start + Duration::from_secs(10);
        assert_eq!(sent(&mut still, later, 60, u64::from), 60);
    }

    #[test]
    fn a_wanted_keyframe_goes_out_at_once() {
        let start = Instant::now();
        let mut still = Still::new();
        sent(&mut still, start, 60, |_| 7);
        let now = start + Duration::from_millis(1010);
        assert!(still.send(7, true, now));
        // And its repeats, for an encoder that holds one back.
        assert!(still.send(7, false, now + Duration::from_millis(16)));
    }
}
