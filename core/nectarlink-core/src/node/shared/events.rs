// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Shared {
    pub fn emit(&self, event: NodeEvent) {
        lock(&self.latest).note(&event);
        crate::diag::health::observe(&event);
        // No subscribers is fine; events are a UI convenience.
        let _ = self.events.send(event);
    }

    /// What happens from now on, for code that waits for something.
    pub(crate) fn subscribe(&self) -> tokio::sync::broadcast::Receiver<NodeEvent> {
        self.events.subscribe()
    }

    pub(crate) fn desired_mdns_cadence(&self) -> (bool, Duration) {
        use std::sync::atomic::Ordering::Relaxed;
        let fast = self.discovery_fast.load(Relaxed);
        let interactive = self.screen_interactive.load(Relaxed);
        (fast, mdns_cadence(fast, interactive))
    }

    /// Whether this device can be paired with nearby right now: it shows a
    /// pairing code (its pairing screen is open) or a list of nearby devices.
    pub(in crate::node) fn open_to_nearby_pairing(&self) -> bool {
        self.discovery_fast.load(std::sync::atomic::Ordering::Relaxed) || self.pairing.is_hosting()
    }

    /// The name this device announces on the LAN now: its own while LAN
    /// discovery runs and it's open to nearby pairing, none otherwise.
    pub(in crate::node) fn lan_announcement(&self) -> Option<UserData> {
        if lock(&self.lan_discovery).is_none() || !self.open_to_nearby_pairing() {
            return None;
        }
        self.announced_name()
    }

    /// This device's name as an announcement can carry it.
    pub(in crate::node) fn announced_name(&self) -> Option<UserData> {
        lan_name(&self.local.read().unwrap_or_else(|e| e.into_inner()).device.name)
    }

    /// Puts this device's name in its mDNS announcement while it's open to
    /// nearby pairing, and takes it out again after. Anyone on the network
    /// sees what mDNS announces, and a name like "Bee's Galaxy S24" says
    /// whose device it is; paired devices find each other by ID and already
    /// know each other's names. Call after anything [`Self::lan_announcement`]
    /// reads changes.
    pub(crate) fn announce_name_on_lan(&self) {
        if self.endpoint.is_closed() {
            return;
        }
        let _switch = lock(&self.mdns_switch);
        self.endpoint.set_user_data_for_address_lookup(self.lan_announcement());
        self.system_announcement_changed();
    }

    /// A device not paired with this one was seen on the LAN, with the name
    /// it announces. Only a device open to pairing announces one (versions
    /// before 0.1.7 always do), and only those can be paired with nearby, so
    /// one without a name leaves the nearby list.
    pub(in crate::node) fn lan_device_seen(&self, id: DeviceId, name: Option<String>) {
        let Some(name) = name else {
            if self.usb_peer_addr(&id).is_none() && lock(&self.discovered).remove(&id).is_some() {
                self.emit(NodeEvent::DiscoveryExpired(id));
            }
            return;
        };
        self.keep_discovered(DiscoveredDevice { id, name: Some(name) });
    }

    /// Puts `device` in the nearby list. Anything on the network can announce itself, so
    /// past [`MAX_LAN_SIGHTINGS`] the one heard from longest ago leaves it, never one on
    /// a cable.
    pub(in crate::node) fn keep_discovered(&self, device: DiscoveredDevice) {
        let id = device.id;
        let (is_new, gone) = {
            let heard = lock(&self.lan_heard).clone();
            let mut all = lock(&self.discovered);
            let gone = (!all.contains_key(&id) && all.len() >= MAX_LAN_SIGHTINGS)
                .then(|| {
                    all.keys()
                        .filter(|id| self.usb_peer_addr(id).is_none())
                        .min_by_key(|id| heard.get(id).copied())
                        .copied()
                })
                .flatten();
            if let Some(gone) = gone {
                all.remove(&gone);
            }
            (all.insert(id, device.clone()).as_ref() != Some(&device), gone)
        };
        if let Some(gone) = gone {
            self.emit(NodeEvent::DiscoveryExpired(gone));
        }
        if is_new {
            self.emit(NodeEvent::Discovered(device));
        }
    }

    pub(crate) fn peer_name(&self, peer: &DeviceId) -> String {
        self.store
            .get_peer(peer)
            .ok()
            .flatten()
            .map(|p| p.info.name)
            .or_else(|| self.localsend.peer_name(peer))
            .unwrap_or_else(|| peer.short())
    }

    pub(crate) fn record_timeline(&self, mut entry: crate::timeline::NewTimelineEntry) -> Option<i64> {
        if entry.device_name.is_empty() {
            entry.device_name = self.peer_name(&entry.device_id);
        }
        let id = self.store.insert_timeline(&entry, crate::now_unix()).ok()?;
        self.emit(NodeEvent::TimelineChanged);
        Some(id)
    }

    pub(crate) fn record_timeline_clip(
        &self,
        peer: DeviceId,
        peer_name: &str,
        incoming: bool,
        detail: &str,
        clip_id: String,
        evicted_ids: Vec<String>,
    ) {
        // A first clip, or the only one left, sets when the next one expires.
        self.clipboard_expiry.notify_one();
        for evicted in evicted_ids {
            let _ = self.store.delete_timeline_by_ref(&evicted);
        }
        let _ = self.store.delete_timeline_by_ref(&clip_id);
        let _ = self.record_timeline(crate::timeline::NewTimelineEntry {
            kind: crate::TimelineKind::Clip,
            device_id: peer,
            device_name: peer_name.to_owned(),
            incoming,
            timestamp: crate::now_unix(),
            title: String::new(),
            detail: detail.to_owned(),
            target: String::new(),
            size_bytes: 0,
            duration_secs: 0,
            ref_id: Some(clip_id.clone()),
        });
        // Clearing history can race the timeline insert after a clip is recorded.
        if self.clipboard_history.entry(&clip_id).is_none()
            && self.store.delete_timeline_by_ref(&clip_id).unwrap_or(false)
        {
            self.emit(NodeEvent::TimelineChanged);
        }
    }

    pub(crate) fn notify_clipboard_pruned(&self, removed: Vec<String>) {
        if removed.is_empty() {
            return;
        }
        for id in removed {
            let _ = self.store.delete_timeline_by_ref(&id);
        }
        self.emit(NodeEvent::ClipboardHistoryChanged);
        self.emit(NodeEvent::TimelineChanged);
    }

    pub(crate) fn finish_timeline_session(&self, row_id: i64, duration_secs: u64) {
        if self.store.update_timeline_duration(row_id, duration_secs.max(1)).unwrap_or(false) {
            self.emit(NodeEvent::TimelineChanged);
        }
    }

    /// No Wi-Fi, Ethernet, VPN or own hotspot, and no mobile data allowed: nothing a dial
    /// could reach, so reconnecting waits instead of trying every two minutes
    /// (#397). A cable to the PC still counts.
    pub(crate) fn nothing_to_dial(&self, peer: &DeviceId) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let no_cable = self.usb_peer_addr(peer).is_none() && !self.usb_tunnel_inbound(peer);
        (self.usb_only()
            || self.bluetooth_only.here(peer)
            || (!self.local_network.load(Relaxed) && !self.away_mode.load(Relaxed)))
            && no_cable
    }

    /// Wakes every reconnect loop for a change on this device: its network
    /// came back or changed, or a setting that decides what it may dial.
    pub(crate) fn nudge_reconnect(&self) {
        for supervisor in lock(&self.supervisors).values() {
            supervisor.own_change.store(true, std::sync::atomic::Ordering::Relaxed);
            supervisor.wake.notify_one();
        }
    }
}
