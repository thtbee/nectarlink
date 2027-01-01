// SPDX-License-Identifier: MPL-2.0
//! One line in the log for each transfer that finished: how fast it went, and
//! what the connection did meanwhile (docs/technical/transfer-speed.md).

use std::time::{Duration, Instant};

use iroh::endpoint::PathStats;

use crate::session::Session;

pub(super) struct Speed {
    started: Instant,
    from: u64,
    before: PathStats,
}

/// The path in use.
fn stats(session: &Session) -> PathStats {
    session.conn.paths().iter().find(|p| p.is_selected()).map(|p| p.stats()).unwrap_or_default()
}

impl Speed {
    /// From now, with `from` bytes there already.
    pub(super) fn start(session: &Session, from: u64) -> Speed {
        Speed { started: Instant::now(), from, before: stats(session) }
    }

    /// `to` bytes are there now. The counts are the path's in use: too low if
    /// that changed meanwhile.
    pub(super) fn log(&self, session: &Session, sent: bool, to: u64) {
        let bytes = to.saturating_sub(self.from);
        let took = self.started.elapsed();
        let now = stats(session);
        tracing::info!(
            sent,
            bytes,
            ms = took.as_millis() as u64,
            mb_per_s = mb_per_s(bytes, took),
            path = ?session.carried_by(),
            rtt_ms = now.rtt.as_millis() as u64,
            mtu = now.current_mtu,
            window = now.cwnd,
            lost = now.lost_packets.saturating_sub(self.before.lost_packets),
            slowed = now.congestion_events.saturating_sub(self.before.congestion_events),
            "files moved"
        );
    }
}

/// Megabytes (10^6) a second, to a tenth.
fn mb_per_s(bytes: u64, took: Duration) -> f64 {
    let secs = took.as_secs_f64();
    if secs > 0.0 { (bytes as f64 / secs / 1e5).round() / 10.0 } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_is_in_megabytes_to_a_tenth() {
        assert_eq!(mb_per_s(1_000_000_000, Duration::from_millis(10_700)), 93.5);
        assert_eq!(mb_per_s(5, Duration::ZERO), 0.0);
    }
}
