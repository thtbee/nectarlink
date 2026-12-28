// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Says in the log when the mouse on the device beside the PC runs late
//! (#1450): the user sees a slow pointer for a second, and only times taken
//! along the way tell where it waited.

use std::time::{Duration, Instant};

/// Slower than this, a step of the way can be seen: a pointer that stands still
/// for 70 to 90 ms, as on a Mac's Wi-Fi (discussion #432), reads as a stutter.
pub const LATE_MS: u32 = 50;
/// At most one line this often, however often it's late.
const LOG_EVERY: Duration = Duration::from_secs(10);

/// What there is to say of one or more late spells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Late {
    pub worst_ms: u32,
    /// How many were late since the last line.
    pub times: u32,
}

/// Collects how long one step takes.
#[derive(Debug, Default)]
pub struct LagLog {
    worst_ms: u32,
    times: u32,
    logged: Option<Instant>,
}

impl LagLog {
    /// The step took `ms` this time. A line is due once it's in time again,
    /// so the line has the worst of it.
    pub fn note(&mut self, ms: u32, now: Instant) -> Option<Late> {
        if ms >= LATE_MS {
            self.worst_ms = self.worst_ms.max(ms);
            self.times = self.times.saturating_add(1);
            return None;
        }
        if self.logged.is_some_and(|at| now.saturating_duration_since(at) < LOG_EVERY) {
            return None;
        }
        let late = self.finish()?;
        self.logged = Some(now);
        Some(late)
    }

    /// The mouse goes back: what's not said yet.
    pub fn finish(&mut self) -> Option<Late> {
        let late = Late { worst_ms: self.worst_ms, times: self.times };
        (self.worst_ms, self.times) = (0, 0);
        (late.times > 0).then_some(late)
    }
}

/// `since` until now, in ms.
pub fn ms_since(since: Instant) -> u32 {
    u32::try_from(since.elapsed().as_millis()).unwrap_or(u32::MAX)
}
