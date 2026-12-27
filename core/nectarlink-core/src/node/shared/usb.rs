// SPDX-License-Identifier: MPL-2.0

use super::*;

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
        lock(&self.usb_bridge_ports).insert(port, peer);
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
    pub(crate) fn runs_on_cable(&self, conn: &Connection) -> bool {
        let peer = crate::device_id(&conn.remote_id());
        let on_cable = |addr: &iroh::TransportAddr| match addr {
            iroh::TransportAddr::Ip(addr) => {
                (self.is_usb_addr_for(&peer, addr) && !self.is_bt_port(addr.port()))
                    || self.local_nets.on_usb_network(*addr)
            }
            _ => false,
        };
        let paths = conn.paths();
        match paths.iter().find(|p| p.is_selected()) {
            Some(path) => on_cable(path.remote_addr()),
            None => self.has_cable(&peer) || paths.iter().any(|p| on_cable(p.remote_addr())),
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

    fn activate_usb_tunnel(self: &Arc<Self>, mut pending: PendingUsbTunnel) {
        let peer = pending.peer;
        let bridge_addr = pending.bridge_addr;
        let bridge_port = bridge_addr.port();
        if self.is_bt_port(bridge_port) && self.has_cable(&peer) {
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
                if on_old_tunnel.is_some_and(|s| Arc::ptr_eq(&s, &session)) {
                    session.close(CLOSE_NORMAL, b"tunnel replaced");
                } else {
                    self.publish_online(&session);
                }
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

    pub(crate) async fn on_usb_tunnel_disconnected(&self, peer: DeviceId, bridge_addr: SocketAddr) {
        let bridge_port = bridge_addr.port();
        // Keep `bridge_port` in `usb_bridge_ports` and `bt_bridge_ports` across
        // `network_change().await` (and until any dead-tunnel session is closed),
        // so path watchers classify the bridge address as USB or Bluetooth rather
        // than LAN while it is still selected. The guard cleans up on early
        // returns too.
        struct ForgetBridgePort<'a> {
            shared: &'a Shared,
            peer: DeviceId,
            port: u16,
        }
        impl Drop for ForgetBridgePort<'_> {
            fn drop(&mut self) {
                let mut bridges = lock(&self.shared.usb_bridge_ports);
                if bridges.get(&self.port) == Some(&self.peer) {
                    bridges.remove(&self.port);
                    lock(&self.shared.bt_bridge_ports).remove(&self.port);
                    // A check that finished while the port was still listed may
                    // have marked it as adb's again.
                    lock(&self.shared.usb_adb_ports).remove(&self.port);
                }
            }
        }
        let forget_port = ForgetBridgePort { shared: self, peer, port: bridge_port };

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
        let survived = if let Some(session) = self.session(&peer) {
            let rode_tunnel = on_tunnel.is_some_and(|s| Arc::ptr_eq(&s, &session));
            if rode_tunnel && !session.selected_path_avoids(bridge_addr) {
                session.close(CLOSE_NORMAL, crate::session::TUNNEL_GONE);
                None
            } else {
                Some(session)
            }
        } else {
            None
        };
        drop(forget_port);
        if let Some(session) = survived {
            self.publish_online(&session);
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
