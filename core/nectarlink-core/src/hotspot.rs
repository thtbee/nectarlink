// SPDX-License-Identifier: MPL-2.0
//! A device and the phone whose hotspot it's on talk over the hotspot's own addresses.
//!
//! On a hotspot the phone can be reached at its hotspot address and, just as directly, at the
//! ones its mobile network gave it. iroh keeps one path, the one that was there first or was a
//! little faster, and closes the other for a minute (#1919). What's only for devices on one
//! network, such as unlocking, takes the hotspot's address alone, so that one is preferred
//! ([`crate::path_choice`]) and opened when it isn't there.
//!
//! The device that dialed a connection chooses its paths, so both ends do this: the one on the
//! hotspot, whose router the other device is, and the phone that shares it. Either only goes by
//! an address the other device named itself, over the connection. mDNS, or where a packet seems
//! to come from, don't count: anyone near could make them up. This says which path is used and
//! never what may run over it.

use std::{
    collections::{BTreeSet, HashMap},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::Duration,
};

use nectarlink_protocol::DeviceId;

use crate::{
    node::Shared,
    session::{Gateway, Session, gateway_at, is_current_gateway},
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
    /// Ports of this computer that stand for a device over a hotspot in tests.
    #[cfg(feature = "test-support")]
    pub(crate) ports: Mutex<std::collections::HashSet<u16>>,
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
    /// `now`: another one's router can have the same address, but not the same hardware.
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

    /// Whether any device was found at `addr`: a look that needs no reading of the networks.
    pub(crate) fn knows(&self, addr: SocketAddr) -> bool {
        let addr = canonical(addr);
        lock(&self.found).values().any(|(at, _)| *at == addr)
    }
}

impl Shared {
    /// Whether `session` may be taken to a hotspot's address: this device dialed it, as only
    /// that one opens paths, and no cable or setting keeps it elsewhere.
    fn may_go_to_hotspot(&self, session: &Session) -> bool {
        let peer = &session.peer;
        session.dialed()
            && session.is_alive()
            && !self.usb_only()
            && self.bluetooth_only.allows_network(peer)
            && !self.bluetooth_only.there(peer)
            && !lock(&self.cable_only_there).contains(peer)
            && !self.has_cable(peer)
    }

    /// Whether `session` runs over a hotspot's own address now.
    pub(crate) fn is_on_hotspot(&self, session: &Session) -> bool {
        session.selected_direct_addr().is_some_and(|addr| {
            self.hotspots.knows(addr)
                && self.local_nets.unchanged().is_some_and(|now| self.hotspots.at(addr, &now).is_some())
        })
    }

    /// Where `session`'s device is over a hotspot, by what it says and the networks as they
    /// are now. Notes it for [`crate::path_choice`].
    async fn hotspot_addr(&self, session: &Session) -> Option<SocketAddr> {
        let said = session.addrs_it_named();
        let mut found = None;
        if !said.is_empty() && self.hotspots.find(&said, &self.local_nets.settled().await).is_some() {
            // Nothing reports a new network on a Mac: fresher, now that it matters.
            found = self.hotspots.find(&said, &self.local_nets.within(LIVE_FRESH).await);
        }
        self.hotspots.note(session.peer, found);
        found.map(|(addr, _)| addr)
    }

    /// Takes `session` to the hotspot's address if its device is over one. Returns whether it
    /// is, also when the address didn't answer.
    async fn go_to_hotspot(&self, session: &Session) -> bool {
        if !self.may_go_to_hotspot(session) {
            return false;
        }
        let Some(addr) = self.hotspot_addr(session).await else { return false };
        if !self.is_on_hotspot(session) && session.open_path(addr, OPENS_WITHIN).await {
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
    /// in use, but is over a hotspot, goes there first. At once for any other device. The
    /// check is still to be made.
    pub(crate) async fn prefer_hotspot(&self, session: &Session) {
        if !self.may_go_to_hotspot(session) {
            return;
        }
        let goes = async {
            self.local_nets.settled_for_unlock().await;
            let local = session
                .selected_ip_path()
                .is_some_and(|(addr, usb)| usb || self.is_unlock_local_ip(&session.peer, addr.ip()));
            if local {
                return;
            }
            while self.go_to_hotspot(session).await && !self.is_on_hotspot(session) {
                // Refused at once while the other device hasn't given out what a path needs.
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        let _ = tokio::time::timeout(OPENS_WITHIN, goes).await;
    }

    /// Takes `session` to the hotspot's address if its device is over one, or is in the next
    /// few seconds. Called when its paths or this device's networks changed.
    pub(crate) fn look_for_hotspot(self: &Arc<Self>, session: &Arc<Session>) {
        if !self.may_go_to_hotspot(session) || self.is_on_hotspot(session) || !session.begins_hotspot_look() {
            return;
        }
        let (weak, session) = (Arc::downgrade(self), session.clone());
        self.runtime.spawn(async move {
            for (look, wait) in LOOKS.into_iter().enumerate() {
                tokio::select! {
                    () = session.cancel.cancelled() => break,
                    () = tokio::time::sleep(Duration::from_secs(wait)) => {}
                }
                let Some(shared) = weak.upgrade() else { break };
                let there = shared.go_to_hotspot(&session).await;
                if shared.is_on_hotspot(&session) || (!there && look + 1 >= LOOKS_FOR_ADDRESS) {
                    break;
                }
            }
            session.ends_hotspot_look();
        });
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
