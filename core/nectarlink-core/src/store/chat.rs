// SPDX-License-Identifier: MPL-2.0

use nectarlink_protocol::messages::{NotificationConversation, NotifyActionChat};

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
                    "SELECT id, text FROM chat_messages WHERE deleted = 1 AND text NOT GLOB 'deleted:*'",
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

    fn chat_key(&self) -> [u8; 32] {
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
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let thread =
                upsert_chat_notification_tx(&tx, &self.chat_key(), &peer_str, n, app_icon, is_snapshot)?;
            if let Some(thread_id) = &thread {
                prune_chat_conn(&tx, &peer_str, thread_id)?;
            }
            tx.commit()?;
            Ok(thread)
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
        let key = self.chat_key();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let mut last_changed = None;
            if whole {
                let showing: Vec<(String, String)> = tx
                    .prepare_cached(
                        "SELECT thread_id, notification_key FROM chat_threads
                         WHERE peer = ?1 AND active = 1",
                    )?
                    .query_map([&peer_str], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?;
                for (thread_id, key) in showing {
                    if items.iter().any(|(n, _)| n.key == key && is_chat_notification(n)) {
                        continue;
                    }
                    tx.execute(
                        "UPDATE chat_threads SET active = 0 WHERE peer = ?1 AND thread_id = ?2",
                        params![peer_str, thread_id],
                    )?;
                    last_changed = Some(thread_id);
                }
            }
            let mut touched: Vec<String> = Vec::new();
            for (n, icon) in items {
                if let Some(thread_id) =
                    upsert_chat_notification_tx(&tx, &key, &peer_str, n, icon.as_deref(), true)?
                {
                    if !touched.contains(&thread_id) {
                        touched.push(thread_id.clone());
                    }
                    last_changed = Some(thread_id);
                }
            }
            for thread_id in &touched {
                prune_chat_messages_conn(&tx, &peer_str, thread_id)?;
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
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let exists_thread: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM chat_threads WHERE peer = ?1 AND thread_id = ?2",
                    params![peer_str, thread_id],
                    |r| r.get(0),
                )
                .optional()?;
            if exists_thread.is_none() {
                return Ok(false);
            }
            let dup: Option<i64> = tx
                .query_row(
                    "SELECT id FROM chat_messages
                     WHERE peer = ?1 AND thread_id = ?2 AND self_sent = 1
                       AND text = ?3 AND ABS(time_ms - ?4) <= 2000
                     LIMIT 1",
                    params![peer_str, thread_id, trimmed, time_ms],
                    |r| r.get(0),
                )
                .optional()?;
            if dup.is_none() {
                tx.execute(
                    "INSERT INTO chat_messages (peer, thread_id, sender, text, time_ms, self_sent, avatar)
                     VALUES (?1, ?2, NULL, ?3, ?4, 1, NULL)",
                    params![peer_str, thread_id, trimmed, time_ms],
                )?;
            }
            let snippet = format!("You: {trimmed}");
            tx.execute(
                "UPDATE chat_threads
                 SET snippet = ?3,
                     last_sender = NULL,
                     updated_ms = MAX(updated_ms, ?4),
                     unread = 0
                 WHERE peer = ?1 AND thread_id = ?2",
                params![peer_str, thread_id, snippet, time_ms],
            )?;
            prune_chat_messages_conn(&tx, &peer_str, thread_id)?;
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
        let thread_id: Option<String> = self.with(|c| {
            c.query_row(
                "SELECT thread_id FROM chat_threads
                 WHERE peer = ?1 AND notification_key = ?2
                 ORDER BY active DESC, updated_ms DESC LIMIT 1",
                params![peer_str, notification_key],
                |r| r.get(0),
            )
            .optional()
        })?;
        let Some(tid) = thread_id else {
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
        self.with(|c| {
            let thread_id: Option<String> = c
                .query_row(
                    "SELECT thread_id FROM chat_threads
                     WHERE peer = ?1 AND notification_key = ?2 AND active = 1
                     ORDER BY updated_ms DESC LIMIT 1",
                    params![peer_str, notification_key],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(ref tid) = thread_id {
                c.execute(
                    "UPDATE chat_threads SET active = 0, unread = 0
                     WHERE peer = ?1 AND thread_id = ?2",
                    params![peer_str, tid],
                )?;
            }
            Ok(thread_id)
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
        self.with(|c| {
            c.query_row(
                "UPDATE chat_threads SET active = 0
                 WHERE peer = ?1 AND notification_key = ?2 AND active = 1
                 RETURNING thread_id",
                params![peer_str, notification_key],
                |r| r.get(0),
            )
            .optional()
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
        self.with(|c| {
            c.query_row(
                "SELECT notification_key, reply_action_id, conversation_id, title, is_group
                 FROM chat_threads
                 WHERE peer = ?1 AND thread_id = ?2 AND active = 1
                   AND reply_action_id IS NOT NULL AND notification_key <> ''",
                params![peer_str, thread_id],
                |r| {
                    Ok(ChatReplyTarget {
                        key: r.get(0)?,
                        action: r.get(1)?,
                        chat: NotifyActionChat {
                            id: r.get(2)?,
                            title: r.get(3)?,
                            group: r.get::<_, i64>(4)? != 0,
                        },
                    })
                },
            )
            .optional()
        })
    }

    pub fn chat_threads(&self, peer: &DeviceId) -> Result<Vec<ChatThreadRecord>> {
        let peer_str = peer.to_string();
        let peer_id = *peer;
        self.with(|c| {
            let mut stmt = c.prepare_cached(&format!(
                "{SELECT_CHAT_THREADS} WHERE peer = ?1 ORDER BY updated_ms DESC, thread_id ASC"
            ))?;
            stmt.query_map([&peer_str], |r| row_to_chat_thread(&peer_id, r))?.collect()
        })
    }

    /// [`Self::chat_threads`] without avatars and app icons.
    pub fn chat_threads_without_pictures(&self, peer: &DeviceId) -> Result<Vec<ChatThreadRecord>> {
        let peer_str = peer.to_string();
        let peer_id = *peer;
        self.with(|c| {
            let mut stmt = c.prepare_cached(&format!(
                "{SELECT_CHAT_THREADS_WITHOUT_PICTURES} WHERE peer = ?1 ORDER BY updated_ms DESC, thread_id ASC"
            ))?;
            stmt.query_map([&peer_str], |r| row_to_chat_thread(&peer_id, r))?.collect()
        })
    }

    pub fn chat_thread(&self, peer: &DeviceId, thread_id: &str) -> Result<Option<ChatThreadRecord>> {
        let peer_str = peer.to_string();
        let peer_id = *peer;
        self.with(|c| {
            c.query_row(
                &format!("{SELECT_CHAT_THREADS} WHERE peer = ?1 AND thread_id = ?2"),
                params![peer_str, thread_id],
                |r| row_to_chat_thread(&peer_id, r),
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
        self.with(|c| {
            let mut stmt = c.prepare_cached(
                "SELECT m.id, thread_id, sender, text, time_ms, self_sent, p.data
                 FROM chat_messages m LEFT JOIN chat_pictures p ON p.id = m.avatar
                 WHERE peer = ?1 AND thread_id = ?2 AND deleted = 0
                 ORDER BY time_ms DESC, m.id DESC
                 LIMIT ?3",
            )?;
            stmt.query_map(params![peer_str, thread_id, capped], |r| row_to_chat_message(&peer_id, r))?
                .collect()
        })
    }

    pub fn mark_chat_thread_read(&self, peer: &DeviceId, thread_id: &str) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            c.execute(
                "UPDATE chat_threads SET unread = 0 WHERE peer = ?1 AND thread_id = ?2 AND unread != 0",
                params![peer_str, thread_id],
            )
            .map(|n| n > 0)
        })
    }

    /// Deletes one message of a chat conversation, by its row ID. The row stays, hidden
    /// and with only a hash of its text ([`deleted_text`]): the next notification repeats
    /// the recent messages, and finding it there keeps it from coming back as a new one.
    pub fn delete_chat_message(&self, peer: &DeviceId, thread_id: &str, id: i64) -> Result<bool> {
        let peer_str = peer.to_string();
        let key = self.chat_key();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let text: Option<String> = tx
                .query_row(
                    "SELECT text FROM chat_messages
                     WHERE peer = ?1 AND thread_id = ?2 AND id = ?3 AND deleted = 0",
                    params![peer_str, thread_id, id],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(text) = text else { return Ok(false) };
            tx.execute(
                "UPDATE chat_messages SET deleted = 1, avatar = NULL, text = ?2 WHERE id = ?1",
                params![id, deleted_text(&key, &text)],
            )?;
            // The list showed it if it was the newest.
            let (snippet, sender) = newest_shown(&tx, &peer_str, thread_id)?.unwrap_or_default();
            tx.execute(
                "UPDATE chat_threads SET snippet = ?3, last_sender = ?4 WHERE peer = ?1 AND thread_id = ?2",
                params![peer_str, thread_id, snippet, sender],
            )?;
            tx.commit()?;
            Ok(true)
        })
    }

    pub fn delete_chat_thread(&self, peer: &DeviceId, thread_id: &str) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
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
            tx.execute("DELETE FROM chat_messages", [])?;
            let removed = tx.execute("DELETE FROM chat_threads", [])?;
            tx.execute("DELETE FROM chat_pictures", [])?;
            tx.commit()?;
            Ok(removed)
        })
    }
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
    key: &[u8; 32],
    peer_str: &str,
    n: &Notification,
    app_icon: Option<&[u8]>,
    is_snapshot: bool,
) -> rusqlite::Result<Option<String>> {
    let Some(conv) = &n.conversation else {
        return Ok(None);
    };
    if conv.messages.is_empty() || conv.title.trim().is_empty() {
        return Ok(None);
    };
    let ChatPlace { thread_id, title, ordinal } = place_chat(tx, peer_str, n, conv)?;
    let reply_action_id = n.actions.iter().find(|a| a.reply).map(|a| a.id.clone());
    let Some(latest) = conv.messages.last() else {
        return Ok(None);
    };
    let updated_ms = conv.messages.iter().map(|m| m.time).max().unwrap_or(n.when).max(n.when);
    let icon_bytes = app_icon.or(n.icon.as_deref());

    let existing: Vec<((String, String, bool), bool)> = {
        let mut stmt = tx.prepare_cached(
            "SELECT IFNULL(sender, ''), text, self_sent, deleted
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
            let message = (r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)? != 0);
            Ok((message, r.get::<_, i64>(3)? != 0))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };

    let incoming_keys: Vec<(String, String, bool)> = conv
        .messages
        .iter()
        .map(|m| (m.sender.clone().unwrap_or_default(), m.text.clone(), m.self_sent))
        .collect();

    let is_same = |(kept, deleted): &((String, String, bool), bool), new: &(String, String, bool)| {
        if *deleted {
            kept.0 == new.0 && kept.2 == new.2 && kept.1 == deleted_text(key, &new.1)
        } else {
            kept == new
        }
    };
    let mut matched_prefix = 0usize;
    for p in (1..=incoming_keys.len().min(existing.len())).rev() {
        let prefix = &incoming_keys[..p];
        if existing.windows(p).any(|w| w.iter().zip(prefix).all(|(kept, new)| is_same(kept, new))) {
            matched_prefix = p;
            break;
        }
    }

    let mut new_incoming_count = 0i64;
    for msg in conv.messages.iter().skip(matched_prefix) {
        let exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM chat_messages
                 WHERE peer = ?1 AND thread_id = ?2
                   AND IFNULL(sender, '') = IFNULL(?3, '')
                   AND text IN (?4, ?7)
                   AND self_sent = ?5
                   AND (time_ms = ?6 OR (self_sent != 0 AND ABS(time_ms - ?6) <= 5000))
                 LIMIT 1",
                params![
                    peer_str,
                    thread_id,
                    msg.sender,
                    msg.text,
                    i64::from(msg.self_sent),
                    msg.time,
                    deleted_text(key, &msg.text),
                ],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            let picture = msg.avatar.as_deref().map(picture_id);
            if let (Some(id), Some(data)) = (&picture, &msg.avatar) {
                tx.execute(
                    "INSERT OR IGNORE INTO chat_pictures (id, data) VALUES (?1, ?2)",
                    params![id.as_slice(), data],
                )?;
            }
            tx.execute(
                "INSERT INTO chat_messages (peer, thread_id, sender, text, time_ms, self_sent, avatar)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    peer_str,
                    thread_id,
                    msg.sender,
                    msg.text,
                    msg.time,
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
             WHERE peer = ?1 AND thread_id = ?2 AND deleted = 1 AND text = ?3)
           AND NOT EXISTS(SELECT 1 FROM chat_messages
             WHERE peer = ?1 AND thread_id = ?2 AND deleted = 0 AND text = ?4)",
        params![peer_str, thread_id, deleted_text(key, &latest.text), latest.text],
        |r| r.get(0),
    )?;
    let (snippet, last_sender) = if latest_deleted {
        newest_shown(tx, peer_str, &thread_id)?.unwrap_or_default()
    } else {
        (latest.text.clone(), latest.sender.clone().filter(|_| !latest.self_sent))
    };

    let snapshot_unread = new_incoming_count.min(conv.messages.len() as i64);
    let initial_unread = if is_snapshot { snapshot_unread } else { new_incoming_count };
    tx.execute(
        "INSERT INTO chat_threads (
            peer, thread_id, app, app_name, notification_key, reply_action_id,
            title, is_group, snippet, last_sender, updated_ms, unread, active, avatar, app_icon,
            conversation_id, ordinal
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 1, ?13, ?14, ?18, ?19)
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
            n.key,
            reply_action_id,
            title,
            i64::from(conv.group),
            snippet,
            last_sender,
            updated_ms,
            initial_unread,
            conv.avatar,
            icon_bytes,
            i64::from(is_snapshot),
            snapshot_unread,
            new_incoming_count,
            conv.id,
            ordinal,
        ],
    )?;
    // The notification may have shown another chat until now: a reply there would
    // go to this one.
    tx.execute(
        "UPDATE chat_threads SET active = 0
         WHERE peer = ?1 AND notification_key = ?2 AND thread_id <> ?3 AND active = 1",
        params![peer_str, n.key, thread_id],
    )?;
    Ok(Some(thread_id))
}

/// The newest message of a thread that's shown, as the list of chats has it: its text,
/// and its sender unless that's the user.
fn newest_shown(
    c: &Connection,
    peer_str: &str,
    thread_id: &str,
) -> rusqlite::Result<Option<(String, Option<String>)>> {
    c.query_row(
        "SELECT text, sender, self_sent FROM chat_messages
         WHERE peer = ?1 AND thread_id = ?2 AND deleted = 0
         ORDER BY time_ms DESC, id DESC LIMIT 1",
        params![peer_str, thread_id],
        |r| {
            let (text, sender): (String, Option<String>) = (r.get(0)?, r.get(1)?);
            Ok(if r.get::<_, i64>(2)? != 0 { (format!("You: {text}"), None) } else { (text, sender) })
        },
    )
    .optional()
}

/// Which thread a conversation belongs in, and what it's called there.
struct ChatPlace {
    thread_id: String,
    title: String,
    ordinal: i64,
}

/// A thread as [`place_chat`] compares it.
struct KnownChat {
    thread_id: String,
    title: String,
    group: bool,
    key: String,
    active: bool,
    conversation_id: Option<String>,
    ordinal: i64,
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
    peer_str: &str,
    n: &Notification,
    conv: &NotificationConversation,
) -> rusqlite::Result<ChatPlace> {
    let known: Vec<KnownChat> = {
        let mut stmt = tx.prepare_cached(
            "SELECT thread_id, title, is_group, notification_key, active, conversation_id, ordinal
             FROM chat_threads WHERE peer = ?1 AND app = ?2
             ORDER BY updated_ms DESC, thread_id ASC",
        )?;
        stmt.query_map(params![peer_str, n.app], |r| {
            Ok(KnownChat {
                thread_id: r.get(0)?,
                title: r.get(1)?,
                group: r.get::<_, i64>(2)? != 0,
                key: r.get(3)?,
                active: r.get::<_, i64>(4)? != 0,
                conversation_id: r.get(5)?,
                ordinal: r.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?
    };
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
            let own_id = found.map(|k| k.thread_id.as_str());
            let taken: Vec<i64> = known
                .iter()
                .filter(|k| Some(k.thread_id.as_str()) != own_id && same_name(k))
                .map(|k| k.ordinal)
                .collect();
            (1..).find(|n| !taken.contains(n)).unwrap_or(1)
        }
    };
    let thread_id = match found {
        Some(k) => k.thread_id.clone(),
        None => {
            let base = chat_thread_id(&n.app, &title);
            let is_free = |id: &String| known.iter().all(|k| &k.thread_id != id);
            std::iter::once(base.clone())
                .chain((2..=known.len() + 1).map(|n| format!("{base} ({n})")))
                .find(is_free)
                .unwrap_or(base)
        }
    };
    Ok(ChatPlace { thread_id, title, ordinal })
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
