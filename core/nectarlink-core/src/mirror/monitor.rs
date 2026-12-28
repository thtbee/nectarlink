// SPDX-License-Identifier: MPL-2.0
//! PCs that use this one's screen as a monitor (docs/protocol/mirror.md §9.2),
//! and how long one that was allowed only once may come back to it.

use std::{collections::HashMap, time::Duration};

use nectarlink_protocol::DeviceId;

/// How long a yes given for this once outlives a lost connection, for a monitor.
/// Its window over there is still open and waits, as "until you close the window"
/// has it: a Wi-Fi drop or a lid closed for a moment. Any longer, and this PC's
/// user no longer has that yes in mind.
pub(super) const COMES_BACK_WITHIN: Duration = Duration::from_secs(120);

/// Now, by a clock that goes on while this PC sleeps.
pub(super) fn now() -> Duration {
    Duration::from_millis(crate::proximity::uptime_ms())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    /// Asked for or shown now.
    Here,
    /// It was allowed once, and the connection went then.
    Lost(Duration),
    /// This PC's user stopped it. The other PC may never have heard of that, with
    /// its connection gone: it doesn't come back by itself, whatever is allowed.
    Stopped,
}

/// The PCs that asked for this PC's screen as a monitor. In memory only.
#[derive(Debug, Default)]
pub(crate) struct MonitorViews(HashMap<DeviceId, View>);

impl MonitorViews {
    /// `peer` asks for the screen, as a monitor or not. `by_itself`: nobody there
    /// did anything for it, which doesn't lift a stop.
    pub(super) fn asked(&mut self, peer: &DeviceId, monitor: bool, by_itself: bool) {
        if by_itself && self.is_stopped(peer) {
            return;
        }
        if monitor {
            self.0.insert(*peer, View::Here);
        } else {
            self.0.remove(peer);
        }
    }

    /// The connection to `peer` went. Only a view that this PC's user had said
    /// yes to (`allowed_once`) has anything to come back to: whether it has.
    pub(super) fn lost(&mut self, peer: &DeviceId, allowed_once: bool, now: Duration) -> bool {
        // Lost again before it was back: the time counts from the first.
        if self.0.get(peer) != Some(&View::Here) {
            return false;
        }
        if allowed_once {
            self.0.insert(*peer, View::Lost(now));
        } else {
            self.0.remove(peer);
        }
        allowed_once
    }

    /// Whether `peer` comes back in time to a view it lost. Once: the view is
    /// here again after that.
    pub(super) fn comes_back(&mut self, peer: &DeviceId, now: Duration) -> bool {
        let in_time = self.is_lost(peer, now);
        if !in_time {
            self.ended(peer);
        }
        in_time
    }

    /// The view ended, or what allowed it was taken back.
    pub(crate) fn ended(&mut self, peer: &DeviceId) {
        if !self.is_stopped(peer) {
            self.0.remove(peer);
        }
    }

    /// This PC's user stopped it.
    pub(crate) fn stopped(&mut self, peer: &DeviceId) {
        self.0.insert(*peer, View::Stopped);
    }

    pub(super) fn is_stopped(&self, peer: &DeviceId) -> bool {
        self.0.get(peer) == Some(&View::Stopped)
    }

    /// `peer` isn't paired any more.
    pub(super) fn forget(&mut self, peer: &DeviceId) {
        self.0.remove(peer);
    }

    /// This PC slept. Who said yes may be long gone, and a connection lost
    /// meanwhile is noticed only now: nothing comes back to a yes from before.
    pub(crate) fn slept(&mut self) {
        self.0.retain(|_, view| *view == View::Stopped);
    }

    /// Whether `peer` lost its view, and the time to come back to it isn't over.
    pub(crate) fn is_lost(&self, peer: &DeviceId, now: Duration) -> bool {
        match self.0.get(peer) {
            Some(View::Lost(at)) => now.saturating_sub(*at) < COMES_BACK_WITHIN,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PEER: DeviceId = DeviceId([1; 32]);
    const OTHER: DeviceId = DeviceId([2; 32]);
    const START: Duration = Duration::from_secs(1000);

    /// One that was allowed once, and lost its connection at [`START`].
    fn lost_one() -> MonitorViews {
        let mut views = MonitorViews::default();
        views.asked(&PEER, true, false);
        assert!(views.lost(&PEER, true, START));
        views
    }

    #[test]
    fn a_lost_monitor_comes_back_in_time_and_only_that_one() {
        let mut views = MonitorViews::default();
        views.asked(&PEER, true, false);
        assert!(!views.is_lost(&PEER, START), "it isn't gone");
        let mut views = lost_one();
        assert!(views.is_lost(&PEER, START) && !views.is_lost(&PEER, START + COMES_BACK_WITHIN));
        assert!(!views.comes_back(&OTHER, START), "another PC");
        assert!(views.comes_back(&PEER, START + COMES_BACK_WITHIN - Duration::from_secs(1)));
        assert!(!views.comes_back(&PEER, START + COMES_BACK_WITHIN), "too late");
        assert!(!views.comes_back(&PEER, START), "and too late is for good");
    }

    #[test]
    fn a_link_that_keeps_dropping_does_not_stretch_the_time() {
        let mut views = lost_one();
        // Connected and gone again without asking.
        assert!(!views.lost(&PEER, true, START + Duration::from_secs(100)));
        assert!(!views.comes_back(&PEER, START + Duration::from_secs(130)));
    }

    #[test]
    fn nothing_comes_back_that_was_not_a_monitor_with_a_yes() {
        let mut views = MonitorViews::default();
        assert!(!views.lost(&PEER, true, START), "never asked");
        views.asked(&PEER, true, false);
        assert!(!views.lost(&PEER, false, START), "nobody had said yes");
        views.asked(&PEER, false, false);
        assert!(!views.lost(&PEER, true, START), "a window, not a monitor");
        let mut views = lost_one();
        views.ended(&PEER);
        assert!(!views.comes_back(&PEER, START), "the switch turned off");
    }

    #[test]
    fn a_stop_here_holds_until_someone_there_asks() {
        let mut views = lost_one();
        views.stopped(&PEER);
        // Whatever ends or is lost after that, and however often it tries by itself.
        views.ended(&PEER);
        views.slept();
        assert!(!views.lost(&PEER, true, START));
        views.asked(&PEER, true, true);
        assert!(views.is_stopped(&PEER) && !views.comes_back(&PEER, START));
        assert!(!views.is_stopped(&OTHER));
        views.asked(&PEER, true, false);
        assert!(!views.is_stopped(&PEER));
        views.stopped(&PEER);
        views.forget(&PEER);
        assert!(!views.is_stopped(&PEER), "unpaired");
    }

    #[test]
    fn no_yes_from_before_a_sleep_counts_after_it() {
        // Lost before the sleep, or noticed only after it.
        let mut views = lost_one();
        views.asked(&OTHER, true, false);
        views.slept();
        assert!(!views.comes_back(&PEER, START));
        assert!(!views.lost(&OTHER, true, START), "there's nothing to come back to");
    }
}
