// SPDX-License-Identifier: MPL-2.0
//! Which of a connection's open paths carries its data.
//!
//! iroh's own choice is the path with the shortest round trip, and that is rarely the
//! cable's: its tunnel goes through adb, and two devices on one Wi-Fi find each other's
//! address there within seconds of connecting. With "USB only" on, that moved every
//! session off the cable. So the cable's tunnel comes first while the switch is on; in
//! every other case this chooses exactly as iroh does.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use iroh::endpoint::transports::{FourTuple, PathSelection, PathSelectionContext, PathSelector};

/// How much faster IPv4 has to be to win over IPv6, as in iroh.
const IPV6_ADVANTAGE: Duration = Duration::from_millis(3);
/// How much better another path of the same kind has to be to move to it, as in iroh:
/// less would go back and forth with every measurement.
const WORTH_MOVING: Duration = Duration::from_millis(5);

/// What a path is worth: its kind first, then its round trip in nanoseconds with the
/// kind's advantage taken off. Less is better.
type Rank = (Kind, i128);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// The tunnel through a USB cable, while nothing else is wanted.
    Cable,
    Direct,
    Relay,
}

#[derive(Debug)]
pub(crate) struct PathChoice {
    usb_only: Arc<AtomicBool>,
}

impl PathChoice {
    pub(crate) fn new(usb_only: Arc<AtomicBool>) -> Self {
        Self { usb_only }
    }
}

fn rank(path: &FourTuple, rtt: Duration, usb_only: bool) -> Rank {
    let rtt = rtt.as_nanos() as i128;
    match path {
        // A tunnel's near end is on this device; no other device has such an address.
        FourTuple::Ip { remote, .. } if usb_only && remote.ip().to_canonical().is_loopback() => {
            (Kind::Cable, rtt)
        }
        FourTuple::Ip { remote, .. } if remote.is_ipv6() => {
            (Kind::Direct, rtt - IPV6_ADVANTAGE.as_nanos() as i128)
        }
        FourTuple::Ip { .. } | FourTuple::Custom { .. } => (Kind::Direct, rtt),
        FourTuple::Relay { .. } => (Kind::Relay, rtt),
    }
}

/// Whether to move from the path in use (`current`; `None` when there's none, or
/// nothing is known of it) to the `best` one.
fn moves(current: Option<Rank>, best: Rank) -> bool {
    current.is_none_or(|current| current.0 != best.0 || best.1 + WORTH_MOVING.as_nanos() as i128 <= current.1)
}

impl PathSelector for PathChoice {
    fn select(&self, ctx: &PathSelectionContext<'_>) -> PathSelection {
        let usb_only = self.usb_only.load(Ordering::Relaxed);
        let mut best = None;
        let mut current: Option<Rank> = None;
        for path in ctx.paths() {
            // Closed just now.
            let Some(stats) = path.stats() else { continue };
            let rank = rank(path.network_path(), stats.rtt, usb_only);
            if Some(path.network_path()) == ctx.current() && current.is_none_or(|c| rank < c) {
                current = Some(rank);
            }
            if best.as_ref().is_none_or(|(_, b)| rank < *b) {
                best = Some((path, rank));
            }
        }
        // An empty selection keeps the path in use.
        let mut selection = PathSelection::none();
        if let Some((path, rank)) = best
            && moves(current, rank)
        {
            selection.set(&path);
        }
        selection
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(remote: &str) -> FourTuple {
        FourTuple::Ip { remote: remote.parse().unwrap(), local: None }
    }

    #[test]
    fn the_cable_comes_first_only_while_nothing_else_is_wanted() {
        let ms = Duration::from_millis;
        let (cable, wifi) = (ip("127.0.0.1:4000"), ip("192.168.1.5:4000"));
        // Usually: the shorter round trip.
        let (slow, fast) = (rank(&cable, ms(20), false), rank(&wifi, ms(2), false));
        assert!(fast < slow && moves(Some(slow), fast));
        // USB only: the cable, however slow, and it's never left for Wi-Fi.
        let (cable, wifi) = (rank(&cable, ms(20), true), rank(&wifi, ms(2), true));
        assert!(cable < wifi && moves(Some(wifi), cable));
    }

    #[test]
    fn paths_of_one_kind_need_a_clear_gain_and_a_relay_is_the_last_choice() {
        let ms = Duration::from_millis;
        let v4 = |rtt| rank(&ip("192.168.1.5:4000"), ms(rtt), false);
        let v6 = |rtt| rank(&ip("[fd00::5]:4000"), ms(rtt), false);
        assert!(v6(12) < v4(10), "IPv6 wins unless it's clearly slower");
        assert!(!moves(Some(v4(10)), v4(6)));
        assert!(moves(Some(v4(10)), v4(5)));
        assert!(moves(None, v4(500)));
        let relay = (Kind::Relay, 0);
        assert!(v4(900) < relay && moves(Some(relay), v4(900)));
    }
}
