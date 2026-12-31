// SPDX-License-Identifier: MPL-2.0

use nectarlink_protocol::messages::{NotificationChatMessage, NotificationConversation, NotifyActionChat};

use super::*;

/// What's left of a deleted message's text: enough to know it when a notification
/// repeats it, and nothing to read. The key is made from the device's own, which isn't in
/// the database: without it, short messages could be found out by trying.
pub(super) fn deleted_text(key: &[u8; 32], text: &str) -> String {
    format!("deleted:{}", blake3::keyed_hash(key, text.as_bytes()).to_hex())
}

impl Store {
    /// Sets the key for deleted chat messages, and takes out the text of those an earlier
    /// version left whole. Call once, at startup.
    pub fn key_deleted_chats(&self, key: [u8; 32]) -> Result<()> {
        let _ = self.chat_key.set(key);
        self.with(|c| {
            let whole: Vec<(i64, String)> = c
                .prepare(
                    "SELECT id, text FROM chat_messages
                     WHERE deleted = 1 AND typeof(text) = 'text' AND text NOT GLOB 'deleted:*'",
                )?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            for (id, text) in whole {
                c.execute(
                    "UPDATE chat_messages SET text = ?2 WHERE id = ?1",
                    params![id, deleted_text(&key, &text)],
                )?;
            }
            Ok(())
        })
    }

    pub(super) fn chat_key(&self) -> [u8; 32] {
        self.chat_key.get().copied().unwrap_or_default()
    }

    // ---- Unified conversations (`MessagingStyle` notifications) ----

    pub fn upsert_chat_notification(
        &self,
        peer: &DeviceId,
        n: &Notification,
        app_icon: Option<&[u8]>,
        is_snapshot: bool,
    ) -> Result<Option<String>> {
        if !is_chat_notification(n) {
            return Ok(None);
        }
        let peer_str = peer.to_string();
        let seal = self.chat_seal();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let thread = upsert_chat_notification_tx(&tx, &seal, &peer_str, n, app_icon, is_snapshot)?;
            if let Some(thread) = &thread {
                prune_chat_conn(&tx, &peer_str, &thread.row)?;
            }
            tx.commit()?;
            Ok(thread.map(|thread| thread.id))
        })
    }

    /// Records many notifications (a phone's snapshot after it connects) in one
    /// transaction, pruning each touched thread and the thread list once at the
    /// end instead of after every item. Returns the last thread that changed.
    ///
    /// A `whole` snapshot is everything the phone shows, so a thread whose notification
    /// isn't in it can't be replied to any more, and its name is free for the next one. One
    /// that may be cut short says nothing of the rest.
    pub fn upsert_chat_notifications_batch(
        &self,
        peer: &DeviceId,
        items: &[(Notification, Option<Vec<u8>>)],
        whole: bool,
    ) -> Result<Option<String>> {
        if !whole && !items.iter().any(|(n, _)| is_chat_notification(n)) {
            return Ok(None);
        }
        let peer_str = peer.to_string();
        let seal = self.chat_seal();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let mut last_changed = None;
            if whole {
                let showing: Vec<(ChatRow, String)> = tx
                    .prepare_cached(
                        "SELECT thread_id, sealed_id, notification_key FROM chat_threads
                         WHERE peer = ?1 AND active = 1",
                    )?
                    .query_map([&peer_str], |r| Ok((seal.read_row(r, 0, 1)?, seal.read_text(r, 2)?)))?
                    .filter_map(readable)
                    .collect::<rusqlite::Result<_>>()?;
                for (thread, key) in showing {
                    if items.iter().any(|(n, _)| n.key == key && is_chat_notification(n)) {
                        continue;
                    }
                    tx.execute(
                        "UPDATE chat_threads SET active = 0 WHERE peer = ?1 AND thread_id = ?2",
                        params![peer_str, thread.row],
                    )?;
                    last_changed = Some(thread.id);
                }
            }
            let mut touched: Vec<String> = Vec::new();
            for (n, icon) in items {
                if let Some(thread) =
                    upsert_chat_notification_tx(&tx, &seal, &peer_str, n, icon.as_deref(), true)?
                {
                    if !touched.contains(&thread.row) {
                        touched.push(thread.row);
                    }
                    last_changed = Some(thread.id);
                }
            }
            for row in &touched {
                prune_chat_messages_conn(&tx, &peer_str, row)?;
            }
            if !touched.is_empty() {
                prune_chat_threads_conn(&tx, &peer_str)?;
            }
            tx.commit()?;
            Ok(last_changed)
        })
    }

    pub fn append_chat_reply(
        &self,
        peer: &DeviceId,
        thread_id: &str,
        text: &str,
        time_ms: i64,
    ) -> Result<bool> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(false);
        }
        let peer_str = peer.to_string();
        let seal = self.chat_seal();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let Some(thread_id) = seal.find_to_write(&tx, &peer_str, thread_id)? else { return Ok(false) };
            let dup = tx
                .prepare_cached(
                    "SELECT text FROM chat_messages
                     WHERE peer = ?1 AND thread_id = ?2 AND self_sent = 1
                       AND time_ms BETWEEN ?3 - 2000 AND ?3 + 2000",
                )?
                .query_map(params![peer_str, thread_id, time_ms], |r| seal.read_text(r, 0))?
                .filter_map(readable)
                .collect::<rusqlite::Result<Vec<_>>>()?
                .iter()
                .any(|text| text == trimmed);
            if !dup {
                tx.execute(
                    "INSERT INTO chat_messages (peer, thread_id, sender, text, time_ms, self_sent, avatar)
                     VALUES (?1, ?2, NULL, ?3, ?4, 1, NULL)",
                    params![peer_str, thread_id, seal.text(trimmed)?, time_ms],
                )?;
            }
            let snippet = seal.text(&format!("You: {trimmed}"))?;
            tx.execute(
                "UPDATE chat_threads
                 SET snippet = ?3,
                     last_sender = NULL,
                     updated_ms = MAX(updated_ms, ?4),
                     unread = 0
                 WHERE peer = ?1 AND thread_id = ?2",
                params![peer_str, thread_id, snippet, time_ms],
            )?;
            prune_chat_messages_conn(&tx, &peer_str, &thread_id)?;
            tx.commit()?;
            Ok(true)
        })
    }

    pub fn append_chat_reply_by_key(
        &self,
        peer: &DeviceId,
        notification_key: &str,
        text: &str,
        time_ms: i64,
    ) -> Result<Option<String>> {
        let peer_str = peer.to_string();
        let seal = self.chat_seal();
        let found = self.with(|c| seal.with_key(c, &peer_str, notification_key, false))?;
        let Some(ChatRow { id: tid, .. }) = found.into_iter().next() else {
            return Ok(None);
        };
        if self.append_chat_reply(peer, &tid, text, time_ms)? { Ok(Some(tid)) } else { Ok(None) }
    }

    pub fn mark_chat_notification_removed(
        &self,
        peer: &DeviceId,
        notification_key: &str,
    ) -> Result<Option<String>> {
        let peer_str = peer.to_string();
        let seal = self.chat_seal();
        self.with(|c| {
            let thread = seal.with_key(c, &peer_str, notification_key, true)?.into_iter().next();
            if let Some(thread) = &thread {
                c.execute(
                    "UPDATE chat_threads SET active = 0, unread = 0
                     WHERE peer = ?1 AND thread_id = ?2",
                    params![peer_str, thread.row],
                )?;
            }
            Ok(thread.map(|thread| thread.id))
        })
    }

    /// A notification that shows no conversation now took this key over: the chat it
    /// showed can't be replied to through it. Its unread count stays, since nobody
    /// read it. Returns that chat's thread.
    pub fn mark_chat_notification_replaced(
        &self,
        peer: &DeviceId,
        notification_key: &str,
    ) -> Result<Option<String>> {
        let peer_str = peer.to_string();
        let seal = self.chat_seal();
        self.with(|c| {
            let threads = seal.with_key(c, &peer_str, notification_key, true)?;
            for thread in &threads {
                c.execute(
                    "UPDATE chat_threads SET active = 0 WHERE peer = ?1 AND thread_id = ?2",
                    params![peer_str, thread.row],
                )?;
            }
            Ok(threads.into_iter().next().map(|thread| thread.id))
        })
    }

    /// The thread of the chat a notification showed: `conv`, from `app`, under `key`. Its name
    /// alone doesn't say: a thread keeps its ID when the chat is renamed, a second chat of one
    /// name gets another, and an unnamed group is called after several people. So by the
    /// phone's ID for the chat, then by the notification, and by the name only when one chat
    /// has it. `None` when it isn't sure: another person's chat is worse than none.
    pub fn chat_thread_of(
        &self,
        peer: &DeviceId,
        app: &str,
        key: &str,
        conv: &NotificationConversation,
    ) -> Result<Option<String>> {
        let peer_str = peer.to_string();
        let seal = self.chat_seal();
        let name = chat_title(conv).to_lowercase();
        self.with(|c| {
            let known = known_chats(c, &seal, &peer_str, app)?;
            if let Some(id) = &conv.id
                && let Some(chat) = known.iter().find(|k| k.conversation_id.as_ref() == Some(id))
            {
                return Ok(Some(chat.thread.id.clone()));
            }
            let could_be =
                |k: &&KnownChat| k.group == conv.group && (conv.id.is_none() || k.conversation_id.is_none());
            let same_name = |k: &&KnownChat| k.title.to_lowercase() == name;
            let by_key = known.iter().filter(could_be).filter(|k| k.key == key);
            let mut by_key = by_key.filter(|k| conv.unnamed || same_name(k));
            if let Some(chat) = by_key.next() {
                return Ok(Some(chat.thread.id.clone()));
            }
            let mut named = known.iter().filter(could_be).filter(same_name);
            Ok(match (named.next(), named.next()) {
                (Some(only), None) => Some(only.thread.id.clone()),
                _ => None,
            })
        })
    }

    /// Where a reply in a thread goes, or `None` when its notification is gone or
    /// takes no reply.
    pub(crate) fn chat_reply_target(
        &self,
        peer: &DeviceId,
        thread_id: &str,
    ) -> Result<Option<ChatReplyTarget>> {
        let peer_str = peer.to_string();
        let seal = self.chat_seal();
        self.with(|c| {
            let Some(row) = seal.find(c, &peer_str, thread_id)? else { return Ok(None) };
            let target = c
                .query_row(
                    "SELECT notification_key, reply_action_id, conversation_id, title, is_group
                     FROM chat_threads
                     WHERE peer = ?1 AND thread_id = ?2 AND active = 1 AND reply_action_id IS NOT NULL",
                    params![peer_str, row],
                    |r| {
                        Ok(ChatReplyTarget {
                            key: seal.read_text(r, 0)?,
                            action: r.get(1)?,
                            chat: NotifyActionChat {
                                id: seal.read_optional(r, 2)?,
                                title: seal.read_text(r, 3)?,
                                group: r.get::<_, i64>(4)? != 0,
                            },
                        })
                    },
                )
                .optional()?;
            Ok(target.filter(|target| !target.key.is_empty()))
        })
    }

    pub fn chat_threads(&self, peer: &DeviceId) -> Result<Vec<ChatThreadRecord>> {
        let peer_str = peer.to_string();
        let peer_id = *peer;
        let seal = self.chat_seal();
        self.with(|c| {
            let mut stmt = c.prepare_cached(&format!(
                "{SELECT_CHAT_THREADS} WHERE peer = ?1 ORDER BY updated_ms DESC, thread_id ASC"
            ))?;
            let rows = stmt.query_map([&peer_str], |r| row_to_chat_thread(&peer_id, &seal, r))?;
            rows.filter_map(readable).collect()
        })
    }

    /// [`Self::chat_threads`] without avatars and app icons.
    pub fn chat_threads_without_pictures(&self, peer: &DeviceId) -> Result<Vec<ChatThreadRecord>> {
        let peer_str = peer.to_string();
        let peer_id = *peer;
        let seal = self.chat_seal();
        self.with(|c| {
            let mut stmt = c.prepare_cached(&format!(
                "{SELECT_CHAT_THREADS_WITHOUT_PICTURES} WHERE peer = ?1 ORDER BY updated_ms DESC, thread_id ASC"
            ))?;
            let rows = stmt.query_map([&peer_str], |r| row_to_chat_thread(&peer_id, &seal, r))?;
            rows.filter_map(readable).collect()
        })
    }

    pub fn chat_thread(&self, peer: &DeviceId, thread_id: &str) -> Result<Option<ChatThreadRecord>> {
        let peer_str = peer.to_string();
        let peer_id = *peer;
        let seal = self.chat_seal();
        self.with(|c| {
            let Some(row) = seal.find(c, &peer_str, thread_id)? else { return Ok(None) };
            c.query_row(
                &format!("{SELECT_CHAT_THREADS} WHERE peer = ?1 AND thread_id = ?2"),
                params![peer_str, row],
                |r| row_to_chat_thread(&peer_id, &seal, r),
            )
            .optional()
        })
    }

    pub fn chat_messages(
        &self,
        peer: &DeviceId,
        thread_id: &str,
        limit: usize,
    ) -> Result<Vec<ChatMessageRecord>> {
        let peer_str = peer.to_string();
        let peer_id = *peer;
        let capped = limit.clamp(1, MAX_CHAT_MESSAGES_PER_THREAD) as i64;
        let seal = self.chat_seal();
        self.with(|c| {
            let Some(row) = seal.find(c, &peer_str, thread_id)? else { return Ok(Vec::new()) };
            let mut stmt = c.prepare_cached(
                "SELECT m.id, sender, text, time_ms, self_sent, p.data
                 FROM chat_messages m LEFT JOIN chat_pictures p ON p.id = m.avatar
                 WHERE peer = ?1 AND thread_id = ?2 AND deleted = 0
                 ORDER BY time_ms DESC, m.id DESC
                 LIMIT ?3",
            )?;
            let rows = stmt.query_map(params![peer_str, row, capped], |r| {
                row_to_chat_message(&peer_id, thread_id, &seal, r)
            })?;
            rows.filter_map(readable).collect()
        })
    }

    pub fn mark_chat_thread_read(&self, peer: &DeviceId, thread_id: &str) -> Result<bool> {
        let peer_str = peer.to_string();
        let seal = self.chat_seal();
        self.with(|c| {
            let Some(row) = seal.find(c, &peer_str, thread_id)? else { return Ok(false) };
            c.execute(
                "UPDATE chat_threads SET unread = 0 WHERE peer = ?1 AND thread_id = ?2 AND unread != 0",
                params![peer_str, row],
            )
            .map(|n| n > 0)
        })
    }

    /// Deletes one message of a chat conversation, by its row ID. The row stays, hidden
    /// and with only a hash of its text ([`deleted_text`]): the next notification repeats
    /// the recent messages, and finding it there keeps it from coming back as a new one.
    pub fn delete_chat_message(&self, peer: &DeviceId, thread_id: &str, id: i64) -> Result<bool> {
        let peer_str = peer.to_string();
        let seal = self.chat_seal();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let Some(thread_id) = seal.find_to_write(&tx, &peer_str, thread_id)? else { return Ok(false) };
            let text: Option<String> = tx
                .query_row(
                    "SELECT text FROM chat_messages
                     WHERE peer = ?1 AND thread_id = ?2 AND id = ?3 AND deleted = 0",
                    params![peer_str, thread_id, id],
                    |r| seal.read_text(r, 0),
                )
                .optional()?;
            let Some(text) = text else { return Ok(false) };
            tx.execute(
                "UPDATE chat_messages SET deleted = 1, avatar = NULL, text = ?2 WHERE id = ?1",
                params![id, seal.deleted(&text)],
            )?;
            // The list showed it if it was the newest.
            let (snippet, sender) = newest_shown(&tx, &seal, &peer_str, &thread_id)?.unwrap_or_default();
            tx.execute(
                "UPDATE chat_threads SET snippet = ?3, last_sender = ?4 WHERE peer = ?1 AND thread_id = ?2",
                params![peer_str, thread_id, seal.text(&snippet)?, seal.optional(sender.as_deref())?],
            )?;
            tx.commit()?;
            Ok(true)
        })
    }

    pub fn delete_chat_thread(&self, peer: &DeviceId, thread_id: &str) -> Result<bool> {
        let peer_str = peer.to_string();
        let seal = self.chat_seal();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let Some(thread_id) = seal.find(&tx, &peer_str, thread_id)? else { return Ok(false) };
            tx.execute(
                "DELETE FROM chat_messages WHERE peer = ?1 AND thread_id = ?2",
                params![peer_str, thread_id],
            )?;
            let removed = tx.execute(
                "DELETE FROM chat_threads WHERE peer = ?1 AND thread_id = ?2",
                params![peer_str, thread_id],
            )? > 0;
            drop_unused_pictures(&tx)?;
            tx.commit()?;
            Ok(removed)
        })
    }

    pub fn clear_chat_threads(&self) -> Result<usize> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let removed = clear_chat_threads_conn(&tx)?;
            tx.commit()?;
            Ok(removed)
        })
    }
}

/// Deletes every conversation collected from other apps' notifications. Returns how many went.
pub(super) fn clear_chat_threads_conn(c: &Connection) -> rusqlite::Result<usize> {
    c.execute("DELETE FROM chat_messages", [])?;
    let removed = c.execute("DELETE FROM chat_threads", [])?;
    c.execute("DELETE FROM chat_pictures", [])?;
    Ok(removed)
}

/// Whether `n` is a conversation that has a thread: a titled
/// `MessagingStyle` notification with at least one message.
pub(crate) fn is_chat_notification(n: &Notification) -> bool {
    n.conversation.as_ref().is_some_and(|c| !c.messages.is_empty() && !c.title.trim().is_empty())
}

/// Records one `MessagingStyle` notification in its thread (new messages and
/// the thread's row) inside the caller's transaction `tx`, without pruning.
/// Returns the thread, or `None` for a notification that isn't a conversation.
fn upsert_chat_notification_tx(
    tx: &Connection,
    seal: &ChatSeal<'_>,
    peer_str: &str,
    n: &Notification,
    app_icon: Option<&[u8]>,
    is_snapshot: bool,
) -> rusqlite::Result<Option<ChatRow>> {
    let Some(conv) = &n.conversation else {
        return Ok(None);
    };
    if conv.messages.is_empty() || conv.title.trim().is_empty() {
        return Ok(None);
    };
    let ChatPlace { thread, title, ordinal } = place_chat(tx, seal, peer_str, n, conv)?;
    let thread_id = &thread.row;
    let reply_action_id = n.actions.iter().find(|a| a.reply).map(|a| a.id.clone());
    let Some(latest) = conv.messages.last() else {
        return Ok(None);
    };
    // Nothing was written later than about now: a clock that ran ahead, or an app's wrong time,
    // would keep the chat on top with its old text until that date came.
    let now_ms = crate::now_unix().saturating_mul(1000);
    let latest_ms = now_ms + CLOCKS_APART_MS;
    pull_back_from_the_future(tx, peer_str, thread_id, now_ms, latest_ms)?;
    let sensible = |time: i64| if time > latest_ms { corrected(now_ms) } else { time };
    let updated_ms =
        conv.messages.iter().map(|m| m.time).chain([n.when]).map(sensible).max().unwrap_or(now_ms);
    let icon_bytes = app_icon.or(n.icon.as_deref());

    let existing: Vec<((String, String, bool), bool, i64)> = {
        let mut stmt = tx.prepare_cached(
            "SELECT IFNULL(sender, ''), text, self_sent, deleted, time_ms
             FROM (
                 SELECT id, sender, text, time_ms, self_sent, deleted
                 FROM chat_messages
                 WHERE peer = ?1 AND thread_id = ?2
                 ORDER BY time_ms DESC, id DESC
                 LIMIT 50
             )
             ORDER BY time_ms ASC, id ASC",
        )?;
        stmt.query_map(params![peer_str, thread_id], |r| {
            let message = (seal.read_text(r, 0)?, seal.read_text(r, 1)?, r.get::<_, i64>(2)? != 0);
            Ok((message, r.get::<_, i64>(3)? != 0, r.get(4)?))
        })?
        .filter_map(readable)
        .collect::<rusqlite::Result<Vec<_>>>()?
    };

    let incoming_keys: Vec<(String, String, bool)> = conv
        .messages
        .iter()
        .map(|m| (m.sender.clone().unwrap_or_default(), m.text.clone(), m.self_sent))
        .collect();

    let is_same = |(kept, deleted, _): &((String, String, bool), bool, i64), new: &(String, String, bool)| {
        if *deleted {
            kept.0 == new.0 && kept.2 == new.2 && kept.1 == seal.deleted(&new.1)
        } else {
            kept == new
        }
    };
    // Someone can write the same again, so a message that's here already has about its time
    // too. Not every app gives a time that says so.
    let still_showing = tx
        .prepare_cached("SELECT active FROM chat_threads WHERE peer = ?1 AND thread_id = ?2")?
        .query_row(params![peer_str, thread_id], |r| r.get::<_, i64>(0))
        .optional()?
        .is_some_and(|active| active != 0);
    let timed = match incoming_keys.as_slice() {
        // The one message that's showing, put up again: a reminder, or an app that stamps it anew.
        [only] => !(still_showing && existing.last().is_some_and(|kept| is_same(kept, only))),
        // All stamped as the notification was made.
        _ => {
            let times = || conv.messages.iter().map(|m| m.time);
            times().max().zip(times().min()).is_some_and(|(last, first)| last.saturating_sub(first) >= 1000)
        }
    };
    let same_time = |kept: i64, new: &NotificationChatMessage| {
        let apart = if new.self_sent { OWN_STAMPS_APART_MS } else { STAMPS_APART_MS };
        !timed || new.time > latest_ms || is_corrected(kept) || kept.abs_diff(new.time) <= apart
    };
    let mut matched_prefix = 0usize;
    for p in (1..=incoming_keys.len().min(existing.len())).rev() {
        let prefix = || incoming_keys[..p].iter().zip(&conv.messages);
        let here = |w: &[((String, String, bool), bool, i64)]| {
            w.iter().zip(prefix()).all(|(kept, (new, msg))| is_same(kept, new) && same_time(kept.2, msg))
        };
        if existing.windows(p).any(here) {
            matched_prefix = p;
            break;
        }
    }

    let mut new_incoming_count = 0i64;
    for (msg, incoming) in conv.messages.iter().zip(&incoming_keys).skip(matched_prefix) {
        // Its time says nothing about whether it's here already.
        if msg.time > latest_ms && existing.iter().any(|kept| is_same(kept, incoming)) {
            continue;
        }
        let time = sensible(msg.time);
        // The same time, or for the user's own about the same.
        let about = if msg.self_sent { 5000 } else { 0 };
        let deleted = seal.deleted(&msg.text);
        let exists = tx
            .prepare_cached(
                "SELECT IFNULL(sender, ''), text FROM chat_messages
                 WHERE peer = ?1 AND thread_id = ?2 AND self_sent = ?3
                   AND time_ms BETWEEN ?4 - ?5 AND ?4 + ?5",
            )?
            .query_map(params![peer_str, thread_id, i64::from(msg.self_sent), time, about], |r| {
                Ok((seal.read_text(r, 0)?, seal.read_text(r, 1)?))
            })?
            .filter_map(readable)
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|(sender, text)| {
                *sender == msg.sender.as_deref().unwrap_or_default()
                    && (*text == msg.text || *text == deleted)
            });
        if !exists {
            let picture = msg.avatar.as_deref().map(picture_id);
            if let (Some(id), Some(data)) = (&picture, &msg.avatar) {
                seal.keep_picture(tx, id.as_slice(), data)?;
            }
            tx.execute(
                "INSERT INTO chat_messages (peer, thread_id, sender, text, time_ms, self_sent, avatar)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    peer_str,
                    thread_id,
                    seal.optional(msg.sender.as_deref())?,
                    seal.text(&msg.text)?,
                    time,
                    i64::from(msg.self_sent),
                    picture.as_ref().map(|id| id.as_slice()),
                ],
            )?;
            if !msg.self_sent {
                new_incoming_count += 1;
            }
        }
    }

    // What the list shows: the notification's latest message, or, when that was deleted
    // here, the newest one left.
    let latest_deleted: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM chat_messages
             WHERE peer = ?1 AND thread_id = ?2 AND deleted = 1 AND text = ?3)",
        params![peer_str, thread_id, seal.deleted(&latest.text)],
        |r| r.get(0),
    )?;
    // Rare enough to open the chat's other messages for: is it there undeleted too?
    let latest_deleted = latest_deleted
        && !tx
            .prepare_cached(
                "SELECT text FROM chat_messages WHERE peer = ?1 AND thread_id = ?2 AND deleted = 0",
            )?
            .query_map(params![peer_str, thread_id], |r| seal.read_text(r, 0))?
            .filter_map(readable)
            .collect::<rusqlite::Result<Vec<_>>>()?
            .contains(&latest.text);
    let (snippet, last_sender) = if latest_deleted {
        newest_shown(tx, seal, peer_str, thread_id)?.unwrap_or_default()
    } else {
        (latest.text.clone(), latest.sender.clone().filter(|_| !latest.self_sent))
    };

    let snapshot_unread = new_incoming_count.min(conv.messages.len() as i64);
    let initial_unread = if is_snapshot { snapshot_unread } else { new_incoming_count };
    tx.execute(
        "INSERT INTO chat_threads (
            peer, thread_id, app, app_name, notification_key, reply_action_id,
            title, is_group, snippet, last_sender, updated_ms, unread, active, avatar, app_icon,
            conversation_id, ordinal, sealed_id
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 1, ?13, ?14, ?18, ?19, ?20)
         ON CONFLICT(peer, thread_id) DO UPDATE SET
            app = excluded.app,
            app_name = excluded.app_name,
            -- One that isn't showing any more can't take a reply, however new it was.
            notification_key = CASE WHEN chat_threads.active = 0
                    OR excluded.updated_ms >= chat_threads.updated_ms
                THEN excluded.notification_key ELSE chat_threads.notification_key END,
            reply_action_id = CASE WHEN chat_threads.active = 0
                    OR excluded.updated_ms >= chat_threads.updated_ms
                THEN excluded.reply_action_id ELSE chat_threads.reply_action_id END,
            conversation_id = COALESCE(excluded.conversation_id, chat_threads.conversation_id),
            sealed_id = excluded.sealed_id,
            title = CASE WHEN excluded.updated_ms >= chat_threads.updated_ms
                THEN excluded.title ELSE chat_threads.title END,
            ordinal = CASE WHEN excluded.updated_ms >= chat_threads.updated_ms
                THEN excluded.ordinal ELSE chat_threads.ordinal END,
            is_group = excluded.is_group,
            -- An older notification (a replay after reconnecting) doesn't
            -- replace what the newest one said.
            snippet = CASE WHEN excluded.updated_ms >= chat_threads.updated_ms
                THEN excluded.snippet ELSE chat_threads.snippet END,
            last_sender = CASE WHEN excluded.updated_ms >= chat_threads.updated_ms
                THEN excluded.last_sender ELSE chat_threads.last_sender END,
            updated_ms = MAX(chat_threads.updated_ms, excluded.updated_ms),
            unread = CASE
                WHEN ?15 != 0 THEN CASE
                    WHEN ?16 > 0 THEN ?16
                    ELSE chat_threads.unread
                END
                ELSE chat_threads.unread + ?17
            END,
            active = 1,
            avatar = COALESCE(excluded.avatar, chat_threads.avatar),
            app_icon = COALESCE(excluded.app_icon, chat_threads.app_icon)",
        params![
            peer_str,
            thread_id,
            n.app,
            n.app_name,
            seal.text(&n.key)?,
            reply_action_id,
            seal.text(&title)?,
            i64::from(conv.group),
            seal.text(&snippet)?,
            seal.optional(last_sender.as_deref())?,
            updated_ms,
            initial_unread,
            seal.picture(conv.avatar.as_deref())?,
            icon_bytes,
            i64::from(is_snapshot),
            snapshot_unread,
            new_incoming_count,
            seal.optional(conv.id.as_deref())?,
            ordinal,
            seal.sealed_id(&thread)?,
        ],
    )?;
    // The notification may have shown another chat until now: a reply there would
    // go to this one.
    for other in seal.with_key(tx, peer_str, &n.key, true)? {
        if other.row != thread.row {
            tx.execute(
                "UPDATE chat_threads SET active = 0 WHERE peer = ?1 AND thread_id = ?2",
                params![peer_str, other.row],
            )?;
        }
    }
    Ok(Some(thread))
}

/// How far a phone's clock may run ahead of this device's before a message's time is taken as wrong.
const CLOCKS_APART_MS: i64 = 60_000;

/// How far apart an app may stamp one message in two notifications.
const STAMPS_APART_MS: u64 = 60_000;
/// The same for the user's own: a reply from here has this device's time, and the phone's clock
/// may be another one.
const OWN_STAMPS_APART_MS: u64 = 600_000;

/// A time given here for a wrong one. It ends in a millisecond that tells it from an app's own
/// ([`is_corrected`]): the same message can come again with a time that's no longer ahead.
fn corrected(about_ms: i64) -> i64 {
    about_ms - about_ms.rem_euclid(1000) + 999
}

fn is_corrected(time_ms: i64) -> bool {
    time_ms.rem_euclid(1000) == 999
}

/// Messages kept from before with a time still to come (later than `latest_ms`) are from about
/// `now_ms`, and so is their thread, so that what comes now is the newest.
fn pull_back_from_the_future(
    tx: &Connection,
    peer_str: &str,
    thread_id: &str,
    now_ms: i64,
    latest_ms: i64,
) -> rusqlite::Result<()> {
    let about_now = corrected(now_ms - CLOCKS_APART_MS);
    for sql in [
        "UPDATE chat_messages SET time_ms = ?3 WHERE peer = ?1 AND thread_id = ?2 AND time_ms > ?4",
        "UPDATE chat_threads SET updated_ms = ?3 WHERE peer = ?1 AND thread_id = ?2 AND updated_ms > ?4",
    ] {
        tx.prepare_cached(sql)?.execute(params![peer_str, thread_id, about_now, latest_ms])?;
    }
    Ok(())
}

/// The newest message of a thread that's shown, as the list of chats has it: its text,
/// and its sender unless that's the user.
fn newest_shown(
    c: &Connection,
    seal: &ChatSeal<'_>,
    peer_str: &str,
    thread_id: &str,
) -> rusqlite::Result<Option<(String, Option<String>)>> {
    c.query_row(
        "SELECT text, sender, self_sent FROM chat_messages
         WHERE peer = ?1 AND thread_id = ?2 AND deleted = 0
         ORDER BY time_ms DESC, id DESC LIMIT 1",
        params![peer_str, thread_id],
        |r| {
            let (text, sender) = (seal.read_text(r, 0)?, seal.read_optional(r, 1)?);
            Ok(if r.get::<_, i64>(2)? != 0 { (format!("You: {text}"), None) } else { (text, sender) })
        },
    )
    .optional()
}

/// Which thread a conversation belongs in, and what it's called there.
struct ChatPlace {
    thread: ChatRow,
    title: String,
    ordinal: i64,
}

/// A thread as [`place_chat`] compares it.
struct KnownChat {
    thread: ChatRow,
    title: String,
    group: bool,
    key: String,
    active: bool,
    conversation_id: Option<String>,
    ordinal: i64,
}

/// `app`'s chats on a phone, the newest first.
fn known_chats(
    c: &Connection,
    seal: &ChatSeal<'_>,
    peer_str: &str,
    app: &str,
) -> rusqlite::Result<Vec<KnownChat>> {
    let mut stmt = c.prepare_cached(
        "SELECT thread_id, title, is_group, notification_key, active, conversation_id, ordinal, sealed_id
         FROM chat_threads WHERE peer = ?1 AND app = ?2
         ORDER BY updated_ms DESC, thread_id ASC",
    )?;
    stmt.query_map(params![peer_str, app], |r| {
        Ok(KnownChat {
            thread: seal.read_row(r, 0, 7)?,
            title: seal.read_text(r, 1)?,
            group: r.get::<_, i64>(2)? != 0,
            key: seal.read_text(r, 3)?,
            active: r.get::<_, i64>(4)? != 0,
            conversation_id: seal.read_optional(r, 5)?,
            ordinal: r.get(6)?,
        })
    })?
    .filter_map(readable)
    .collect()
}

/// What stays the same in a notification's key while an app posts to one chat: the
/// Android user, and the app's own number and tag for it. Empty user for a key that
/// isn't Android's `user|package|id|tag|uid`, which is compared whole.
fn key_source<'a>(app: &str, key: &'a str) -> (&'a str, &'a str) {
    let parts = key.split_once('|').and_then(|(user, rest)| {
        let own = rest.strip_prefix(app)?.strip_prefix('|')?;
        let (own, uid) = own.rsplit_once('|')?;
        let is_number = |s: &str| s.parse::<i64>().is_ok();
        (is_number(user) && is_number(uid)).then_some((user, own))
    });
    parts.unwrap_or(("", key))
}

/// A group without a name goes by who wrote in it, up to three of them.
fn chat_title(conv: &NotificationConversation) -> String {
    if !conv.unnamed {
        return conv.title.trim().to_owned();
    }
    let mut names: Vec<&str> = Vec::new();
    for name in conv.messages.iter().filter_map(|m| m.sender.as_deref()).map(str::trim) {
        if !name.is_empty() && !names.contains(&name) && names.len() < 3 {
            names.push(name);
        }
    }
    if names.is_empty() { conv.title.trim().to_owned() } else { names.join(", ") }
}

/// Finds the thread of the conversation `n` shows, or a place for a new one.
///
/// A name isn't enough: two contacts, a contact and a group, or the same app under
/// two Android users can share it, and a reply goes to whatever notification its
/// thread holds. The phone's ID for the chat decides when it sent one. Without it,
/// chats of one name are the same while their notifications come from the same place,
/// and a new place only continues a chat whose own notification is gone.
fn place_chat(
    tx: &Connection,
    seal: &ChatSeal<'_>,
    peer_str: &str,
    n: &Notification,
    conv: &NotificationConversation,
) -> rusqlite::Result<ChatPlace> {
    let known = known_chats(tx, seal, peer_str, &n.app)?;
    let title = chat_title(conv);
    let name = title.to_lowercase();
    let same_name = |k: &KnownChat| k.title.to_lowercase() == name;
    let source = key_source(&n.app, &n.key);
    let same_source = |k: &KnownChat| key_source(&n.app, &k.key) == source;
    // Threads this could be, going by the notification alone.
    let could_be = |k: &KnownChat| {
        k.group == conv.group
            && (conv.id.is_none() || k.conversation_id.is_none())
            && key_source(&n.app, &k.key).0 == source.0
    };
    let by_id = conv.id.as_ref().and_then(|id| known.iter().find(|k| k.conversation_id.as_ref() == Some(id)));
    let found = by_id
        // An unnamed group's name changes with who writes in it.
        .or_else(|| known.iter().find(|k| could_be(k) && same_source(k) && (conv.unnamed || same_name(k))))
        .or_else(|| known.iter().find(|k| could_be(k) && same_name(k) && !k.active));

    let ordinal = match found {
        Some(k) if same_name(k) => k.ordinal,
        // New, or renamed: the first number its name leaves free.
        _ => {
            let own = found.map(|k| &k.thread);
            let taken: Vec<i64> =
                known.iter().filter(|k| Some(&k.thread) != own && same_name(k)).map(|k| k.ordinal).collect();
            (1..).find(|n| !taken.contains(n)).unwrap_or(1)
        }
    };
    let thread = match found {
        // One from before is sealed now, before anything new goes in.
        Some(k) => match seal.find_to_write(tx, peer_str, &k.thread.id)? {
            Some(row) => ChatRow { row, id: k.thread.id.clone() },
            None => k.thread.clone(),
        },
        None => {
            let base = chat_thread_id(&n.app, &title);
            let is_free = |id: &String| known.iter().all(|k| &k.thread.id != id);
            let id = std::iter::once(base.clone())
                .chain((2..=known.len() + 1).map(|n| format!("{base} ({n})")))
                .find(is_free)
                .unwrap_or(base);
            seal.new_row(id)
        }
    };
    Ok(ChatPlace { thread, title, ordinal })
}

fn prune_chat_messages_conn(c: &Connection, peer_str: &str, thread_id: &str) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM chat_messages
         WHERE peer = ?1 AND thread_id = ?2
           AND id NOT IN (
               SELECT id FROM chat_messages
               WHERE peer = ?1 AND thread_id = ?2
               ORDER BY time_ms DESC, id DESC
               LIMIT ?3
           )",
        params![peer_str, thread_id, MAX_CHAT_MESSAGES_PER_THREAD as i64],
    )?;
    Ok(())
}

fn prune_chat_conn(c: &Connection, peer_str: &str, thread_id: &str) -> rusqlite::Result<()> {
    prune_chat_messages_conn(c, peer_str, thread_id)?;
    prune_chat_threads_conn(c, peer_str)
}

/// Drops `peer_str`'s threads that are too old or past the per-device limit,
/// and any messages left without a thread.
fn prune_chat_threads_conn(c: &Connection, peer_str: &str) -> rusqlite::Result<()> {
    let max_updated: Option<i64> = c
        .query_row("SELECT MAX(updated_ms) FROM chat_threads WHERE peer = ?1", [peer_str], |r| r.get(0))
        .optional()?
        .flatten();
    if let Some(latest_ms) = max_updated {
        let retention_ms = CHAT_RETENTION_SECS * 1000;
        // Never later than now: one message stamped in the future (a phone
        // whose clock is wrong) would otherwise age out every other thread.
        let now_ms = crate::now_unix().saturating_mul(1000);
        let latest_ms = latest_ms.min(now_ms);
        if latest_ms > retention_ms {
            let cutoff_ms = latest_ms - retention_ms;
            c.execute(
                "DELETE FROM chat_threads WHERE peer = ?1 AND updated_ms < ?2",
                params![peer_str, cutoff_ms],
            )?;
        }
    }
    c.execute(
        "DELETE FROM chat_threads
         WHERE peer = ?1
           AND thread_id NOT IN (
               SELECT thread_id FROM chat_threads
               WHERE peer = ?1
               ORDER BY updated_ms DESC, thread_id ASC
               LIMIT ?2
           )",
        params![peer_str, MAX_CHAT_THREADS_PER_PEER as i64],
    )?;
    c.execute(
        "DELETE FROM chat_messages
         WHERE peer = ?1
           AND thread_id NOT IN (
               SELECT thread_id FROM chat_threads WHERE peer = ?1
           )",
        [peer_str],
    )?;
    Ok(())
}
