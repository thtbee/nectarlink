// SPDX-License-Identifier: MPL-2.0
//! Chats at rest: what was said, by whom, the chats' names and pictures are sealed with
//! the database's own key, the one the send queue has ([`Store::seal_queue_with`]).
//!
//! What stays plain is what the database itself needs, to sort, count and let go of old
//! chats: times, numbers, whether it's a group, unread or showing, and the app.
//!
//! A chat's ID has its name in it (`chat:com.chat:alex`), so the database knows it by a
//! keyed hash instead, in `thread_id`, and has the ID itself sealed in `sealed_id`.
//! Outside of the store nothing changes: it takes and gives the IDs it always had. The
//! phone's own ID for a chat and a notification's key can have a phone number in them;
//! they're sealed too, and compared once opened. There are 200 chats of a phone at most.
//!
//! Rows from before are sealed in the background, one chat or a few pictures at a time,
//! each in a transaction of its own ([`Store::seal_chats_step`]), and a chat something new
//! comes in for right then. A row is one or the other: `sealed_id` says which, for a chat
//! and its messages together. Cut off anywhere, the next start goes on with what's left.

use rusqlite::types::{Type, Value, ValueRef};

use super::*;
use crate::identity::KeyProtector;

/// How a sealed value starts. Text is kept as text and pictures start otherwise, so
/// what's from before is told apart.
const MARK: &[u8] = b"\0NLS1";
/// How many pictures one step seals.
const PICTURES_PER_STEP: usize = 16;
/// In `meta` while plain text can still be in the write-ahead log.
const CLEANUP: &str = "chat_seal_cleanup";

/// Seals and opens what a chat holds. Without a protector (tests of the rest) everything
/// stays as it is.
pub(super) struct ChatSeal<'a> {
    protector: Option<&'a dyn KeyProtector>,
    /// The device's own, which isn't in the database.
    key: [u8; 32],
}

/// A chat's row: how the database knows it, and its ID everywhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChatRow {
    pub row: String,
    pub id: String,
}

impl Store {
    pub(super) fn chat_seal(&self) -> ChatSeal<'_> {
        ChatSeal { protector: self.queue_seal.0.get().map(|p| &**p), key: self.chat_key() }
    }

    /// Seals a little of what earlier versions left plain in the chats. Returns whether
    /// there's more to do. Takes the database for some milliseconds; the last step, which
    /// writes it anew without what was plain, for up to a second.
    pub fn seal_chats_step(&self) -> Result<bool> {
        let seal = self.chat_seal();
        if seal.protector.is_none() {
            return Ok(false);
        }
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let plain: Option<(String, String)> = tx
                .query_row(
                    "SELECT peer, thread_id FROM chat_threads WHERE sealed_id IS NULL LIMIT 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let sealed = match plain {
                Some((peer, id)) => {
                    seal.seal_chat(&tx, &peer, &id)?;
                    1
                }
                None => seal.seal_pictures(&tx)?,
            };
            if sealed > 0 {
                tx.commit()?;
                return Ok(true);
            }
            let left: Option<i64> =
                tx.query_row("SELECT 1 FROM meta WHERE key = ?1", [CLEANUP], |r| r.get(0)).optional()?;
            if left.is_some() {
                // Messages without a chat show nowhere.
                tx.execute(
                    "DELETE FROM chat_messages WHERE NOT EXISTS (SELECT 1 FROM chat_threads t
                         WHERE t.peer = chat_messages.peer AND t.thread_id = chat_messages.thread_id)",
                    [],
                )?;
                tx.commit()?;
                // `secure_delete` overwrote the old rows, but pages that were split or moved
                // can have a copy, and so has the log. Once, so it may take a moment.
                c.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
                c.execute("DELETE FROM meta WHERE key = ?1", [CLEANUP])?;
            }
            Ok(false)
        })
    }

    /// How many chats and pictures are still plain.
    #[cfg(test)]
    pub(super) fn plain_chats(&self) -> (i64, i64) {
        self.with(|c| {
            Ok((
                c.query_row("SELECT COUNT(*) FROM chat_threads WHERE sealed_id IS NULL", [], |r| r.get(0))?,
                c.query_row(
                    "SELECT COUNT(*) FROM chat_pictures WHERE substr(data, 1, ?1) IS NOT ?2",
                    params![MARK.len() as i64, MARK],
                    |r| r.get(0),
                )?,
            ))
        })
        .unwrap()
    }
}

impl ChatSeal<'_> {
    /// How the database knows the chat `id`.
    fn hashed(&self, id: &str) -> String {
        let mut hasher = blake3::Hasher::new_keyed(&self.key);
        hasher.update(b"nectarlink chat thread id v1\0");
        hasher.update(id.as_bytes());
        // Half of it: 128 bits, in every row and the index over them.
        format!("t:{}", &hasher.finalize().to_hex()[..32])
    }

    /// The row a new chat gets.
    pub fn new_row(&self, id: String) -> ChatRow {
        let row = if self.protector.is_some() { self.hashed(&id) } else { id.clone() };
        ChatRow { row, id }
    }

    /// What a chat's row has in `sealed_id`: nothing when chats aren't sealed.
    pub fn sealed_id(&self, chat: &ChatRow) -> rusqlite::Result<Value> {
        self.optional(self.protector.is_some().then_some(chat.id.as_str()))
    }

    /// What's left of the message `text` once it's deleted.
    pub fn deleted(&self, text: &str) -> String {
        super::chat::deleted_text(&self.key, text)
    }

    /// How the database knows the chat `id`, sealed or not yet. `None`: there's none.
    pub fn find(&self, c: &Connection, peer: &str, id: &str) -> rusqlite::Result<Option<String>> {
        c.prepare_cached(
            "SELECT thread_id FROM chat_threads WHERE peer = ?1 AND thread_id IN (?2, ?3) LIMIT 1",
        )?
        .query_row(params![peer, self.hashed(id), id], |r| r.get(0))
        .optional()
    }

    /// [`Self::find`], for writing to it: one from before is sealed first, so a chat is
    /// never half of each.
    pub fn find_to_write(&self, c: &Connection, peer: &str, id: &str) -> rusqlite::Result<Option<String>> {
        match self.find(c, peer, id)? {
            Some(row) if row == id && self.protector.is_some() => self.seal_chat(c, peer, id).map(Some),
            found => Ok(found),
        }
    }

    /// Seals the chat `id` from before with all its messages, inside the caller's
    /// transaction. Returns its row.
    fn seal_chat(&self, c: &Connection, peer: &str, id: &str) -> rusqlite::Result<String> {
        let row = self.hashed(id);
        type Plain = (String, String, Option<String>, String, Option<String>, Option<Vec<u8>>);
        let (title, snippet, sender, key, conversation, avatar): Plain = c.query_row(
            "SELECT title, snippet, last_sender, notification_key, conversation_id, avatar
             FROM chat_threads WHERE peer = ?1 AND thread_id = ?2",
            params![peer, id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )?;
        c.execute(
            "UPDATE chat_threads SET thread_id = ?3, sealed_id = ?4, title = ?5, snippet = ?6,
                 last_sender = ?7, notification_key = ?8, conversation_id = ?9, avatar = ?10
             WHERE peer = ?1 AND thread_id = ?2",
            params![
                peer,
                id,
                row,
                self.text(id)?,
                self.text(&title)?,
                self.text(&snippet)?,
                self.optional(sender.as_deref())?,
                self.text(&key)?,
                self.optional(conversation.as_deref())?,
                self.picture(avatar.as_deref())?,
            ],
        )?;
        let messages: Vec<(i64, Option<String>, String, bool)> = c
            .prepare_cached(
                "SELECT id, sender, text, deleted FROM chat_messages WHERE peer = ?1 AND thread_id = ?2",
            )?
            .query_map(params![peer, id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut update = c.prepare_cached(
            "UPDATE chat_messages SET thread_id = ?2, sender = ?3, text = ?4 WHERE id = ?1",
        )?;
        for (message, sender, text, deleted) in messages {
            // What's left of a deleted one is a hash already, and looked for as it is.
            let text = if deleted { Value::Text(text) } else { self.text(&text)? };
            update.execute(params![message, row, self.optional(sender.as_deref())?, text])?;
        }
        self.clean_up_later(c)?;
        Ok(row)
    }

    fn seal_pictures(&self, c: &Connection) -> rusqlite::Result<usize> {
        let plain: Vec<(Vec<u8>, Vec<u8>)> = c
            .prepare_cached(
                "SELECT id, data FROM chat_pictures WHERE substr(data, 1, ?1) IS NOT ?2 LIMIT ?3",
            )?
            .query_map(params![MARK.len() as i64, MARK, PICTURES_PER_STEP as i64], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        for (id, data) in &plain {
            c.execute("UPDATE chat_pictures SET data = ?2 WHERE id = ?1", params![id, self.bytes(data)?])?;
        }
        if !plain.is_empty() {
            self.clean_up_later(c)?;
        }
        Ok(plain.len())
    }

    /// Something plain was just overwritten: the last step cleans up after it.
    fn clean_up_later(&self, c: &Connection) -> rusqlite::Result<()> {
        c.execute("INSERT OR REPLACE INTO meta (key, value) VALUES (?1, '1')", [CLEANUP]).map(drop)
    }

    fn bytes(&self, plain: &[u8]) -> rusqlite::Result<Vec<u8>> {
        let Some(protector) = self.protector else { return Ok(plain.to_vec()) };
        let sealed =
            protector.protect(plain).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        Ok([MARK, &sealed].concat())
    }

    /// `text` as it's kept.
    pub fn text(&self, text: &str) -> rusqlite::Result<Value> {
        Ok(if self.protector.is_some() {
            Value::Blob(self.bytes(text.as_bytes())?)
        } else {
            Value::Text(text.to_owned())
        })
    }

    pub fn optional(&self, text: Option<&str>) -> rusqlite::Result<Value> {
        text.map_or(Ok(Value::Null), |text| self.text(text))
    }

    /// A picture as it's kept.
    pub fn picture(&self, picture: Option<&[u8]>) -> rusqlite::Result<Value> {
        picture.map_or(Ok(Value::Null), |picture| self.bytes(picture).map(Value::Blob))
    }

    /// The bytes of the value in column `at`, opened. `None` for NULL.
    fn read(&self, row: &rusqlite::Row<'_>, at: usize) -> rusqlite::Result<Option<Vec<u8>>> {
        let kept = match row.get_ref(at)? {
            ValueRef::Null => return Ok(None),
            // What's sealed is never text, whatever a text starts with.
            ValueRef::Text(text) => return Ok(Some(text.to_vec())),
            ValueRef::Blob(bytes) => bytes,
            other => {
                return Err(rusqlite::Error::InvalidColumnType(at, "chat".into(), other.data_type()));
            }
        };
        let Some(sealed) = kept.strip_prefix(MARK) else { return Ok(Some(kept.to_vec())) };
        let opened = match self.protector {
            Some(protector) => protector.unprotect(sealed),
            None => Err(std::io::Error::other("no key")),
        };
        opened.map(Some).map_err(|e| unopened(at, e))
    }

    pub fn read_optional(&self, row: &rusqlite::Row<'_>, at: usize) -> rusqlite::Result<Option<String>> {
        self.read(row, at)?.map(|bytes| String::from_utf8(bytes).map_err(|e| unopened(at, e))).transpose()
    }

    pub fn read_text(&self, row: &rusqlite::Row<'_>, at: usize) -> rusqlite::Result<String> {
        Ok(self.read_optional(row, at)?.unwrap_or_default())
    }

    /// A picture, or none when it can't be opened: what was said still shows without it.
    pub fn read_picture(&self, row: &rusqlite::Row<'_>, at: usize) -> rusqlite::Result<Option<Vec<u8>>> {
        match self.read(row, at) {
            Err(rusqlite::Error::FromSqlConversionFailure(..)) => Ok(None),
            picture => picture,
        }
    }

    /// Keeps `data` as the picture `id`, once for all the messages that have it. One that's
    /// there but can't be opened any more is replaced.
    pub fn keep_picture(&self, c: &Connection, id: &[u8], data: &[u8]) -> rusqlite::Result<()> {
        let kept = c
            .prepare_cached("SELECT data FROM chat_pictures WHERE id = ?1")?
            .query_row([id], |r| self.read_picture(r, 0))
            .optional()?
            .flatten();
        if kept.is_none() {
            c.prepare_cached(
                "INSERT INTO chat_pictures (id, data) VALUES (?1, ?2)
                 ON CONFLICT(id) DO UPDATE SET data = excluded.data",
            )?
            .execute(params![id, self.bytes(data)?])?;
        }
        Ok(())
    }

    /// A chat's row and ID, from its `thread_id` and `sealed_id` columns.
    pub fn read_row(
        &self,
        row: &rusqlite::Row<'_>,
        thread: usize,
        sealed: usize,
    ) -> rusqlite::Result<ChatRow> {
        let known: String = row.get(thread)?;
        Ok(ChatRow { id: self.read_optional(row, sealed)?.unwrap_or_else(|| known.clone()), row: known })
    }

    /// The chats whose notification has `key`, the ones still showing first and then the
    /// newest.
    pub fn with_key(
        &self,
        c: &Connection,
        peer: &str,
        key: &str,
        showing: bool,
    ) -> rusqlite::Result<Vec<ChatRow>> {
        let mut stmt = c.prepare_cached(
            "SELECT thread_id, sealed_id, notification_key FROM chat_threads
             WHERE peer = ?1 AND (active = 1 OR ?2 = 0)
             ORDER BY active DESC, updated_ms DESC",
        )?;
        let rows = stmt.query_map(params![peer, i64::from(showing)], |r| {
            Ok((self.read_text(r, 2)? == key).then_some(self.read_row(r, 0, 1)?))
        })?;
        let found: Vec<Option<ChatRow>> = rows.filter_map(readable).collect::<rusqlite::Result<_>>()?;
        Ok(found.into_iter().flatten().collect())
    }
}

fn unopened(at: usize, e: impl std::error::Error + Send + Sync + 'static) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(at, Type::Blob, Box::new(e))
}

/// Leaves out a row that doesn't open (another key's, or damaged) instead of losing the
/// whole list for it. It ages out with the rest.
pub(super) fn readable<T>(row: rusqlite::Result<T>) -> Option<rusqlite::Result<T>> {
    match row {
        Err(e @ rusqlite::Error::FromSqlConversionFailure(..)) => {
            tracing::debug!(error = %e, "a chat's row can't be opened; left out");
            None
        }
        row => Some(row),
    }
}
