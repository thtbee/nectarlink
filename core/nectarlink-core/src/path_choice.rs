// SPDX-License-Identifier: MPL-2.0
//! Which of a connection's open paths carries its data.
//!
//! iroh's own choice is the path with the shortest round trip, and that is rarely the
//! cable's: its tunnel goes through adb, and two devices on one Wi-Fi find each other's
//! address there within seconds of connecting. With "USB only" on, that moved every
//! session off the cable. So the cable's tunnel comes first while the switch is on, here or
//! on the other device, which would close the session each time it moved; in
//! every other case this chooses exactly as iroh does, but for Bluetooth: it carries only
//! light messages, so any other direct path is better, however slow it starts. A path that
//! isn't chosen is closed, and iroh tries again only a minute later.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use iroh::endpoint::transports::{FourTuple, PathSelection, PathSelectionContext, PathSelector};
use nectarlink_protocol::DeviceId;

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
    /// The tunnel over Bluetooth.
    Bluetooth,
    Relay,
}

#[derive(Debug, Clone)]
pub(crate) struct PathChoice {
    pub(crate) usb_only: Arc<AtomicBool>,
    /// The local ports of the tunnels, over a cable or Bluetooth.
    pub(crate) tunnels: Arc<Mutex<HashMap<u16, DeviceId>>>,
    /// The ones of them over Bluetooth.
    pub(crate) bluetooth: Arc<Mutex<HashSet<u16>>>,
    /// The devices that said USB only is on there: they close a session off the cable.
    pub(crate) cable_only_there: Arc<Mutex<HashSet<DeviceId>>>,
}

impl PathChoice {
    pub(crate) fn new(usb_only: bool) -> Self {
        Self {
            usb_only: Arc::new(AtomicBool::new(usb_only)),
            tunnels: Arc::default(),
            bluetooth: Arc::default(),
            cable_only_there: Arc::default(),
        }
    }

    /// The kind of `path` when it's a tunnel with a place of its own, `None` for any other.
    fn tunnel(&self, path: &FourTuple) -> Option<Kind> {
        // A tunnel's near end is on this device.
        let FourTuple::Ip { remote, .. } = path else { return None };
        if !remote.ip().to_canonical().is_loopback() {
            return None;
        }
        let peer = *self.tunnels.lock().unwrap_or_else(|e| e.into_inner()).get(&remote.port())?;
        if self.bluetooth.lock().unwrap_or_else(|e| e.into_inner()).contains(&remote.port()) {
            return Some(Kind::Bluetooth);
        }
        let only_the_cable = self.usb_only.load(Ordering::Relaxed)
            || self.cable_only_there.lock().unwrap_or_else(|e| e.into_inner()).contains(&peer);
        only_the_cable.then_some(Kind::Cable)
    }
}

/// `tunnel`: see [`PathChoice::tunnel`].
fn rank(path: &FourTuple, rtt: Duration, tunnel: Option<Kind>) -> Rank {
    let rtt = rtt.as_nanos() as i128;
    if let Some(kind) = tunnel {
        return (kind, rtt);
    }
    match path {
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
        let mut best = None;
        let mut current: Option<Rank> = None;
        for path in ctx.paths() {
            // Closed just now.
            let Some(stats) = path.stats() else { continue };
            let rank = rank(path.network_path(), stats.rtt, self.tunnel(path.network_path()));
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
        let (slow, fast) = (rank(&cable, ms(20), None), rank(&wifi, ms(2), None));
        assert!(fast < slow && moves(Some(slow), fast));
        // USB only: the cable, however slow, and it's never left for Wi-Fi.
        let (cable, wifi) = (rank(&cable, ms(20), Some(Kind::Cable)), rank(&wifi, ms(2), None));
        assert!(cable < wifi && moves(Some(wifi), cable));
    }

    #[test]
    fn any_direct_path_is_better_than_bluetooth_and_bluetooth_better_than_a_relay() {
        let ms = Duration::from_millis;
        let bluetooth = rank(&ip("127.0.0.1:4000"), ms(30), Some(Kind::Bluetooth));
        let wifi = rank(&ip("192.168.1.5:4000"), ms(300), None);
        assert!(wifi < bluetooth && moves(Some(bluetooth), wifi));
        assert!(bluetooth < (Kind::Relay, 0));
    }

    #[test]
    fn only_a_tunnels_own_port_is_one() {
        let choice = PathChoice::new(true);
        choice.tunnels.lock().unwrap().extend([(4000, DeviceId([7; 32])), (4002, DeviceId([8; 32]))]);
        choice.bluetooth.lock().unwrap().insert(4002);
        let kind = |addr: &str| choice.tunnel(&ip(addr));
        assert_eq!(kind("127.0.0.1:4000"), Some(Kind::Cable));
        assert_eq!(kind("[::ffff:127.0.0.1]:4000"), Some(Kind::Cable));
        assert_eq!(kind("127.0.0.1:4002"), Some(Kind::Bluetooth));
        assert_eq!((kind("127.0.0.1:4001"), kind("192.168.1.5:4000")), (None, None));
        choice.usb_only.store(false, Ordering::Relaxed);
        assert_eq!((kind("127.0.0.1:4000"), kind("127.0.0.1:4002")), (None, Some(Kind::Bluetooth)));
        // USB only is on at the other end of one cable.
        choice.tunnels.lock().unwrap().insert(4003, DeviceId([9; 32]));
        choice.cable_only_there.lock().unwrap().insert(DeviceId([9; 32]));
        assert_eq!((kind("127.0.0.1:4000"), kind("127.0.0.1:4003")), (None, Some(Kind::Cable)));
    }

    #[test]
    fn paths_of_one_kind_need_a_clear_gain_and_a_relay_is_the_last_choice() {
        let ms = Duration::from_millis;
        let v4 = |rtt| rank(&ip("192.168.1.5:4000"), ms(rtt), None);
        let v6 = |rtt| rank(&ip("[fd00::5]:4000"), ms(rtt), None);
        assert!(v6(12) < v4(10), "IPv6 wins unless it's clearly slower");
        assert!(!moves(Some(v4(10)), v4(6)));
        assert!(moves(Some(v4(10)), v4(5)));
        assert!(moves(None, v4(500)));
        let relay = (Kind::Relay, 0);
        assert!(v4(900) < relay && moves(Some(relay), v4(900)));
    }
}
