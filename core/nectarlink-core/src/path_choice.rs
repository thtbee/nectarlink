// SPDX-License-Identifier: MPL-2.0
//! Which of a connection's open paths carries its data.
//!
//! iroh's own choice is the path with the shortest round trip, which says nothing of how much
//! a path carries: files went on over Wi-Fi with the cable in (#1868), and with "USB only" on
//! every session moved off the cable within seconds, which closed it. So a cable comes first,
//! its tunnel through adb and the phone's USB tethering beside it alike, once the other device
//! said that it takes a session along when the cable goes ([`crate::node::Shared::leave_tunnel`]),
//! or when one of the two wants only the cable. A tunnel that ended comes last. In every other
//! case this chooses exactly as iroh does, but for Bluetooth: it carries only light messages, so
//! any other direct path is better, however slow it starts. A path that isn't chosen is closed,
//! and iroh tries again only a minute later.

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

use crate::usb_net::LocalNetworks;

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
    /// Through a USB cable: its tunnel, or the phone's USB tethering.
    Cable,
    Direct,
    /// The tunnel over Bluetooth.
    Bluetooth,
    Relay,
    /// A tunnel that ended: nothing gets through it any more.
    Ended,
}

#[derive(Debug, Clone)]
pub(crate) struct PathChoice {
    pub(crate) usb_only: Arc<AtomicBool>,
    /// The local ports of the tunnels, over a cable or Bluetooth.
    pub(crate) tunnels: Arc<Mutex<HashMap<u16, DeviceId>>>,
    /// The ones of them over Bluetooth.
    pub(crate) bluetooth: Arc<Mutex<HashSet<u16>>>,
    /// The ones that ended, while a connection may still have a path through one.
    pub(crate) ended: Arc<Mutex<HashSet<u16>>>,
    /// The devices that said USB only is on there: they close a session off the cable.
    pub(crate) cable_only_there: Arc<Mutex<HashSet<DeviceId>>>,
    /// The devices that take a session along when the cable goes in or out (from 0.1.8).
    pub(crate) go_along: Arc<Mutex<HashSet<DeviceId>>>,
    local_nets: Arc<LocalNetworks>,
}

impl PathChoice {
    pub(crate) fn new(usb_only: bool, local_nets: Arc<LocalNetworks>) -> Self {
        Self {
            usb_only: Arc::new(AtomicBool::new(usb_only)),
            tunnels: Arc::default(),
            bluetooth: Arc::default(),
            ended: Arc::default(),
            cable_only_there: Arc::default(),
            go_along: Arc::default(),
            local_nets,
        }
    }

    /// The kind of `path` when it has a place of its own, `None` for any other.
    fn special(&self, path: &FourTuple) -> Option<Kind> {
        fn has<T: std::hash::Hash + Eq>(set: &Mutex<HashSet<T>>, item: &T) -> bool {
            set.lock().unwrap_or_else(|e| e.into_inner()).contains(item)
        }
        let FourTuple::Ip { remote, .. } = path else { return None };
        let kind = |port: &u16, peer: &DeviceId| {
            if has(&self.ended, port) {
                Some(Kind::Ended)
            } else if has(&self.bluetooth, port) {
                Some(Kind::Bluetooth)
            } else {
                (self.usb_only.load(Ordering::Relaxed)
                    || has(&self.cable_only_there, peer)
                    || has(&self.go_along, peer))
                .then_some(Kind::Cable)
            }
        };
        let tunnels = self.tunnels.lock().unwrap_or_else(|e| e.into_inner());
        // A tunnel's near end is on this device.
        if remote.ip().to_canonical().is_loopback() {
            return tunnels.get_key_value(&remote.port()).and_then(|(port, peer)| kind(port, peer));
        }
        // USB tethering beside a tunnel is the same cable: the shorter round trip decides.
        // Without one it's a network like any other, as it can go while Wi-Fi stays.
        let cable_in = tunnels.iter().any(|(port, peer)| kind(port, peer) == Some(Kind::Cable));
        drop(tunnels);
        (cable_in && self.local_nets.on_usb_network(*remote)).then_some(Kind::Cable)
    }
}

/// `special`: see [`PathChoice::special`].
fn rank(path: &FourTuple, rtt: Duration, special: Option<Kind>) -> Rank {
    let rtt = rtt.as_nanos() as i128;
    if let Some(kind) = special {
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
            let rank = rank(path.network_path(), stats.rtt, self.special(path.network_path()));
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
    use crate::usb_net::{LocalNet, Reading};

    fn ip(remote: &str) -> FourTuple {
        FourTuple::Ip { remote: remote.parse().unwrap(), local: None }
    }

    #[test]
    fn the_cable_comes_first_however_slow() {
        let ms = Duration::from_millis;
        let cable = rank(&ip("127.0.0.1:4000"), ms(20), Some(Kind::Cable));
        let wifi = rank(&ip("192.168.1.5:4000"), ms(2), None);
        assert!(cable < wifi && moves(Some(wifi), cable));
        // Its tunnel and the phone's tethering are the same cable: the shorter round trip.
        let tethering = rank(&ip("192.168.42.129:4000"), ms(2), Some(Kind::Cable));
        assert!(tethering < cable && moves(Some(cable), tethering));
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
    fn only_a_tunnels_own_port_and_a_usb_network_are_special() {
        fn reading() -> Reading {
            let net = |net: &str, usb| LocalNet {
                net: net.parse().unwrap(),
                index: 1,
                usb,
                tunnel: false,
                routed: true,
            };
            let nets = vec![net("192.168.1.2/24", false), net("192.168.42.10/24", true)];
            Reading { nets, ips: Arc::new([]), gateways: Vec::new() }
        }
        let choice = PathChoice::new(false, LocalNetworks::reading_from(reading, reading()));
        let (phone, other) = (DeviceId([7; 32]), DeviceId([8; 32]));
        choice.tunnels.lock().unwrap().extend([(4000, phone), (4002, other)]);
        choice.bluetooth.lock().unwrap().insert(4002);
        let kind = |addr: &str| choice.special(&ip(addr));
        let tethered = "192.168.42.129:4000";
        // A phone that doesn't take a session along: as iroh chooses, until USB only is on.
        assert_eq!((kind("127.0.0.1:4000"), kind(tethered)), (None, None));
        assert_eq!(kind("127.0.0.1:4002"), Some(Kind::Bluetooth));
        choice.usb_only.store(true, Ordering::Relaxed);
        assert_eq!(kind("127.0.0.1:4000"), Some(Kind::Cable));
        choice.usb_only.store(false, Ordering::Relaxed);
        choice.cable_only_there.lock().unwrap().insert(phone);
        assert_eq!(kind("127.0.0.1:4000"), Some(Kind::Cable));
        choice.cable_only_there.lock().unwrap().clear();
        // One that does.
        choice.go_along.lock().unwrap().insert(phone);
        assert_eq!(kind("127.0.0.1:4000"), Some(Kind::Cable));
        assert_eq!(kind("[::ffff:127.0.0.1]:4000"), Some(Kind::Cable));
        assert_eq!(kind(tethered), Some(Kind::Cable));
        assert_eq!((kind("127.0.0.1:4001"), kind("192.168.1.5:4000")), (None, None));
        // Its tunnel ended: it's worth less than a relay, and tethering is a network like
        // any other.
        choice.ended.lock().unwrap().insert(4000);
        assert_eq!((kind("127.0.0.1:4000"), kind(tethered)), (Some(Kind::Ended), None));
        assert!(Kind::Relay < Kind::Ended);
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
