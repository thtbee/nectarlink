// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Node {
    // ---- Files (docs/protocol/files.md) ----

    /// Sends files to a paired device; returns the transfer's ID. Progress
    /// and the outcome arrive as [`NodeEvent::Transfer`]; the transfer
    /// waits for the device to connect and resumes after interruptions.
    pub async fn send_files(&self, peer: DeviceId, files: Vec<transfer::OutgoingFile>) -> Result<String> {
        transfer::send(&self.shared, peer, files).await
    }

    /// Hands off a document to a paired device and asks the receiver to open it
    /// with the default application once it arrives (`docs/protocol/files.md`).
    pub async fn send_handoff_files(
        &self,
        peer: DeviceId,
        files: Vec<transfer::OutgoingFile>,
    ) -> Result<String> {
        transfer::send_handoff(&self.shared, peer, files).await
    }

    /// Sends files another app on this device handed over: the receiver saves
    /// them, but doesn't put them on its clipboard ([`transfer::is_from_app`]).
    pub async fn send_files_from_app(
        &self,
        peer: DeviceId,
        files: Vec<transfer::OutgoingFile>,
    ) -> Result<String> {
        transfer::send_from_app(&self.shared, peer, files).await
    }

    /// Sends files to a paired device and asks it to show its share chooser
    /// once they arrive. Receivers without a chooser still save the files.
    pub async fn send_share_files(
        &self,
        peer: DeviceId,
        files: Vec<transfer::OutgoingFile>,
    ) -> Result<String> {
        transfer::send_share(&self.shared, peer, files).await
    }

    /// Sends a voice recording and its markers to a paired PC; returns the
    /// transfer's ID. Progress and the outcome arrive as
    /// [`NodeEvent::Transfer`]; the transfer waits for the PC to connect and
    /// resumes after interruptions.
    pub async fn send_recording(
        &self,
        peer: DeviceId,
        file: transfer::OutgoingFile,
        markers: Vec<transfer::RecordingMarker>,
    ) -> Result<String> {
        transfer::send_recording(&self.shared, peer, file, markers).await
    }

    /// Accepts an incoming transfer waiting for user confirmation (LocalSend).
    /// False when none with that ID is waiting (any more).
    pub fn accept_transfer(&self, id: &str) -> bool {
        self.shared.localsend.resolve_transfer_approval(id, true)
    }

    /// Pauses an active transfer in either direction, preserving partial files
    /// on the receiver so it can be resumed later. Unknown IDs are ignored.
    pub fn pause_transfer(&self, id: &str) {
        if let Some(ctrl) = lock(&self.shared.transfers).get(id) {
            let _ = ctrl.paused.send(true);
        }
    }

    /// Resumes a manually paused transfer in either direction. Unknown IDs are ignored.
    pub fn resume_transfer(&self, id: &str) {
        let target = {
            let mut map = lock(&self.shared.transfers);
            if let Some(ctrl) = map.get_mut(id) {
                if ctrl.peer != DeviceId([0; 32])
                    && lock(&self.shared.cancelled_transfers).contains(&(ctrl.peer, id.to_owned()))
                {
                    return;
                }
                let _ = ctrl.paused.send(false);
                // An incoming one keeps what it showed until the sender
                // offers it again (that replaces the record): if the sender
                // no longer has it, Cancel still ends the row (#1055).
                if ctrl.direction == transfer::Direction::Outgoing {
                    ctrl.paused_transfer = None;
                }
                (!ctrl.local_only).then_some((ctrl.peer, ctrl.direction))
            } else {
                None
            }
        };
        if let Some((peer, transfer::Direction::Incoming)) = target
            && peer != DeviceId([0; 32])
            && let Some(session) = self.shared.session(&peer)
            && let Ok(env) = Envelope::new(
                types::FILES_RESUME,
                &nectarlink_protocol::messages::FilesControl { id: id.to_owned() },
            )
        {
            self.shared.runtime.spawn(async move {
                let _ = session.send(env).await;
            });
        }
    }

    /// Cancels a transfer in either direction (or declines a pending incoming
    /// LocalSend transfer). Unknown IDs are ignored.
    pub fn cancel_transfer(&self, id: &str) {
        let _ = self.shared.cancel_queue_or_transfer(id);
    }

    // ---- Persistent outgoing send queue ----

    /// Lists items in the persistent outgoing send queue (ordered by `seq ASC`),
    /// optionally filtered to a single paired `peer`.
    pub fn send_queue(&self, peer: Option<DeviceId>) -> Result<Vec<crate::QueueItem>> {
        self.shared.store.list_send_queue(peer.as_ref())
    }

    /// Returns the ID of the most recently queued active (`Waiting` or `Sending`)
    /// item for `peer`, if any.
    pub fn latest_queued_id_for_peer(&self, peer: DeviceId) -> Option<String> {
        self.shared
            .store
            .list_send_queue(Some(&peer))
            .ok()?
            .into_iter()
            .rev()
            .find(|i| matches!(i.status, crate::QueueStatus::Waiting | crate::QueueStatus::Sending))
            .map(|i| i.id)
    }

    /// Cancels and removes a single item from the outgoing send queue (and cancels
    /// its active file transfer and cleans up staged files if applicable).
    pub fn cancel_queue_item(&self, id: &str) -> Result<bool> {
        self.shared.cancel_queue_or_transfer(id)
    }

    /// Cancels one file of a queued send of several: file `index` of
    /// [`QueueItem::files`](crate::QueueItem::files), `name` being its name there. The
    /// others still go; the last one left takes the send with it. `false`, and nothing
    /// changes, once the send [began](crate::QueueItem::started) or lists another file there.
    pub fn cancel_queued_file(&self, id: &str, index: u32, name: &str) -> Result<bool> {
        self.shared.cancel_queued_file(id, index as usize, name)
    }

    /// Cancels all active (`Waiting` or `Sending`) items in the outgoing send queue
    /// (optionally filtered to `peer`) and returns the number of items cancelled.
    pub fn cancel_all_queue_items(&self, peer: Option<DeviceId>) -> Result<u32> {
        let items = self.shared.store.list_send_queue(peer.as_ref())?;
        let mut count: u32 = 0;
        for item in items {
            if matches!(item.status, crate::QueueStatus::Waiting | crate::QueueStatus::Sending)
                && self.shared.cancel_queue_or_transfer(&item.id).unwrap_or(false)
            {
                count = count.saturating_add(1);
            }
        }
        Ok(count)
    }

    /// Resets a failed or expired queue item back to `Waiting` so it retries immediately.
    pub fn retry_queue_item(&self, id: &str) -> Result<bool> {
        let retried = self.shared.store.retry_queue_item(id, crate::now_unix_ms())?;
        if retried {
            transfer::fail_lost_sends(&self.shared)?;
            self.shared.emit(NodeEvent::QueueChanged);
            self.shared.queue_notify.notify_waiters();
        }
        Ok(retried)
    }

    /// Ends the queued sends whose files went with this app's last run, each with
    /// [`TransferFailure::ShareAgain`](crate::TransferFailure::ShareAgain). Called once the
    /// app listens to [`Node::events`], so it hears of them.
    pub fn fail_lost_sends(&self) -> Result<()> {
        transfer::fail_lost_sends(&self.shared)
    }

    /// Resets all failed or expired queue items (optionally filtered to `peer`)
    /// back to `Waiting` and returns the number of items reset.
    pub fn retry_all_failed_queue_items(&self, peer: Option<DeviceId>) -> Result<u32> {
        let count = self.shared.store.retry_all_failed_queue_items(peer.as_ref(), crate::now_unix_ms())?;
        if count > 0 {
            transfer::fail_lost_sends(&self.shared)?;
            self.shared.emit(NodeEvent::QueueChanged);
            self.shared.queue_notify.notify_waiters();
        }
        Ok(count)
    }

    /// Removes all failed and expired items from the outgoing send queue
    /// (optionally filtered to `peer`), cleans up their staged files, and returns
    /// the number of items removed.
    pub fn clear_finished_queue_items(&self, peer: Option<DeviceId>) -> Result<u32> {
        let removed = self.shared.store.clear_finished_queue_items(peer.as_ref())?;
        for (id, _) in &removed {
            transfer::cleanup_staging_id(&self.shared, id);
        }
        let count = u32::try_from(removed.len()).unwrap_or(u32::MAX);
        if count > 0 {
            self.shared.emit(NodeEvent::QueueChanged);
        }
        Ok(count)
    }

    /// Alias for [`Node::clear_finished_queue_items`].
    pub fn clear_finished_queue(&self, peer: Option<DeviceId>) -> Result<u32> {
        self.clear_finished_queue_items(peer)
    }

    /// Sets how long clipboard items keep trying to send to offline devices (#1300)
    /// and updates or drops any already-waiting clipboard items immediately.
    pub fn set_offline_clipboard_expiry(&self, policy: crate::OfflineClipboardExpiry) -> Result<usize> {
        self.shared
            .offline_clipboard_expiry_ms
            .store(policy.to_atomic(), std::sync::atomic::Ordering::Relaxed);
        let changed = self.shared.store.apply_clipboard_queue_expiry(policy, crate::now_unix_ms())?;
        if changed > 0 {
            self.shared.emit(NodeEvent::QueueChanged);
        }
        self.shared.queue_notify.notify_waiters();
        Ok(changed)
    }

    /// Marks any `Waiting` queue items whose TTL has elapsed as `Expired` and
    /// returns the number of items expired.
    pub fn expire_stale_queue_items(&self) -> Result<u32> {
        let expired = self.shared.store.expire_stale_queue_items(crate::now_unix_ms())?;
        let count = u32::try_from(expired).unwrap_or(u32::MAX);
        if count > 0 {
            self.shared.emit(NodeEvent::QueueChanged);
        }
        Ok(count)
    }

    /// Returns the number of wake-up ticks executed by the background send-queue coordinator.
    #[doc(hidden)]
    pub fn queue_coordinator_ticks(&self) -> usize {
        self.shared.queue_coordinator_ticks.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Sets `attempts` and `next_retry_ms` on a waiting queue item and wakes the queue coordinator.
    #[doc(hidden)]
    pub fn debug_set_queue_retry_ms(&self, id: &str, attempts: u32, next_retry_ms: i64) -> Result<bool> {
        let updated =
            self.shared.store.mark_queue_retry_or_wait(id, attempts, next_retry_ms, Some("test retry"))?;
        self.shared.queue_notify.notify_waiters();
        Ok(updated)
    }

    // ---- LocalSend compatibility (docs/protocol/v0.md) ----

    /// Whether LocalSend v2.1 compatibility is enabled on this device.
    pub fn localsend_enabled(&self) -> bool {
        self.shared.localsend.enabled()
    }

    /// Turns LocalSend v2.1 compatibility on or off (persisted encrypted on disk).
    pub fn set_localsend_enabled(&self, enabled: bool) -> Result<()> {
        self.shared.localsend.set_enabled(&self.shared, enabled)?;
        if self.shared.usb_only() {
            // Remembered for when the other paths are back.
            self.shared.localsend.stop(&self.shared);
        }
        Ok(())
    }

    /// Turns LocalSend v2.1 compatibility on until this process ends, without
    /// saving it: the next start goes by the saved choice.
    pub fn use_localsend_for_now(&self) {
        self.shared.localsend.enable_for_now(&self.shared);
    }

    /// Whether this device's LocalSend HTTP/HTTPS server is actively bound and
    /// able to receive incoming files (false when turned off, or when TCP port
    /// 53317 is already owned by a standalone LocalSend process, or by NectarLink
    /// in another Android profile, on the same device: that one receives).
    pub fn localsend_receiving(&self) -> bool {
        self.shared.localsend.receiving()
    }

    /// Tests only (the `test-support` feature): the TCP port the LocalSend
    /// server actually bound to (useful with `localsend_ephemeral_port`).
    #[cfg(feature = "test-support")]
    pub fn localsend_bound_port(&self) -> u16 {
        self.shared.localsend.bound_port()
    }

    /// Tests only (the `test-support` feature): files on their way are treated as if every
    /// connection went over a relay now, as when a cable is pulled away from home.
    #[cfg(feature = "test-support")]
    pub fn storage_as_if_relayed(&self, relayed: bool) {
        self.shared.storage.lock().unwrap_or_else(|e| e.into_inner()).as_if_relayed = relayed;
    }

    /// LocalSend devices nearby, apart from paired devices that also answer
    /// LocalSend (a NectarLink phone does): those are reached as themselves.
    pub fn localsend_peers(&self) -> Vec<crate::LocalSendPeer> {
        let paired = self.paired_localsend_fingerprints();
        let mut peers = self.shared.localsend.peers();
        peers.retain(|p| !paired.contains(&p.fingerprint.to_ascii_lowercase()));
        peers
    }

    /// The user agreed to send to a nearby LocalSend device that doesn't encrypt
    /// ([`LocalSendPeer::protocol`](crate::LocalSendPeer::protocol) is `http`). It holds
    /// for the next send to it at the address it has now, for a few minutes; without it a
    /// send fails with [`Error::Unencrypted`].
    pub fn localsend_allow_unencrypted(&self, id: DeviceId) {
        self.shared.localsend.allow_unencrypted(&id);
    }

    /// How many paired devices answer LocalSend nearby and are left out of
    /// [`Node::localsend_peers`], so the apps can say why they aren't listed.
    pub fn localsend_paired_hidden(&self) -> usize {
        let paired = self.paired_localsend_fingerprints();
        self.shared
            .localsend
            .peers()
            .iter()
            .map(|p| p.fingerprint.to_ascii_lowercase())
            .filter(|f| paired.contains(f))
            .collect::<std::collections::HashSet<_>>()
            .len()
    }

    fn paired_localsend_fingerprints(&self) -> std::collections::HashSet<String> {
        lock(&self.shared.paired_localsend).values().cloned().collect()
    }

    /// Tests only (the `test-support` feature): asks every listed LocalSend
    /// peer whether it still answers, as the periodic check does for quiet
    /// ones, and waits. The ones that don't answer drop off the list.
    #[cfg(feature = "test-support")]
    pub async fn check_localsend_peers(&self) {
        self.shared.localsend.check_all_peers(&self.shared).await;
    }

    /// Broadcasts a fresh LocalSend UDP multicast announcement and probes local ports.
    pub fn refresh_localsend(&self) {
        self.shared.localsend.refresh(&self.shared);
    }

    /// Probes `host:port` via the LocalSend v2.1 HTTP/HTTPS API and adds the peer if found.
    pub async fn probe_localsend_peer(&self, host: &str, port: u16) -> Result<crate::LocalSendPeer> {
        crate::localsend::probe_peer(&self.shared, host, port).await
    }
}
