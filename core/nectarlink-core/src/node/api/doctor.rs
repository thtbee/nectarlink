// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Node {
    // ---- Connection Doctor diagnostics ----

    /// Returns LAN mDNS sighting and consecutive dial failure diagnostics for `peer`.
    pub fn peer_diagnostics(&self, peer: &DeviceId) -> PeerDiagnostics {
        let mdns_addrs =
            lock(&self.shared.lan_seen).get(peer).map(|(_, addrs)| addrs.clone()).unwrap_or_default();
        // From when it was last heard: `lan_seen` is stamped again by every dial that
        // finds it in mDNS's cache, also while the device is off.
        let mdns_seen_ago_secs = lock(&self.shared.lan_heard).get(peer).map(|at| at.elapsed().as_secs());
        let dial_failures = lock(&self.shared.dial_failures).get(peer).copied().unwrap_or(0);
        let declined_by_peer = lock(&self.shared.declined_by_peer).contains(peer);
        let gateways = self.shared.default_gateways();
        let seen_at = lock(&self.shared.router_peers).get(peer).copied();
        let is_router = crate::session::is_peer_router(&mdns_addrs, seen_at.as_ref(), &gateways);
        let removed_by_peer = self.shared.removed_by_peer(peer);
        let reached_here_before = self.shared.store.peer(peer).ok().flatten().is_some_and(|record| {
            let reached = |ip: std::net::IpAddr| {
                record.last_addrs.iter().any(|a| a.ip().to_canonical() == ip.to_canonical())
            };
            mdns_addrs.iter().any(|a| reached(a.ip()))
        });
        PeerDiagnostics {
            mdns_seen_ago_secs,
            mdns_addrs,
            dial_failures,
            declined_by_peer,
            removed_by_peer,
            is_router,
            reached_here_before,
        }
    }

    /// Records a LAN discovery sighting for `peer` (e.g. from mDNS or LocalSend).
    pub fn record_lan_sighting(&self, peer: DeviceId, addrs: Vec<SocketAddr>) {
        let now = std::time::Instant::now();
        remember_sighting(&mut lock(&self.shared.lan_seen), peer, (now, addrs), |(at, _)| *at);
        remember_sighting(&mut lock(&self.shared.lan_heard), peer, now, |at| *at);
    }

    /// Increments the consecutive dial failure counter for `peer`.
    pub fn record_dial_failure(&self, peer: DeviceId) {
        *lock(&self.shared.dial_failures).entry(peer).or_insert(0) += 1;
    }
}
