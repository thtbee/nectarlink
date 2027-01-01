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
//! any other direct path is better, however slow it starts, and for a device over a hotspot,
//! whose addresses on this place's networks come before its public ones ([`crate::hotspot`]).
//! A path that isn't chosen is closed, and iroh tries again only a minute later. A device
//! that's only reached over Bluetooth ([`OverBluetooth`]) has no other path: none is looked
//! for, and none is used.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use iroh::{
    EndpointId,
    endpoint::transports::{FourTuple, PathSelection, PathSelectionContext, PathSelector},
};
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
    /// The tunnel over Bluetooth to a device that's only reached that way.
    Only,
    /// Through a USB cable: its tunnel, or the phone's USB tethering.
    Cable,
    /// For a device over a hotspot: the hotspot's own address, and any other on a network the
    /// two share. One in use isn't left for another.
    Near,
    Direct,
    /// The tunnel over Bluetooth.
    Bluetooth,
    Relay,
    /// A tunnel that ended: nothing gets through it any more.
    Ended,
}

/// The devices that are only reached over Bluetooth ([`crate::Node::set_bluetooth_only`]).
#[derive(Debug, Default)]
pub(crate) struct OverBluetooth {
    /// The ones with the switch on here.
    here: Mutex<HashSet<DeviceId>>,
    /// The ones that turned this device away on another path, as it's on there.
    there: Mutex<HashSet<DeviceId>>,
    /// The ones being paired with again, which needs a network or a cable.
    pairing: Mutex<HashSet<DeviceId>>,
}

/// Allows every path to a device while this one pairs with it ([`OverBluetooth::pair`]).
pub(crate) struct PairsAnyWay {
    of: Arc<OverBluetooth>,
    peer: DeviceId,
}

impl Drop for PairsAnyWay {
    fn drop(&mut self) {
        lock(&self.of.pairing).remove(&self.peer);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl OverBluetooth {
    /// Whether the switch is on for `peer` on this device.
    pub(crate) fn here(&self, peer: &DeviceId) -> bool {
        lock(&self.here).contains(peer)
    }

    /// Whether it's on for any device.
    pub(crate) fn any(&self) -> bool {
        !lock(&self.here).is_empty()
    }

    pub(crate) fn set_here(&self, peer: DeviceId, on: bool) {
        if on {
            lock(&self.here).insert(peer);
        } else {
            lock(&self.here).remove(&peer);
        }
    }

    /// Whether `peer` is known to have the switch on for this device.
    pub(crate) fn there(&self, peer: &DeviceId) -> bool {
        lock(&self.there).contains(peer)
    }

    /// Returns whether that's news.
    pub(crate) fn set_there(&self, peer: DeviceId, on: bool) -> bool {
        if on { lock(&self.there).insert(peer) } else { lock(&self.there).remove(&peer) }
    }

    pub(crate) fn forget(&self, peer: &DeviceId) {
        lock(&self.here).remove(peer);
        lock(&self.there).remove(peer);
    }

    /// Whether `peer` may be looked up and reached on a network or through a cable: it's not
    /// only over Bluetooth, or this device pairs with it.
    pub(crate) fn allows_network(&self, peer: &DeviceId) -> bool {
        !self.here(peer) || lock(&self.pairing).contains(peer)
    }

    /// This device starts pairing with `peer`, until what this returns is dropped.
    pub(crate) fn pair(self: &Arc<Self>, peer: DeviceId) -> PairsAnyWay {
        lock(&self.pairing).insert(peer);
        PairsAnyWay { of: self.clone(), peer }
    }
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
    pub(crate) bluetooth_only: Arc<OverBluetooth>,
    pub(crate) hotspots: Arc<crate::hotspot::Hotspots>,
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
            bluetooth_only: Arc::default(),
            hotspots: Arc::default(),
            local_nets,
        }
    }

    /// Whether `port` is the near end of a Bluetooth tunnel to `peer`.
    fn is_bluetooth_to(&self, peer: &DeviceId, port: u16) -> bool {
        lock(&self.tunnels).get(&port) == Some(peer) && lock(&self.bluetooth).contains(&port)
    }

    /// Whether `peer` is only reached over Bluetooth now. With the switch on there alone,
    /// that's while there's a tunnel: without one it's dialed as ever, to hear when it's off.
    fn only_over_bluetooth(&self, peer: &DeviceId) -> bool {
        if lock(&self.bluetooth_only.pairing).contains(peer) {
            return false;
        }
        if self.bluetooth_only.here(peer) {
            return true;
        }
        if !self.bluetooth_only.there(peer) {
            return false;
        }
        let ports: Vec<u16> =
            lock(&self.tunnels).iter().filter(|(_, id)| *id == peer).map(|(port, _)| *port).collect();
        let bluetooth = lock(&self.bluetooth);
        ports.iter().any(|port| bluetooth.contains(port))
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
                Some(if self.bluetooth_only.here(peer) { Kind::Only } else { Kind::Bluetooth })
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
            if let Some((port, peer)) = tunnels.get_key_value(&remote.port()) {
                return kind(port, peer);
            }
            drop(tunnels);
            return self.hotspot_peer(path).map(|_| Kind::Near);
        }
        // USB tethering beside a tunnel is the same cable: the shorter round trip decides.
        // Without one it's a network like any other, as it can go while Wi-Fi stays.
        let cable_in = tunnels.iter().any(|(port, peer)| kind(port, peer) == Some(Kind::Cable));
        drop(tunnels);
        if cable_in && self.local_nets.on_usb_network(*remote) {
            return Some(Kind::Cable);
        }
        self.hotspot_peer(path).map(|_| Kind::Near)
    }

    /// The device whose address over a hotspot `path` goes to, unless it has a cable in: with
    /// one, the cable comes first or iroh chooses, as it does without a hotspot.
    fn hotspot_peer(&self, path: &FourTuple) -> Option<DeviceId> {
        let FourTuple::Ip { remote, .. } = path else { return None };
        if !self.hotspots.knows(*remote) {
            return None;
        }
        // Right after a network change nothing is known to be.
        let peer = self.local_nets.unchanged().and_then(|now| self.hotspots.at(*remote, &now))?;
        let tunnels = lock(&self.tunnels);
        let cable = tunnels.iter().any(|(port, id)| {
            *id == peer && !lock(&self.ended).contains(port) && !lock(&self.bluetooth).contains(port)
        });
        (!cable).then_some(peer)
    }

    /// Which of a device's open `paths`, each with its round trip, to move to from the one in
    /// use; `None` to stay.
    fn choose(&self, paths: &[(&FourTuple, Duration)], in_use: Option<&FourTuple>) -> Option<usize> {
        // With a path over a hotspot, the others on this place's networks are as good.
        let hotspot = paths.iter().find_map(|(path, _)| self.hotspot_peer(path));
        let shared = hotspot.and_then(|peer| Some((peer, self.local_nets.unchanged()?)));
        let near = |path: &FourTuple| match (path, &shared) {
            (FourTuple::Ip { remote, .. }, Some((peer, now))) => {
                self.hotspots.is_local(peer, *remote, now).then_some(Kind::Near)
            }
            _ => None,
        };
        let mut best: Option<(usize, Rank)> = None;
        let mut current: Option<Rank> = None;
        for (i, &(path, rtt)) in paths.iter().enumerate() {
            let rank = rank(path, rtt, self.special(path).or_else(|| near(path)));
            if Some(path) == in_use && current.is_none_or(|c| rank < c) {
                current = Some(rank);
            }
            if best.is_none_or(|(_, b)| rank < b) {
                best = Some((i, rank));
            }
        }
        best.filter(|(_, rank)| moves(current, *rank)).map(|(i, _)| i)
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
    current.is_none_or(|current| {
        current.0 != best.0 || (best.0 != Kind::Near && best.1 + WORTH_MOVING.as_nanos() as i128 <= current.1)
    })
}

impl PathSelector for PathChoice {
    fn select(&self, ctx: &PathSelectionContext<'_>) -> PathSelection {
        // One without stats closed just now.
        let open: Vec<_> = ctx.paths().filter_map(|path| path.stats().map(|s| (path, s.rtt))).collect();
        let paths: Vec<_> = open.iter().map(|(path, rtt)| (path.network_path(), *rtt)).collect();
        // An empty selection keeps the path in use.
        let mut selection = PathSelection::none();
        if let Some(i) = self.choose(&paths, ctx.current()) {
            selection.set(&open[i].0);
        }
        selection
    }

    fn may_use(&self, remote: EndpointId, path: &FourTuple) -> bool {
        let peer = crate::device_id(&remote);
        if !self.only_over_bluetooth(&peer) {
            return true;
        }
        matches!(path, FourTuple::Ip { remote, .. }
            if remote.ip().to_canonical().is_loopback() && self.is_bluetooth_to(&peer, remote.port()))
    }

    fn looks_around(&self, remote: EndpointId) -> bool {
        !self.only_over_bluetooth(&crate::device_id(&remote))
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

    /// A PC on the phone's hotspot: the hotspot's own address is used, however much faster the
    /// phone's public one seems, and nothing changes for a PC anywhere else (#1919).
    #[test]
    fn a_hotspots_own_address_comes_before_the_phones_public_ones() {
        fn reading() -> Reading {
            let net = LocalNet {
                net: "10.243.5.20/24".parse().unwrap(),
                index: 1,
                usb: false,
                tunnel: false,
                routed: true,
            };
            let router = crate::session::Gateway { ip: "10.243.5.214".parse().unwrap(), mac: [2; 6] };
            Reading { nets: vec![net], ips: Arc::new([]), gateways: vec![router] }
        }
        let ms = Duration::from_millis;
        let nets = LocalNetworks::reading_from(reading, reading());
        let choice = PathChoice::new(false, nets.clone());
        let (hotspot, public) = (ip("10.243.5.214:46510"), ip("[2001:db8:5::1]:46510"));
        let phone = DeviceId([7; 32]);
        assert_eq!(choice.special(&hotspot), None, "nobody said it's there");
        let said: [std::net::SocketAddr; 1] = ["10.243.5.214:46510".parse().unwrap()];
        choice.hotspots.note(phone, choice.hotspots.find(&said, &reading()));
        assert_eq!((choice.special(&hotspot), choice.special(&public)), (Some(Kind::Near), None));
        let slow = rank(&hotspot, ms(300), choice.special(&hotspot));
        let fast = rank(&public, ms(1), None);
        assert!(slow < fast && moves(Some(fast), slow));
        assert!(Kind::Cable < Kind::Near && Kind::Near < Kind::Direct);

        // With the phone's cable in as well, all is as without a hotspot; not over Bluetooth
        // or once the cable's tunnel ended.
        lock(&choice.tunnels).insert(4000, phone);
        assert_eq!(choice.special(&hotspot), None);
        lock(&choice.bluetooth).insert(4000);
        assert_eq!(choice.special(&hotspot), Some(Kind::Near));
        lock(&choice.bluetooth).clear();
        lock(&choice.ended).insert(4000);
        assert_eq!(choice.special(&hotspot), Some(Kind::Near));

        // The network changed: nothing counts until it's been read again.
        nets.forget();
        assert_eq!(choice.special(&hotspot), None);
    }

    /// A phone with the PC on its Wi-Fi and on its USB tethering: whichever of the two is in use
    /// stays, as Wi-Fi stays when the cable is pulled. From a public address it goes to either.
    #[test]
    fn a_path_over_wifi_is_not_left_for_tethering() {
        fn reading() -> Reading {
            let net = |net: &str, index| LocalNet {
                net: net.parse().unwrap(),
                index,
                usb: false,
                tunnel: false,
                routed: false,
            };
            let nets =
                vec![net("192.168.1.31/24", 1), net("2001:db8:1::31/64", 1), net("192.168.42.129/24", 2)];
            Reading { nets, ips: Arc::new([]), gateways: Vec::new() }
        }
        let choice = PathChoice::new(false, LocalNetworks::reading_from(reading, reading()));
        let pc = DeviceId([7; 32]);
        let (wifi, tethering) = (ip("192.168.1.20:4000"), ip("192.168.42.17:4000"));
        let (wifi_v6, public) = (ip("[2001:db8:1::20]:4000"), ip("203.0.113.9:4000"));
        choice.hotspots.set_own([std::net::Ipv4Addr::new(192, 168, 42, 129)].into());
        let said: [std::net::SocketAddr; 1] = ["192.168.42.17:4000".parse().unwrap()];
        choice.hotspots.note(pc, choice.hotspots.find(&said, &reading()));
        let v6 = vec!["[2001:db8:1::20]:4000".parse().unwrap()];
        lock(&choice.hotspots.lan_seen).insert(pc, (std::time::Instant::now(), v6));

        let ms = Duration::from_millis;
        for local in [&wifi, &wifi_v6] {
            let open = [(local, ms(40)), (&tethering, ms(1))];
            assert_eq!(choice.choose(&open, Some(local)), None, "{local:?} stays");
            let open = [(local, ms(1)), (&tethering, ms(40))];
            assert_eq!(choice.choose(&open, Some(&tethering)), None, "and so does the tethering");
            // The cable was pulled, and its path closed.
            assert_eq!(choice.choose(&open[..1], Some(&tethering)), Some(0));
        }
        for open in [[(&public, ms(1)), (&tethering, ms(40))], [(&public, ms(1)), (&wifi, ms(40))]] {
            let to = (open[1].0 == &tethering).then_some(1);
            assert_eq!(choice.choose(&open, Some(&public)), to, "as iroh chooses without a hotspot");
        }
        let all = [(&public, ms(1)), (&tethering, ms(40)), (&wifi, ms(20))];
        assert_eq!(choice.choose(&all, Some(&public)), Some(2));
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

    /// A device that's only reached over Bluetooth: no other address is tried, in whatever
    /// way this device came to know it, and none is looked for.
    #[test]
    fn only_bluetooth_leaves_no_other_way() {
        fn reading() -> Reading {
            Reading { nets: Vec::new(), ips: Arc::new([]), gateways: Vec::new() }
        }
        let choice = PathChoice::new(false, LocalNetworks::reading_from(reading, reading()));
        let secret = iroh::SecretKey::from_bytes(&[7; 32]);
        let remote = secret.public();
        let phone = crate::device_id(&remote);
        let other = DeviceId([9; 32]);
        lock(&choice.tunnels).extend([(4001, phone), (4002, phone), (4003, other)]);
        lock(&choice.bluetooth).extend([4002, 4003]);
        let relay = FourTuple::Relay { url: "https://relay.example".parse().unwrap(), endpoint_id: remote };
        let network = [
            ip("127.0.0.1:4001"),
            ip("127.0.0.1:4003"),
            ip("127.0.0.1:5000"),
            ip("192.168.1.5:4002"),
            ip("203.0.113.9:4002"),
            ip("[2001:db8::1]:4002"),
            relay,
        ];
        let bluetooth = ip("127.0.0.1:4002");
        assert!(network.iter().all(|path| choice.may_use(remote, path)) && choice.looks_around(remote));
        assert_eq!(choice.special(&bluetooth), Some(Kind::Bluetooth));

        choice.bluetooth_only.set_here(phone, true);
        assert!(choice.may_use(remote, &bluetooth));
        for path in &network {
            assert!(!choice.may_use(remote, path), "{path:?}");
        }
        assert!(!choice.looks_around(remote) && !choice.bluetooth_only.allows_network(&phone));
        assert_eq!(choice.special(&bluetooth), Some(Kind::Only));
        assert!(Kind::Only < Kind::Cable);

        // Pairing again needs a network or a cable.
        let pairs = choice.bluetooth_only.pair(phone);
        assert!(network.iter().all(|path| choice.may_use(remote, path)));
        assert!(choice.bluetooth_only.allows_network(&phone));
        drop(pairs);
        assert!(!choice.may_use(remote, &network[0]));
        choice.bluetooth_only.set_here(phone, false);

        // On there alone: it's so while there's a tunnel.
        assert!(choice.bluetooth_only.set_there(phone, true));
        assert!(!choice.may_use(remote, &network[0]) && choice.may_use(remote, &bluetooth));
        lock(&choice.bluetooth).remove(&4002);
        assert!(choice.may_use(remote, &network[0]), "it may be off there by now");
    }
}
