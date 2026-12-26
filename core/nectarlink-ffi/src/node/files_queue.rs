// SPDX-License-Identifier: MPL-2.0

use super::*;

#[uniffi::export]
impl NectarlinkNode {
    // ---- Files ----

    /// Sends files to a paired PC; returns the transfer's ID. Progress
    /// arrives as `Event::Transfer`.
    pub async fn send_files(&self, id: String, files: Vec<FileToSend>) -> Result<String> {
        let files = files_to_send(files)?;
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.send_files(id, files).await?) }).await
    }

    /// Hands off a document to a paired PC and asks the PC to open it with the
    /// default application once it arrives (`docs/protocol/files.md`).
    pub async fn send_handoff_files(&self, id: String, files: Vec<FileToSend>) -> Result<String> {
        let files = files_to_send(files)?;
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.send_handoff_files(id, files).await?) }).await
    }

    /// Sends files another app on this phone handed over: the receiver saves
    /// them, but doesn't put them on its clipboard.
    pub async fn send_files_from_app(&self, id: String, files: Vec<FileToSend>) -> Result<String> {
        let files = files_to_send(files)?;
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.send_files_from_app(id, files).await?) }).await
    }

    /// Sends files and asks the receiver to show its share chooser on arrival.
    pub async fn send_share_files(&self, id: String, files: Vec<FileToSend>) -> Result<String> {
        let files = files_to_send(files)?;
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.send_share_files(id, files).await?) }).await
    }

    /// Sends a voice recording and its markers to a paired PC; returns the
    /// transfer's ID. Progress arrives as `Event::Transfer`.
    pub async fn send_recording(
        &self,
        id: String,
        file: FileToSend,
        markers: Vec<RecordingMarker>,
    ) -> Result<String> {
        let file = file_to_send(file)?;
        let id = parse_id(&id)?;
        let markers = markers.into_iter().map(Into::into).collect();
        let node = self.node.clone();
        self.run(async move { Ok(node.send_recording(id, file, markers).await?) }).await
    }

    /// Accepts an incoming transfer waiting for user confirmation (LocalSend).
    pub fn accept_transfer(&self, transfer_id: String) {
        self.node.accept_transfer(&transfer_id);
    }

    /// Pauses an active transfer in either direction, preserving partial files on the receiver.
    pub fn pause_transfer(&self, transfer_id: String) {
        self.node.pause_transfer(&transfer_id);
    }

    /// Resumes a manually paused transfer in either direction.
    pub fn resume_transfer(&self, transfer_id: String) {
        self.node.resume_transfer(&transfer_id);
    }

    /// Cancels a transfer in either direction (or declines a pending incoming
    /// LocalSend transfer).
    pub fn cancel_transfer(&self, transfer_id: String) {
        self.node.cancel_transfer(&transfer_id);
    }

    // ---- Persistent outgoing send queue ----

    /// Lists items in the persistent outgoing send queue (ordered by `seq ASC`),
    /// optionally filtered to a single paired `peer_id`.
    pub fn send_queue(&self, peer_id: Option<String>) -> Result<Vec<FfiQueueItem>> {
        let peer = match peer_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => Some(parse_id(id)?),
            None => None,
        };
        Ok(self.node.send_queue(peer)?.into_iter().map(Into::into).collect())
    }

    /// Returns the ID of the most recently queued active (`Waiting` or `Sending`) item for `peer_id`.
    pub fn latest_queued_id_for_peer(&self, peer_id: String) -> Option<String> {
        let peer = parse_id(peer_id.trim()).ok()?;
        self.node.latest_queued_id_for_peer(peer)
    }

    /// Cancels and removes a single item from the outgoing send queue (and cancels
    /// its active file transfer and cleans up staged files if applicable).
    pub fn cancel_queue_item(&self, id: String) -> Result<bool> {
        Ok(self.node.cancel_queue_item(&id)?)
    }

    /// Cancels one file of a queued send of several: file `index` of the item's `files`,
    /// `name` being its name there. The others still go. False, with nothing changed, once
    /// the send started.
    pub fn cancel_queued_file(&self, id: String, index: u32, name: String) -> Result<bool> {
        Ok(self.node.cancel_queued_file(&id, index, &name)?)
    }

    /// Cancels and removes all active (`Waiting` and `Sending`) items in the outgoing
    /// send queue (optionally filtered to `peer_id`), returning the number of items cancelled.
    pub fn cancel_all_queue_items(&self, peer_id: Option<String>) -> Result<u32> {
        let peer = match peer_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => Some(parse_id(id)?),
            None => None,
        };
        Ok(self.node.cancel_all_queue_items(peer)?)
    }

    /// Resets a failed or expired queue item back to `Waiting` so it retries immediately.
    pub fn retry_queue_item(&self, id: String) -> Result<bool> {
        Ok(self.node.retry_queue_item(&id)?)
    }

    /// Resets all failed or expired queue items (optionally filtered to `peer_id`)
    /// back to `Waiting` and returns the number of items reset.
    pub fn retry_all_failed_queue_items(&self, peer_id: Option<String>) -> Result<u32> {
        let peer = match peer_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => Some(parse_id(id)?),
            None => None,
        };
        Ok(self.node.retry_all_failed_queue_items(peer)?)
    }

    /// Removes all failed and expired items from the outgoing send queue
    /// (optionally filtered to `peer_id`), cleans up their staged files, and returns
    /// the number of items removed.
    pub fn clear_finished_queue_items(&self, peer_id: Option<String>) -> Result<u32> {
        let peer = match peer_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => Some(parse_id(id)?),
            None => None,
        };
        Ok(self.node.clear_finished_queue_items(peer)?)
    }

    /// Marks any `Waiting` queue items whose TTL has elapsed as `Expired` and
    /// returns the number of items expired.
    pub fn expire_stale_queue_items(&self) -> Result<u32> {
        Ok(self.node.expire_stale_queue_items()?)
    }

    // ---- LocalSend compatibility ----

    /// Whether LocalSend v2.1 compatibility is enabled on this phone.
    pub fn localsend_enabled(&self) -> bool {
        self.node.localsend_enabled()
    }

    /// Turns LocalSend v2.1 compatibility on or off (persisted encrypted on disk).
    pub fn set_localsend_enabled(&self, enabled: bool) -> Result<()> {
        Ok(self.node.set_localsend_enabled(enabled)?)
    }

    /// Whether this phone's LocalSend server is actively bound and receiving.
    pub fn localsend_receiving(&self) -> bool {
        self.node.localsend_receiving()
    }

    /// Returns the LocalSend peers currently discovered on the local network.
    pub fn localsend_peers(&self) -> Vec<LocalSendPeer> {
        self.node.localsend_peers().into_iter().map(Into::into).collect()
    }

    /// The user agreed to send to a LocalSend device that doesn't encrypt (its `protocol`
    /// is `http`): for the next send, within a few minutes. Without it that send fails
    /// with `Unencrypted`.
    pub fn localsend_allow_unencrypted(&self, id: String) -> Result<()> {
        self.node.localsend_allow_unencrypted(parse_id(&id)?);
        Ok(())
    }

    /// How many paired devices answer LocalSend nearby and aren't in
    /// `localsend_peers`: they send through NectarLink.
    pub fn localsend_paired_hidden(&self) -> u32 {
        u32::try_from(self.node.localsend_paired_hidden()).unwrap_or(u32::MAX)
    }

    /// Broadcasts a fresh LocalSend UDP multicast announcement.
    pub fn refresh_localsend(&self) {
        self.node.refresh_localsend();
    }

    /// Probes `host:port` via the LocalSend v2.1 HTTP/HTTPS API and adds the peer if found.
    pub async fn probe_localsend_peer(&self, host: String, port: u16) -> Result<LocalSendPeer> {
        let node = self.node.clone();
        self.run(async move { Ok(node.probe_localsend_peer(&host, port).await?.into()) }).await
    }
}
