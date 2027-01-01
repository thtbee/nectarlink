// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! When a Windows session counts as unlocked by its user (ADR 0009).
//!
//! Windows can sign in by itself after a restart and lock the session right
//! away. For a moment in between it says "unlocked", though nobody has signed
//! in, so one look isn't enough: the session has to stay unlocked.

use std::time::Duration;

/// How long to wait between two looks at the session.
pub const LOOK_EVERY: Duration = Duration::from_secs(2);

/// Looks in a row, after the first, that must find the same logon unlocked:
/// 30 seconds. Counted in looks and not by a clock, so time the PC slept or a
/// clock that was set adds nothing.
pub const STEADY_LOOKS: u32 = 15;

/// Follows the looks at a session until it has stayed unlocked long enough.
#[derive(Debug, Default)]
pub struct SteadyUnlock {
    /// The logon found unlocked, and how many looks in a row found it so again.
    seen: Option<(i64, u32)>,
}

impl SteadyUnlock {
    /// Notes one look: the logon time if Windows positively says "unlocked",
    /// `None` for locked or for no answer. Returns whether the session now
    /// counts as unlocked by its user.
    pub fn look(&mut self, unlocked: Option<i64>) -> bool {
        self.seen = match (unlocked, self.seen) {
            (Some(logon), Some((same, looks))) if logon == same => Some((logon, looks.saturating_add(1))),
            (Some(logon), _) => Some((logon, 0)),
            (None, _) => None,
        };
        self.seen.is_some_and(|(_, looks)| looks >= STEADY_LOOKS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOGON: i64 = 134_090_000_000_000_000;

    /// Looks `n` times and says whether any of them was enough.
    fn looks(steady: &mut SteadyUnlock, n: u32, unlocked: Option<i64>) -> bool {
        (0..n).any(|_| steady.look(unlocked))
    }

    #[test]
    fn it_takes_thirty_seconds() {
        assert_eq!(LOOK_EVERY * STEADY_LOOKS, Duration::from_secs(30));
        let mut steady = SteadyUnlock::default();
        assert!(!looks(&mut steady, STEADY_LOOKS, Some(LOGON)));
        assert!(steady.look(Some(LOGON)));
    }

    #[test]
    fn the_moment_before_windows_locks_after_signing_in_by_itself_doesnt_count() {
        let mut steady = SteadyUnlock::default();
        assert!(!looks(&mut steady, 3, Some(LOGON)));
        assert!(!looks(&mut steady, 1_000, None));
        // The user signs in at the lock screen: counted from there.
        assert!(!looks(&mut steady, STEADY_LOOKS, Some(LOGON)));
        assert!(steady.look(Some(LOGON)));
    }

    #[test]
    fn a_lock_or_no_answer_starts_over() {
        let mut steady = SteadyUnlock::default();
        assert!(!looks(&mut steady, STEADY_LOOKS, Some(LOGON)));
        assert!(!steady.look(None));
        assert!(!looks(&mut steady, STEADY_LOOKS, Some(LOGON)));
    }

    #[test]
    fn another_logon_starts_over() {
        let mut steady = SteadyUnlock::default();
        assert!(!looks(&mut steady, STEADY_LOOKS, Some(LOGON)));
        assert!(!looks(&mut steady, STEADY_LOOKS, Some(LOGON + 1)));
        assert!(steady.look(Some(LOGON + 1)));
    }
}
