// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

#[uniffi::export]
impl NectarlinkNode {
    // ---- Pairing ----

    /// Enters pairing mode and returns the link to show as a QR code.
    pub async fn pairing_start_qr(&self) -> Result<String> {
        let node = self.node.clone();
        self.run(async move { Ok(node.pairing_start_qr().await?.to_uri()) }).await
    }

    /// Pairs with the device whose pairing link was scanned.
    pub async fn pairing_join(&self, link: String) -> Result<()> {
        let node = self.node.clone();
        self.run(async move { Ok(node.pairing_join(&link).await?) }).await
    }

    /// Pairs with the device a pairing link names by comparing codes: for a
    /// link opened from outside the app. The code arrives as
    /// `Event::PairingCode`.
    pub async fn pairing_join_compared(&self, link: String) -> Result<()> {
        let node = self.node.clone();
        self.run(async move { Ok(node.pairing_join_compared(&link).await?) }).await
    }

    /// Starts nearby pairing with a discovered device in pairing mode; the
    /// code to compare arrives as `Event::PairingCode`.
    pub async fn pairing_start_nearby(&self, peer: String) -> Result<()> {
        let peer = parse_id(&peer)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.pairing_start_nearby(peer).await?) }).await
    }

    /// What the last try that ended as `PairingFailure.Unreachable` points at.
    pub fn pairing_unreached(&self) -> Option<PairingUnreached> {
        self.node.pairing_unreached().map(Into::into)
    }

    /// Answers the comparison of `code` with `peer`, and no other one.
    pub fn pairing_answer(&self, peer: String, code: String, codes_match: bool) -> Result<()> {
        Ok(self.node.pairing_answer(&parse_id(&peer)?, &code, codes_match)?)
    }

    /// Turns down the comparison of `code` with `peer` without looking at the codes:
    /// `peer` learns it was cancelled, not that they differ.
    pub fn pairing_ignore(&self, peer: String, code: String) -> Result<()> {
        self.node.pairing_ignore(&parse_id(&peer)?, &code);
        Ok(())
    }

    pub fn pairing_cancel(&self) {
        self.node.pairing_cancel();
    }

    /// Whether a list of nearby devices (pairing) is on screen: the LAN is
    /// then asked who's there often, and rarely otherwise, to save battery.
    pub fn set_discovery_fast(&self, fast: bool) {
        self.node.set_discovery_fast(fast);
    }

    /// Tells the core whether the device screen is interactive (on).
    ///
    /// When `false`, LAN discovery stays alive to answer peer queries, while
    /// periodic mDNS announcements/queries slow down to save battery.
    pub fn set_screen_interactive(&self, interactive: bool) {
        self.node.set_screen_interactive(interactive);
    }

    pub fn discovered_devices(&self) -> Vec<DiscoveredDevice> {
        self.node.discovered_devices().into_iter().map(Into::into).collect()
    }

    // ---- Paired devices ----

    pub fn paired_devices(&self) -> Result<Vec<PairedDevice>> {
        Ok(self.node.paired_devices()?.into_iter().map(Into::into).collect())
    }

    /// Devices paired again after a reinstall gave them a new ID: what the app
    /// keeps by device ID moves from the old one to the new one.
    pub fn replaced_devices(&self) -> Result<Vec<ReplacedDevice>> {
        let replaced = self.node.replaced_devices()?;
        Ok(replaced
            .into_iter()
            .map(|(old, new)| ReplacedDevice { old_id: old.to_string(), new_id: new.to_string() })
            .collect())
    }

    pub async fn unpair(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.unpair(id).await?) }).await
    }

    /// Asks paired device `id` for its part of the problem report being
    /// made; with `log`, its user is asked to share its recent log too
    /// (a `ReportLogArrived` event follows). `report_prepare` includes what
    /// came back.
    pub async fn report_ask(&self, id: String, log: bool, just_now: bool) -> ReportPeer {
        let Ok(peer) = parse_id(&id) else { return ReportPeer::Offline };
        // One that doesn't answer now has no part, not the one it sent before.
        peer_parts().remove(&peer);
        let node = self.node.clone();
        let asked = self.run(async move { Ok(node.diag_ask(peer, log, just_now).await?) }).await;
        match asked {
            Ok(part) => {
                let state = match part.log {
                    core::PeerLog::Asking => ReportPeer::Asking,
                    core::PeerLog::Busy => ReportPeer::Busy,
                    core::PeerLog::NotAsked => ReportPeer::Included,
                };
                peer_parts().insert(peer, part);
                state
            }
            Err(NectarlinkError::Unsupported) => ReportPeer::Unsupported,
            Err(_) => ReportPeer::Offline,
        }
    }

    /// This phone's user answered `id`'s request for its log.
    pub async fn report_log_answer(&self, id: String, share: bool) -> Result<()> {
        let peer = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.diag_log_answer(peer, share).await?) }).await
    }

    pub async fn ring(&self, id: String, on: bool) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.ring(id, on).await?) }).await
    }

    pub async fn stop_ringing(&self) -> Result<()> {
        let node = self.node.clone();
        self.run(async move {
            node.stop_ringing().await;
            Ok(())
        })
        .await
    }

    /// Puts a note to device `id` in the chat between them (#698); its note ID. It goes
    /// out at once when the device is connected and else when it next is: until then its
    /// timeline entry has `waiting` or `sending` as its `target`. An error means it
    /// wasn't kept.
    pub async fn send_chat(&self, id: String, text: String) -> Result<String> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.send_chat(id, text).await?) }).await
    }

    /// Lets a note that couldn't be sent to device `id` (`failed` in its `target`) wait to
    /// go out again.
    pub fn retry_chat(&self, id: String, note_id: String) -> Result<()> {
        Ok(self.node.retry_chat(parse_id(&id)?, &note_id)?)
    }

    /// Changes a note this device wrote to device `id`. One that still waits goes out with
    /// the new text.
    pub async fn edit_chat(&self, id: String, note_id: String, text: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.edit_chat(id, note_id, text).await?) }).await
    }

    /// Deletes a note in the chat with device `id`, on both. One that still waits never
    /// shows there.
    pub async fn delete_chat(&self, id: String, note_id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.delete_chat(id, note_id).await?) }).await
    }

    /// Whether paired device `id` offered `capability` (`chat.messages`, say)
    /// when it last connected: false when its app is too old for it.
    pub fn peer_offers(&self, id: String, capability: String) -> Result<bool> {
        Ok(self.node.peer_offers(parse_id(&id)?, &capability))
    }

    /// Which session paired device `id` is connected through, as a number that
    /// changes with every new session; `None` while it's offline. A link that
    /// changes on the same path can still be a new connection: when the PC's
    /// app restarts and dials again, its new session replaces the old one with
    /// no "offline" between.
    pub fn session_epoch(&self, id: String) -> Result<Option<u64>> {
        Ok(self.node.session_epoch(&parse_id(&id)?))
    }

    /// The Bluetooth beacon frames paired PC `id` may broadcast around now
    /// (`nectarlink_core::beacon`), to look for it. Empty until that PC has
    /// given its beacon secret (an older PC never does).
    pub fn peer_beacon_frames(&self, id: String) -> Result<Vec<Vec<u8>>> {
        Ok(self.node.peer_beacon_frames(parse_id(&id)?).into_iter().map(|f| f.to_vec()).collect())
    }

    /// The beacon UUIDs paired PC `id` may broadcast around now, for a PC
    /// that sends that form (macOS). Empty otherwise.
    pub fn peer_beacon_uuids(&self, id: String) -> Result<Vec<String>> {
        Ok(self.node.peer_beacon_uuids(parse_id(&id)?).iter().map(core::beacon::uuid_string).collect())
    }

    /// This phone's proximity settings for PC `id` (#862).
    pub fn proximity_settings(&self, id: String) -> Result<ProximitySettings> {
        Ok(self.node.proximity_settings(parse_id(&id)?).into())
    }

    /// Changes this phone's proximity settings for PC `id`.
    pub fn set_proximity_settings(&self, id: String, settings: ProximitySettings) -> Result<()> {
        Ok(self.node.set_proximity_settings(parse_id(&id)?, settings.into())?)
    }

    /// Whether this phone can listen for beacons now.
    pub fn set_proximity_radio(&self, radio: ProximityRadio) {
        self.node.set_proximity_radio(match radio {
            ProximityRadio::On => core::ProximityRadio::On,
            ProximityRadio::Off => core::ProximityRadio::Off,
            ProximityRadio::NoPermission => core::ProximityRadio::NoPermission,
        });
    }

    /// "I'm at <PC>" for PC `id`: near for an hour, or cancelled.
    pub fn set_proximity_override(&self, id: String, on: bool) -> Result<()> {
        self.node.set_proximity_override(parse_id(&id)?, on);
        Ok(())
    }

    /// The scanner heard `data` (manufacturer data for company `0xFFFF`, or
    /// a service UUID's 16 bytes) at `rssi_dbm`. Returns the PC's ID if it's
    /// one of this phone's PCs.
    pub fn proximity_heard(&self, data: Vec<u8>, rssi_dbm: i16) -> Option<String> {
        self.node.proximity_heard(&data, rssi_dbm).map(|id| id.to_string())
    }

    /// The PCs to listen for now. Ask again on each `Event::Proximity` and
    /// at every 15-minute window.
    pub fn proximity_scan_targets(&self) -> Vec<ProximityScanTarget> {
        self.node
            .proximity_scan_targets()
            .into_iter()
            .map(|t| ProximityScanTarget {
                pc_id: t.pc.to_string(),
                frames: t.frames.iter().map(|f| f.to_vec()).collect(),
                uuids: t.uuids.iter().map(core::beacon::uuid_string).collect(),
            })
            .collect()
    }

    /// This phone's verdict for PC `id`, once it has one.
    pub fn proximity(&self, id: String) -> Result<Option<ProximityView>> {
        Ok(self.node.proximity(parse_id(&id)?).map(Into::into))
    }

    /// The smoothed reading of PC `id`'s beacon now, for "Measure where I sit".
    pub fn proximity_median(&self, id: String) -> Result<Option<i16>> {
        Ok(self.node.proximity_median(parse_id(&id)?))
    }

    /// Whether automatic clipboard sync with PC `id` is paused because this
    /// phone is away from it.
    pub fn proximity_pauses_clipboard(&self, id: String) -> Result<bool> {
        Ok(self.node.proximity_pauses_clipboard(parse_id(&id)?))
    }

    /// Dismisses a paired phone's or tablet's notification there, after it
    /// was dismissed here (`notify.dismiss`).
    pub async fn dismiss_peer_notification(&self, id: String, key: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.dismiss_notification(id, key).await?) }).await
    }

    pub fn capabilities(&self, id: String) -> Result<Vec<Feature>> {
        Ok(features(&self.node.capabilities(parse_id(&id)?)?))
    }

    pub fn device_toggles(&self, id: String) -> Result<Vec<DeviceToggle>> {
        Ok(self
            .node
            .device_toggles(parse_id(&id)?)?
            .into_iter()
            .map(|(name, enabled)| DeviceToggle { name: name.into(), enabled })
            .collect())
    }

    pub fn set_device_toggle(&self, id: String, name: String, enabled: bool) -> Result<()> {
        Ok(self.node.set_device_toggle(parse_id(&id)?, &name, enabled)?)
    }

    /// Turns reconnecting to a paired device by itself off ("Stop
    /// reconnecting": disconnects and stays disconnected, still paired) or
    /// back on (dials it right away). Kept across restarts.
    pub fn set_reconnect(&self, id: String, on: bool) -> Result<()> {
        Ok(self.node.set_reconnect(parse_id(&id)?, on)?)
    }

    /// Reaches a paired PC over nothing but Bluetooth, or in every way again. The PC takes it
    /// over once the two are connected over Bluetooth. `Unsupported` when one of them has no
    /// Bluetooth link (`PairedDevice.can_be_bluetooth_only`). Kept across restarts.
    pub fn set_bluetooth_only(&self, id: String, on: bool) -> Result<()> {
        Ok(self.node.set_bluetooth_only(parse_id(&id)?, on)?)
    }
}

#[cfg(feature = "elevated")]
#[uniffi::export]
impl NectarlinkNode {
    /// Asks a PC this phone is plugged into over USB to start this phone's
    /// Elevated helper (`docs/protocol/elevated-usb.md`); returns its port.
    pub async fn elevated_usb_start(
        &self,
        pc_id: String,
        apk: String,
        token: String,
        grants: Vec<String>,
    ) -> Result<u16> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.elevated_usb_start(id, apk, token, grants).await?) }).await
    }

    /// Phone: whether the PC has debugging access to this phone over adb right now
    /// (`docs/protocol/elevated-usb.md` §4). `false` for a PC that can't show it.
    /// `wireless_port`: where this phone's own Wireless debugging listens, for a PC whose adb
    /// has reached this phone before and lost it.
    pub async fn has_adb_access(&self, pc_id: String, wireless_port: Option<u16>) -> Result<bool> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.has_adb_access(id, wireless_port).await?) }).await
    }
}
