// SPDX-License-Identifier: MPL-2.0
//! What's typed on another device is only worth it soon (`docs/protocol/remote.md`
//! §2.3): a key that was on its way for more than [`TOO_LATE`] isn't typed any more.
//!
//! The sender says when it was pressed, by its own steady clock ([`stamp`]). The two
//! clocks have nothing to do with each other, so the receiver goes by the quickest way
//! one took so far ([`Arrivals`]). A clock that jumps, as after a sleep, looks like keys
//! that are all late: so they're only dropped for [`AT_MOST`], and then taken again.

use std::time::Duration;

use serde::Deserialize;

use crate::Envelope;

/// How old what's typed may be when it gets there.
pub const TOO_LATE: Duration = Duration::from_secs(2);
/// How long keys are dropped in a row, whatever their times say.
const AT_MOST: Duration = Duration::from_secs(1);
/// Two clocks drift apart by less than one part in this many.
const DRIFT: u32 = 5_000;

/// The name of the time in the message.
const FIELD: &str = "typed";

#[derive(Deserialize)]
struct Stamp {
    #[serde(default)]
    typed: Option<u32>,
}

/// Says in `env` that it was typed `ago`, at `now` by the sender's clock in ms.
pub fn stamp(env: &mut Envelope, ago: Duration, now: u32) {
    let ago = u32::try_from(ago.as_millis()).unwrap_or(u32::MAX);
    env.push_map_entry(FIELD, now.wrapping_sub(ago));
}

/// How long what's typed takes to get here, in one session.
#[derive(Debug, Default)]
pub struct Arrivals {
    /// Of the quickest so far: its arrival minus its time, and when it came.
    quickest: Option<(u32, u32)>,
    /// Since when nothing but late ones came.
    dropping_since: Option<u32>,
}

impl Arrivals {
    /// Whether what's in `env`, here at `now` by the receiver's clock in ms, comes too late to
    /// be typed. Never for a message without a time.
    pub fn is_too_late(&mut self, env: &Envelope, now: u32) -> bool {
        let Ok(Stamp { typed: Some(typed) }) = env.body() else { return false };
        self.too_late(typed, now)
    }

    /// Whether one typed at `typed` (the sender's clock) that's here at `now` (ours) is too late.
    fn too_late(&mut self, typed: u32, now: u32) -> bool {
        let took = now.wrapping_sub(typed);
        let late = self.quickest.map_or(0, |(quickest, at)| {
            let drift = now.wrapping_sub(at) / DRIFT;
            // Below zero for one that was quicker.
            took.wrapping_sub(quickest).wrapping_sub(drift).cast_signed()
        });
        if late <= 0 {
            self.quickest = Some((took, now));
        }
        if i64::from(late) <= TOO_LATE.as_millis() as i64 {
            self.dropping_since = None;
            return false;
        }
        let since = *self.dropping_since.get_or_insert(now);
        if now.wrapping_sub(since) < AT_MOST.as_millis() as u32 {
            return true;
        }
        // Not the network, or not only: the clocks are apart by something else now.
        *self = Arrivals { quickest: Some((took, now)), dropping_since: None };
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sender's clock is this far from ours.
    const APART: u32 = 4_000_000_000;

    /// One typed at `typed` that comes after `took`, both by our clock.
    fn comes(arrivals: &mut Arrivals, typed: u32, took: u32) -> bool {
        !arrivals.too_late(typed.wrapping_add(APART), typed.wrapping_add(took))
    }

    #[test]
    fn only_what_was_on_its_way_for_long_is_dropped() {
        let mut arrivals = Arrivals::default();
        assert!(comes(&mut arrivals, 1_000, 40));
        assert!(comes(&mut arrivals, 2_000, 5));
        assert!(comes(&mut arrivals, 3_000, 1_900), "late, but still wanted");
        // The network stands still from 5 s to 9 s, and then brings everything at once.
        let typed = [5_000, 5_200, 6_000, 6_900, 7_100, 8_800];
        let came = typed.map(|typed| comes(&mut arrivals, typed, 9_000 - typed));
        assert_eq!(came, [false, false, false, false, true, true]);
        assert!(comes(&mut arrivals, 9_500, 10));
    }

    /// Nobody is left without a keyboard: a clock that jumped by any amount stops
    /// nothing for longer than a second.
    #[test]
    fn a_clock_that_jumps_never_stops_the_keyboard_for_long() {
        for jump in [2_100, 30_000, 3_600_000, u32::MAX / 2 - 10_000] {
            let mut arrivals = Arrivals::default();
            assert!(comes(&mut arrivals, 1_000, 5));
            let mut dropped = Vec::new();
            for now in (10_000..20_000).step_by(100) {
                // The sender's clock stood still for so long.
                if arrivals.too_late((now - 5u32).wrapping_add(APART).wrapping_sub(jump), now) {
                    dropped.push(now);
                }
            }
            assert!(dropped.iter().all(|now| *now < 11_000), "{jump}: {dropped:?}");
            // And is as far ahead again.
            assert!(comes(&mut arrivals, 21_000, 5));
        }
    }

    #[test]
    fn clocks_that_drift_apart_make_nothing_late() {
        let mut arrivals = Arrivals::default();
        // A day of typing now and then, with one clock a ten-thousandth slower.
        for typed in (0..86_400_000u32).step_by(600_000) {
            assert!(comes(&mut arrivals, typed, 5 + typed / 10_000));
        }
    }

    #[test]
    fn a_message_says_when_it_was_typed_and_an_older_one_nothing() {
        use crate::messages::{RemoteInput, types};
        let text = RemoteInput::Text { text: "a".into() };
        let mut arrivals = Arrivals::default();
        let plain = Envelope::new(types::REMOTE_INPUT, &text).unwrap();
        assert!(!arrivals.is_too_late(&plain, 10_000));
        let sent = |ago, now| {
            let mut env = Envelope::new(types::REMOTE_INPUT, &text).unwrap();
            stamp(&mut env, Duration::from_millis(ago), now);
            Envelope::from_cbor(&env.to_cbor()).unwrap()
        };
        assert!(!arrivals.is_too_late(&sent(0, 500), 10_000));
        let late = sent(2_500, 1_500);
        assert!(arrivals.is_too_late(&late, 11_000));
        // Any version reads the input itself as ever.
        assert!(matches!(late.body::<RemoteInput>(), Ok(RemoteInput::Text { text }) if text == "a"));
    }
}
