// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Node {
    // ---- Local state reported by the app ----

    /// Reports this device's battery; forwarded to connected devices.
    pub async fn update_battery(&self, battery: Battery) {
        let battery = battery.sanitized();
        let changed = {
            let mut local = self.shared.local.write().unwrap_or_else(|e| e.into_inner());
            let changed = local.battery.as_ref() != Some(&battery);
            local.battery = Some(battery.clone());
            changed
        };
        if changed && let Ok(env) = Envelope::new(types::EVENT_BATTERY, &battery) {
            self.shared.broadcast(env).await;
        }
    }

    /// Tells connected devices, and ones that connect later, that `version`
    /// of NectarLink is out on `channel` ("stable" or "nightly"), so they can
    /// check without polling themselves. Only devices that take hints get it;
    /// a hint that isn't new for its channel isn't sent again.
    pub async fn announce_update(&self, channel: String, version: String) {
        let Some(hint) = nectarlink_protocol::messages::UpdateHint { channel, version }.sanitized() else {
            return;
        };
        let new = lock(&self.shared.update_hints).insert(hint.channel.clone(), hint.version.clone()).as_ref()
            != Some(&hint.version);
        if !new {
            return;
        }
        let Ok(env) = Envelope::new(types::EVENT_UPDATE, &hint) else { return };
        for session in self.shared.live_sessions() {
            if self.shared.offers(&session.peer, nectarlink_protocol::messages::UPDATE_HINT).unwrap_or(false)
                && let Err(e) = session.send(env.clone()).await
            {
                tracing::debug!(peer = %session.peer.short(), error = %e, "update hint not sent");
            }
        }
    }

    /// Updates this device's description (e.g. after a rename). Its install
    /// ID, the install's secret, is kept apart and never sent.
    pub async fn update_device_info(&self, device: DeviceInfo) {
        let (device, install_key) = crate::identity::split_install_secret(device.sanitized());
        {
            let mut local = self.shared.local.write().unwrap_or_else(|e| e.into_inner());
            local.device = device.clone();
            if install_key.is_some() {
                local.install_key = install_key;
            }
        }
        self.shared.announce_name_on_lan();
        let update = HelloUpdate { device: Some(device), ..Default::default() };
        if let Ok(env) = Envelope::new(types::HELLO_UPDATE, &update) {
            self.shared.broadcast(env).await;
        }
        self.shared.refresh_all_capabilities();
    }

    /// Tests only (the `test-support` feature): sends `env` to a connected
    /// `peer` as it is, the way an older or misbehaving device would.
    #[cfg(feature = "test-support")]
    pub async fn send_raw(&self, peer: &DeviceId, env: Envelope) -> Result<()> {
        let session = self.shared.session(peer).ok_or(Error::NotFound)?;
        session.send(env).await
    }

    /// Updates this device's Material You seed color (`accent`, ARGB) and
    /// broadcasts it to connected peers (`hello.update`).
    pub async fn update_accent(&self, accent: Option<u32>) {
        let device = {
            let mut local = self.shared.local.write().unwrap_or_else(|e| e.into_inner());
            if local.device.accent == accent {
                return;
            }
            local.device.accent = accent;
            local.device.clone()
        };
        let update = HelloUpdate { device: Some(device), ..Default::default() };
        if let Ok(env) = Envelope::new(types::HELLO_UPDATE, &update) {
            self.shared.broadcast(env).await;
        }
    }

    /// Updates this device's power level and the capabilities it offers
    /// beyond the built-in ones (they depend on permissions and add-ons).
    /// Nothing is sent when neither changed: a phone's app calls this each
    /// time it looks at its permissions again (coming back to the front,
    /// Elevated starting or stopping), and every call sent each PC the whole
    /// capability list and Deck.
    pub async fn update_power(&self, power: PowerLevel, extra_capabilities: Vec<String>) {
        let caps = {
            let mut local = self.shared.local.write().unwrap_or_else(|e| e.into_inner());
            if local.power == power && local.extra_capabilities == extra_capabilities {
                return;
            }
            local.power = power;
            local.extra_capabilities = extra_capabilities;
            local.capabilities()
        };
        let update = HelloUpdate { power: Some(power), caps: Some(caps), ..Default::default() };
        if let Ok(env) = Envelope::new(types::HELLO_UPDATE, &update) {
            self.shared.broadcast(env).await;
        }
        self.shared.refresh_all_capabilities();
        for session in self.shared.live_sessions() {
            self.shared.send_deck(&session).await;
        }
    }

    // ---- Chat (docs/protocol/chat.md) ----

    /// Puts a note to `peer` in the chat between them (#698), on this device's
    /// timeline, and returns its ID. It goes out at once when `peer` is connected
    /// and else when it next is, after the notes written before it; until `peer` has
    /// it, its entry says it waits ([`crate::TimelineEntry::note_state`]).
    ///
    /// An error means the note wasn't kept, so writing it again can't send it twice:
    /// `peer` isn't paired, or said when it last connected that it doesn't take notes.
    pub async fn send_chat(&self, peer: DeviceId, text: String) -> Result<String> {
        use nectarlink_protocol::messages::{ChatMessage, chat};
        let note = ChatMessage { id: crate::chat::new_id(), text };
        if !note.is_valid() {
            return Err(Error::Protocol("a chat note needs text, at most 8,192 characters".into()));
        }
        let device = self.shared.store.peer(&peer)?.ok_or(Error::NotPaired)?;
        // None known yet: it hasn't connected since it was paired.
        if !device.caps.is_empty() && !device.caps.contains(chat::CAP) {
            return Err(Error::Unsupported);
        }
        crate::chat::record(&self.shared, peer, false, &note.id, &note.text)
            .ok_or_else(|| Error::Storage("the note couldn't be kept".into()))?;
        crate::chat::send_waiting(&self.shared, peer);
        Ok(note.id)
    }

    /// Lets a note that couldn't be sent to `peer` wait to go out again.
    pub fn retry_chat(&self, peer: DeviceId, id: &str) -> Result<()> {
        if !self.shared.store.retry_note(&peer, &crate::chat::ref_id(id))? {
            return Err(Error::NotFound);
        }
        self.shared.emit(NodeEvent::TimelineChanged);
        crate::chat::send_waiting(&self.shared, peer);
        Ok(())
    }

    /// Changes the text of a note this device wrote to `peer`. Here at once. One
    /// that still waits goes out with the new text; one `peer` has is changed there
    /// only while it's connected.
    pub async fn edit_chat(&self, peer: DeviceId, id: String, text: String) -> Result<()> {
        let edit = nectarlink_protocol::messages::ChatEdit { id, text };
        if !edit.is_valid() {
            return Err(Error::Protocol("a chat note needs text, at most 8,192 characters".into()));
        }
        let state = self
            .shared
            .store
            .edit_own_note(&peer, &crate::chat::ref_id(&edit.id), &edit.text)?
            .ok_or(Error::NotFound)?;
        self.shared.emit(NodeEvent::TimelineChanged);
        if state != crate::NoteState::Sent {
            crate::chat::send_waiting(&self.shared, peer);
        } else if let Some(session) = self.shared.session(&peer)
            && let Ok(env) = Envelope::new(types::CHAT_EDIT, &edit)
        {
            let _ = session.send(env).await;
        }
        Ok(())
    }

    /// Deletes a note in the chat with `peer`, either one's. Here at once; on
    /// `peer` if it's connected. One that still waits never shows on `peer`, or is
    /// deleted there too when it was just on its way.
    pub async fn delete_chat(&self, peer: DeviceId, id: String) -> Result<()> {
        let delete = nectarlink_protocol::messages::ChatDelete { id };
        if !delete.is_valid() {
            return Err(Error::NotFound);
        }
        let state = self
            .shared
            .store
            .delete_note_here(&peer, &crate::chat::ref_id(&delete.id))?
            .ok_or(Error::NotFound)?;
        self.shared.emit(NodeEvent::TimelineChanged);
        if state != crate::NoteState::Sent {
            crate::chat::send_waiting(&self.shared, peer);
        } else if let Some(session) = self.shared.session(&peer)
            && let Ok(env) = Envelope::new(types::CHAT_DELETE, &delete)
        {
            let _ = session.send(env).await;
        }
        Ok(())
    }

    /// Whether the local chat with this device contains any notes.
    pub fn has_chat_notes(&self, peer: DeviceId) -> Result<bool> {
        self.shared.store.has_chat_notes(&peer)
    }

    /// Clears local notes in the chat with this device. Those still waiting to go
    /// are dropped: they never show on it.
    pub fn clear_chat_notes(&self, peer: DeviceId) -> Result<()> {
        if self.shared.store.clear_chat_notes(&peer)? > 0 {
            self.shared.emit(NodeEvent::TimelineChanged);
            crate::chat::send_waiting(&self.shared, peer);
        }
        Ok(())
    }

    /// Sets the local age limit for chat notes and immediately applies it.
    /// Zero disables this limit. A note that hasn't gone out stays, however old.
    pub fn set_chat_retention_days(&self, days: u32) -> Result<()> {
        if self.shared.store.set_chat_retention_days(days, crate::now_unix())? > 0 {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        Ok(())
    }

    /// Expires local notes even when no new timeline entry is recorded.
    pub fn purge_chat_notes(&self) -> Result<()> {
        if self.shared.store.purge_chat_notes(crate::now_unix())? > 0 {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        Ok(())
    }

    /// How many chat notes keeping them `days` days would delete now, in
    /// every chat on this device. Zero for `0` (no age limit).
    pub fn chat_notes_older_than(&self, days: u32) -> Result<u64> {
        self.shared.store.count_chat_notes_older_than(days, crate::now_unix())
    }

    // ---- Timeline ----

    /// Returns the current retention policy for the local timeline.
    pub fn timeline_retention(&self) -> Result<crate::TimelineRetention> {
        self.shared.store.timeline_retention()
    }

    /// Sets the retention policy for the local timeline and runs auto-purge immediately.
    pub fn set_timeline_retention(&self, retention: crate::TimelineRetention) -> Result<()> {
        self.shared.store.set_timeline_retention(retention, crate::now_unix())?;
        self.shared.emit(NodeEvent::TimelineChanged);
        Ok(())
    }

    /// Queries one page of the local timeline, resolving linked clipboard items
    /// in memory without duplicating clip content in SQLite.
    ///
    /// Image clips come without their pictures: reading one means decrypting the
    /// whole of it, which froze a PC's window at every copy and ran a phone out of
    /// memory (#1621). Load one with
    /// [`clipboard_history_image`](Self::clipboard_history_image) to show it.
    pub fn timeline_page(&self, query: &crate::TimelineQuery) -> Result<crate::TimelinePage> {
        let matching_clip_refs: Vec<String> = match query.search.as_deref().map(str::trim) {
            Some(q) if !q.is_empty() => {
                self.shared.clipboard_history.list(Some(q)).into_iter().map(|c| c.id).collect()
            }
            _ => Vec::new(),
        };
        let mut page = self.shared.store.query_timeline(query, &matching_clip_refs)?;
        for entry in &mut page.entries {
            self.resolve_timeline_clip(entry);
            Self::resolve_timeline_link(entry);
        }
        Ok(page)
    }

    /// Records a custom local timeline entry (e.g. a saved mirror screenshot or
    /// mirror video recording) and emits [`NodeEvent::TimelineChanged`].
    #[allow(clippy::too_many_arguments)]
    pub fn record_timeline(
        &self,
        kind: crate::TimelineKind,
        peer: DeviceId,
        incoming: bool,
        title: String,
        detail: String,
        target: String,
        size_bytes: u64,
        duration_secs: u64,
        ref_id: Option<String>,
    ) -> Option<i64> {
        self.shared.record_timeline(crate::timeline::NewTimelineEntry {
            kind,
            device_id: peer,
            device_name: self.shared.peer_name(&peer),
            incoming,
            timestamp: crate::now_unix(),
            title,
            detail,
            target,
            size_bytes,
            duration_secs,
            ref_id,
        })
    }

    /// Updates a timeline entry matching `ref_id` (e.g. when a photo or voice
    /// recording finishes post-processing into its final destination).
    pub fn update_timeline_by_ref(
        &self,
        ref_id: &str,
        kind: crate::TimelineKind,
        title: &str,
        detail: &str,
        target: &str,
        size_bytes: u64,
    ) -> bool {
        let updated = self
            .shared
            .store
            .update_timeline_by_ref(ref_id, kind, title, detail, target, size_bytes)
            .unwrap_or(false);
        if updated {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        updated
    }

    /// Removes a timeline entry matching `ref_id` (e.g. private photo preview fetches).
    pub fn delete_timeline_by_ref(&self, ref_id: &str) -> bool {
        let deleted = self.shared.store.delete_timeline_by_ref(ref_id).unwrap_or(false);
        if deleted {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        deleted
    }

    /// Removes one entry from the local timeline by row ID.
    pub fn delete_timeline_entry(&self, id: i64) -> Result<bool> {
        let deleted = self.shared.store.delete_timeline(id)?;
        if deleted {
            self.shared.emit(NodeEvent::TimelineChanged);
            self.send_owed_note_deletes();
        }
        Ok(deleted)
    }

    /// Clears the local timeline. The chats' notes stay: [`Self::clear_chat_notes`] clears those.
    pub fn clear_timeline(&self) -> Result<usize> {
        let removed = self.shared.store.clear_timeline()?;
        if removed > 0 {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        Ok(removed)
    }

    // ---- Data retention & privacy ----

    /// Returns current item/byte counts and retention settings across local history and caches.
    pub fn data_retention_counts(&self) -> DataRetentionCounts {
        let (clip_count, clip_bytes) = self.shared.clipboard_history.count_and_bytes();
        let timeline_items = self.shared.store.timeline_total_count().unwrap_or(0);
        let timeline_retention_days = self
            .shared
            .store
            .timeline_retention()
            .map(|r| r.max_days)
            .unwrap_or(crate::DEFAULT_TIMELINE_MAX_DAYS);
        let (chat_threads, chat_messages) = self.shared.store.chat_cache_counts().unwrap_or((0, 0));
        let received_file_records =
            self.shared.store.timeline_count_by_kind(crate::TimelineKind::File).unwrap_or(0);
        DataRetentionCounts {
            clipboard_items: u32::try_from(clip_count).unwrap_or(u32::MAX),
            clipboard_bytes: clip_bytes,
            timeline_items,
            timeline_retention_days,
            chat_threads,
            chat_messages,
            received_file_records,
        }
    }

    /// Clears all locally cached `MessagingStyle` chat threads and messages.
    pub fn clear_message_cache(&self) -> Result<()> {
        let removed = self.shared.store.clear_chat_threads()?;
        if removed > 0
            && let Ok(peers) = self.shared.store.list_peers()
        {
            for peer in peers {
                self.shared.emit(NodeEvent::SmsChanged { device: peer.id, thread: None });
            }
        }
        Ok(())
    }

    /// Clears all file transfer records (`TimelineKind::File`) from the local timeline
    /// without deleting downloaded files on disk.
    pub fn clear_received_file_history(&self) -> Result<()> {
        let removed = self.shared.store.delete_timeline_kind(crate::TimelineKind::File)?;
        if removed > 0 {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        Ok(())
    }

    /// What the database was made from anew, if the old one was damaged: once, for the
    /// app to say.
    pub fn take_restored_storage(&self) -> Option<crate::RestoredStorage> {
        self.shared.store.take_restored()
    }

    /// Whether something [`NodeConfig::start_empty`](crate::NodeConfig::start_empty) names
    /// couldn't be deleted at this start: once, for the app to say.
    pub fn take_start_empty_failed(&self) -> bool {
        self.shared.start_empty_failed.swap(false, std::sync::atomic::Ordering::AcqRel)
    }

    /// Wipes all local history and caches (encrypted clipboard history + image files,
    /// timeline entries, and `MessagingStyle` conversation cache) while preserving
    /// device identity, paired devices, per-device feature toggles, and the outgoing send queue.
    /// Also the copies of the database, which still have them. What can't be cleared doesn't
    /// keep the rest: the first error is given at the end.
    pub fn clear_all_local_data(&self) -> Result<()> {
        let clips = self.shared.clipboard_history.clear();
        *self.shared.last_clip_suggestion.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.shared.exchanged_pictures.clear();
        self.shared.notifications.clear_all();
        let history = self.shared.store.clear_all_history_and_cache();
        // Files waiting to send stay: they're only references, and the user
        // chose to send them. What's copied or linked goes with everything else.
        let waiting = self.shared.store.remove_queue_items_of_kinds(&[
            crate::QueueKind::Clipboard,
            crate::QueueKind::ClipboardImage,
            crate::QueueKind::Link,
            crate::QueueKind::TaskNotify,
        ]);
        let copies = self.shared.store.drop_copies();
        self.send_owed_note_deletes();
        self.shared.emit(NodeEvent::QueueChanged);
        self.shared.emit(NodeEvent::ClipboardHistoryChanged);
        self.shared.emit(NodeEvent::TimelineChanged);
        if let Ok(peers) = self.shared.store.list_peers() {
            for peer in peers {
                self.shared.emit(NodeEvent::SmsChanged { device: peer.id, thread: None });
            }
        }
        clips.and(history).and(waiting.map(drop)).and(copies)
    }

    /// Notes that were on their way as they were deleted here go from the connected
    /// devices too; the others hear of it when they connect.
    fn send_owed_note_deletes(&self) {
        for session in self.shared.live_sessions() {
            crate::chat::send_waiting(&self.shared, session.peer);
        }
    }

    fn resolve_timeline_clip(&self, entry: &mut crate::TimelineEntry) {
        if entry.kind != crate::TimelineKind::Clip {
            return;
        }
        if let Some(ref_id) = entry.ref_id.as_deref()
            && let Some(clip) = self.shared.clipboard_history.entry(ref_id)
        {
            entry.clip_available = true;
            match clip.kind {
                crate::ClipboardItemKind::Text => {
                    entry.title = clip.text;
                    entry.detail = "text".into();
                }
                crate::ClipboardItemKind::Image => {
                    entry.title = "Image clip".into();
                    entry.detail = clip.mime.unwrap_or_else(|| "image/png".into());
                }
            }
        } else {
            entry.clip_available = false;
            if entry.title.is_empty() {
                entry.title =
                    if entry.detail.contains("image") { "Image clip".into() } else { "Text clip".into() };
            }
        }
    }

    fn resolve_timeline_link(entry: &mut crate::TimelineEntry) {
        if entry.kind != crate::TimelineKind::Link {
            return;
        }
        let raw_url = if !entry.target.is_empty() {
            entry.target.clone()
        } else if !entry.title.is_empty() {
            entry.title.clone()
        } else {
            return;
        };
        let lower = raw_url.chars().take(8).collect::<String>().to_ascii_lowercase();
        let is_uri =
            lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("geo:");
        if !is_uri {
            return;
        }
        let title_lower = entry.title.chars().take(8).collect::<String>().to_ascii_lowercase();
        let title_is_raw_uri = entry.title.is_empty()
            || entry.title == raw_url
            || title_lower.starts_with("http://")
            || title_lower.starts_with("https://")
            || title_lower.starts_with("geo:");
        if title_is_raw_uri {
            let (friendly_title, detail) = crate::handoff::timeline_link_title_and_detail(&raw_url, None);
            entry.title = friendly_title;
            entry.detail = detail;
        } else if entry.detail != raw_url {
            entry.detail = raw_url;
        }
    }
}
