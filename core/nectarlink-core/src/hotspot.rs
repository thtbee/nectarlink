// SPDX-License-Identifier: MPL-2.0
//! A device and the phone whose hotspot it's on talk over the hotspot's own addresses.
//!
//! On a hotspot the phone can be reached at its hotspot address and, just as directly, at the
//! ones its mobile network gave it. iroh keeps one path, the one that was there first or was a
//! little faster, and closes the other for a minute (#1919). What's only for devices on one
//! network, such as unlocking, takes the hotspot's address alone, so that one is preferred to
//! the public ones ([`crate::path_choice`]) and opened when it isn't there. A session that runs
//! over a network the two share anyway stays where it is: USB tethering counts as a hotspot, and
//! its cable can be pulled while Wi-Fi stays.
//!
//! The device that dialed a connection chooses its paths, so both ends do this: the one on the
//! hotspot, whose router the other device is, and the phone that shares it. Where the other one
//! dialed, this one can only wait for it. What's opened is an address the other device named over
//! the connection. That isn't proof that it's there: it also names what its router and a relay
//! told it. So this says which path is used and never what may run over it, which each device
//! goes on checking for itself.

use std::{
    collections::{BTreeSet, HashMap},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

use nectarlink_protocol::DeviceId;
use tokio::sync::Notify;

use crate::{
    node::Shared,
    session::{
        Gateway, Session, gateway_at, is_current_gateway, is_private_lan_ip, is_same_subnet, is_tailnet_ip,
    },
    usb_net::{LIVE_FRESH, Reading, on_own_network},
};

/// How long opening a path over a hotspot may take, and how long unlocking waits for one.
const OPENS_WITHIN: Duration = Duration::from_secs(2);
/// The seconds between the looks for a hotspot after a session's paths changed. The first ones
/// are for a device that only now says its addresses or joined the network, the later ones
/// only for an address that's there and doesn't answer.
const LOOKS: [u64; 6] = [0, 1, 3, 15, 60, 300];
/// How many of [`LOOKS`] are made while no address is known.
const LOOKS_FOR_ADDRESS: usize = 3;

/// The addresses each device last announced over mDNS here, and when.
pub(crate) type Sightings = HashMap<DeviceId, (Instant, Vec<SocketAddr>)>;

/// Which of two devices shares the hotspot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sharing {
    /// The other one: it's this device's router.
    There(Gateway),
    /// This one.
    Here,
}

/// This device's own hotspot, and where the devices on the other end of one are.
#[derive(Debug, Default)]
pub(crate) struct Hotspots {
    /// This device's addresses on the hotspot and tethering links it shares.
    own: Mutex<BTreeSet<Ipv4Addr>>,
    found: Mutex<HashMap<DeviceId, (SocketAddr, Sharing)>>,
    /// The node's own list ([`Shared`]), for [`Self::is_local`].
    pub(crate) lan_seen: Arc<Mutex<Sightings>>,
    /// Ports of this computer that stand for a device over a hotspot in tests.
    #[cfg(feature = "test-support")]
    pub(crate) ports: Mutex<std::collections::HashSet<u16>>,
    /// The ones that stand for a device's public address.
    #[cfg(feature = "test-support")]
    pub(crate) public_ports: Mutex<std::collections::HashSet<u16>>,
}

/// A session's look for a hotspot ([`Shared::look_for_hotspot`]): one at a time.
#[derive(Debug, Default)]
pub(crate) struct Look {
    state: Mutex<LookState>,
    woken: Notify,
}

#[derive(Debug, Default)]
struct LookState {
    runs: bool,
    /// The networks changed since it began.
    anew: bool,
}

impl Look {
    /// Whether the caller is to look. If one does already, it starts over for `anew`.
    fn begins(&self, anew: bool) -> bool {
        let mut state = lock(&self.state);
        if state.runs {
            state.anew |= anew;
            if anew {
                self.woken.notify_waiters();
            }
            return false;
        }
        state.runs = true;
        true
    }

    /// Whether the look is over, rather than to start over.
    fn ends(&self) -> bool {
        let mut state = lock(&self.state);
        state.runs = std::mem::take(&mut state.anew);
        !state.runs
    }

    /// Waits for `wait`. False when the look starts over instead.
    async fn rests(&self, wait: Duration) -> bool {
        // Before the look at the state, so that nothing in between is missed.
        let woken = self.woken.notified();
        if lock(&self.state).anew {
            return false;
        }
        tokio::select! {
            () = woken => false,
            () = tokio::time::sleep(wait) => true,
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn canonical(addr: SocketAddr) -> SocketAddr {
    SocketAddr::new(addr.ip().to_canonical(), addr.port())
}

impl Hotspots {
    pub(crate) fn set_own(&self, addresses: BTreeSet<Ipv4Addr>) {
        *lock(&self.own) = addresses;
    }

    pub(crate) fn forget(&self, peer: &DeviceId) {
        lock(&self.found).remove(peer);
    }

    /// Notes where `peer` is over a hotspot, or that it's over none.
    pub(crate) fn note(&self, peer: DeviceId, found: Option<(SocketAddr, Sharing)>) {
        match found {
            Some(found) => lock(&self.found).insert(peer, found),
            None => lock(&self.found).remove(&peer),
        };
    }

    /// The first of `said`, the addresses a device named as its own, that's over a hotspot.
    pub(crate) fn find(&self, said: &[SocketAddr], now: &Reading) -> Option<(SocketAddr, Sharing)> {
        said.iter().find_map(|addr| Some((canonical(*addr), self.sharing(*addr, now)?)))
    }

    /// Who shares the hotspot that `addr`, another device's address, is on. Only a private IPv4
    /// address on one of this device's own networks can be.
    fn sharing(&self, addr: SocketAddr, now: &Reading) -> Option<Sharing> {
        #[cfg(feature = "test-support")]
        if lock(&self.ports).contains(&addr.port()) {
            return Some(Sharing::Here);
        }
        let ip = addr.ip().to_canonical();
        let IpAddr::V4(v4) = ip else { return None };
        if !v4.is_private() || now.nets.is_empty() || !on_own_network(ip, &now.nets) {
            return None;
        }
        if let Some(router) = gateway_at(ip, &now.gateways) {
            return Some(Sharing::There(router));
        }
        let own = lock(&self.own);
        let net = now.nets.iter().filter(|n| n.net.contains(&ip)).max_by_key(|n| n.net.prefix_len())?;
        matches!(net.net.addr(), IpAddr::V4(here) if here != v4 && own.contains(&here))
            .then_some(Sharing::Here)
    }

    /// The device found at `addr`, if it's still over that hotspot by the networks as they are
    /// `now`. Another one's router can have the same address: its hardware address tells, when
    /// the system knows it.
    pub(crate) fn at(&self, addr: SocketAddr, now: &Reading) -> Option<DeviceId> {
        let addr = canonical(addr);
        let (peer, sharing) =
            lock(&self.found).iter().find(|(_, (at, _))| *at == addr).map(|(peer, (_, s))| (*peer, *s))?;
        let still = match sharing {
            Sharing::There(router) => is_current_gateway(&router, &now.gateways),
            Sharing::Here => self.sharing(addr, now) == Some(Sharing::Here),
        };
        still.then_some(peer)
    }

    /// Whether `addr` is one `peer` needn't be taken to the hotspot from: on a network the two
    /// share `now`, as `Shared::is_unlock_local_ip` tells. A public address on the hotspot's
    /// own link isn't, as the other device may see that otherwise, and the hotspot's address is
    /// no worse. Only for choosing a path.
    pub(crate) fn is_local(&self, peer: &DeviceId, addr: SocketAddr, now: &Reading) -> bool {
        #[cfg(feature = "test-support")]
        if lock(&self.public_ports).contains(&addr.port()) {
            return false;
        }
        let ip = addr.ip().to_canonical();
        if is_private_lan_ip(ip) {
            return on_own_network(ip, &now.nets);
        }
        let hotspot = lock(&self.found).get(peer).map(|(at, _)| at.ip()).and_then(|at| {
            let holding = now.nets.iter().filter(|n| n.net.contains(&at));
            holding.max_by_key(|n| n.net.prefix_len()).map(|n| n.index)
        });
        !is_tailnet_ip(ip)
            && lock(&self.lan_seen)
                .get(peer)
                .is_some_and(|(_, said)| said.iter().any(|a| a.ip().to_canonical() == ip))
            && now.nets.iter().any(|n| is_same_subnet(n.net.addr(), ip) && Some(n.index) != hotspot)
    }

    /// Whether any device was found at `addr`: a look that needs no reading of the networks.
    pub(crate) fn knows(&self, addr: SocketAddr) -> bool {
        let addr = canonical(addr);
        lock(&self.found).values().any(|(at, _)| *at == addr)
    }
}

impl Shared {
    /// Whether `session` may run over a hotspot's address: no cable or setting keeps it
    /// elsewhere.
    fn may_use_hotspot(&self, session: &Session) -> bool {
        let peer = &session.peer;
        session.is_alive()
            && !self.usb_only()
            && self.bluetooth_only.allows_network(peer)
            && !self.bluetooth_only.there(peer)
            && !lock(&self.cable_only_there).contains(peer)
            && !self.has_cable(peer)
    }

    /// Whether `session` runs over a hotspot's own address now.
    fn is_on_hotspot(&self, session: &Session) -> bool {
        session.selected_direct_addr().is_some_and(|addr| {
            self.hotspots.knows(addr)
                && self.local_nets.unchanged().is_some_and(|now| self.hotspots.at(addr, &now).is_some())
        })
    }

    /// Whether `session` runs over a cable or a network the two share, as unlocking sees it.
    fn is_near_already(&self, session: &Session) -> bool {
        session.selected_ip_path().is_some_and(|(addr, usb)| {
            #[cfg(feature = "test-support")]
            if lock(&self.hotspots.public_ports).contains(&addr.port()) {
                return false;
            }
            usb || self.is_unlock_local_ip(&session.peer, addr.ip())
        })
    }

    /// Whether `peer` is over a hotspot by any address this device knows of it: good enough to
    /// wait a moment for, not to open a path by. By the networks as they are now.
    pub(crate) fn seems_on_hotspot(&self, peer: &DeviceId) -> bool {
        let Some(now) = self.local_nets.unchanged() else { return false };
        let mut known = self.known_addrs(peer);
        known.extend(lock(&self.hotspots.lan_seen).get(peer).into_iter().flat_map(|(_, said)| said));
        if let Ok(Some(record)) = self.store.peer(peer) {
            known.extend(&record.last_addrs);
        }
        self.hotspots.find(&known, &now).is_some()
    }

    /// Where `session`'s device is over a hotspot, by what it says and the networks as they
    /// are now. Notes it for [`crate::path_choice`].
    async fn hotspot_addr(&self, session: &Session) -> Option<SocketAddr> {
        let said = session.addrs_it_named();
        let mut found = None;
        if !said.is_empty() {
            let now = self.local_nets.settled().await;
            found = self.hotspots.find(&said, &now);
        }
        if found.is_some() {
            // Nothing reports a new network on a Mac: fresher, now that it matters.
            let now = self.local_nets.within(LIVE_FRESH).await;
            found = self.hotspots.find(&said, &now);
        }
        self.hotspots.note(session.peer, found);
        found.map(|(addr, _)| addr)
    }

    /// Takes `session`, which this device dialed, to the hotspot's address if its device is over
    /// one and the path in use isn't local. Returns whether that's so, also when the address
    /// didn't answer.
    async fn go_to_hotspot(&self, session: &Session) -> bool {
        if !session.dialed() || !self.may_use_hotspot(session) {
            return false;
        }
        let Some(addr) = self.hotspot_addr(session).await else { return false };
        // The network may have changed just now: then nothing can be told.
        let Some(now) = self.local_nets.unchanged() else { return true };
        // The same as what chooses the path goes by.
        if session
            .selected_direct_addr()
            .is_some_and(|in_use| self.hotspots.is_local(&session.peer, in_use, &now))
        {
            return false;
        }
        if session.open_path(addr, OPENS_WITHIN).await {
            // iroh chooses it a moment after it opened.
            for _ in 0..25 {
                if self.is_on_hotspot(session) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        true
    }

    /// Before a check of whether `session`'s device is on this network: if it isn't by the path
    /// in use, but is over a hotspot, goes there first, or gives the other device the time to if
    /// that one dialed. At once for any other device. The check is still to be made.
    pub(crate) async fn prefer_hotspot(&self, session: &Session) {
        let goes = async {
            self.local_nets.settled_for_unlock().await;
            while !self.is_near_already(session) && self.may_use_hotspot(session) {
                let there = if session.dialed() {
                    self.go_to_hotspot(session).await
                } else {
                    self.seems_on_hotspot(&session.peer)
                };
                if !there {
                    return;
                }
                // Opening is refused at once while the other device hasn't given out what a
                // path needs.
                tokio::time::sleep(Duration::from_millis(50)).await;
                self.local_nets.settled_for_unlock().await;
            }
        };
        let _ = tokio::time::timeout(OPENS_WITHIN, goes).await;
    }

    /// Takes `session` to the hotspot's address if its device is over one, or is in the next
    /// few seconds, and it runs over no network the two share. Called when its paths changed,
    /// and with `anew` when this device's networks did.
    pub(crate) fn look_for_hotspot(self: &Arc<Self>, session: &Arc<Session>, anew: bool) {
        if !session.dialed()
            || !self.may_use_hotspot(session)
            || self.is_on_hotspot(session)
            || !session.hotspot_look.begins(anew)
        {
            return;
        }
        let (weak, session) = (Arc::downgrade(self), session.clone());
        self.runtime.spawn(async move {
            loop {
                tokio::select! {
                    () = session.cancel.cancelled() => return,
                    () = look(&weak, &session) => {}
                }
                if session.hotspot_look.ends() {
                    return;
                }
            }
        });
    }
}

/// One round of [`LOOKS`], until `session` is where it should be or the networks change.
async fn look(shared: &Weak<Shared>, session: &Session) {
    for (nth, wait) in LOOKS.into_iter().enumerate() {
        if !session.hotspot_look.rests(Duration::from_secs(wait)).await {
            return;
        }
        let Some(shared) = shared.upgrade() else { return };
        let there = shared.go_to_hotspot(session).await;
        if shared.is_on_hotspot(session) || (!there && nth + 1 >= LOOKS_FOR_ADDRESS) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb_net::LocalNet;

    const ROUTER: [u8; 6] = [0x2a, 1, 2, 3, 4, 5];

    fn addr(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    fn reading(nets: &[(&str, bool)], gateways: &[(&str, [u8; 6])]) -> Reading {
        let net = |(net, tunnel): &(&str, bool)| LocalNet {
            net: net.parse().unwrap(),
            index: 1,
            usb: false,
            tunnel: *tunnel,
            routed: true,
        };
        let gateway = |(ip, mac): &(&str, [u8; 6])| Gateway { ip: ip.parse().unwrap(), mac: *mac };
        Reading {
            nets: nets.iter().map(net).collect(),
            ips: Arc::new([]),
            gateways: gateways.iter().map(gateway).collect(),
        }
    }

    /// A PC on the phone's hotspot, as in #1919: an IPv6 prefix from the carrier beside the
    /// hotspot's own network.
    fn on_the_hotspot() -> Reading {
        reading(&[("10.243.5.20/24", false), ("2001:db8:5::20/64", false)], &[("10.243.5.214", ROUTER)])
    }

    #[test]
    fn only_the_routers_private_address_is_the_hotspots() {
        let hotspots = Hotspots::default();
        let said = [addr("[2001:db8:5::1]:46510"), addr("203.0.113.9:46510"), addr("10.243.5.214:46510")];
        let (found, sharing) = hotspots.find(&said, &on_the_hotspot()).expect("the phone is the router");
        assert_eq!(found, said[2]);
        assert!(matches!(sharing, Sharing::There(router) if router.mac == ROUTER));
        // Nothing but its public addresses.
        assert_eq!(hotspots.find(&said[..2], &on_the_hotspot()), None);
        // The router of another network, or another device on this one.
        let home = reading(&[("192.168.1.20/24", false)], &[("192.168.1.1", ROUTER)]);
        assert_eq!(hotspots.find(&said, &home), None);
        assert_eq!(hotspots.find(&[addr("10.243.5.30:46510")], &on_the_hotspot()), None);
        // A router at the other end of a VPN, a public one, and a carrier's.
        let vpn = reading(&[("10.243.5.20/24", true)], &[("10.243.5.214", ROUTER)]);
        assert_eq!(hotspots.find(&said, &vpn), None);
        let public = reading(&[("203.0.113.20/24", false)], &[("203.0.113.9", ROUTER)]);
        assert_eq!(hotspots.find(&said, &public), None);
        let carrier = reading(&[("100.64.0.20/24", false)], &[("100.64.0.1", ROUTER)]);
        assert_eq!(hotspots.find(&[addr("100.64.0.1:46510")], &carrier), None);
        // The system doesn't say which networks there are.
        assert_eq!(hotspots.find(&said, &reading(&[], &[("10.243.5.214", ROUTER)])), None);
    }

    #[test]
    fn a_phone_knows_who_is_on_the_hotspot_it_shares() {
        let hotspots = Hotspots::default();
        // Sharing its hotspot while it's on Wi-Fi itself.
        let phone = reading(&[("10.243.5.214/24", false), ("192.168.1.31/24", false)], &[]);
        let pc = [addr("192.168.1.20:4000"), addr("10.243.5.20:4000")];
        assert_eq!(hotspots.find(&pc, &phone), None, "it shares none");
        hotspots.set_own(BTreeSet::from([Ipv4Addr::new(10, 243, 5, 214)]));
        assert_eq!(hotspots.find(&pc, &phone), Some((pc[1], Sharing::Here)));
        assert_eq!(hotspots.find(&pc[..1], &phone), None, "a PC on the same Wi-Fi");
        assert_eq!(hotspots.find(&[addr("10.243.5.214:4000")], &phone), None, "its own address");
    }

    #[test]
    fn local_is_whatever_network_the_two_share() {
        let hotspots = Hotspots::default();
        let pc = DeviceId([7; 32]);
        // A phone on Wi-Fi with IPv6, the PC also on its USB tethering.
        let nets = [("192.168.1.31/24", false), ("2001:db8:1::31/64", false), ("192.168.42.129/24", false)];
        let mut phone = reading(&nets, &[]);
        phone.nets[2].index = 2;
        let local = |s: &str| hotspots.is_local(&pc, addr(s), &phone);
        assert!(local("192.168.1.20:4000") && local("192.168.42.17:4000"));
        assert!(!local("10.0.0.5:4000") && !local("203.0.113.9:4000") && !local("100.64.0.9:4000"));
        // A public one only if it's announced here and on the same subnet, as for unlocking.
        assert!(!local("[2001:db8:1::20]:4000"));
        let said = vec![addr("[2001:db8:1::20]:4000"), addr("[2001:db8:9::20]:4000")];
        lock(&hotspots.lan_seen).insert(pc, (Instant::now(), said));
        assert!(local("[2001:db8:1::20]:4000") && !local("[2001:db8:9::20]:4000"));

        // On the phone's hotspot with the carrier's IPv6: the hotspot's own address is used.
        let (phone, at) = (DeviceId([8; 32]), addr("10.243.5.214:46510"));
        let public = addr("[2001:db8:5::1]:46510");
        lock(&hotspots.lan_seen).insert(phone, (Instant::now(), vec![public, at]));
        hotspots.note(phone, hotspots.find(&[at], &on_the_hotspot()));
        assert!(!hotspots.is_local(&phone, public, &on_the_hotspot()));
        assert!(hotspots.is_local(&phone, at, &on_the_hotspot()));
    }

    /// One look at a time; a network change starts it over at once, however long it would rest.
    #[tokio::test]
    async fn a_network_change_starts_the_look_over() {
        let look = Look::default();
        assert!(look.begins(false) && !look.begins(false), "one at a time");
        assert!(look.rests(Duration::ZERO).await);
        let changed = async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            assert!(!look.begins(true));
        };
        let long = Duration::from_secs(300);
        let both = async { tokio::join!(look.rests(long), changed).0 };
        assert!(!tokio::time::timeout(Duration::from_secs(10), both).await.expect("it's woken"));
        assert!(!look.ends(), "it starts over");
        // Changed while it was at work rather than resting.
        assert!(!look.begins(true) && !look.rests(long).await);
        assert!(!look.ends() && look.rests(Duration::ZERO).await);
        assert!(look.ends() && look.begins(false));
    }

    #[test]
    fn an_address_counts_only_while_the_network_is_the_same() {
        let hotspots = Hotspots::default();
        let (phone, at) = (DeviceId([7; 32]), addr("10.243.5.214:46510"));
        hotspots.note(phone, hotspots.find(&[at], &on_the_hotspot()));
        assert!(hotspots.knows(at) && !hotspots.knows(addr("10.243.5.214:4000")));
        assert_eq!(hotspots.at(at, &on_the_hotspot()), Some(phone));
        assert_eq!(hotspots.at(addr("[::ffff:10.243.5.214]:46510"), &on_the_hotspot()), Some(phone));
        // At home, and on another network whose router has the same address.
        let home = reading(&[("192.168.1.20/24", false)], &[("192.168.1.1", [9; 6])]);
        assert_eq!(hotspots.at(at, &home), None);
        let other = reading(&[("10.243.5.20/24", false)], &[("10.243.5.214", [9; 6])]);
        assert_eq!(hotspots.at(at, &other), None);
        // Back on the hotspot.
        assert_eq!(hotspots.at(at, &on_the_hotspot()), Some(phone));
        hotspots.note(phone, None);
        assert!(!hotspots.knows(at));
    }
}
