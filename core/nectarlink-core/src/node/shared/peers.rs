// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Most addresses kept for one device on its own network, and as many outside it.
const MAX_KNOWN_ADDRS: usize = 12;

/// `addrs` once each, in order, up to [`MAX_KNOWN_ADDRS`] that are `local` and as many
/// that aren't, so new mobile addresses never push out the one at home. None of those
/// without `internet`.
fn merge_addrs(
    addrs: impl Iterator<Item = SocketAddr>,
    local: impl Fn(&SocketAddr) -> bool,
    internet: bool,
) -> Vec<SocketAddr> {
    let mut kept: Vec<SocketAddr> = Vec::new();
    let mut left = [if internet { MAX_KNOWN_ADDRS } else { 0 }, MAX_KNOWN_ADDRS];
    for addr in addrs {
        let left = &mut left[usize::from(local(&addr))];
        if *left > 0 && !kept.contains(&addr) {
            *left -= 1;
            kept.push(addr);
        }
    }
    kept
}

impl Shared {
    /// Stores what `peer` says about itself, and shows its current name on the clips in
    /// clipboard history too.
    pub(crate) fn update_peer_info(&self, peer: &DeviceId, info: &DeviceInfo) -> crate::Result<()> {
        let before = self.store.peer(peer).ok().flatten().map(|p| p.info.name.clone());
        self.store.update_info(peer, info)?;
        let Some(now) = self.store.peer(peer).ok().flatten() else { return Ok(()) };
        let shared_name = self
            .store
            .list_peers()
            .is_ok_and(|all| all.iter().any(|p| p.id != *peer && Some(&p.info.name) == before.as_ref()));
        let old = before.as_deref().filter(|_| !shared_name);
        if self.clipboard_history.rename_device(peer, old, &now.info.name) {
            self.emit(NodeEvent::ClipboardHistoryChanged);
        }
        Ok(())
    }

    /// Stores what a connected `peer` says about itself and tells the apps. They
    /// show what's stored, never the message itself: what kind of device it is
    /// was settled when it was paired.
    pub(crate) fn peer_described_itself(&self, peer: &DeviceId, info: &DeviceInfo) -> crate::Result<()> {
        let before = self.store.get_peer(peer)?.map(|p| p.info);
        self.update_peer_info(peer, info)?;
        let now = self.store.get_peer(peer)?.map(|p| p.info);
        if now != before
            && let Some(stored) = now
        {
            self.emit(NodeEvent::PeerInfoChanged { device: *peer, info: stored });
        }
        Ok(())
    }

    /// Adds addresses `peer` can be reached at to the ones known, for dialing. Only
    /// those this device may use as it's set now stay among them, so call it for each
    /// device when that changes; a tunnel's address goes with the tunnel.
    pub fn remember_addrs(&self, peer: &DeviceId, addrs: &[SocketAddr]) {
        self.keep_addrs(peer, addrs, true);
    }

    /// The addresses dialed for `peer` now.
    pub(crate) fn known_addrs(&self, peer: &DeviceId) -> Vec<SocketAddr> {
        let Ok(key) = crate::public_key(peer) else { return Vec::new() };
        self.memory.get_endpoint_info(key).map(|info| info.ip_addrs().copied().collect()).unwrap_or_default()
    }

    /// Whether `peer` was heard over mDNS on this network in the last `within`.
    pub(crate) fn heard_on_lan(&self, peer: &DeviceId, within: Duration) -> bool {
        // The system's search says when a device is gone, not again and again that it's here.
        self.sleep.is_listed(peer) || lock(&self.lan_heard).get(peer).is_some_and(|at| at.elapsed() < within)
    }

    /// Whether this device may dial `addr` for `peer` with the switches as they are now.
    fn may_dial(&self, peer: &DeviceId, addr: &SocketAddr) -> bool {
        if self.usb_peer_addr(peer) == Some(*addr) {
            return self.bluetooth_only.allows_network(peer) || self.is_bt_port(addr.port());
        }
        // Another tunnel's, or this computer itself.
        if self.is_usb_addr(addr) || crate::loopback::is_this_computer(addr.ip()) {
            return false;
        }
        !self.usb_only()
            && self.bluetooth_only.allows_network(peer)
            && (self.internet_on() || self.is_lan_peer_ip(peer, addr.ip()))
    }

    /// Sets what's dialed for `peer`: `addrs`, the newest, then what was known.
    /// Without `internet`, only addresses on this network.
    fn keep_addrs(&self, peer: &DeviceId, addrs: &[SocketAddr], internet: bool) {
        let Ok(key) = crate::public_key(peer) else { return };
        let known = self.known_addrs(peer);
        let all = self.usb_peer_addr(peer).into_iter().chain(addrs.iter().copied()).chain(known);
        let kept = merge_addrs(
            all.filter(|a| self.may_dial(peer, a)),
            |a| a.ip().to_canonical().is_loopback() || self.is_lan_peer_ip(peer, a.ip()),
            internet,
        );
        if kept.is_empty() && (self.internet_on() || self.usb_only() || self.bluetooth_only.here(peer)) {
            self.memory.remove_endpoint_info(key);
        } else {
            self.memory.set_endpoint_info(EndpointInfo::new(key).with_ip_addrs(kept));
        }
    }

    /// The addresses to store for `peer` after a session at `current`: those first, then
    /// the ones stored before. A day on mobile data doesn't lose the address at home,
    /// which is what finds a PC again where mDNS is blocked.
    pub(in crate::node) fn addrs_to_store(&self, peer: &DeviceId, current: &[SocketAddr]) -> Vec<SocketAddr> {
        let stored = self.store.peer(peer).ok().flatten().map(|p| p.last_addrs.clone()).unwrap_or_default();
        merge_addrs(
            current
                .iter()
                .copied()
                .chain(stored)
                .filter(|a| !self.is_usb_addr(a) && !crate::loopback::is_this_computer(a.ip())),
            |a| self.is_lan_peer_ip(peer, a.ip()),
            true,
        )
    }

    /// Removes any cached non-LAN (cellular / public IPv6 / WAN) or stale loopback
    /// addresses for `peer` so `maintain` does not repeatedly dial a dead endpoint.
    pub(crate) fn purge_non_lan_addrs(&self, peer: &DeviceId) {
        if let Ok(Some(record)) = self.store.get_peer(peer) {
            let lan_only: Vec<SocketAddr> = record
                .last_addrs
                .iter()
                .copied()
                .filter(|a| !crate::loopback::is_this_computer(a.ip()) && self.is_lan_peer_ip(peer, a.ip()))
                .collect();
            if lan_only.len() != record.last_addrs.len()
                && let Some(seen) = record.last_seen
            {
                let _ = self.store.record_seen(peer, seen, &lan_only);
            }
            self.keep_addrs(peer, &lan_only, false);
        }
    }

    /// Computes the capability matrix for a paired device from its last known
    /// capabilities, this device's state and the user's toggles.
    pub fn capability_matrix(&self, peer: &DeviceId) -> Result<CapabilityMatrix> {
        let record = self.store.get_peer(peer)?.ok_or(Error::NotPaired)?;
        let toggles = self.store.toggles(peer)?;
        let local = {
            let local = self.local.read().unwrap_or_else(|e| e.into_inner());
            DeviceFacts::new(&local.device, local.capabilities().into_iter().collect(), local.power)
        };
        let mut remote = DeviceFacts::new(&record.info, record.caps, record.power);
        // It's about whichever of the two is the iPhone.
        let mut local = local;
        (local.bridge, remote.bridge) = (self.bridges.state(peer), self.bridges.state(peer));
        let usb_only = self.usb_only();
        let mut paths = if usb_only { Vec::new() } else { vec![ConnectionPath::Lan] };
        if self.usb_peer_addr(peer).is_some()
            || self.session(peer).is_some_and(|s| s.path() == ConnectionPath::Usb)
        {
            paths.push(ConnectionPath::Usb);
        }
        if self.internet_on() {
            paths.push(ConnectionPath::Relay);
        }
        let allows = lock(&self.peer_allows).get(peer).cloned();
        Ok(features::compute(
            *peer,
            MatrixInputs {
                local: &local,
                peer: &remote,
                paths: &paths,
                toggles: &toggles,
                peer_allows: allows.as_ref(),
            },
        ))
    }

    /// Tells a peer which toggles this device has on for it
    /// (`hello.update.allows`), so it can show what's waiting on this side.
    pub(crate) async fn send_allows(&self, session: &Arc<Session>) {
        let Ok(toggles) = self.store.toggles(&session.peer) else { return };
        let allows = features::DEVICE_TOGGLES
            .iter()
            .filter(|(name, default)| toggles.get(*name).copied().unwrap_or(*default))
            .map(|(name, _)| (*name).to_owned())
            .collect();
        let update = HelloUpdate {
            allows: Some(allows),
            usb_only: Some(self.usb_only()),
            bluetooth_only: self.bluetooth_only_for(&session.peer),
            ..Default::default()
        };
        if let Ok(env) = Envelope::new(types::HELLO_UPDATE, &update) {
            let _ = session.send(env).await;
        }
    }

    /// Tells a peer what this device offers it now, and its power level if that changed too.
    pub(in crate::node) async fn send_capabilities(&self, session: &Session, power: Option<PowerLevel>) {
        let caps = Some(self.capabilities_for(&session.peer));
        let update = HelloUpdate { caps, power, ..Default::default() };
        if let Ok(env) = Envelope::new(types::HELLO_UPDATE, &update)
            && let Err(e) = session.send(env).await
        {
            tracing::debug!(peer = %session.peer.short(), error = %e, "can't say what this device offers");
        }
    }

    /// Stores what a peer announced it allows this device, and recomputes
    /// its matrix. The matrix goes out even when it's the same (a switch
    /// behind another one that's off changes nothing in it), so Settings
    /// shows what the peer allows now.
    pub(crate) fn peer_allows_changed(&self, peer: &DeviceId, allows: Vec<String>) {
        let allows = features::sanitize_allows(allows);
        let changed = lock(&self.peer_allows).insert(*peer, allows.clone()).as_ref() != Some(&allows);
        if changed {
            self.emit_capabilities(peer, true);
        }
    }

    /// Whether `peer` has its switch `toggle` for this device on, if it said.
    pub(crate) fn allows_us(&self, peer: &DeviceId, toggle: &str) -> Option<bool> {
        lock(&self.peer_allows).get(peer).map(|allows| allows.contains(toggle))
    }

    /// Recomputes a device's capability matrix and emits it if it changed.
    pub fn refresh_capabilities(&self, peer: &DeviceId) {
        self.emit_capabilities(peer, false);
    }

    /// Recomputes a device's capability matrix and emits it if it changed,
    /// or `always`.
    fn emit_capabilities(&self, peer: &DeviceId, always: bool) {
        let matrix = match self.capability_matrix(peer) {
            Ok(matrix) => matrix,
            Err(Error::NotPaired) => return,
            Err(e) => {
                tracing::warn!(peer = %peer.short(), error = %e, "failed to compute capabilities");
                return;
            }
        };
        let changed = lock(&self.matrices).insert(*peer, matrix.clone()).as_ref() != Some(&matrix);
        if changed || always {
            self.emit(NodeEvent::Capabilities(matrix));
        }
    }

    /// Recomputes every paired device's matrix (after a local change).
    pub(in crate::node) fn refresh_all_capabilities(&self) {
        match self.store.list_peers() {
            Ok(peers) => peers.iter().for_each(|p| self.refresh_capabilities(&p.id)),
            Err(e) => tracing::warn!(error = %e, "failed to list peers"),
        }
    }

    /// Whether a magic packet can wake `stored`: it goes over the network.
    pub(crate) fn can_wake(&self, stored: &crate::store::PeerRecord) -> bool {
        stored.wake_info.as_ref().is_some_and(|w| !w.macs.is_empty()) && !self.bluetooth_only.here(&stored.id)
    }

    /// A stored device as the apps show it.
    pub(in crate::node) fn paired_device(&self, stored: crate::store::PeerRecord) -> PairedDevice {
        PairedDevice {
            link: self.link(&stored.id, stored.last_seen),
            can_wake: self.can_wake(&stored),
            reconnect: self.reconnects(&stored.id),
            bluetooth_only: self.bluetooth_only.here(&stored.id),
            bluetooth_only_there: !self.bluetooth_only.here(&stored.id)
                && self.bluetooth_only.there(&stored.id),
            can_be_bluetooth_only: self.may_keep_to_bluetooth(&stored),
            removed_by_peer: self.removed_by_peer(&stored.id),
            sleeps: peer_sleeps(&stored),
            asleep: self.is_asleep(&stored.id),
            too_old: self.is_too_old(&stored),
            id: stored.id,
            info: stored.info,
            paired_at: stored.paired_at,
        }
    }

    /// Stores a newly paired device and starts keeping it connected. `place` tells it
    /// from other accounts on the same computer, and from other computers with a copy of
    /// its system.
    pub async fn complete_pairing(
        self: &Arc<Self>,
        peer: DeviceId,
        info: DeviceInfo,
        place: &Place,
    ) -> Result<()> {
        // The version was for the pairing alone; each session says it.
        let info = DeviceInfo { app: None, ..info.sanitized() };
        let paired_at = crate::now_unix();
        let mut reassigned_queue = false;
        // The same physical device paired again (after a reinstall it has a new identity):
        // move its history and queue to the new pairing and forget the old one. Only the
        // install ID, the account and the computer decide; same-name devices (two family
        // phones) stay separate. All in one step: if storing the new pairing fails, the old one is
        // untouched.
        let online_peers: Vec<DeviceId> = self.live_sessions().into_iter().map(|s| s.peer).collect();
        let replaced = self.store.upsert_peer_skipping(&peer, &info, place, paired_at, &online_peers)?;
        for old in replaced {
            let _ = self.store.reassign_timeline(&old, &peer);
            let _ = self.store.reassign_send_queue_peer(&old, &peer);
            let _ = self.store.reassign_cancelled_transfers_peer(&old, &peer);
            {
                let mut cancelled = lock(&self.cancelled_transfers);
                let moved: Vec<String> =
                    cancelled.iter().filter(|(p, _)| *p == old).map(|(_, id)| id.clone()).collect();
                for id in moved {
                    cancelled.remove(&(old, id.clone()));
                    cancelled.insert((peer, id));
                }
            }
            reassigned_queue = true;
            let _ = self.forget_peer(&old).await;
            // Its row is already gone, so forget_peer doesn't announce it.
            self.emit(NodeEvent::DeviceRemoved(old));
        }
        tracing::info!(peer = %peer.short(), "paired");
        // It may have removed this device before; now they're paired again.
        self.dialed_as_paired(peer);
        // Whoever pairs wants the two connected, so an earlier "Stop reconnecting" ends
        // here. Kept, it would turn away the device just paired (#1730, #1750).
        let reconnect_on = !self.reconnects(&peer);
        if reconnect_on {
            self.store.set_toggle(&peer, RECONNECT_TOGGLE, true)?;
            tracing::info!(peer = %peer.short(), on = true, "reconnecting");
            lock(&self.dial_failures).remove(&peer);
            self.emit(NodeEvent::ReconnectChanged { device: peer, on: true });
            self.relay_scope.notify_one();
        }
        self.end_bluetooth_only_for_pairing(&peer)?;
        // As it is now: one paired already can still be connected, and no change of
        // its link follows to say so.
        let stored = self.store.get_peer(&peer)?.ok_or(Error::NotPaired)?;
        let device = self.paired_device(stored);
        self.emit(NodeEvent::DeviceAdded(device.clone()));
        self.emit(NodeEvent::Pairing(PairingEvent::Paired(device)));
        if reassigned_queue {
            self.emit(NodeEvent::QueueChanged);
        }
        // The nearby list on either side would keep offering the device it
        // just paired with until the mDNS entry expired (#514).
        if lock(&self.discovered).remove(&peer).is_some() {
            self.emit(NodeEvent::DiscoveryExpired(peer));
        }
        self.start_supervisor(peer);
        if reconnect_on {
            self.wake_supervisor_for_pairing(&peer);
        } else {
            self.wake_supervisor(&peer);
        }
        self.queue_notify.notify_waiters();
        Ok(())
    }

    /// This PC's beacon secret, made the first time it's needed.
    pub(crate) fn beacon_key(&self) -> Result<[u8; 32]> {
        let mut cached = lock(&self.beacon_key);
        if let Some(key) = *cached {
            return Ok(key);
        }
        let key = match self.store.own_beacon_key()? {
            Some(key) => key,
            None => {
                let key = crate::beacon::new_key();
                self.store.set_own_beacon_key(&key)?;
                key
            }
        };
        *cached = Some(key);
        Ok(key)
    }

    /// A new beacon secret, when this PC has one, for the phones still
    /// paired: a removed phone can't recognise the beacon any more.
    async fn renew_beacon_key(self: &Arc<Self>) {
        if !matches!(self.store.own_beacon_key(), Ok(Some(_))) {
            return;
        }
        let key = crate::beacon::new_key();
        if let Err(e) = self.store.set_own_beacon_key(&key) {
            tracing::warn!(error = %e, "can't renew the beacon secret");
            return;
        }
        *lock(&self.beacon_key) = Some(key);
        for session in self.live_sessions() {
            crate::beacon::send_key(self, &session).await;
        }
    }

    /// Removes a paired device locally (after we or the peer unpaired).
    pub async fn forget_peer(self: &Arc<Self>, peer: &DeviceId) -> Result<()> {
        let peer_name = self.peer_name(peer);
        // The Elevated helper this PC started for it over the cable goes too.
        crate::elevated_usb::stop_for_peer(self, peer);
        let linux_cleanup = self.linux_unlock_activity.begin_cleanup(*peer);
        // Keys a phone kept to unlock that PC (ADR 0009). The PC's sealed
        // passwords go with the device's row.
        {
            let (platform, pc) = (self.platform.clone(), *peer);
            let _ = tokio::task::spawn_blocking(move || platform.unlock_forget(&pc, None)).await;
        }
        let dropped_count = self
            .store
            .list_send_queue(Some(peer))
            .map(|items| {
                u32::try_from(
                    items
                        .iter()
                        .filter(|i| {
                            matches!(i.status, crate::QueueStatus::Waiting | crate::QueueStatus::Sending)
                        })
                        .count(),
                )
                .unwrap_or(u32::MAX)
            })
            .unwrap_or(0);
        // A receive that runs reports its own end. One that's paused or waiting
        // has nobody left to, so its row and partial files end here.
        let mut unfinished: Vec<transfer::Transfer> = Vec::new();
        lock(&self.transfers).retain(|_, ctrl| {
            if &ctrl.peer != peer {
                return true;
            }
            ctrl.cancel.cancel();
            if ctrl.direction == transfer::Direction::Incoming && !ctrl.running {
                unfinished.extend(ctrl.paused_transfer.take().or_else(|| ctrl.last.take()));
            }
            false
        });
        for mut stopped in unfinished {
            self.remove_incoming_staging_for(*peer, &stopped.id).await;
            stopped.state = transfer::TransferState::Cancelled;
            self.emit(NodeEvent::Transfer(stopped));
        }
        lock(&self.cancelled_transfers).retain(|(p, _)| p != peer);
        // One transaction: an error leaves both the device and its queue.
        let (existed, dropped_queue) = self.store.remove_peer_with_queue(peer)?;
        for (id, _) in &dropped_queue {
            transfer::cleanup_staging_id(self, id);
        }
        if let Some(sup) = lock(&self.supervisors).remove(peer) {
            sup.cancel.cancel();
        }
        if let Some(session) = lock(&self.sessions).remove(peer) {
            session.close(CLOSE_NORMAL, UNPAIRED);
        }
        if existed {
            // They'd still have it, and would bring it back.
            if let Err(e) = self.store.drop_copies() {
                tracing::warn!(error = %e, "can't remove the copies of the database yet");
            }
            self.renew_beacon_key().await;
        }
        if existed {
            // Notes still waiting for it show as not sent now.
            self.emit(NodeEvent::TimelineChanged);
        }
        let (platform, pc) = (self.platform.clone(), *peer);
        let _ = tokio::task::spawn_blocking(move || {
            let _cleanup = linux_cleanup;
            platform.linux_unlock_forget(&pc, None);
        })
        .await;
        if let Ok(key) = crate::public_key(peer) {
            self.memory.remove_endpoint_info(key);
        }
        lock(&self.links).remove(peer);
        self.sleep.forget(peer);
        self.drop_send_helper(peer);
        self.end_visit(peer);
        lock(&self.lan_seen).remove(peer);
        lock(&self.lan_heard).remove(peer);
        lock(&self.mdns_retried).remove(peer);
        lock(&self.dial_failures).remove(peer);
        lock(&self.declined_by_peer).remove(peer);
        lock(&self.cable_only_there).remove(peer);
        self.bluetooth_only.forget(peer);
        lock(&self.go_along).remove(peer);
        lock(&self.removed_by_peer).remove(peer);
        lock(&self.router_peers).remove(peer);
        self.hotspots.forget(peer);
        lock(&self.matrices).remove(peer);
        lock(&self.peer_allows).remove(peer);
        self.bridges.forget(peer);
        self.doorbell.gone(peer);
        lock(&self.remote).remove_peer(peer);
        // The session was taken out above, so `on_session_end` leaves this
        // here: a one-time "show my screen", say, must not outlive the pairing.
        self.forget_session_state(peer);
        lock(&self.mirror_runs).forget(peer);
        self.proximity.forget(peer);
        lock(&self.storage).forget_saves(peer);
        self.deck.forget_peer(peer);
        self.shown_calls.forget(peer);
        self.wallpaper.forget(peer);
        self.sound_not_carried(peer);
        let peer_id = *peer;
        self.stop_local_ring_if(move |ring| ring.peer == peer_id).await;
        self.notifications.clear_peer(peer);
        self.stop_session_streams(peer);
        // Unpaired, it's a LocalSend device like any other again.
        if lock(&self.paired_localsend).remove(peer).is_some() {
            self.emit(NodeEvent::LocalSendChanged);
        }
        if !dropped_queue.is_empty() {
            self.emit(NodeEvent::QueueChanged);
            if dropped_count > 0 {
                self.emit(NodeEvent::QueueDroppedOnUnpair { peer: *peer, peer_name, dropped_count });
            }
        }
        if existed {
            self.emit(NodeEvent::DeviceRemoved(*peer));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_mobile_addresses_never_push_out_the_one_at_home() {
        let addr = |s: &str| -> SocketAddr { s.parse().unwrap() };
        let local = |a: &SocketAddr| crate::session::is_lan_ip(a.ip());
        let home = addr("192.168.1.20:4000");
        let mobile: Vec<SocketAddr> =
            (0..40u16).map(|n| addr(&format!("203.0.113.9:{}", 5000 + n))).collect();
        let all = || mobile.iter().chain(&mobile).copied().chain([home]);
        let kept = merge_addrs(all(), local, true);
        assert_eq!(kept.len(), MAX_KNOWN_ADDRS + 1);
        assert_eq!(kept[0], mobile[0], "the newest first");
        assert!(kept.contains(&home));
        assert_eq!(merge_addrs(all(), local, false), [home]);
    }
}
