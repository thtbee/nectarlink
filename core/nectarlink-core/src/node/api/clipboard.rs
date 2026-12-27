// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::clipboard::{Copied, ImageSent, OutgoingImage, Turn};

/// How an image is sent.
#[derive(Debug, Clone, Copy)]
struct ImageSend {
    /// Because it was copied, not because the user sent it: then a picture that
    /// other device has already, or one that came from a device, isn't sent.
    automatic: bool,
    queue_if_offline: bool,
}

impl ImageSend {
    /// The user sends it.
    const ASKED: ImageSend = ImageSend { automatic: false, queue_if_offline: true };
}

impl Node {
    // ---- Clipboard (docs/protocol/clipboard.md) ----

    /// Something was copied here. Call it at once, and pass it on with each send of the clip:
    /// that way a clip that's sent later, or slower, never replaces one copied after it.
    /// `skip_local_history` and `no_history` as in [`Self::send_clipboard_rich_with_options`].
    pub fn copied(&self, skip_local_history: bool, no_history: bool) -> Copied {
        self.shared.outgoing_clips.copied(
            self.shared.clipboard_history.began(),
            skip_local_history,
            no_history,
        )
    }

    /// Sends text because it was copied, as [`Self::send_clipboard_rich_with_options`]. Not
    /// when something copied later already goes to `peer`, which is no error.
    pub async fn send_copied_text(
        &self,
        peer: DeviceId,
        text: String,
        html: Option<String>,
        rtf: Option<String>,
        copied: Copied,
    ) -> Result<()> {
        if self.shared.outgoing_clips.is_replaced(copied.turn(peer)) {
            // It's still something that was copied here.
            let skip = copied.skip_local_history || copied.no_history || self.clipboard_history_policy().0;
            if !skip && self.shared.toggle_on(&peer, crate::clipboard::TOGGLE) {
                crate::clipboard::record_text(&self.shared, peer, text, false, copied.began).await;
            }
            return Ok(());
        }
        self.send_text(peer, text, html, rtf, copied).await
    }

    /// Puts text on a paired device's clipboard. Fails with
    /// [`Error::Denied`] when the user turned the clipboard off for that
    /// device (here or there), and [`Error::TooLarge`] beyond
    /// [`crate::CLIP_MAX_BYTES`].
    pub async fn send_clipboard(&self, peer: DeviceId, text: String) -> Result<()> {
        self.send_clipboard_rich(peer, text, None, None).await
    }

    /// Puts text (and optional HTML and RTF rich text) on a paired device's
    /// clipboard. Rich-text fields that would push the payload beyond
    /// [`crate::CLIP_MAX_BYTES`] are dropped so the plain text still arrives.
    pub async fn send_clipboard_rich(
        &self,
        peer: DeviceId,
        text: String,
        html: Option<String>,
        rtf: Option<String>,
    ) -> Result<()> {
        self.send_clipboard_rich_with_history(peer, text, html, rtf, false).await
    }

    /// Sends text, skipping history for copies made during incognito even if
    /// the upload finishes after incognito ends.
    pub async fn send_clipboard_rich_with_history(
        &self,
        peer: DeviceId,
        text: String,
        html: Option<String>,
        rtf: Option<String>,
        skip_history: bool,
    ) -> Result<()> {
        self.send_clipboard_rich_with_options(peer, text, html, rtf, skip_history, false).await
    }

    /// Sends text with explicit history control: `skip_local_history` skips
    /// recording on this device (Incognito mode), while `no_history` skips
    /// recording on both devices (history-only excluded apps, #1279).
    pub async fn send_clipboard_rich_with_options(
        &self,
        peer: DeviceId,
        text: String,
        html: Option<String>,
        rtf: Option<String>,
        skip_local_history: bool,
        no_history: bool,
    ) -> Result<()> {
        self.send_text(peer, text, html, rtf, self.copied(skip_local_history, no_history)).await
    }

    async fn send_text(
        &self,
        peer: DeviceId,
        text: String,
        html: Option<String>,
        rtf: Option<String>,
        copied: Copied,
    ) -> Result<()> {
        let Copied { began, skip_local_history, no_history, .. } = copied;
        let skip_history = skip_local_history || no_history || self.clipboard_history_policy().0;
        if text.is_empty() {
            return Ok(());
        }
        let max = nectarlink_protocol::messages::CLIP_MAX_BYTES;
        if text.len() > max {
            return Err(Error::TooLarge);
        }
        if !self.shared.store.is_paired(&peer)? {
            return Err(Error::NotPaired);
        }
        if !self.shared.toggle_on(&peer, crate::clipboard::TOGGLE) {
            return Err(Error::Denied);
        }
        let (clips, turn) = (&self.shared.outgoing_clips, copied.turn(peer));
        self.shared.exchanged_pictures.has_text(peer);
        let mut used = text.len();
        let html = html.filter(|s| !s.trim().is_empty()).and_then(|s| {
            if used.saturating_add(s.len()) <= max {
                used += s.len();
                Some(s)
            } else {
                None
            }
        });
        let rtf = rtf.filter(|s| !s.trim().is_empty()).filter(|s| used.saturating_add(s.len()) <= max);
        if no_history {
            let session = self.connected(&peer)?;
            if !session.clip_no_history {
                return Err(Error::Unsupported);
            }
            let env =
                Envelope::new(types::CLIP_SET, &ClipSet { text, html, rtf, sensitive: false, no_history })?;
            clips.goes(turn);
            session.request(env, REQUEST_TIMEOUT).await?.expect(types::OK)?;
            clips.arrived(turn);
            return Ok(());
        }
        clips.goes(turn);
        let has_queue = self.shared.store.has_active_messages_for_peer(&peer).unwrap_or(false);
        if !has_queue && self.shared.session(&peer).is_some() {
            let env = Envelope::new(
                types::CLIP_SET,
                &ClipSet {
                    text: text.clone(),
                    html: html.clone(),
                    rtf: rtf.clone(),
                    sensitive: false,
                    no_history,
                },
            )?;
            match self.request(peer, env).await.and_then(|r| r.expect(types::OK).map_err(Into::into)) {
                Ok(()) => {
                    clips.arrived(turn);
                    if !skip_history {
                        crate::clipboard::record_text(&self.shared, peer, text, false, began).await;
                    }
                    return Ok(());
                }
                Err(e) if !crate::actions::is_transient_send_error(&e) => return Err(e),
                // It would only wait to replace what was copied after it.
                Err(e) if clips.is_replaced(turn) => return Err(e),
                Err(_) => {}
            }
        }
        let now_ms = crate::now_unix_ms();
        let policy = crate::OfflineClipboardExpiry::from_atomic(
            self.shared.offline_clipboard_expiry_ms.load(std::sync::atomic::Ordering::Relaxed),
        );
        let Some(expires_at) = policy.expires_at(now_ms) else {
            return Err(Error::Offline);
        };
        let id = transfer::new_id();
        let payload = crate::QueuePayload::Clipboard { text, html, rtf, skip_history, no_history };
        self.shared.store.enqueue_send_item_with_expiry(
            &id,
            &peer,
            &payload,
            None,
            now_ms,
            Some(expires_at),
        )?;
        self.shared.emit(NodeEvent::QueueChanged);
        self.shared.queue_notify.notify_waiters();
        Ok(())
    }

    /// Puts a password or the like on a connected device's clipboard, as the user
    /// chose to allow. Never recorded on either side and never queued:
    /// [`Error::Offline`] when the device isn't connected.
    pub async fn send_clipboard_private(&self, peer: DeviceId, text: String) -> Result<()> {
        self.send_private(peer, text, self.copied(true, true)).await
    }

    /// [`Self::send_clipboard_private`] because it was copied: not when something copied
    /// later already goes to `peer`, which is no error.
    pub async fn send_copied_private(&self, peer: DeviceId, text: String, copied: Copied) -> Result<()> {
        if self.shared.outgoing_clips.is_replaced(copied.turn(peer)) {
            return Ok(());
        }
        self.send_private(peer, text, copied).await
    }

    async fn send_private(&self, peer: DeviceId, text: String, copied: Copied) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        if text.len() > nectarlink_protocol::messages::CLIP_MAX_BYTES {
            return Err(Error::TooLarge);
        }
        if !self.shared.store.is_paired(&peer)? {
            return Err(Error::NotPaired);
        }
        if !self.shared.toggle_on(&peer, crate::clipboard::TOGGLE) {
            return Err(Error::Denied);
        }
        self.connected(&peer)?;
        let (clips, turn) = (&self.shared.outgoing_clips, copied.turn(peer));
        clips.goes(turn);
        self.shared.exchanged_pictures.has_text(peer);
        let env = Envelope::new(
            types::CLIP_SET,
            &ClipSet { text, html: None, rtf: None, sensitive: true, no_history: false },
        )?;
        self.request(peer, env).await?.expect(types::OK)?;
        clips.arrived(turn);
        Ok(())
    }

    /// Puts an image on a paired device's clipboard (`image/png` or
    /// `image/jpeg`), when the user copied one. [`Error::Unsupported`] when
    /// the device's app can't take images, [`Error::Denied`] when the user
    /// turned the clipboard off for it, and [`Error::TooLarge`] beyond
    /// [`crate::CLIP_MAX_IMAGE_BYTES`].
    pub async fn send_clipboard_image(&self, peer: DeviceId, mime: String, bytes: Vec<u8>) -> Result<()> {
        self.send_clipboard_image_with_history(peer, mime, bytes, false).await
    }

    /// Sends an image, optionally skipping history even if it is queued.
    pub async fn send_clipboard_image_with_history(
        &self,
        peer: DeviceId,
        mime: String,
        bytes: Vec<u8>,
        skip_history: bool,
    ) -> Result<()> {
        self.send_clipboard_image_with_options(peer, mime, bytes, skip_history, false).await
    }

    /// Sends an image with explicit local and cross-device history control (#1279).
    pub async fn send_clipboard_image_with_options(
        &self,
        peer: DeviceId,
        mime: String,
        bytes: Vec<u8>,
        skip_local_history: bool,
        no_history: bool,
    ) -> Result<()> {
        let copied = self.copied(skip_local_history, no_history);
        self.send_clipboard_image_inner(peer, mime, bytes, ImageSend::ASKED, copied).await
    }

    /// Sends an image because it was copied, without the user asking for it: as
    /// [`Self::send_clipboard_image_with_options`], but a picture that came from
    /// another device or already went to `peer` lately, in whatever format,
    /// isn't sent, which is no error (#1765). Nor is one that something copied
    /// later replaced, also when that's copied while this one is on its way.
    pub async fn send_copied_image(
        &self,
        peer: DeviceId,
        mime: String,
        bytes: Vec<u8>,
        copied: Copied,
    ) -> Result<()> {
        let how = ImageSend { automatic: true, ..ImageSend::ASKED };
        self.send_clipboard_image_inner(peer, mime, bytes, how, copied).await
    }

    /// Sends an image as [`Self::send_copied_image`] does, but only over a live session.
    pub async fn send_clipboard_image_live(
        &self,
        peer: DeviceId,
        mime: String,
        bytes: Vec<u8>,
    ) -> Result<()> {
        let how = ImageSend { automatic: true, queue_if_offline: false };
        self.send_clipboard_image_inner(peer, mime, bytes, how, self.copied(false, false)).await
    }

    async fn send_clipboard_image_inner(
        &self,
        peer: DeviceId,
        mime: String,
        bytes: Vec<u8>,
        how: ImageSend,
        copied: Copied,
    ) -> Result<()> {
        let ImageSend { automatic, queue_if_offline } = how;
        let Copied { began, skip_local_history, no_history, .. } = copied;
        let skip_history = skip_local_history || no_history || self.clipboard_history_policy().0;
        let (clips, turn) = (&self.shared.outgoing_clips, copied.turn(peer));
        let Some(peer_rec) = self.shared.store.get_peer(&peer)? else {
            return Err(Error::NotPaired);
        };
        let image = nectarlink_protocol::messages::ClipImage {
            mime: mime.clone(),
            size: bytes.len() as u64,
            no_history,
        };
        if image.size > nectarlink_protocol::messages::clip::MAX_IMAGE_BYTES {
            return Err(Error::TooLarge);
        }
        if !image.is_valid() {
            return Err(Error::Internal("not a PNG or JPEG image".into()));
        }
        if !self.shared.toggle_on(&peer, crate::clipboard::TOGGLE) {
            return Err(Error::Denied);
        }
        if !peer_rec.caps.is_empty() && !peer_rec.caps.iter().any(|c| c == "clip.image") {
            return Err(Error::Unsupported);
        }
        let live = if !queue_if_offline || no_history { Some(self.connected(&peer)?) } else { None };
        let bytes = Arc::new(bytes);
        let Some(sending) = self.shared.exchanged_pictures.sending(peer, bytes.clone(), automatic).await
        else {
            tracing::debug!(to = %peer.short(), "a copied picture that device has already isn't sent again");
            return Ok(());
        };
        clips.goes(turn);
        let image = OutgoingImage {
            mime: &mime,
            bytes: &bytes,
            skip_history,
            no_history,
            began,
            replaceable: automatic.then_some(turn),
        };
        let sent = if let Some(session) = live {
            let sent = crate::clipboard::send_image(&self.shared, &session, image).await?;
            if sent == ImageSent::Arrived {
                clips.arrived(turn);
            }
            sent
        } else {
            self.send_or_queue_image(peer, image, turn).await?
        };
        // The device doesn't have one that was replaced, so that one may go again.
        if sent == ImageSent::Arrived {
            sending.done();
        }
        Ok(())
    }

    /// Sends an image now, or puts it in the send queue when that can't be done, which counts
    /// as arrived. Not when a newer clip went or waits to go there.
    async fn send_or_queue_image(
        &self,
        peer: DeviceId,
        image: OutgoingImage<'_>,
        turn: Turn,
    ) -> Result<ImageSent> {
        let has_queue = self.shared.store.has_active_messages_for_peer(&peer).unwrap_or(false);
        // Over Bluetooth it waits in the queue for a network path (#1220).
        if !has_queue && let Some(session) = self.shared.session(&peer).filter(|s| !s.on_bluetooth()) {
            match crate::clipboard::send_image(&self.shared, &session, image).await {
                Ok(ImageSent::Arrived) => {
                    self.shared.outgoing_clips.arrived(turn);
                    return Ok(ImageSent::Arrived);
                }
                Ok(ImageSent::Replaced) => return Ok(ImageSent::Replaced),
                Err(e) if !crate::actions::is_transient_send_error(&e) => return Err(e),
                Err(e) if self.shared.outgoing_clips.is_replaced(turn) => return Err(e),
                Err(_) => {}
            }
        }
        if self.shared.outgoing_clips.is_replaced(turn) {
            // Copied while this one was looked at. In the queue this one would take its place.
            if !image.skip_history {
                let (mime, bytes) = (image.mime.to_owned(), Arc::new(image.bytes.to_vec()));
                crate::clipboard::record_image(&self.shared, peer, mime, bytes, false, image.began).await;
            }
            return Ok(ImageSent::Replaced);
        }
        let now_ms = crate::now_unix_ms();
        let policy = crate::OfflineClipboardExpiry::from_atomic(
            self.shared.offline_clipboard_expiry_ms.load(std::sync::atomic::Ordering::Relaxed),
        );
        let Some(expires_at) = policy.expires_at(now_ms) else {
            return Err(Error::Offline);
        };
        let id = transfer::new_id();
        let payload = crate::QueuePayload::ClipboardImage {
            mime: image.mime.to_owned(),
            width: 0,
            height: 0,
            skip_history: image.skip_history,
            no_history: false,
            asked: image.replaceable.is_none(),
        };
        self.shared.store.enqueue_send_item_with_expiry(
            &id,
            &peer,
            &payload,
            Some(image.bytes),
            now_ms,
            Some(expires_at),
        )?;
        self.shared.emit(NodeEvent::QueueChanged);
        self.shared.queue_notify.notify_waiters();
        Ok(ImageSent::Arrived)
    }

    /// Whether the local clipboard history is enabled.
    pub fn clipboard_history_enabled(&self) -> bool {
        self.shared.clipboard_history.enabled()
    }

    /// Turns the local clipboard history on or off.
    pub fn set_clipboard_history_enabled(&self, enabled: bool) -> Result<()> {
        self.shared.clipboard_history.set_enabled(enabled)
    }

    /// Sets whether copying something already in clipboard history moves it to
    /// the top of recent clips (#1293).
    pub fn set_clipboard_history_move_to_top(&self, move_to_top: bool) -> Result<()> {
        self.shared.clipboard_history.set_move_to_top(move_to_top)
    }

    /// Lists the local clipboard history (pinned in display order, then newest first),
    /// optionally filtered by `query`.
    pub fn clipboard_history(&self, query: Option<&str>) -> Vec<crate::ClipboardHistoryEntry> {
        self.shared.clipboard_history.list(query)
    }

    /// Decrypts and returns `(mime, bytes)` for an image entry in the
    /// clipboard history.
    pub fn clipboard_history_image(&self, id: &str) -> Option<(String, Vec<u8>)> {
        self.shared.clipboard_history.image_bytes(id)
    }

    /// Pins or unpins an entry in the clipboard history.
    pub fn pin_clipboard_history(&self, id: &str, pinned: bool) -> bool {
        let Ok(removed) = self.shared.clipboard_history.update_pin(id, pinned) else {
            return false;
        };
        if !pinned {
            // An unpinned clip ages again: it may now be the next to expire.
            self.shared.clipboard_expiry.notify_one();
        }
        if removed.is_empty() {
            self.shared.emit(NodeEvent::ClipboardHistoryChanged);
        } else {
            self.shared.notify_clipboard_pruned(removed);
        }
        true
    }

    /// Moves a pinned clip before another pinned clip, or to the end.
    pub fn move_pinned_clipboard_history(&self, id: &str, before_id: Option<&str>) -> Result<()> {
        self.shared.clipboard_history.move_pinned(id, before_id)?;
        self.shared.emit(NodeEvent::ClipboardHistoryChanged);
        Ok(())
    }

    /// Edits the saved text of a clip on this device. Its Timeline row keeps
    /// no copy of the text (it's read from history), so the Timeline shows
    /// and searches the edited text once it reloads.
    pub fn edit_clipboard_history_text(&self, id: &str, text: &str) -> Result<()> {
        let removed = self.shared.clipboard_history.edit_text(id, text)?;
        for duplicate in removed {
            let _ = self.shared.store.delete_timeline_by_ref(&duplicate);
        }
        self.shared.emit(NodeEvent::ClipboardHistoryChanged);
        self.shared.emit(NodeEvent::TimelineChanged);
        Ok(())
    }

    /// Clears unpinned clips and their Timeline rows. Pinned clips stay.
    pub fn clear_recent_clipboard_history(&self) -> Result<()> {
        self.clear_clipboard_history_since(None)
    }

    /// Clears clips copied at or after the given Unix timestamp, preserving pins.
    pub fn clear_clipboard_history_since(&self, cutoff: Option<i64>) -> Result<()> {
        let removed = self.shared.clipboard_history.clear_recent(cutoff)?;
        self.shared.notify_clipboard_pruned(removed);
        Ok(())
    }

    /// Returns incognito mode, maximum items and retention in seconds (0 means forever).
    pub fn clipboard_history_policy(&self) -> (bool, usize, i64) {
        self.shared.clipboard_history.policy()
    }

    /// Saves clipboard history controls and immediately applies the new limits.
    pub fn set_clipboard_history_policy(
        &self,
        incognito: bool,
        max_items: usize,
        retention_secs: i64,
    ) -> Result<()> {
        let removed = self.shared.clipboard_history.set_policy(incognito, max_items, retention_secs)?;
        self.shared.clipboard_expiry.notify_one();
        self.shared.notify_clipboard_pruned(removed);
        Ok(())
    }

    /// How many saved clips these limits would delete now, so the app can ask first.
    pub fn clipboard_history_removed_by_policy(&self, max_items: usize, retention_secs: i64) -> usize {
        self.shared.clipboard_history.removed_by_policy(max_items, retention_secs)
    }

    /// Deletes one entry from the clipboard history.
    pub fn delete_clipboard_history(&self, id: &str) -> Result<()> {
        let deleted = self.shared.clipboard_history.delete(id);
        if !matches!(deleted, Ok(()) | Err(Error::NotFound)) {
            // It's still there, so its Timeline row stays too.
            return deleted;
        }
        if deleted.is_ok() {
            self.shared.emit(NodeEvent::ClipboardHistoryChanged);
        }
        if self.shared.store.delete_timeline_by_ref(id).unwrap_or(false) {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        deleted
    }

    /// Clears the entire clipboard history and deletes its encrypted files from disk.
    pub fn clear_clipboard_history(&self) -> Result<()> {
        self.shared.clipboard_history.clear()?;
        let _ = self.shared.store.delete_timeline_clips();
        // Clips still waiting to send are clipboard history too.
        let _ = self
            .shared
            .store
            .remove_queue_items_of_kinds(&[crate::QueueKind::Clipboard, crate::QueueKind::ClipboardImage]);
        self.shared.emit(NodeEvent::QueueChanged);
        self.shared.emit(NodeEvent::ClipboardHistoryChanged);
        self.shared.emit(NodeEvent::TimelineChanged);
        Ok(())
    }

    /// Copies a clipboard history entry back onto this device's OS clipboard.
    pub fn copy_clipboard_history(&self, id: &str) -> Result<()> {
        let entry = self.shared.clipboard_history.entry(id).ok_or(Error::NotFound)?;
        match entry.kind {
            crate::ClipboardItemKind::Text => {
                self.shared
                    .platform
                    .set_clipboard(&entry.text)
                    .map_err(|e| Error::Internal(e.to_string()))?;
            }
            crate::ClipboardItemKind::Image => {
                let (mime, bytes) = self.shared.clipboard_history.image_bytes(id).ok_or(Error::NotFound)?;
                self.shared
                    .platform
                    .set_clipboard_image(&mime, &bytes)
                    .map_err(|e| Error::Internal(e.to_string()))?;
            }
        }
        if self.shared.clipboard_history.touch_copied(id) {
            self.shared.emit(NodeEvent::ClipboardHistoryChanged);
        }
        Ok(())
    }

    /// Sends a clipboard history entry to `peer` again.
    pub async fn resend_clipboard_history(&self, peer: DeviceId, id: &str) -> Result<()> {
        let entry = self.shared.clipboard_history.entry(id).ok_or(Error::NotFound)?;
        match entry.kind {
            crate::ClipboardItemKind::Text => self.send_clipboard(peer, entry.text).await,
            crate::ClipboardItemKind::Image => {
                let (mime, bytes) = self.shared.clipboard_history.image_bytes(id).ok_or(Error::NotFound)?;
                self.send_clipboard_image(peer, mime, bytes).await
            }
        }
    }

    /// Returns the smart suggestion classified for the most recently received
    /// text clip (`None` when the latest clip had no suggestion or was an OTP).
    pub fn last_clip_suggestion(&self) -> Option<(DeviceId, crate::ClipSuggestion)> {
        self.shared.last_clip_suggestion.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}
