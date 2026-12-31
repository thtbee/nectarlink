// SPDX-License-Identifier: MPL-2.0
//! The chat between two paired devices (#698, docs/protocol/chat.md): notes
//! typed on one show on the other, beside the files, links and clips they
//! already share. Each note is a timeline entry of kind `message`, its text
//! in `detail` and `chat:<id>` in `ref_id`, so history and search
//! apply to it as to everything else shared. Clearing the timeline and its
//! limits leave notes: they have their own.
//!
//! A note is changed only by the device that wrote it, and deleted by
//! either; both act only on notes of the chat with the device that asks.
//!
//! # Notes written while the devices are apart
//!
//! A new note goes on the timeline first, marked as waiting, and out from there
//! ([`send_waiting`]), whether or not the other device is connected. One task for each
//! device sends them, one after another, in the order they were written, and takes the
//! mark off when the answer is `ok`. Why none is lost and none arrives twice:
//!
//! - **The connection goes before the `ok`,** or this app ends meanwhile: the note was
//!   marked as on its way before it left, so it goes out again under the same ID, and a
//!   device that has it answers `ok` and adds nothing, also when it deleted it since
//!   (`Store::note_seen`).
//! - **Changed while it's on its way:** the mark only comes off a note whose text is the
//!   one that was sent. A note that goes out again has a `chat.edit` with its text before
//!   it: the device that has it with the old text changes it, and the `ok` that follows
//!   on the same ordered stream says both were read.
//! - **Deleted while it's on its way:** in the same step as the delete here, the device is
//!   owed a `chat.delete`, kept until a ping sent after it is answered. One deleted before
//!   it was marked as on its way never leaves.
//! - **Paired again after a reinstall:** the row goes to the new identity in the
//!   transaction that merges the two, with its mark.
//!
//! A note for a sleeping iPhone rings its doorbell, as a text does, and goes along with the
//! visit that follows ([`Turn`], `node/visit.rs`). Whoever sends to a device, its session or
//! its visit, is the only one: two at once could show a note twice.

use std::{sync::Arc, time::Duration};

use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, ProtocolError,
    messages::{ChatDelete, ChatEdit, ChatMessage, Ping, chat, types},
};

use crate::{
    Result, TimelineKind,
    events::NodeEvent,
    node::Shared,
    session::{REQUEST_TIMEOUT, Session},
    timeline::{NOTE_WAITING, NewTimelineEntry},
};

/// The longest wait before a device that is connected but doesn't take a note is asked
/// again: 1 s at first, then twice as long each time.
const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// The timeline `ref_id` of the note `id`: kept apart from other entries' refs.
pub(crate) fn ref_id(id: &str) -> String {
    format!("chat:{id}")
}

/// A fresh note ID: 32 random hex digits.
pub(crate) fn new_id() -> String {
    format!("{:032x}", rand::random::<u128>())
}

/// Puts a note in the chat with `peer` on this device's timeline: one of its own
/// (`!incoming`) as waiting to go. `None` when it couldn't be kept.
pub(crate) fn record(shared: &Shared, peer: DeviceId, incoming: bool, id: &str, text: &str) -> Option<i64> {
    shared.record_timeline(NewTimelineEntry {
        kind: TimelineKind::Message,
        device_id: peer,
        device_name: String::new(),
        incoming,
        timestamp: crate::now_unix(),
        title: String::new(),
        detail: text.to_owned(),
        target: if incoming { String::new() } else { NOTE_WAITING.to_owned() },
        size_bytes: 0,
        duration_secs: 0,
        ref_id: Some(ref_id(id)),
    })
}

/// Handles a `chat.*` message on a session. Returns false for other types.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    match env.t.as_str() {
        types::CHAT_MESSAGE => {
            let note: ChatMessage = env.body()?;
            let reply = if !note.is_valid() {
                Envelope::error(ErrorCode::BadMessage, "invalid chat note")
            } else if !shared.remote.lock().unwrap_or_else(|e| e.into_inner()).allow_noticed(
                peer,
                crate::remote::Noticed::Note,
                std::time::Instant::now(),
            ) {
                Envelope::error(ErrorCode::Busy, "too many notes at once")
            } else {
                keep_received(shared, peer, note)?
            };
            if env.id.is_some() {
                session.send(reply.reply_to(env.id)).await?;
            }
        }
        types::CHAT_EDIT => {
            let edit: ChatEdit = env.body()?;
            // Only a note that device wrote, in the chat with it.
            if edit.is_valid() && shared.store.edit_chat_note(&peer, &ref_id(&edit.id), true, &edit.text)? {
                shared.emit(NodeEvent::TimelineChanged);
                shared.emit(NodeEvent::ChatChanged { device: peer, id: edit.id, text: Some(edit.text) });
            }
        }
        types::CHAT_DELETE => {
            let delete: ChatDelete = env.body()?;
            if delete.is_valid() && shared.store.delete_chat_note(&peer, &ref_id(&delete.id))? {
                shared.emit(NodeEvent::TimelineChanged);
                shared.emit(NodeEvent::ChatChanged { device: peer, id: delete.id, text: None });
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Keeps a note `peer` sent, unless it's here already or was: sent again after a lost
/// answer, it doesn't show twice, nor come back once it was deleted. The answer.
fn keep_received(shared: &Shared, peer: DeviceId, note: ChatMessage) -> Result<Envelope> {
    let _one_at_a_time = shared.chat_keeping.lock().unwrap_or_else(|e| e.into_inner());
    let here = shared.store.chat_note_exists(&peer, &ref_id(&note.id))?;
    if !here && shared.store.note_seen(&peer, &note.id)? {
        return Ok(Envelope::empty(types::OK));
    }
    if !here && record(shared, peer, true, &note.id, &note.text).is_none() {
        // Not `ok`: its writer keeps it, and tries again.
        return Ok(Envelope::error(ErrorCode::Internal, "couldn't keep the note"));
    }
    // After it's kept: remembered first, a note lost in between would never be taken.
    if let Err(error) = shared.store.remember_note(&peer, &note.id) {
        tracing::warn!(peer = %peer.short(), %error, "couldn't remember a note's ID");
    }
    if !here {
        shared.emit(NodeEvent::ChatReceived { device: peer, id: note.id, text: note.text });
    }
    Ok(Envelope::empty(types::OK))
}

/// Sends `peer` the notes that wait for it, and the deletes it's owed, on a task of their
/// own. One runs for each device at most; asked while it runs, it looks once more before
/// it ends, so what was noted meanwhile isn't left waiting.
pub(crate) fn send_waiting(shared: &Arc<Shared>, peer: DeviceId) {
    if shared.session(&peer).is_none() {
        // An iPhone that sleeps can be woken for it.
        shared.look_at_doorbell();
    }
    {
        let mut senders = shared.chat_senders.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(again) = senders.get_mut(&peer) {
            *again = true;
            return;
        }
        senders.insert(peer, false);
    }
    let sender = Sender { shared: Arc::downgrade(shared), peer, over: false };
    shared.runtime.spawn(async move { sender.run().await });
}

/// The right to send one device its notes, while it's held. A visit has it for as long as it
/// hands them over; a session that comes meanwhile takes over after it.
pub(crate) struct Turn {
    shared: Arc<Shared>,
    peer: DeviceId,
}

impl Turn {
    /// `None` while someone else has it.
    pub(crate) fn take(shared: &Arc<Shared>, peer: DeviceId) -> Option<Turn> {
        let mut senders = shared.chat_senders.lock().unwrap_or_else(|e| e.into_inner());
        if senders.contains_key(&peer) {
            return None;
        }
        senders.insert(peer, false);
        Some(Turn { shared: shared.clone(), peer })
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let again = {
            let mut senders = self.shared.chat_senders.lock().unwrap_or_else(|e| e.into_inner());
            senders.remove(&self.peer)
        };
        if again == Some(true) && self.shared.session(&self.peer).is_some() {
            send_waiting(&self.shared, self.peer);
        }
    }
}

/// The task that sends one device's notes.
struct Sender {
    shared: std::sync::Weak<Shared>,
    peer: DeviceId,
    /// It took itself off `chat_senders`, where another may be by now.
    over: bool,
}

impl Drop for Sender {
    /// When it panicked, say: the next note starts another.
    fn drop(&mut self) {
        if !self.over
            && let Some(shared) = self.shared.upgrade()
        {
            shared.chat_senders.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.peer);
        }
    }
}

impl Sender {
    async fn run(mut self) {
        let mut in_a_row = 0u32;
        loop {
            let Some(shared) = self.shared.upgrade() else { return };
            // Nobody to send to: the next session starts this again.
            let session = shared.session(&self.peer);
            let error = match &session {
                Some(session) => match send_next(&shared, session).await {
                    Ok(Some(_)) => {
                        in_a_row = 0;
                        continue;
                    }
                    Ok(None) => None,
                    Err(e) => Some(e),
                },
                None => None,
            };
            let (Some(error), Some(session)) = (error, session) else {
                if self.is_over(&shared) {
                    return;
                }
                continue;
            };
            drop(shared);
            tracing::debug!(peer = %self.peer.short(), %error, in_a_row, "a note has to wait");
            let wait = Duration::from_secs(1 << in_a_row.min(5)).min(LONGEST_WAIT);
            in_a_row = in_a_row.saturating_add(1);
            tokio::select! {
                () = session.cancel.cancelled() => {}
                () = tokio::time::sleep(wait) => {}
            }
        }
    }

    /// Ends unless [`send_waiting`] asked for another look since the last one. Decided
    /// under its lock: either it still finds this task, or it starts the next.
    fn is_over(&mut self, shared: &Shared) -> bool {
        let mut senders = shared.chat_senders.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(again) = senders.get_mut(&self.peer)
            && *again
        {
            *again = false;
            return false;
        }
        senders.remove(&self.peer);
        self.over = true;
        true
    }
}

/// Sends the deletes `session`'s peer is owed, or else its oldest waiting note: how many
/// bytes of text went. `None` when there's nothing (more) to send.
pub(crate) async fn send_next(shared: &Arc<Shared>, session: &Arc<Session>) -> Result<Option<u64>> {
    let (store, peer) = (&shared.store, session.peer);
    if !shared.offers(&peer, chat::CAP)? {
        // Only known now that it connected: its app is too old for notes.
        if store.waiting_notes_cant_go(&peer)? > 0 {
            shared.emit(NodeEvent::TimelineChanged);
        }
        return Ok(None);
    }

    let owed = store.owed_note_deletes(&peer)?;
    if !owed.is_empty() {
        for id in &owed {
            session.send(Envelope::new(types::CHAT_DELETE, &ChatDelete { id: id.clone() })?).await?;
        }
        // A delete has no answer; a ping behind it on the same ordered stream says it was read.
        session.request(Envelope::new(types::PING, &Ping { ts: 0 })?, REQUEST_TIMEOUT).await?;
        store.note_deletes_told(&peer, &owed)?;
        return Ok(Some(0));
    }

    let Some(note) = store.take_waiting_note(&peer)? else { return Ok(None) };
    if note.tried {
        // It may have it with the text from before a change here. If not, this is ignored.
        let edit = ChatEdit { id: note.id.clone(), text: note.text.clone() };
        session.send(Envelope::new(types::CHAT_EDIT, &edit)?).await?;
    }
    let message = ChatMessage { id: note.id.clone(), text: note.text.clone() };
    let reply = session.request(Envelope::new(types::CHAT_MESSAGE, &message)?, REQUEST_TIMEOUT).await?;
    let settled = match reply.expect(types::OK) {
        Ok(()) => store.note_arrived(&peer, &note)?,
        // It won't take it however often it's asked.
        Err(ProtocolError::Remote {
            code: ErrorCode::BadMessage | ErrorCode::Unsupported | ErrorCode::Denied,
            ..
        }) => store.note_turned_down(&peer, &note)?,
        // Too many at once, or it couldn't keep it just now.
        Err(e) => return Err(e.into()),
    };
    if settled {
        shared.emit(NodeEvent::TimelineChanged);
    }
    Ok(Some(note.text.len() as u64))
}
