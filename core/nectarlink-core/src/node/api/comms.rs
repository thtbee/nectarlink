// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Node {
    // ---- Messages (docs/protocol/sms.md) ----

    /// This phone's messages changed (in `thread`, or anywhere): connected
    /// PCs that show them catch up.
    pub async fn sms_changed(&self, thread: Option<String>) {
        self.shared.sms_changed(thread).await;
    }

    /// A paired phone's latest conversations, newest first.
    pub async fn sms_threads(&self, peer: DeviceId, limit: u32) -> Result<Vec<crate::SmsThread>> {
        if let Some(texts) = self.shared.bridged_texts(&peer)? {
            return Ok(texts.threads(peer, limit as usize));
        }
        let session = self.connected(&peer)?;
        crate::sms::threads(&self.shared, &session, limit).await
    }

    /// A conversation's messages before `before` (Unix ms; the latest when
    /// `None`), newest first.
    pub async fn sms_messages(
        &self,
        peer: DeviceId,
        thread: String,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<crate::SmsMessage>> {
        if let Some(texts) = self.shared.bridged_texts(&peer)? {
            return Ok(texts.messages(peer, &thread, before, limit as usize));
        }
        let session = self.connected(&peer)?;
        crate::sms::messages(&self.shared, &session, thread, before, limit).await
    }

    /// A paired phone's conversations after `before`, the last one of a list, newest first.
    /// `Unsupported` from a phone that only lists its latest.
    pub async fn sms_threads_before(
        &self,
        peer: DeviceId,
        before: crate::SmsPlace,
        limit: u32,
    ) -> Result<Vec<crate::SmsThread>> {
        if self.shared.bridged_texts(&peer)?.is_some() {
            return Err(Error::Unsupported);
        }
        let session = self.connected(&peer)?;
        crate::sms::threads_before(&self.shared, &session, before, limit).await
    }

    /// A paired phone's conversations with exactly `people`, however old. `Unsupported` from a
    /// phone that only lists its latest.
    pub async fn sms_threads_with(
        &self,
        peer: DeviceId,
        people: Vec<String>,
    ) -> Result<Vec<crate::SmsThread>> {
        if self.shared.bridged_texts(&peer)?.is_some() {
            return Err(Error::Unsupported);
        }
        let session = self.connected(&peer)?;
        crate::sms::threads_with(&self.shared, &session, people).await
    }

    /// Looks for `text` in all of a paired phone's messages: those after `before`, newest first,
    /// and the conversations they're in. None: there's no more. `Unsupported` from a phone that
    /// can't.
    pub async fn sms_search(
        &self,
        peer: DeviceId,
        text: String,
        before: Option<crate::SmsPlace>,
        limit: u32,
    ) -> Result<crate::SmsResults> {
        if self.shared.bridged_texts(&peer)?.is_some() {
            return Err(Error::Unsupported);
        }
        let session = self.connected(&peer)?;
        crate::sms::search(&self.shared, &session, text, before, limit).await
    }

    /// Sends a text through a paired phone.
    pub async fn sms_send(&self, peer: DeviceId, to: Vec<String>, body: String) -> Result<()> {
        if let Some(texts) = self.shared.bridged_texts(&peer)? {
            return crate::iphone_texts::send(&texts, peer, to, body).await;
        }
        let session = self.connected(&peer)?;
        crate::sms::send(&self.shared, &session, to, body, Vec::new(), None, false).await
    }

    /// The SIMs a paired phone texts from (#474), to pick one for
    /// [`send_sms_on`](Self::send_sms_on); none from a phone that doesn't
    /// list them.
    pub async fn sms_sims(&self, peer: DeviceId) -> Result<crate::CallSims> {
        if self.shared.bridged_texts(&peer)?.is_some() {
            return Ok(crate::CallSims::default());
        }
        let session = self.connected(&peer)?;
        crate::sms::sims(&self.shared, &session).await
    }

    /// Asks a paired phone to mark a conversation's texts read in its own
    /// messages. `Unsupported` from a phone that doesn't offer it.
    pub async fn sms_mark_read(&self, peer: DeviceId, thread: String) -> Result<()> {
        if let Some(texts) = self.shared.bridged_texts(&peer)? {
            texts.mark_read(peer, thread);
            return Ok(());
        }
        let session = self.connected(&peer)?;
        crate::sms::mark_read(&self.shared, &session, thread).await
    }

    /// Asks a paired phone to mark a conversation's latest received text (or the
    /// one `message` names) unread in its own messages. `Unsupported` from a
    /// phone that doesn't offer it.
    pub async fn sms_mark_unread(
        &self,
        peer: DeviceId,
        thread: String,
        message: Option<String>,
    ) -> Result<()> {
        if self.shared.bridged_texts(&peer)?.is_some() {
            return Err(Error::Unsupported);
        }
        let session = self.connected(&peer)?;
        crate::sms::mark_unread(&self.shared, &session, thread, message).await
    }

    /// Asks a paired phone to delete a conversation (`messages` empty) or just
    /// those messages from its own messages. Not undoable: only after the
    /// user chose it. For a whole conversation, `before` is the date (ms) of its
    /// newest message the user saw: a text that came after isn't deleted.
    /// `Unsupported` from a phone that doesn't offer it.
    pub async fn sms_delete(
        &self,
        peer: DeviceId,
        thread: String,
        messages: Vec<String>,
        before: Option<i64>,
    ) -> Result<()> {
        if self.shared.bridged_texts(&peer)?.is_some() {
            return Err(Error::Unsupported);
        }
        let session = self.connected(&peer)?;
        crate::sms::delete(&self.shared, &session, thread, messages, before).await
    }

    /// Sends a text or MMS through a paired phone on the SIM `sim` (an id
    /// from [`sms_sims`](Self::sms_sims)), or on its default when `None`.
    /// [`Error::Timeout`] when no answer came and the phone may have sent it;
    /// [`Error::Offline`] when it never got it.
    pub async fn send_sms_on(
        &self,
        peer: DeviceId,
        to: Vec<String>,
        body: String,
        attachments: Vec<crate::SmsAttachment>,
        sim: Option<String>,
    ) -> Result<()> {
        if let Some(texts) = self.shared.bridged_texts(&peer)? {
            if !attachments.is_empty() {
                return Err(Error::Unsupported);
            }
            return crate::iphone_texts::send(&texts, peer, to, body).await;
        }
        let session = self.connected(&peer)?;
        crate::sms::send(&self.shared, &session, to, body, attachments, sim, false).await
    }

    /// One group text to everyone in `to` through a paired phone, so their
    /// replies go to the group (#720), on `sim` or the phone's default.
    /// [`Error::Unsupported`] from a phone that can't (one without
    /// `sms.group`, which would text each number instead).
    pub async fn send_group_sms(
        &self,
        peer: DeviceId,
        to: Vec<String>,
        body: String,
        attachments: Vec<crate::SmsAttachment>,
        sim: Option<String>,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::sms::send(&self.shared, &session, to, body, attachments, sim, true).await
    }

    /// Whether a paired phone sends one group text to several numbers (#720).
    pub fn peer_sends_group_sms(&self, peer: DeviceId) -> bool {
        self.peer_offers(peer, nectarlink_protocol::messages::sms::GROUP)
    }

    /// Sends a text or MMS with optional image attachments through a paired phone.
    pub async fn send_sms_with_attachments(
        &self,
        peer: impl std::borrow::Borrow<DeviceId>,
        to: Vec<String>,
        body: String,
        attachments: Vec<crate::SmsAttachment>,
    ) -> Result<()> {
        let session = self.connected(peer.borrow())?;
        crate::sms::send(&self.shared, &session, to, body, attachments, None, false).await
    }

    /// A picture in a message: its type and bytes.
    pub async fn sms_part(&self, peer: DeviceId, id: String) -> Result<(String, Vec<u8>)> {
        let session = self.connected(&peer)?;
        crate::sms::part(&self.shared, &session, id).await
    }

    // ---- Backup of texts and calls (#755) ----

    /// Up to `limit` whole rows of a paired phone's `set` after its row number
    /// `after`, in increasing order; none once there are no more. `Denied`
    /// while the backup or the set's switch is off on this side, `Unsupported`
    /// from a phone that doesn't offer it or may not read that set.
    pub async fn backup_list(
        &self,
        peer: DeviceId,
        set: crate::backup::BackupSet,
        after: i64,
        limit: u32,
    ) -> Result<Vec<crate::backup::BackupRow>> {
        let session = self.connected(&peer)?;
        crate::backup::list(&self.shared, &session, set, after, limit).await
    }

    /// A picture message part's whole size, and its next bytes from `offset`.
    pub async fn backup_part(&self, peer: DeviceId, id: i64, offset: u64) -> Result<(u64, Vec<u8>)> {
        let session = self.connected(&peer)?;
        crate::backup::part(&self.shared, &session, id, offset).await
    }

    /// A page of a paired phone's contacts as vCards after its number `after`
    /// for the last one (0: from the start), for a backup (#1591); see
    /// [`crate::backup::read_contacts`] for all of them. `Denied` while the
    /// contacts backup or Contacts is off on this side, `Unsupported` from a
    /// phone that doesn't offer it or may not read its contacts.
    pub async fn backup_contacts(
        &self,
        peer: DeviceId,
        after: i64,
        seen: Option<String>,
    ) -> Result<crate::backup::BackupContacts> {
        let session = self.connected(&peer)?;
        crate::backup::contacts_page(&self.shared, &session, after, seen).await
    }

    // ---- Unified Conversations (MessagingStyle notification threads) ----

    /// Lists locally stored `MessagingStyle` chat threads for a paired phone,
    /// newest first.
    pub fn chat_threads(&self, peer: impl std::borrow::Borrow<DeviceId>) -> Vec<crate::ChatThreadRecord> {
        self.shared.store.chat_threads(peer.borrow()).unwrap_or_default()
    }

    /// [`Self::chat_threads`] without avatars and app icons: enough to count what's unread.
    pub fn chat_threads_without_pictures(
        &self,
        peer: impl std::borrow::Borrow<DeviceId>,
    ) -> Vec<crate::ChatThreadRecord> {
        self.shared.store.chat_threads_without_pictures(peer.borrow()).unwrap_or_default()
    }

    /// Looks up a single `MessagingStyle` chat thread by ID.
    pub fn chat_thread(
        &self,
        peer: impl std::borrow::Borrow<DeviceId>,
        thread_id: &str,
    ) -> Option<crate::ChatThreadRecord> {
        self.shared.store.chat_thread(peer.borrow(), thread_id).ok().flatten()
    }

    /// The thread of the chat that `app`'s notification `key` showed as `conversation`, or
    /// `None` when it isn't sure which one that is.
    pub fn chat_thread_of(
        &self,
        peer: impl std::borrow::Borrow<DeviceId>,
        app: &str,
        key: &str,
        conversation: &crate::NotificationConversation,
    ) -> Option<String> {
        self.shared.store.chat_thread_of(peer.borrow(), app, key, conversation).ok().flatten()
    }

    /// Lists up to `limit` messages in a locally stored `MessagingStyle` chat
    /// thread, newest first.
    pub fn chat_messages(
        &self,
        peer: impl std::borrow::Borrow<DeviceId>,
        thread_id: &str,
        limit: u32,
    ) -> Vec<crate::ChatMessageRecord> {
        self.shared.store.chat_messages(peer.borrow(), thread_id, limit as usize).unwrap_or_default()
    }

    /// Marks a locally stored `MessagingStyle` chat thread as read (`unread = 0`).
    pub fn mark_chat_thread_read(&self, peer: impl std::borrow::Borrow<DeviceId>, thread_id: &str) -> bool {
        self.shared.store.mark_chat_thread_read(peer.borrow(), thread_id).unwrap_or(false)
    }

    /// Deletes one message (by row ID) of a locally stored `MessagingStyle` chat thread.
    pub fn delete_chat_message(
        &self,
        peer: impl std::borrow::Borrow<DeviceId>,
        thread_id: &str,
        id: i64,
    ) -> bool {
        self.shared.store.delete_chat_message(peer.borrow(), thread_id, id).unwrap_or(false)
    }

    /// Deletes a single `MessagingStyle` chat thread and its messages.
    pub fn delete_chat_thread(&self, peer: impl std::borrow::Borrow<DeviceId>, thread_id: &str) -> bool {
        self.shared.store.delete_chat_thread(peer.borrow(), thread_id).unwrap_or(false)
    }

    /// Clears all locally stored `MessagingStyle` chat threads.
    pub fn clear_chat_threads(&self) -> usize {
        self.shared.store.clear_chat_threads().unwrap_or(0)
    }

    /// Upserts a `MessagingStyle` conversation notification into the local chat thread store.
    pub fn upsert_chat_notification(
        &self,
        peer: DeviceId,
        notification: &Notification,
        is_snapshot: bool,
    ) -> Result<Option<String>> {
        self.shared.store.upsert_chat_notification(
            &peer,
            notification,
            notification.icon.as_deref(),
            is_snapshot,
        )
    }

    /// Sends an inline reply to a `MessagingStyle` chat thread using its
    /// latest active notification key and reply action ID, and appends the
    /// outgoing message to the local thread history. [`Error::NotFound`] when that
    /// notification is gone, or shows another chat by now.
    pub async fn reply_chat_thread(
        &self,
        peer: impl std::borrow::Borrow<DeviceId>,
        thread_id: &str,
        text: String,
    ) -> Result<()> {
        let peer = *peer.borrow();
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(Error::Protocol("empty reply".into()));
        }
        let target = self.shared.store.chat_reply_target(&peer, thread_id)?.ok_or(Error::NotFound)?;
        let env = Envelope::new(
            types::NOTIFY_ACTION,
            &NotifyAction {
                key: target.key,
                action: target.action,
                reply: Some(trimmed.into()),
                // Another chat may have taken the notification over a moment ago.
                chat: self.shared.tells_chats_apart(&peer).then_some(target.chat),
                label: None,
            },
        )?;
        let (reply, went_out) = self.request_tracked(peer, env).await;
        reply.map_err(|e| crate::sms::unanswered(e, went_out))?.expect(types::OK)?;
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let _ = self.shared.store.append_chat_reply(&peer, thread_id, trimmed, now_ms);
        self.shared.emit(NodeEvent::SmsChanged { device: peer, thread: Some(thread_id.to_owned()) });
        Ok(())
    }

    // ---- Calls (docs/protocol/calls.md) ----

    /// A call on this phone rang, was answered or ended; sent to every
    /// connected PC the user allows (and to PCs that connect during it).
    pub async fn call_changed(&self, call: crate::CallState) -> Result<()> {
        self.shared.call_changed(call).await
    }

    /// Answers, declines or silences a call on a paired phone.
    pub async fn call_command(&self, peer: DeviceId, id: String, command: crate::CallCommand) -> Result<()> {
        if let Some(result) = self.shared.bridged_call(peer, &id, command).await {
            return result;
        }
        let session = self.connected(&peer)?;
        crate::calls::command(&self.shared, &session, id, command).await
    }

    /// This phone's call history changed: connected PCs that show it catch up.
    pub async fn call_log_changed(&self) {
        self.shared.call_log_changed().await;
    }

    /// A paired phone's recent calls before `before` (Unix ms; the latest
    /// when `None`), newest first.
    pub async fn call_log(
        &self,
        peer: DeviceId,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<crate::CallLogEntry>> {
        if let Some(texts) = self.shared.bridged_log(&peer)? {
            let mut calls = texts.calls(peer).await.unwrap_or(Err(Error::Offline))?;
            calls.retain(|c| before.is_none_or(|b| c.date < b));
            calls.truncate(limit as usize);
            return Ok(calls);
        }
        let session = self.connected(&peer)?;
        crate::calls::log(&self.shared, &session, before, limit).await
    }

    /// Asks a paired phone to place a call to `number` (or open the dialer
    /// with it filled in), on the SIM `sim` (an id from [`call_sims`](Self::call_sims))
    /// when given.
    pub async fn call_dial(&self, peer: DeviceId, number: String, sim: Option<String>) -> Result<()> {
        if let Some(result) = self.shared.bridged_dial(peer, &number).await {
            return result;
        }
        let session = self.connected(&peer)?;
        crate::calls::dial(&self.shared, &session, number, sim).await
    }

    /// A paired phone's SIMs, to choose which one [`call_dial`](Self::call_dial)
    /// uses; empty for a phone that doesn't list them.
    pub async fn call_sims(&self, peer: DeviceId) -> Result<crate::CallSims> {
        if self.shared.bridges.state(&peer).hfp == nectarlink_protocol::messages::BridgePart::On {
            return Ok(crate::CallSims::default());
        }
        let session = self.connected(&peer)?;
        crate::calls::sims(&self.shared, &session).await
    }

    // ---- Contacts (docs/protocol/contacts.md) ----

    /// This phone's contacts changed: connected PCs that show them catch up.
    pub async fn contacts_changed(&self) {
        self.shared.contacts_changed().await;
    }

    /// Lists or searches a paired phone's contacts (favorites first, then
    /// alphabetical), skipping `offset`.
    pub async fn contacts(
        &self,
        peer: DeviceId,
        query: Option<String>,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<crate::Contact>> {
        if let Some(texts) = self.shared.bridged_contacts(&peer)? {
            let all = texts.contacts(peer).await.unwrap_or(Err(Error::Offline))?;
            return Ok(crate::iphone_texts::found(all, query.as_deref(), offset, limit));
        }
        let session = self.connected(&peer)?;
        crate::contacts::list(&self.shared, &session, query, offset, limit).await
    }
}
