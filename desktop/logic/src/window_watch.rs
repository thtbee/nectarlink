// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Whether the thread that draws the app's windows still answers, from looks
//! at it every few seconds (#1923). Says when to note where it's stuck, and
//! when it goes on: once each, and only a few times a run.

use std::time::Duration;

/// How often to look.
pub const LOOK_EVERY: Duration = Duration::from_secs(5);
/// Two looks further apart than this had the PC asleep in between.
const MOST_BETWEEN: Duration = Duration::from_secs(8);
/// A look finds it stuck only after this long without an answer.
const STUCK_BEFORE: Duration = Duration::from_secs(5);
/// The most a run notes.
const MOST_NOTED: u32 = 3;

/// What a look says to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Say {
    Nothing,
    /// It has been stuck for about so long: note where.
    Stuck(Duration),
    /// It answers again, after about so long. Only after a noted one.
    Back(Duration),
}

#[derive(Debug, Default)]
pub struct Looks {
    /// How long it has been stuck, while it is.
    stuck: Option<Duration>,
    /// This one is noted.
    told: bool,
    noted: u32,
}

impl Looks {
    pub const fn new() -> Self {
        Self { stuck: None, told: false, noted: 0 }
    }

    /// One look, `gap` after the one before it.
    pub fn look(&mut self, gap: Duration, stuck: bool) -> Say {
        if !stuck {
            let after = self.stuck.take().unwrap_or_default();
            return if std::mem::take(&mut self.told) { Say::Back(after) } else { Say::Nothing };
        }
        let slept = gap > MOST_BETWEEN;
        let so_far = match self.stuck {
            // Right after sleep everything is late: it counts anew.
            Some(_) if slept && !self.told => STUCK_BEFORE,
            Some(so_far) => so_far + if slept { LOOK_EVERY } else { gap },
            None => STUCK_BEFORE,
        };
        self.stuck = Some(so_far);
        // The first look may have come just before it goes on.
        if so_far == STUCK_BEFORE || self.told || self.noted == MOST_NOTED {
            return Say::Nothing;
        }
        self.told = true;
        self.noted += 1;
        Say::Stuck(so_far)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn a_stuck_thread_is_noted_once_and_so_is_its_return() {
        let mut looks = Looks::new();
        assert_eq!(looks.look(LOOK_EVERY, false), Say::Nothing);
        assert_eq!(looks.look(LOOK_EVERY, true), Say::Nothing, "it may be about to go on");
        assert_eq!(looks.look(LOOK_EVERY, true), Say::Stuck(secs(10)));
        assert_eq!(looks.look(LOOK_EVERY, true), Say::Nothing);
        assert_eq!(looks.look(LOOK_EVERY, false), Say::Back(secs(15)));
        assert_eq!(looks.look(LOOK_EVERY, false), Say::Nothing);
    }

    #[test]
    fn a_short_stall_is_nothing() {
        let mut looks = Looks::new();
        for _ in 0..5 {
            assert_eq!(looks.look(LOOK_EVERY, true), Say::Nothing);
            assert_eq!(looks.look(LOOK_EVERY, false), Say::Nothing);
        }
    }

    #[test]
    fn sleep_isnt_a_stall() {
        let mut looks = Looks::new();
        assert_eq!(looks.look(LOOK_EVERY, true), Say::Nothing);
        assert_eq!(looks.look(secs(3600), true), Say::Nothing, "the PC slept in between");
        assert_eq!(looks.look(LOOK_EVERY, true), Say::Stuck(secs(10)), "stuck after it woke too");
        assert_eq!(looks.look(secs(3600), true), Say::Nothing);
        assert_eq!(looks.look(LOOK_EVERY, false), Say::Back(secs(15)), "without the hour");
    }

    #[test]
    fn a_run_notes_only_a_few() {
        let mut looks = Looks::new();
        let mut noted = 0;
        for _ in 0..10 {
            for _ in 0..3 {
                noted += u32::from(matches!(looks.look(LOOK_EVERY, true), Say::Stuck(_)));
            }
            looks.look(LOOK_EVERY, false);
        }
        assert_eq!(noted, MOST_NOTED);
    }
}
