// SPDX-License-Identifier: MPL-2.0
//! PCs that use this one's screen as a monitor (docs/protocol/mirror.md §9.2),
//! and how long one that was allowed only once may come back to it.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use nectarlink_protocol::DeviceId;

/// How long a yes given for this once outlives a lost connection, for a monitor.
/// Its window over there is still open and waits, as "until you close the window"
/// has it: a Wi-Fi drop or a lid closed for a moment. Any longer, and this PC's
/// user no longer has that yes in mind.
pub(super) const COMES_BACK_WITHIN: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    /// Asked for or shown now.
    Here,
    /// It was allowed once, and the connection went then.
    Lost(Instant),
}

/// The PCs that asked for this PC's screen as a monitor.
#[derive(Debug, Default)]
pub(crate) struct MonitorViews(HashMap<DeviceId, View>);

impl MonitorViews {
    /// `peer` asks for the screen, as a monitor or not.
    pub(super) fn asked(&mut self, peer: &DeviceId, monitor: bool) {
        if monitor {
            self.0.insert(*peer, View::Here);
        } else {
            self.0.remove(peer);
        }
    }

    /// The connection to `peer` went. Only a view that this PC's user had said
    /// yes to (`allowed_once`) has anything to come back to.
    pub(crate) fn lost(&mut self, peer: &DeviceId, allowed_once: bool, now: Instant) {
        // Lost again before it was back: the time counts from the first.
        if self.0.get(peer) != Some(&View::Here) {
            return;
        }
        if allowed_once {
            self.0.insert(*peer, View::Lost(now));
        } else {
            self.0.remove(peer);
        }
    }

    /// Whether `peer` comes back in time to a view it lost. Once: the view is
    /// here again after that.
    pub(super) fn comes_back(&mut self, peer: &DeviceId, now: Instant) -> bool {
        let Some(View::Lost(at)) = self.0.get(peer).copied() else { return false };
        let in_time = now.saturating_duration_since(at) < COMES_BACK_WITHIN;
        if !in_time {
            self.0.remove(peer);
        }
        in_time
    }

    /// Either side ended the view, or what allowed it was taken back.
    pub(crate) fn ended(&mut self, peer: &DeviceId) {
        self.0.remove(peer);
    }

    /// Whether `peer` lost its view, and the time to come back to it isn't over.
    pub(crate) fn is_lost(&self, peer: &DeviceId, now: Instant) -> bool {
        match self.0.get(peer) {
            Some(View::Lost(at)) => now.saturating_duration_since(*at) < COMES_BACK_WITHIN,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PEER: DeviceId = DeviceId([1; 32]);
    const OTHER: DeviceId = DeviceId([2; 32]);

    #[test]
    fn a_lost_monitor_comes_back_in_time_and_only_that_one() {
        let start = Instant::now();
        let mut views = MonitorViews::default();
        views.asked(&PEER, true);
        assert!(!views.comes_back(&PEER, start), "it isn't gone");
        views.lost(&PEER, true, start);
        assert!(views.is_lost(&PEER, start) && !views.is_lost(&PEER, start + COMES_BACK_WITHIN));
        assert!(!views.comes_back(&OTHER, start), "another PC");
        assert!(views.comes_back(&PEER, start + COMES_BACK_WITHIN - Duration::from_secs(1)));
        assert!(!views.comes_back(&PEER, start + COMES_BACK_WITHIN), "too late");
        assert!(!views.comes_back(&PEER, start), "and too late is for good");
    }

    #[test]
    fn a_link_that_keeps_dropping_does_not_stretch_the_time() {
        let start = Instant::now();
        let mut views = MonitorViews::default();
        views.asked(&PEER, true);
        views.lost(&PEER, true, start);
        // Connected and gone again without asking.
        views.lost(&PEER, true, start + Duration::from_secs(100));
        assert!(!views.comes_back(&PEER, start + Duration::from_secs(130)));
    }

    #[test]
    fn nothing_comes_back_that_was_not_a_monitor_with_a_yes() {
        let now = Instant::now();
        let mut views = MonitorViews::default();
        views.lost(&PEER, true, now);
        assert!(!views.comes_back(&PEER, now), "never asked");
        views.asked(&PEER, true);
        views.lost(&PEER, false, now);
        assert!(!views.comes_back(&PEER, now), "nobody had said yes");
        views.asked(&PEER, false);
        views.lost(&PEER, true, now);
        assert!(!views.comes_back(&PEER, now), "a window, not a monitor");
        views.asked(&PEER, true);
        views.lost(&PEER, true, now);
        views.ended(&PEER);
        assert!(!views.comes_back(&PEER, now), "stopped, or the switch turned off");
    }
}
