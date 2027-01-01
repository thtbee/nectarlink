// SPDX-License-Identifier: MPL-2.0

use super::*;

/// How long a session whose cable was pulled has to get through on the network. A phone
/// whose Wi-Fi saves power answers within half a second, and a lost packet is sent again
/// after one.
const LEAVES_TUNNEL_WITHIN: Duration = Duration::from_secs(2);
/// The addresses tried meanwhile, the likeliest first.
const LEAVES_TO: usize = 4;
/// How long each has before the next is tried too: a path to an address that doesn't answer
/// stays open for a while, and a connection has room for eight.
const NEXT_ADDR_AFTER: Duration = Duration::from_millis(250);

/// Whether a session that left its cable waits for a better way than the relay it can go on
/// over (`relay_open`): it isn't `direct` yet, and an address of the other device may still
/// answer (`may_be_near`).
fn waits_for_direct(relay_open: bool, direct: bool, may_be_near: bool) -> bool {
    relay_open && !direct && may_be_near
}

/// Keeps a bridge port listed as `peer`'s tunnel, and forgets it once dropped.
struct ForgetBridgePort {
    shared: Arc<Shared>,
    peer: DeviceId,
    port: u16,
    /// A cable's, marked as ended until it's forgotten. A new tunnel that got the same port
    /// meanwhile isn't: that one stays.
    ended: bool,
}

impl Drop for ForgetBridgePort {
    fn drop(&mut self) {
        let mut bridges = lock(&self.shared.usb_bridge_ports);
        let replaced = self.ended && !lock(&self.shared.usb_ended_ports).contains(&self.port);
        if !replaced && bridges.get(&self.port) == Some(&self.peer) {
            bridges.remove(&self.port);
            lock(&self.shared.bt_bridge_ports).remove(&self.port);
            lock(&self.shared.usb_ended_ports).remove(&self.port);
            // A check that finished while the port was still listed may
            // have marked it as adb's again.
            lock(&self.shared.usb_adb_ports).remove(&self.port);
        }
    }
}

impl Shared {
    /// Returns the wildcard IPv4 UDP port used by the USB bridge.
    pub(crate) fn bound_v4_port(&self) -> Option<u16> {
        self.endpoint
            .bound_sockets()
            .into_iter()
            .find(|addr| addr.is_ipv4() && crate::loopback::is_open_to_others(addr.ip()) && addr.port() != 0)
            .map(|addr| addr.port())
    }

    /// Wakes everything that waits to look at the USB phones again.
    pub(crate) fn poke_usb(&self) {
        self.usb_poke.send_modify(|pokes| *pokes = pokes.wrapping_add(1));
    }

    /// Whether a datagram from the local port `port` may go into a tunnel: this node's own,
    /// or a running probe's. Any other program can send to a tunnel's port too.
    pub(crate) fn may_use_tunnel(&self, port: u16) -> bool {
        self.bound_v4_port() == Some(port) || lock(&self.usb_probe_ports).contains(&port)
    }

    pub(crate) fn register_usb_bridge_port(&self, port: u16, peer: DeviceId) {
        let mut bridges = lock(&self.usb_bridge_ports);
        lock(&self.usb_ended_ports).remove(&port);
        bridges.insert(port, peer);
    }

    pub(crate) fn cancel_pending_usb_port(&self, port: u16) {
        if let Some(pending) = lock(&self.usb_pending).remove(&port) {
            pending.cancel.cancel();
        }
    }

    pub(crate) fn is_usb_addr(&self, addr: &SocketAddr) -> bool {
        addr.ip().to_canonical().is_loopback() && lock(&self.usb_bridge_ports).contains_key(&addr.port())
    }

    pub(crate) fn is_usb_addr_for(&self, peer: &DeviceId, addr: &SocketAddr) -> bool {
        addr.ip().to_canonical().is_loopback() && lock(&self.usb_bridge_ports).get(&addr.port()) == Some(peer)
    }

    pub(crate) fn usb_peer_addr(&self, peer: &DeviceId) -> Option<SocketAddr> {
        lock(&self.usb_peers).get(peer).map(|(addr, _)| *addr)
    }

    pub(crate) fn is_bt_port(&self, port: u16) -> bool {
        lock(&self.bt_bridge_ports).contains(&port)
    }

    /// Whether `peer` has a tunnel over a USB cable (not over Bluetooth).
    pub(crate) fn has_cable(&self, peer: &DeviceId) -> bool {
        self.usb_peer_addr(peer).is_some_and(|addr| !self.is_bt_port(addr.port()))
    }

    pub(crate) fn usb_peer_or_pending_addr(&self, peer: &DeviceId) -> Option<(SocketAddr, bool)> {
        if let Some(addr) = self.usb_peer_addr(peer) {
            return Some((addr, false));
        }
        lock(&self.usb_pending).values().find(|p| &p.peer == peer).map(|p| (p.bridge_addr, true))
    }

    /// Whether `peer` is a PC this phone is plugged into: the PC dials through the cable.
    /// If this device dialed too (over Wi-Fi, say), the two connections would replace each
    /// other, and a Wi-Fi path that only works one way would keep breaking the USB one.
    pub(crate) fn usb_tunnel_inbound(&self, peer: &DeviceId) -> bool {
        lock(&self.usb_inbound).contains(peer) && self.usb_peer_addr(peer).is_some()
    }

    pub(crate) fn is_usb_connection(&self, conn: &Connection) -> bool {
        let peer = crate::device_id(&conn.remote_id());
        if self.has_cable(&peer) {
            return true;
        }
        conn.paths().iter().any(|p| match p.remote_addr() {
            iroh::TransportAddr::Ip(addr) => {
                self.is_usb_addr_for(&peer, addr) && !self.is_bt_port(addr.port())
            }
            _ => false,
        })
    }

    /// USB only, with a cable in: whether a connection that begins from `addr` is left
    /// alone. A device sends its greeting to every address it knows, and the answer over
    /// Wi-Fi is often the first, which puts the connection there. Unanswered, the same
    /// greeting's copy through the cable opens it. With no cable in, the other device is
    /// told instead ([`Shared::is_connection_allowed`]), so it needn't wait for nothing.
    pub(crate) fn waits_for_the_cable(&self, addr: Option<SocketAddr>) -> bool {
        if !self.usb_only() {
            return false;
        }
        let cable_in = lock(&self.usb_bridge_ports).keys().any(|port| !self.is_bt_port(*port));
        cable_in
            && !addr.is_some_and(|addr| {
                (self.is_usb_addr(&addr) && !self.is_bt_port(addr.port()))
                    || self.local_nets.on_usb_network(addr)
            })
    }

    /// USB only: whether `conn`'s data goes through the cable, its tunnel or the phone's
    /// USB tethering. Having a cable in isn't enough: a session over Wi-Fi goes on over
    /// Wi-Fi beside it. While iroh hasn't picked a path (as a connection opens, or after
    /// a network change) having one will do; this is asked again every few seconds.
    pub(crate) fn runs_on_cable_of(&self, peer: &DeviceId, conn: &Connection) -> bool {
        let on_cable = |addr: &iroh::TransportAddr| match addr {
            iroh::TransportAddr::Ip(addr) => {
                (self.is_usb_addr_for(peer, addr) && !self.is_bt_port(addr.port()))
                    || self.local_nets.on_usb_network(*addr)
            }
            _ => false,
        };
        let paths = conn.paths();
        match paths.iter().find(|p| p.is_selected()) {
            Some(path) => on_cable(path.remote_addr()),
            None => self.has_cable(peer) || paths.iter().any(|p| on_cable(p.remote_addr())),
        }
    }

    /// Whether the tunnel at the local `port` is a cable's that adb opened, with adb on.
    pub(crate) fn is_adb_tunnel(&self, port: u16) -> bool {
        self.platform.adb_may_be_connected()
            && !self.is_bt_port(port)
            && lock(&self.usb_adb_ports).contains(&port)
    }

    /// Whether pairing over `conn` may go without pairing mode: it comes through a USB
    /// cable's tunnel that adb opened ([`Shared::usb_adb_ports`]), and adb is on. Any app
    /// on a phone can reach the tunnel's port: a tunnel adb didn't open still carries
    /// sessions of PCs already paired (their keys are checked), but pairs only in pairing
    /// mode.
    pub(crate) fn may_pair_over_usb(&self, conn: &Connection) -> bool {
        if !self.is_usb_connection(conn) || !self.platform.adb_may_be_connected() {
            return false;
        }
        let peer = crate::device_id(&conn.remote_id());
        // The ports this connection came in on, and the tunnel this peer proved it is on.
        let mut ports: Vec<u16> = conn
            .paths()
            .iter()
            .filter_map(|p| match p.remote_addr() {
                iroh::TransportAddr::Ip(addr) if self.is_usb_addr_for(&peer, addr) => Some(addr.port()),
                _ => None,
            })
            .collect();
        ports.extend(self.usb_peer_addr(&peer).map(|addr| addr.port()));
        ports.retain(|port| !self.is_bt_port(*port));
        let adb_ports = lock(&self.usb_adb_ports);
        ports.iter().any(|port| adb_ports.contains(port))
    }

    /// Verifies that if `conn` uses a local USB bridge port, its QUIC TLS `DeviceId`
    /// matches the `UsbHello` recorded for that bridge port, promoting the pending
    /// USB tunnel only once authenticated.
    pub(crate) async fn verify_usb_connection(self: &Arc<Self>, conn: &Connection) -> bool {
        let peer = crate::device_id(&conn.remote_id());
        let has_pending_for_peer = || lock(&self.usb_pending).values().any(|p| p.peer == peer);
        let max_iters = if has_pending_for_peer() { 25 } else { 1 };
        for i in 0..max_iters {
            let mut matched_ports = Vec::new();
            for p in conn.paths().iter() {
                let iroh::TransportAddr::Ip(addr) = p.remote_addr() else { continue };
                if !addr.ip().to_canonical().is_loopback() {
                    continue;
                }
                let Some(expected) = lock(&self.usb_bridge_ports).get(&addr.port()).copied() else {
                    continue;
                };
                if expected != peer {
                    self.cancel_pending_usb_port(addr.port());
                    return false;
                }
                matched_ports.push(addr.port());
            }
            if !matched_ports.is_empty() {
                #[cfg(feature = "test-support")]
                self.holds.pass("usb.verified").await;
                for port in matched_ports {
                    let pending = lock(&self.usb_pending).remove(&port);
                    if let Some(pending) = pending {
                        self.activate_usb_tunnel(pending);
                    }
                }
                return true;
            }
            if i + 1 < max_iters && has_pending_for_peer() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            } else {
                break;
            }
        }
        true
    }

    /// Moves the session with `peer` that runs another way onto the cable's tunnel at
    /// `tunnel`, as it is: nothing on its way over it stops (#1868). Whichever device dialed
    /// the session opens the path. More than one try, as the tunnel still carries its check
    /// ([`Self::probe_usb_tunnel`]) at first, when it's `new`. Nothing else opens that path for a
    /// session that's on another one, so after the quick tries it goes on, less and less often.
    async fn move_to_cable(self: Arc<Self>, peer: DeviceId, tunnel: SocketAddr, new: bool) {
        for wait in [if new { 300 } else { 0 }, 1000, 2000, 4000] {
            tokio::select! {
                () = self.cancel.cancelled() => return,
                () = tokio::time::sleep(Duration::from_millis(wait)) => {}
            }
            if self.usb_peer_addr(&peer) != Some(tunnel) {
                return;
            }
            // An older app's session stays where it is.
            let Some(session) = self.session(&peer).filter(|s| s.goes_along()) else { continue };
            if session.is_on_cable(tunnel) {
                return;
            }
            session.open_path(tunnel, Duration::from_secs(2)).await;
        }
        let Some(session) = self.session(&peer).filter(|s| s.goes_along()) else { return };
        if session.is_on_cable(tunnel) {
            return;
        }
        tracing::info!(peer = %peer.short(), "the cable is in, but the session stays on another path");
        // Only the one that dialed can open it, and one of these is enough.
        if !session.dialed() || !session.goes_on_trying(tunnel) {
            return;
        }
        let session = Arc::downgrade(&session);
        for wait in [15, 30, 60, 120].into_iter().chain(std::iter::repeat(300)) {
            tokio::select! {
                () = self.cancel.cancelled() => return,
                () = tokio::time::sleep(Duration::from_secs(wait)) => {}
            }
            let Some(session) = session.upgrade() else { return };
            let counts = self.session(&peer).is_some_and(|now| Arc::ptr_eq(&now, &session));
            if !counts || self.usb_peer_addr(&peer) != Some(tunnel) || session.is_on_cable(tunnel) {
                session.stops_trying(tunnel);
                return;
            }
            session.open_path(tunnel, Duration::from_secs(2)).await;
        }
    }

    /// `peer` said whether it wants only a cable, in its hello through one or on a session.
    pub(crate) fn note_usb_only_there(&self, peer: DeviceId, on: bool) {
        if on {
            lock(&self.cable_only_there).insert(peer);
        } else {
            lock(&self.cable_only_there).remove(&peer);
        }
    }

    /// Where `session`'s peer can be on the network, as far as this device may go: where it
    /// was last, then the addresses that would be dialed and the ones used before, this
    /// network's first.
    async fn network_addrs(&self, session: &Session) -> Vec<SocketAddr> {
        let peer = &session.peer;
        let used = match crate::public_key(peer) {
            Ok(key) => self.endpoint.remote_info(key).await,
            Err(_) => None,
        };
        let used = used.into_iter().flat_map(|info| info.into_addrs()).filter_map(|a| match a.addr() {
            iroh::TransportAddr::Ip(addr) => Some(*addr),
            _ => None,
        });
        let mut addrs: Vec<SocketAddr> = Vec::new();
        for addr in session.network_addr().into_iter().chain(self.known_addrs(peer)).chain(used) {
            // Loopback is a tunnel's near end, but in tests, which run on it.
            let network = !addr.ip().to_canonical().is_loopback() || crate::loopback::only();
            if network
                && !self.is_usb_addr(&addr)
                && self.is_allowed_peer_ip(peer, addr.ip())
                && !addrs.contains(&addr)
            {
                addrs.push(addr);
            }
        }
        addrs.sort_by_key(|a| (Some(*a) != session.network_addr(), !self.is_lan_peer_ip(peer, a.ip())));
        addrs.truncate(LEAVES_TO);
        addrs
    }

    /// `session`'s peer takes it along when a cable goes in or out. If its cable is in, it
    /// goes there: a connection begins wherever the first answer came from.
    pub(crate) fn note_goes_along(self: &Arc<Self>, session: &Session) {
        let peer = session.peer;
        lock(&self.go_along).insert(peer);
        if !session.note_goes_along() {
            return;
        }
        if let Some(cable) = self.usb_peer_addr(&peer).filter(|addr| !self.is_bt_port(addr.port())) {
            tokio::spawn(self.clone().move_to_cable(peer, cable, false));
        }
    }

    /// The cable's tunnel at `ended`, which `session` runs over, is gone: takes the session
    /// to another tunnel or to the network, as it is, so nothing running over it stops
    /// (#1868). The device that dialed it opens the path, and the other one waits for that.
    /// Returns whether the session got through; at once when there's nowhere to go. A relay
    /// carries it at once, but iroh looks for a better way by itself only a minute later: every
    /// address gets its turn first, as the likeliest may be from another network.
    async fn leave_tunnel(self: &Arc<Self>, session: &Arc<Session>, ended: SocketAddr) -> bool {
        let peer = session.peer;
        // Also one that's still being checked: the other device may be a moment ahead.
        let checked: Vec<SocketAddr> =
            lock(&self.usb_pending).values().filter(|p| p.peer == peer).map(|p| p.bridge_addr).collect();
        let cable = self
            .usb_peer_addr(&peer)
            .into_iter()
            .chain(checked)
            .find(|addr| *addr != ended && !self.is_bt_port(addr.port()));
        let to_network = !self.usb_only()
            && !self.bluetooth_only.here(&peer)
            && !lock(&self.cable_only_there).contains(&peer)
            && (self.away_mode() || self.local_network.load(std::sync::atomic::Ordering::Relaxed))
            && !self.own_networks().is_empty();
        let mut to: Vec<SocketAddr> = cable.into_iter().collect();
        if to_network {
            to.extend(self.network_addrs(session).await);
        }
        if to.is_empty() && !(to_network && self.internet_on() && session.relay_open()) {
            return false;
        }
        let may_be_near = to_network && !to.is_empty();
        // Another path that's open already, such as a relay's, carries it meanwhile.
        session.close_path(ended);
        let mut opening = tokio::task::JoinSet::new();
        for (addr, after) in to.into_iter().zip(0u32..) {
            let session = session.clone();
            opening.spawn(async move {
                tokio::time::sleep(NEXT_ADDR_AFTER * after).await;
                // Refused at once while the other device hasn't given out what a path needs.
                while !session.open_path(addr, LEAVES_TUNNEL_WITHIN).await {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            });
        }
        let deadline = tokio::time::Instant::now() + LEAVES_TUNNEL_WITHIN;
        while session.is_alive() && tokio::time::Instant::now() < deadline {
            // The other device said just now that it wants only a cable.
            if cable.is_none() && !self.has_cable(&peer) && lock(&self.cable_only_there).contains(&peer) {
                return false;
            }
            if session.selected_path_avoids(ended) {
                let direct = session.selected_ip_path().is_some();
                if !waits_for_direct(session.relay_open(), direct, may_be_near) {
                    return true;
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        session.is_alive() && session.selected_path_avoids(ended)
    }

    fn activate_usb_tunnel(self: &Arc<Self>, mut pending: PendingUsbTunnel) {
        let peer = pending.peer;
        let bridge_addr = pending.bridge_addr;
        let bridge_port = bridge_addr.port();
        let bluetooth = self.is_bt_port(bridge_port);
        if (bluetooth && self.has_cable(&peer)) || (!bluetooth && self.bluetooth_only.here(&peer)) {
            pending.cancel.cancel();
            return;
        }
        if let Some(cb) = pending.on_verified.take() {
            cb();
        }
        // Asked before the old tunnel closes below: a session iroh still runs
        // over it is left on a dead path, which nothing else ends until the
        // heartbeat gives up.
        let old_tunnel =
            lock(&self.usb_peers).get(&peer).map(|(addr, _)| *addr).filter(|addr| addr.port() != bridge_port);
        let on_old_tunnel =
            old_tunnel.and_then(|old| self.session(&peer).filter(|s| s.selected_path_uses(old)));
        if let Some((old_addr, old_cancel)) =
            lock(&self.usb_peers).insert(peer, (bridge_addr, pending.cancel))
            && old_addr != bridge_addr
        {
            old_cancel.cancel();
        }
        if pending.inbound {
            lock(&self.usb_inbound).insert(peer);
        } else {
            lock(&self.usb_inbound).remove(&peer);
            if pending.auto_pair {
                lock(&self.usb_manual_pair).remove(&peer);
            } else {
                lock(&self.usb_manual_pair).insert(peer);
            }
            if let Some((serial, adb_addr)) = pending.serial {
                lock(&self.usb_serials).insert(peer, (serial, adb_addr, bridge_port));
            }
        }
        self.note_discovered(peer, (!pending.name.is_empty()).then_some(pending.name));
        self.remember_addrs(&peer, &[bridge_addr]);
        if self.store.is_paired(&peer).unwrap_or(false) {
            self.start_supervisor(peer);
            self.wake_supervisor(&peer);
            if let Some(session) = self.session(&peer) {
                // One on another cable's tunnel leaves it for this one as that ends.
                let stays =
                    session.goes_along() && old_tunnel.is_some_and(|old| !self.is_bt_port(old.port()));
                if !stays && on_old_tunnel.is_some_and(|s| Arc::ptr_eq(&s, &session)) {
                    session.close(CLOSE_NORMAL, b"tunnel replaced");
                } else {
                    if !self.is_bt_port(bridge_port) {
                        session.note_cable_in();
                    }
                    self.publish_online(&session);
                }
            }
            if !self.is_bt_port(bridge_port) {
                tokio::spawn(self.clone().move_to_cable(peer, bridge_addr, true));
            }
            self.refresh_capabilities(&peer);
        } else if !pending.inbound && pending.auto_pair {
            let s = self.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(100)).await;
                if !s.store.is_paired(&peer).unwrap_or(false) {
                    let _ = pairing::start_nearby(&s, peer).await;
                }
            });
        }
    }

    pub(crate) fn note_discovered(&self, peer: DeviceId, name: Option<String>) {
        if self.store.is_paired(&peer).unwrap_or(false) {
            return;
        }
        self.keep_discovered(DiscoveredDevice { id: peer, name });
    }

    /// Phone: a PC opened a tunnel into this phone; `from_adb` when its hello carried a
    /// nonce this phone was given through adb.
    pub(crate) fn on_usb_tunnel_accepted(
        self: &Arc<Self>,
        peer: DeviceId,
        name: String,
        bridge_addr: SocketAddr,
        cancel: CancellationToken,
        from_adb: bool,
    ) {
        let port = bridge_addr.port();
        if from_adb {
            lock(&self.usb_adb_ports).insert(port);
        } else {
            lock(&self.usb_adb_ports).remove(&port);
        }
        if let Some(old) = lock(&self.usb_pending).insert(
            port,
            PendingUsbTunnel {
                peer,
                name,
                bridge_addr,
                cancel: cancel.clone(),
                inbound: true,
                auto_pair: false,
                serial: None,
                on_verified: None,
            },
        ) {
            old.cancel.cancel();
        }
        let s = self.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = cancel.cancelled() => {}
                _ = tokio::time::sleep(DIAL_TIMEOUT + Duration::from_secs(5)) => {
                    s.cancel_pending_usb_port(port);
                }
            }
        });
    }

    /// PC: this PC opened a tunnel to `peer`. `from_adb` when it went through adb and adb
    /// didn't say something other than the phone's app answered it: only then may `peer`
    /// pair over it without pairing mode ([`Shared::may_pair_over_usb`]).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn on_usb_tunnel_connected(
        self: &Arc<Self>,
        peer: DeviceId,
        name: String,
        bridge_addr: SocketAddr,
        cancel: CancellationToken,
        auto_pair: bool,
        from_adb: bool,
        serial: Option<(String, SocketAddr)>,
        on_verified: Option<Box<dyn FnOnce() + Send>>,
    ) {
        let port = bridge_addr.port();
        // Unless it already ended: the port may come back for another. Under the bridge
        // ports' lock, so it can't end in between.
        let bridges = lock(&self.usb_bridge_ports);
        if from_adb && bridges.contains_key(&port) {
            lock(&self.usb_adb_ports).insert(port);
        } else {
            lock(&self.usb_adb_ports).remove(&port);
        }
        drop(bridges);
        if let Some(old) = lock(&self.usb_pending).insert(
            port,
            PendingUsbTunnel {
                peer,
                name,
                bridge_addr,
                cancel,
                inbound: false,
                auto_pair,
                serial,
                on_verified,
            },
        ) {
            old.cancel.cancel();
        }
        let s = self.clone();
        tokio::spawn(async move {
            s.probe_usb_tunnel(peer, bridge_addr).await;
        });
    }

    pub(crate) async fn on_usb_tunnel_disconnected(
        self: &Arc<Self>,
        peer: DeviceId,
        bridge_addr: SocketAddr,
    ) {
        let bridge_port = bridge_addr.port();
        // Keep `bridge_port` in `usb_bridge_ports` and `bt_bridge_ports` across
        // `network_change().await` (and until any dead-tunnel session is closed),
        // so path watchers classify the bridge address as USB or Bluetooth rather
        // than LAN while it is still selected. The guard cleans up on early
        // returns too.
        let cable = !self.is_bt_port(bridge_port);
        if cable {
            // From here on any other path is better.
            lock(&self.usb_ended_ports).insert(bridge_port);
        }
        let forget_port = ForgetBridgePort { shared: self.clone(), peer, port: bridge_port, ended: cable };

        // Asked before the tunnel is forgotten below: afterwards nothing says the
        // session ran over it, and a session still on the dead tunnel read as the LAN.
        let on_tunnel = self.session(&peer).filter(|s| s.uses_usb_bridge_port(bridge_port));
        lock(&self.usb_pending).remove(&bridge_port);
        lock(&self.usb_adb_ports).remove(&bridge_port);
        let removed = {
            let mut peers = lock(&self.usb_peers);
            if peers.get(&peer).is_some_and(|(addr, _)| *addr == bridge_addr) {
                peers.remove(&peer);
                lock(&self.usb_inbound).remove(&peer);
                lock(&self.usb_manual_pair).remove(&peer);
                let mut serials = lock(&self.usb_serials);
                if serials.get(&peer).is_some_and(|(_, _, port)| *port == bridge_port) {
                    serials.remove(&peer);
                }
                // An Elevated helper started over this phone's adb keeps running: the
                // tunnel also ends while the cable stays in (Wi-Fi came or went, a stalled
                // tunnel was recycled), and ending the helper then moved the phone off the
                // cable (#1272). It stops when adb loses the phone (`usb::reconcile_adb_devices`).
                true
            } else {
                false
            }
        };
        if !removed {
            // Another tunnel took its place, and the session goes there.
            if let Some(session) = on_tunnel.filter(|s| cable && s.goes_along()) {
                let node = self.clone();
                tokio::spawn(async move { node.end_on_tunnel(session, bridge_addr, forget_port).await });
            }
            return;
        }
        if !self.store.is_paired(&peer).unwrap_or(false) && !lock(&self.lan_seen).contains_key(&peer) {
            if lock(&self.discovered).remove(&peer).is_some() {
                self.emit(NodeEvent::DiscoveryExpired(peer));
            }
            return;
        }
        if let Ok(Some(record)) = self.store.get_peer(&peer) {
            self.remember_addrs(&peer, &record.last_addrs);
        }
        self.endpoint.network_change().await;
        match self.session(&peer) {
            Some(session)
                if on_tunnel.is_some_and(|s| Arc::ptr_eq(&s, &session))
                    && !session.selected_path_avoids(bridge_addr) =>
            {
                if cable && session.goes_along() {
                    // Not awaited: the cable's next tunnel waits for this to return.
                    let node = self.clone();
                    tokio::spawn(async move { node.end_on_tunnel(session, bridge_addr, forget_port).await });
                    return;
                }
                session.close(CLOSE_NORMAL, crate::session::TUNNEL_GONE);
                drop(forget_port);
            }
            Some(session) => self.stays_without_cable(&session, forget_port),
            None => drop(forget_port),
        }
        self.wake_supervisor(&peer);
        self.refresh_capabilities(&peer);
    }

    /// `session` runs on another path, now that the cable's tunnel is gone. With USB only on
    /// here it ends all the same: the other device may not have known in time.
    fn stays_without_cable(&self, session: &Session, port: ForgetBridgePort) {
        drop(port);
        if self.usb_only() && !self.runs_on_cable_of(&session.peer, &session.conn) {
            session.close(CLOSE_NORMAL, USB_ONLY);
        } else {
            self.publish_online(session);
            // How near the device is goes by the cable, also when it's shown on Wi-Fi already.
            self.proximity_link_changed(session.peer);
        }
    }

    /// The rest of [`Self::on_usb_tunnel_disconnected`] for `session`, which ran over the
    /// cable's tunnel at `ended`: goes on another way, or ends.
    async fn end_on_tunnel(
        self: Arc<Self>,
        session: Arc<Session>,
        ended: SocketAddr,
        port: ForgetBridgePort,
    ) {
        let peer = session.peer;
        if self.leave_tunnel(&session, ended).await {
            tracing::info!(peer = %peer.short(), "the session went on without its cable");
            self.stays_without_cable(&session, port);
            // The other device may have given up just before.
            crate::session::probe_after_network_change(&self, &session, NetworkChange::Moved).await;
        } else {
            session.close(CLOSE_NORMAL, crate::session::TUNNEL_GONE);
            drop(port);
        }
        self.wake_supervisor(&peer);
        self.refresh_capabilities(&peer);
    }

    pub(crate) fn retry_usb_auto_pair(self: &Arc<Self>) {
        let peers: Vec<DeviceId> = lock(&self.usb_peers).keys().copied().collect();
        let manual = lock(&self.usb_manual_pair).clone();
        for peer in peers.into_iter().filter(|p| !manual.contains(p)) {
            if !self.store.is_paired(&peer).unwrap_or(false) {
                let s = self.clone();
                tokio::spawn(async move {
                    let _ = pairing::start_nearby(&s, peer).await;
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::waits_for_direct;

    /// The relay took over the moment the cable was pulled, and the addresses after the first
    /// were never tried: at home, the session stayed on the relay for up to a minute.
    #[test]
    fn a_relay_doesnt_end_the_look_for_the_other_device_nearby() {
        assert!(waits_for_direct(true, false, true), "the next address gets its turn");
        assert!(!waits_for_direct(true, true, true), "one answered");
        assert!(!waits_for_direct(true, false, false), "nowhere else to look");
        assert!(!waits_for_direct(false, false, true), "without a relay, any other path will do");
    }
}
