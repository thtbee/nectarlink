// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Whether what's on the clipboard was copied again or is still the same copy, for Linux
//! and the Mac. `win/clipboard.rs` has the same rule and the same times.
//!
//! Copied again by hand, the same text has to go to the phone again: that has something
//! else by now, or never got it. But apps write one copy in steps, clipboard managers
//! write it again, and a tool that shares the clipboard between the same PCs puts back
//! what NectarLink wrote there. Sent on, that would go round between them.

use std::time::{Duration, Instant};

/// The same content again this soon is still the same copy.
const SAME_COPY: Duration = Duration::from_secs(2);
/// The same for a text NectarLink wrote, and the most for one that's copied again and again.
const WRITTEN_COPY: Duration = Duration::from_secs(30);
/// Unseen for this long, a text that was copied again and again starts over.
const COPIED_LONG_AGO: Duration = Duration::from_secs(60);

/// The last content that was sent from the clipboard or written there by NectarLink.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reported<T> {
    pub what: T,
    at: Instant,
    /// How long after `at` the same content is still the same copy.
    same_for: Duration,
}

impl<T: PartialEq> Reported<T> {
    /// A text NectarLink writes `now`, or finds when it starts to look.
    pub fn written(what: T, now: Instant) -> Self {
        Reported { what, at: now, same_for: WRITTEN_COPY }
    }

    /// `what` as found on the clipboard `now`, after `last`; `None` when it's still the
    /// same copy.
    ///
    /// A `text` copied again soon is the same copy for longer each time: when it's a tool
    /// that puts it back after each send, that comes to an end. Pictures the core knows by
    /// what they show, and does the same for them (`clipboard/exchanged.rs`).
    pub fn copied(what: T, text: bool, last: Option<&Self>, now: Instant) -> Option<Self> {
        let mut same_for = SAME_COPY;
        if let Some(last) = last.filter(|last| last.what == what) {
            let since = now.saturating_duration_since(last.at);
            if since < last.same_for {
                return None;
            }
            if text && since < COPIED_LONG_AGO {
                same_for = (last.same_for * 2).min(WRITTEN_COPY);
            }
        }
        Some(Reported { what, at: now, same_for })
    }
}

/// Whether the clipboard, emptied at `emptied`, was filled again so soon `now` that a
/// clipboard manager did it: it keeps the last copy when the app it's from closes.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn put_back(emptied: Option<Instant>, now: Instant) -> bool {
    emptied.is_some_and(|at| now.saturating_duration_since(at) < SAME_COPY)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn copied_again_by_hand_it_goes_again() {
        let start = Instant::now();
        let first = Reported::copied("address", true, None, start).unwrap();
        let again = |what, after| Reported::copied(what, true, Some(&first), start + after);
        assert_eq!(again("address", Duration::from_millis(500)), None, "one copy, written in steps");
        assert!(again("other", Duration::from_millis(500)).is_some());
        assert!(again("address", SAME_COPY).is_some());
    }

    /// Two PCs with NectarLink and another tool that shares the clipboard between them, which
    /// puts a text on the other PC's clipboard `lag` after it changed. How often NectarLink
    /// sends one copy in ten minutes.
    fn sends(lag: Duration) -> usize {
        let start = Instant::now();
        let mut last: [Option<Reported<&str>>; 2] = [None, None];
        let mut changes = vec![(start, 0)];
        let mut sent = 0;
        while let Some((now, pc)) = changes.pop() {
            if now > start + seconds(600) {
                continue;
            }
            if let Some(copy) = Reported::copied("address", true, last[pc].as_ref(), now) {
                last[pc] = Some(copy);
                sent += 1;
                // The other PC gets it from NectarLink at once, and from the tool a little later.
                last[1 - pc] = Some(Reported::written("address", now));
                changes.push((now + lag, 1 - pc));
            }
        }
        sent
    }

    #[test]
    fn another_tool_between_the_same_pcs_makes_no_loop() {
        for lag in [0, 1, 3, 10, 29] {
            assert_eq!(sends(seconds(lag)), 1, "{lag} s");
        }
    }

    // A manager that writes every copy again, forever, where it was copied.
    #[test]
    fn what_is_put_back_again_and_again_goes_less_and_less_often() {
        let start = Instant::now();
        let rounds = |every: Duration, text: bool| {
            let (mut last, mut sent) = (None, 0);
            for round in 0..20u32 {
                if let Some(copy) = Reported::copied("address", text, last.as_ref(), start + every * round) {
                    last = Some(copy);
                    sent += 1;
                }
            }
            sent
        };
        assert!(rounds(seconds(5), true) < 8);
        assert_eq!(rounds(COPIED_LONG_AGO, true), 20, "copied by hand now and then, it goes each time");
        assert_eq!(rounds(SAME_COPY, false), 20, "the core looks after pictures");
    }

    #[test]
    fn a_clipboard_filled_right_after_it_was_emptied_was_put_back() {
        let now = Instant::now();
        assert!(put_back(Some(now), now + Duration::from_millis(300)));
        assert!(!put_back(Some(now), now + SAME_COPY));
        assert!(!put_back(None, now));
    }
}
