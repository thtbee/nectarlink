// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Shared {
    /// Every connected device's session.
    pub fn live_sessions(&self) -> Vec<Arc<Session>> {
        lock(&self.sessions).values().filter(|s| s.is_alive()).cloned().collect()
    }

    /// Whether this device reconnects to `peer` by itself (see [`Node::set_reconnect`]).
    pub(crate) fn reconnects(&self, peer: &DeviceId) -> bool {
        self.store.toggle(peer, RECONNECT_TOGGLE).ok().flatten().unwrap_or(true)
    }

    /// Whether a device toggle (see [`features::DEVICE_TOGGLES`]) is on for
    /// `peer`; unknown toggles are off, and so is one that can't be read: the
    /// user may have turned it off.
    pub fn toggle_on(&self, peer: &DeviceId, toggle: &str) -> bool {
        match self.store.toggle(peer, toggle) {
            Ok(set) => set.or_else(|| features::toggle_default(toggle)).unwrap_or(false),
            Err(e) => {
                tracing::warn!(peer = %peer.short(), toggle, error = %e, "can't read a switch; taking it as off");
                false
            }
        }
    }

    /// This device's key, for what it signs beside the connection itself
    /// (`crate::secure_desktop`).
    pub(crate) fn secret_key(&self) -> &iroh::SecretKey {
        &self.secret
    }

    /// What this device and `peer` are to each other: a phone or a PC.
    fn roles(&self, peer: &DeviceId) -> (Option<features::Role>, Option<features::Role>) {
        let here = features::role_of(&self.local.read().unwrap_or_else(|e| e.into_inner()).device);
        let there = self.store.peer(peer).ok().flatten().and_then(|p| features::role_of(&p.info));
        (here, there)
    }

    /// Whether this device takes message `t` from a device of `peer`'s kind.
    pub(crate) fn takes_message(&self, peer: &DeviceId, t: &str) -> bool {
        let (here, there) = self.roles(peer);
        features::takes_message(here, there, t)
            || (features::are_phones(here, there) && self.phone_screen_takes(peer, t))
    }

    /// Whether this device and `peer` are phones or tablets both.
    pub(crate) fn both_phones(&self, peer: &DeviceId) -> bool {
        let (here, there) = self.roles(peer);
        features::are_phones(here, there)
    }

    /// Whether this device takes a stream of service `svc` from a device of `peer`'s kind.
    pub(crate) fn takes_stream(&self, peer: &DeviceId, svc: &str) -> bool {
        let (here, there) = self.roles(peer);
        features::takes_stream(here, there, svc)
            || (features::are_phones(here, there) && self.phone_screen_takes_stream(peer, svc))
    }

    /// The capabilities this device offers right now.
    pub fn local_capabilities(&self) -> Vec<String> {
        self.local.read().unwrap_or_else(|e| e.into_inner()).capabilities()
    }

    /// What this device offers `peer` right now. That a lock screen waits for a phone only
    /// concerns one that may unlock this device: any other would learn from it when its user
    /// is away.
    pub(crate) fn capabilities_for(&self, peer: &DeviceId) -> Vec<String> {
        let mut caps = self.local_capabilities();
        if !self.toggle_on(peer, crate::unlock::TOGGLE) {
            caps.retain(|cap| cap != crate::linux_unlock::FROM_PHONE);
        }
        caps
    }

    /// Whether this device offers `cap` right now (checked per message, so it
    /// doesn't build the list).
    pub fn we_offer(&self, cap: &str) -> bool {
        self.local.read().unwrap_or_else(|e| e.into_inner()).offers(cap)
    }

    pub fn session(&self, peer: &DeviceId) -> Option<Arc<Session>> {
        lock(&self.sessions).get(peer).filter(|s| s.is_alive()).cloned()
    }

    /// Whether `peer` is connected over a link that carries files: any but Bluetooth.
    pub(crate) fn has_network_session(&self, peer: &DeviceId) -> bool {
        self.session(peer).is_some_and(|s| !s.on_bluetooth())
    }

    pub(in crate::node) fn set_link(&self, peer: DeviceId, link: LinkState) {
        self.say_link(peer, link, false);
    }

    /// [`Self::set_link`], said even when nothing in it changed if it's a `new_session`'s:
    /// one that replaced another can have the same path and round trip, and the apps learn
    /// of it only from this ([`Node::session_epoch`]).
    pub(in crate::node) fn say_link(&self, peer: DeviceId, link: LinkState, new_session: bool) {
        let before = lock(&self.links).insert(peer, link.clone());
        if new_session || before.as_ref() != Some(&link) {
            // The way a device is connected changed, not just its round trip.
            let route = |link: &LinkState| match link {
                LinkState::Online { path, .. } => Some(*path),
                _ => None,
            };
            if before.as_ref().map(route) != Some(route(&link)) {
                self.relay_scope.notify_one();
                self.proximity_link_changed(peer);
            }
            self.emit(NodeEvent::LinkChanged { device: peer, link });
        }
    }

    pub fn link(&self, peer: &DeviceId, last_seen: Option<i64>) -> LinkState {
        lock(&self.links).get(peer).cloned().unwrap_or(LinkState::Offline { last_seen })
    }

    /// Publishes the session's current path and round-trip time, if it's
    /// still the peer's session (a replaced one has nothing to say).
    pub fn publish_online(&self, session: &Session) {
        self.say_online(session, false);
    }

    /// [`Self::publish_online`] for a session just registered.
    pub(in crate::node) fn publish_new_session(&self, session: &Session) {
        self.say_online(session, true);
    }

    fn say_online(&self, session: &Session, new_session: bool) {
        // Worked out first: it can read this device's networks, and everything that
        // looks for a session waits for the lock.
        let link = LinkState::Online { path: session.shown_path(), rtt_ms: session.rtt_ms() };
        let sessions = lock(&self.sessions);
        if sessions
            .get(&session.peer)
            .is_some_and(|current| std::ptr::eq(current.as_ref(), session) && current.is_alive())
        {
            self.say_link(session.peer, link, new_session);
        }
    }

    pub(crate) fn screen_interactive(&self) -> bool {
        self.screen_interactive.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Whether something here waits for `peer` to disconnect ([`Node::set_waits_for_disconnect`]).
    pub(crate) fn waits_for_disconnect(&self, peer: &DeviceId) -> bool {
        let waits = lock(&self.disconnect_waits);
        waits.any || waits.devices.contains(peer)
    }

    pub fn away_mode(&self) -> bool {
        self.away_mode.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn usb_only(&self) -> bool {
        self.usb_only.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Whether relays and internet lookups run: Away mode, unless only the cable is wanted.
    pub(crate) fn internet_on(&self) -> bool {
        self.away_mode() && !self.usb_only()
    }

    /// Whether iroh's network checks can leave out every relay but the home
    /// relay: this is a phone or tablet, no pairing screen is open, and every
    /// auto-reconnecting paired device is connected over a local path.
    pub(crate) fn trims_relays(&self) -> bool {
        let mobile = matches!(
            self.local.read().unwrap_or_else(|e| e.into_inner()).device.kind,
            DeviceKind::Phone | DeviceKind::Tablet
        );
        if !mobile
            || self.discovery_fast.load(std::sync::atomic::Ordering::Relaxed)
            || self.pairing.is_hosting()
        {
            return false;
        }
        let Ok(peers) = self.store.list_peers() else { return false };
        let kept: Vec<DeviceId> = peers.into_iter().map(|p| p.id).filter(|id| self.reconnects(id)).collect();
        let paths: Vec<Option<ConnectionPath>> =
            kept.iter().map(|id| self.session(id).map(|s| s.shown_path())).collect();
        all_local(&paths)
    }

    /// The relays iroh checks the network against: the enabled ones, or only
    /// the home relay while [`Self::trims_relays`] (see
    /// [`RelaySettings::probe_scope`]).
    pub(in crate::node) fn relays_to_check(&self) -> RelayMap {
        let full = lock(&self.relay_settings).enabled_map(self.internet_on());
        if full.len() < 2 || !self.trims_relays() {
            return full;
        }
        let home = self.endpoint.home_relay_status().get().first().map(|relay| relay.url().clone());
        RelaySettings::probe_scope(full, home.as_ref())
    }

    pub(crate) fn is_allowed_peer_ip(&self, peer: &DeviceId, ip: std::net::IpAddr) -> bool {
        self.away_mode() || self.is_lan_peer_ip(peer, ip)
    }

    /// Whether `ip` reaches `peer` on this network (`session::is_lan_peer_ip`),
    /// from the addresses `peer` last announced over mDNS here.
    pub(crate) fn is_lan_peer_ip(&self, peer: &DeviceId, ip: std::net::IpAddr) -> bool {
        crate::session::is_lan_ip(ip)
            || lock(&self.lan_seen)
                .get(peer)
                .is_some_and(|(_, announced)| crate::session::is_lan_peer_ip(ip, announced))
            || crate::session::is_on_own_link(ip, &self.own_networks())
    }

    /// This device's own networks: the address and prefix of each interface
    /// that's up, from the OS (never the outside address a relay sees). Sessions
    /// ask on every heartbeat, so the list is shared rather than copied.
    pub(crate) fn own_networks(&self) -> Arc<[netdev::ipnet::IpNet]> {
        Arc::clone(&self.local_nets.recent().ips)
    }

    /// The routers this device's default interface sends through (an IPv4
    /// and an IPv6 one, usually), from the OS. Empty when the OS doesn't say.
    /// Can take seconds ([`crate::usb_net::LocalNetworks::get`]).
    pub(crate) fn default_gateways(&self) -> Vec<crate::session::Gateway> {
        self.local_nets.get(crate::usb_net::LIVE_FRESH).gateways.clone()
    }

    /// The cached [`own_networks`](Self::own_networks) (and the gateways and USB
    /// networks read with them) are out of date: they're read from the OS again.
    pub(crate) fn forget_own_networks(&self) {
        self.local_nets.forget();
    }

    /// The kinds of path a connection has (relay, usb, v4-private, v6-global
    /// and so on), for logs: never the addresses.
    pub(crate) fn path_kinds(&self, conn: &Connection) -> String {
        let kinds: Vec<&str> = conn
            .paths()
            .iter()
            .map(|p| {
                if p.is_relay() {
                    return "relay";
                }
                match p.remote_addr() {
                    iroh::TransportAddr::Ip(addr) if self.is_usb_addr(addr) => "usb",
                    iroh::TransportAddr::Ip(addr) => crate::session::address_kind(addr.ip()),
                    _ => "other",
                }
            })
            .collect();
        if kinds.is_empty() { "none".to_owned() } else { kinds.join(",") }
    }

    /// Whether `ip` is the peer's address on this network, strictly enough to unlock a
    /// PC with: a private, link-local or loopback address on one of this device's own
    /// networks (never a tailnet or CGNAT one, nor one behind a VPN), or one the peer announced over mDNS here that's also on one of this
    /// device's own subnets. An address announced here once but reached later from
    /// elsewhere (a phone's mobile data address) doesn't count. Nothing does between a
    /// network change and the reading after it, so wait for that first
    /// ([`crate::usb_net::LocalNetworks::settled`]).
    pub(crate) fn is_unlock_local_ip(&self, peer: &DeviceId, ip: std::net::IpAddr) -> bool {
        self.local_nets.unchanged().is_some_and(|now| self.is_local_ip_on(peer, ip, &now.nets))
    }

    /// [`Self::is_unlock_local_ip`] by the networks as last read, for what only shows or
    /// guesses where the peer is.
    pub(crate) fn seems_local_ip(&self, peer: &DeviceId, ip: std::net::IpAddr) -> bool {
        self.is_local_ip_on(peer, ip, &self.local_nets.recent().nets)
    }

    fn is_local_ip_on(
        &self,
        peer: &DeviceId,
        ip: std::net::IpAddr,
        nets: &[crate::usb_net::LocalNet],
    ) -> bool {
        let ip = ip.to_canonical();
        if crate::session::is_private_lan_ip(ip) {
            return crate::usb_net::on_own_network(ip, nets);
        }
        if crate::session::is_tailnet_ip(ip) {
            return false;
        }
        let announced = lock(&self.lan_seen)
            .get(peer)
            .is_some_and(|(_, addrs)| addrs.iter().any(|a| a.ip().to_canonical() == ip));
        announced
            && self.endpoint.addr().ip_addrs().any(|own| {
                let own = own.ip().to_canonical();
                !own.is_loopback() && crate::session::is_same_subnet(own, ip)
            })
    }

    /// Whether `conn` may stay, on the network as it is now. Waits for that to be read.
    pub(crate) async fn is_connection_allowed(&self, conn: &Connection) -> bool {
        let peer = crate::device_id(&conn.remote_id());
        if self.bluetooth_only.here(&peer) {
            return self.connection_allowed_by(peer, conn, None).unwrap_or(false);
        }
        self.is_network_allowed(peer, conn).await
    }

    /// [`Self::is_connection_allowed`] for any device, whether or not it's only reached over
    /// Bluetooth.
    async fn is_network_allowed(&self, peer: DeviceId, conn: &Connection) -> bool {
        self.local_nets.settled().await;
        if let Some(allowed) = self.network_allowed_by(peer, conn, None) {
            return allowed;
        }
        // Fresher: the hotspot check (`is_current_gateway`) admits a peer at
        // this router, and on a Mac nothing reports joining a new network.
        let live = self.local_nets.within(crate::usb_net::LIVE_FRESH).await;
        self.network_allowed_by(peer, conn, Some(&live.gateways)).unwrap_or(false)
    }

    /// [`Self::is_connection_allowed`] by the networks as last read, for right after that
    /// was asked.
    pub(crate) fn is_connection_still_allowed(&self, conn: &Connection) -> bool {
        self.is_connection_of_still_allowed(crate::device_id(&conn.remote_id()), conn)
    }

    /// The same for a connection of `peer` with a key that isn't its own: its share sheet's.
    pub(crate) fn is_connection_of_still_allowed(&self, peer: DeviceId, conn: &Connection) -> bool {
        self.connection_allowed_by(peer, conn, Some(&self.local_nets.recent().gateways)).unwrap_or(false)
    }

    /// Closes the sessions this device doesn't allow any more: at once where that's
    /// certain, the others once the networks were read.
    pub(crate) fn close_disallowed(self: &Arc<Self>, reason: &'static [u8], why: &'static str) {
        for session in self.live_sessions() {
            let close = move |session: &Session| {
                tracing::info!(peer = %session.peer.short(), why, "closing a session that isn't allowed any more");
                session.close(CLOSE_NORMAL, reason);
            };
            if self.connection_allowed_by(session.peer, &session.conn, None) == Some(false) {
                close(&session);
                continue;
            }
            let shared = self.clone();
            self.runtime.spawn(async move {
                if !shared.is_connection_allowed(&session.conn).await {
                    close(&session);
                }
            });
        }
    }

    /// Whether `conn`, one of `peer`'s, is allowed with `gateways` as this device's routers.
    /// `None` when it depends on them and they weren't given.
    fn connection_allowed_by(
        &self,
        peer: DeviceId,
        conn: &Connection,
        gateways: Option<&[crate::session::Gateway]>,
    ) -> Option<bool> {
        // With USB only on as well, nothing is left.
        if self.bluetooth_only.here(&peer) {
            return Some(!self.usb_only() && self.runs_on_bluetooth_of(&peer, conn));
        }
        self.network_allowed_by(peer, conn, gateways)
    }

    /// [`Self::connection_allowed_by`] for any device, whether or not it's only reached over
    /// Bluetooth.
    fn network_allowed_by(
        &self,
        peer: DeviceId,
        conn: &Connection,
        gateways: Option<&[crate::session::Gateway]>,
    ) -> Option<bool> {
        if self.usb_only() {
            return Some(self.runs_on_cable_of(&peer, conn));
        }
        if self.away_mode() || self.is_usb_connection(conn) {
            return Some(true);
        }
        // Any direct LAN (or USB) path will do: a connection often reports its
        // relay path first while the direct one comes up.
        let direct: Vec<SocketAddr> = conn
            .paths()
            .iter()
            .filter(|p| !p.is_relay())
            .filter_map(|p| match p.remote_addr() {
                iroh::TransportAddr::Ip(addr) => Some(*addr),
                _ => None,
            })
            .collect();
        let (usb, ip): (Vec<SocketAddr>, Vec<SocketAddr>) =
            direct.into_iter().partition(|a| self.is_usb_addr(a));
        if usb.iter().any(|a| self.is_usb_addr_for(&peer, a)) {
            return Some(true);
        }
        if ip.is_empty() {
            return Some(false);
        }
        // On the peer's hotspot, iroh keeps one direct path and may pick the
        // peer's mobile address over its hotspot one; that path still goes
        // straight to the peer, as its router (#945).
        let note_router = |gateways: &[crate::session::Gateway]| {
            if let Some(gateway) = ip.iter().find_map(|a| crate::session::gateway_at(a.ip(), gateways)) {
                lock(&self.router_peers).insert(peer, gateway);
            }
        };
        // The heartbeat asks this every few seconds: a reading that's a while old does
        // for an address that's allowed anyway.
        if ip.iter().any(|a| self.is_allowed_peer_ip(&peer, a.ip())) {
            note_router(&self.local_nets.recent().gateways);
            return Some(true);
        }
        let gateways = gateways?;
        note_router(gateways);
        let seen = lock(&self.router_peers).get(&peer).copied();
        Some(seen.is_some_and(|g| crate::session::is_current_gateway(&g, gateways)))
    }

    pub(crate) async fn wait_connection_allowed(&self, conn: &Connection) -> bool {
        let peer = crate::device_id(&conn.remote_id());
        if !self.bluetooth_only.here(&peer) {
            return self.wait_pairing_allowed(conn).await;
        }
        // Its path is there from the start, as no other is tried.
        for _ in 0..20 {
            if self.is_connection_allowed(conn).await {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.is_connection_allowed(conn).await
    }

    /// [`Self::wait_connection_allowed`] for a connection to pair, which needs a network or a
    /// cable also with a device that's only reached over Bluetooth.
    pub(crate) async fn wait_pairing_allowed(&self, conn: &Connection) -> bool {
        if !self.usb_only() && (self.away_mode() || self.is_usb_connection(conn)) {
            return true;
        }
        let peer = crate::device_id(&conn.remote_id());
        // Up to 200 ms for a direct path, not just for the first path of any kind; the
        // cable's can come up a while after one over Wi-Fi (`path_choice`).
        for _ in 0..if self.usb_only() { 200 } else { 20 } {
            if self.is_network_allowed(peer, conn).await {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.is_network_allowed(peer, conn).await
    }

    /// Our direct addresses, for pairing links. Waits briefly for the
    /// endpoint to learn them right after startup; if no non-loopback
    /// interface is up yet (e.g. right after a PC restart while Wi-Fi is still
    /// associating), falls back to `127.0.0.1:<port>` from the bound socket.
    pub async fn direct_addrs(&self) -> Vec<SocketAddr> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let addrs: Vec<SocketAddr> = self
                .endpoint
                .addr()
                .ip_addrs()
                .copied()
                .filter(|a| self.away_mode() || self.is_pairing_addr(a.ip()))
                .collect();
            if addrs.iter().any(|a| !crate::loopback::is_this_computer(a.ip()))
                || tokio::time::Instant::now() >= deadline
            {
                if !addrs.is_empty() {
                    return addrs;
                }
                return self
                    .bound_v4_port()
                    .map(|port| vec![SocketAddr::from(([127, 0, 0, 1], port))])
                    .unwrap_or_default();
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// Whether a pairing link may name `ip`: a LAN address, or one of this
    /// device's own interface addresses on a network outside the private
    /// ranges (#774), so a phone there can reach it. Never the outside address
    /// a relay reports.
    fn is_pairing_addr(&self, ip: std::net::IpAddr) -> bool {
        crate::session::is_lan_ip(ip)
            || self.own_networks().iter().any(|net| {
                net.addr().to_canonical() == ip.to_canonical()
                    && crate::session::is_on_own_link(ip, std::slice::from_ref(net))
            })
    }
}
