// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Node {
    /// Sends a request to a connected device. If the connection is replaced
    /// mid-request (e.g. a duplicate connection was resolved), retries once
    /// on the new one, so requests must be idempotent.
    pub(in crate::node) async fn request(&self, peer: DeviceId, env: Envelope) -> Result<Envelope> {
        let first = self.connected(&peer)?;
        #[cfg(feature = "test-support")]
        self.shared.holds.pass("request.send").await;
        match first.request_tracked(env.clone(), REQUEST_TIMEOUT).await {
            // The connection was replaced before the request went out: send it
            // on the new one. Once it went out it may have run (a reply to a
            // chat, a notification's action), so it isn't sent twice.
            (Err(Error::Offline), false) => match self.shared.session(&peer) {
                Some(next) if !Arc::ptr_eq(&next, &first) => next.request(env, REQUEST_TIMEOUT).await,
                _ => Err(Error::Offline),
            },
            (other, _) => other,
        }
    }

    /// Which session `peer` is connected through, as a number that changes
    /// with every new session; `None` while it's offline. A `LinkChanged`
    /// that keeps the path can still be a new connection: when the peer's
    /// app restarts and dials again, the new session replaces the old one
    /// and no "offline" goes out between them. Comparing this tells the two
    /// apart from a new round-trip time on the same session.
    pub fn session_epoch(&self, peer: &DeviceId) -> Option<u64> {
        self.shared.session(peer).map(|s| s.epoch)
    }

    /// Whether `peer` is reached without the internet: over a cable, Bluetooth, or a direct
    /// path to an address of this network or a private one, a tailnet included. A relay
    /// never counts, nor does a direct path across the internet, although both of its ends
    /// show it as [`ConnectionPath::Lan`]. `None` while it's offline, and for the moment no
    /// path is chosen yet.
    pub fn is_near(&self, peer: &DeviceId) -> Option<bool> {
        let session = self.shared.session(peer)?;
        let here = session.selected_direct_addr().map(|addr| self.shared.is_lan_peer_ip(peer, addr.ip()));
        near(session.path(), here)
    }

    /// How many heartbeat pings this device sent `peer` on the current
    /// session (tests: a quiet healthy link sends none after the first).
    #[doc(hidden)]
    pub fn heartbeat_pings(&self, peer: &DeviceId) -> u64 {
        self.connected(peer).map_or(0, |s| s.heartbeat_pings.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Whether this side of the link with `peer` rests (tests).
    #[doc(hidden)]
    pub fn link_rests(&self, peer: &DeviceId) -> bool {
        self.shared.session(peer).is_some_and(|s| s.is_resting())
    }

    /// The packets this device sent `peer` and got from it on the current connection,
    /// QUIC's own included (tests and benchmarks).
    #[doc(hidden)]
    pub fn link_packets(&self, peer: &DeviceId) -> Option<(u64, u64)> {
        let stats = self.shared.session(peer)?.conn.stats();
        Some((stats.udp_tx.datagrams, stats.udp_rx.datagrams))
    }

    /// What the current session with `peer` carried on its control stream
    /// since it started, by message type, busiest first (empty when not
    /// connected). Types and counts only.
    pub fn link_traffic(&self, peer: &DeviceId) -> Vec<crate::LinkTraffic> {
        self.shared.session(peer).map(|s| s.traffic.totals()).unwrap_or_default()
    }

    pub(in crate::node) fn connected(&self, peer: &DeviceId) -> Result<Arc<Session>> {
        if !self.shared.store.is_paired(peer)? {
            return Err(Error::NotPaired);
        }
        self.shared.session(peer).ok_or(Error::Offline)
    }

    /// Like [`connected`](Self::connected), but waits up to [`STREAM_RECONNECT_WAIT`]
    /// for a connection that just dropped or was replaced to come back.
    ///
    /// Woken when a session starts or ends (`queue_notify`), not by polling.
    pub(in crate::node) async fn connected_soon(&self, peer: &DeviceId) -> Result<Arc<Session>> {
        let deadline = tokio::time::Instant::now() + STREAM_RECONNECT_WAIT;
        let found = wait_until_notified(&self.shared.queue_notify, deadline, &self.shared.cancel, || {
            match self.connected(peer) {
                Err(Error::Offline) => None,
                other => Some(other),
            }
        })
        .await;
        found.unwrap_or(Err(Error::Offline))
    }
}

/// `here`: whether the direct path in use ends on this network, `None` with none chosen.
fn near(path: ConnectionPath, here: Option<bool>) -> Option<bool> {
    match path {
        ConnectionPath::Usb | ConnectionPath::UsbNetwork | ConnectionPath::Bluetooth => Some(true),
        ConnectionPath::Relay => Some(false),
        ConnectionPath::Lan => here,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_direct_path_across_the_internet_is_not_near() {
        assert_eq!(near(ConnectionPath::Lan, Some(true)), Some(true));
        assert_eq!(near(ConnectionPath::Lan, Some(false)), Some(false));
        assert_eq!(near(ConnectionPath::Lan, None), None, "no path chosen yet");
        assert_eq!(near(ConnectionPath::Relay, None), Some(false));
        for cable in [ConnectionPath::Usb, ConnectionPath::UsbNetwork, ConnectionPath::Bluetooth] {
            assert_eq!(near(cable, None), Some(true), "{cable:?}");
        }
    }
}
