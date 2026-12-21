// SPDX-License-Identifier: MPL-2.0
//! Input another device sent that this one didn't apply, in the activity log
//! (#1631): a phone's touchpad, keys or taps on a PC's screen, and why they
//! went nowhere. Input comes many times a second, so each reason for each
//! device makes at most one line every [`LOG_EVERY`], with how many were
//! dropped since its last line.
//!
//! `kind` and `reason` are fixed words from the code (`control`, `screen`,
//! `pen`; `remote_input_off`, `no_share`, `secure_desktop`...), never text
//! from the other device.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use nectarlink_protocol::DeviceId;

/// How often one reason for one device may make a line.
pub const LOG_EVERY: Duration = Duration::from_secs(10);

/// Lines kept apart: more than this and the ones quiet for a while go.
const KEPT: usize = 64;

/// Counts dropped input by device, kind and reason, and says when it's
/// time for a line.
#[derive(Debug, Default)]
pub struct DropLog {
    seen: HashMap<(DeviceId, &'static str, &'static str), Seen>,
}

#[derive(Debug, Clone, Copy)]
struct Seen {
    /// When its last line was written.
    logged_at: Instant,
    /// Dropped since then.
    count: u64,
}

impl DropLog {
    /// Notes one dropped input. `Some(n)` when a line is due now: `n` input
    /// dropped for this reason since its last line, this one included.
    pub fn note(
        &mut self,
        peer: DeviceId,
        kind: &'static str,
        reason: &'static str,
        now: Instant,
    ) -> Option<u64> {
        if self.seen.len() >= KEPT {
            self.seen.retain(|_, seen| now.saturating_duration_since(seen.logged_at) < LOG_EVERY);
        }
        match self.seen.get_mut(&(peer, kind, reason)) {
            Some(seen) => {
                seen.count += 1;
                if now.saturating_duration_since(seen.logged_at) < LOG_EVERY {
                    return None;
                }
                let count = seen.count;
                *seen = Seen { logged_at: now, count: 0 };
                Some(count)
            }
            None => {
                self.seen.insert((peer, kind, reason), Seen { logged_at: now, count: 0 });
                Some(1)
            }
        }
    }
}

static LOG: LazyLock<Mutex<DropLog>> = LazyLock::new(Mutex::default);

/// Notes input from `peer` that wasn't applied, and logs it when it's time.
pub fn dropped(peer: &DeviceId, kind: &'static str, reason: &'static str) {
    let due = LOG.lock().unwrap_or_else(|e| e.into_inner()).note(*peer, kind, reason, Instant::now());
    if let Some(count) = due {
        tracing::info!(peer = %peer.short(), kind, reason, count, "input from a device was not applied");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(n: u8) -> DeviceId {
        DeviceId([n; 32])
    }

    #[test]
    fn the_first_drop_makes_a_line_and_the_rest_wait() {
        let mut log = DropLog::default();
        let t0 = Instant::now();
        assert_eq!(log.note(peer(1), "control", "secure_desktop", t0), Some(1));
        for ms in [1, 500, 5_000, 9_999] {
            assert_eq!(log.note(peer(1), "control", "secure_desktop", t0 + Duration::from_millis(ms)), None);
        }
        // Ten seconds on: the four held back and this one.
        assert_eq!(log.note(peer(1), "control", "secure_desktop", t0 + LOG_EVERY), Some(5));
        assert_eq!(
            log.note(peer(1), "control", "secure_desktop", t0 + LOG_EVERY + Duration::from_secs(1)),
            None
        );
        assert_eq!(log.note(peer(1), "control", "secure_desktop", t0 + LOG_EVERY * 2), Some(2));
    }

    #[test]
    fn each_device_kind_and_reason_has_its_own_line() {
        let mut log = DropLog::default();
        let t0 = Instant::now();
        assert_eq!(log.note(peer(1), "screen", "no_share", t0), Some(1));
        assert_eq!(log.note(peer(1), "screen", "remote_input_off", t0), Some(1));
        assert_eq!(log.note(peer(1), "control", "no_share", t0), Some(1));
        assert_eq!(log.note(peer(2), "screen", "no_share", t0), Some(1));
        assert_eq!(log.note(peer(1), "screen", "no_share", t0 + Duration::from_secs(1)), None);
    }

    #[test]
    fn many_devices_keep_it_small() {
        let mut log = DropLog::default();
        let t0 = Instant::now();
        for n in 0..=200u8 {
            log.note(peer(n), "control", "remote_input_off", t0);
        }
        let later = t0 + LOG_EVERY;
        assert_eq!(log.note(peer(250), "control", "remote_input_off", later), Some(1));
        assert!(log.seen.len() <= KEPT + 1, "{}", log.seen.len());
    }
}
