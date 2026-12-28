// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Every row but the chats' own notes: a chat is a conversation, not a log, so clearing the
/// timeline and its limits leave them. They have their own ([`Store::clear_chat_notes`],
/// [`Store::set_chat_retention_days`]).
const NOT_A_CHAT_NOTE: &str = "NOT (kind = 'message' AND COALESCE(ref_id, '') GLOB 'chat:?*')";

impl Store {
    // ---- Timeline ----

    pub fn timeline_retention(&self) -> Result<TimelineRetention> {
        if let Some(retention) = *self.retention_cache() {
            return Ok(retention);
        }
        self.with(|c| self.cached_retention(c))
    }

    pub fn set_timeline_retention(&self, retention: TimelineRetention, now_unix: i64) -> Result<()> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute(
                "INSERT INTO meta (key, value) VALUES ('timeline_max_days', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![retention.max_days.to_string()],
            )?;
            tx.execute(
                "INSERT INTO meta (key, value) VALUES ('timeline_max_entries', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![retention.max_entries.to_string()],
            )?;
            purge_timeline_conn(&tx, now_unix, retention)?;
            tx.commit()?;
            *self.retention_cache() = Some(retention);
            Ok(())
        })
    }

    pub fn insert_timeline(&self, entry: &NewTimelineEntry, now_unix: i64) -> Result<i64> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let retention = self.cached_retention(&tx)?;
            tx.execute(
                "INSERT INTO timeline (
                    kind, device_id, device_name, incoming, timestamp,
                    title, detail, target, size_bytes, duration_secs, ref_id
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    entry.kind.as_str(),
                    entry.device_id.as_bytes().as_slice(),
                    entry.device_name,
                    i64::from(entry.incoming),
                    entry.timestamp,
                    entry.title,
                    entry.detail,
                    entry.target,
                    entry.size_bytes.min(i64::MAX as u64) as i64,
                    entry.duration_secs.min(i64::MAX as u64) as i64,
                    entry.ref_id,
                ],
            )?;
            let id = tx.last_insert_rowid();
            purge_timeline_conn(&tx, now_unix, retention)?;
            tx.commit()?;
            Ok(id)
        })
    }

    pub fn update_timeline_by_ref(
        &self,
        ref_id: &str,
        kind: TimelineKind,
        title: &str,
        detail: &str,
        target: &str,
        size_bytes: u64,
    ) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "UPDATE timeline SET kind = ?2, title = ?3, detail = ?4, target = ?5, size_bytes = ?6
                 WHERE ref_id = ?1",
                params![ref_id, kind.as_str(), title, detail, target, size_bytes.min(i64::MAX as u64) as i64],
            )
            .map(|n| n > 0)
        })
    }

    /// Makes the entry of `device`'s transfer `ref_id` one of `kind`.
    pub fn update_transfer_kind(&self, device: &DeviceId, ref_id: &str, kind: TimelineKind) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "UPDATE timeline SET kind = ?3 WHERE ref_id = ?1 AND device_id = ?2",
                params![ref_id, device.as_bytes().as_slice(), kind.as_str()],
            )
            .map(|n| n > 0)
        })
    }

    /// Deletes the entry of `device`'s transfer `ref_id`, and no other device's.
    pub fn delete_transfer_entry(&self, device: &DeviceId, ref_id: &str) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "DELETE FROM timeline WHERE ref_id = ?1 AND device_id = ?2",
                params![ref_id, device.as_bytes().as_slice()],
            )
            .map(|n| n > 0)
        })
    }

    pub fn update_timeline_duration(&self, id: i64, duration_secs: u64) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "UPDATE timeline SET duration_secs = ?2 WHERE id = ?1",
                params![id, duration_secs.min(i64::MAX as u64) as i64],
            )
            .map(|n| n > 0)
        })
    }

    pub fn delete_timeline(&self, id: i64) -> Result<bool> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            owe_deletes_of(&tx, "id = ?1", id)?;
            let deleted = tx.execute("DELETE FROM timeline WHERE id = ?1", [id])? > 0;
            tx.commit()?;
            Ok(deleted)
        })
    }

    /// Whether `device` already has a chat note with `ref_id` here.
    pub fn chat_note_exists(&self, device: &DeviceId, ref_id: &str) -> Result<bool> {
        self.with(|c| {
            c.query_row(
                "SELECT 1 FROM timeline WHERE kind = 'message' AND device_id = ?1 AND ref_id = ?2",
                params![device.as_bytes().as_slice(), ref_id],
                |_| Ok(()),
            )
            .optional()
            .map(|row| row.is_some())
        })
    }

    /// Changes the text of a chat note with `device`, and returns whether that
    /// changed anything. Only a note in that chat, written by `incoming` (true:
    /// the device; false: this one).
    pub fn edit_chat_note(
        &self,
        device: &DeviceId,
        ref_id: &str,
        incoming: bool,
        text: &str,
    ) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "UPDATE timeline SET detail = ?4
                 WHERE kind = 'message' AND device_id = ?1 AND ref_id = ?2 AND incoming = ?3
                   AND detail != ?4",
                params![device.as_bytes().as_slice(), ref_id, i64::from(incoming), text],
            )
            .map(|n| n > 0)
        })
    }

    /// Deletes a chat note with `device`, and nothing else.
    pub fn delete_chat_note(&self, device: &DeviceId, ref_id: &str) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "DELETE FROM timeline WHERE kind = 'message' AND device_id = ?1 AND ref_id = ?2",
                params![device.as_bytes().as_slice(), ref_id],
            )
            .map(|n| n > 0)
        })
    }

    /// Whether the chat with `device` has any notes on this device.
    pub fn has_chat_notes(&self, device: &DeviceId) -> Result<bool> {
        self.with(|c| {
            c.query_row(
                "SELECT EXISTS(SELECT 1 FROM timeline
                 WHERE device_id = ?1 AND kind = 'message' AND ref_id GLOB 'chat:?*')",
                [device.as_bytes().as_slice()],
                |row| row.get(0),
            )
        })
    }

    /// Deletes every note of the chat with `device` here, those still waiting to go
    /// included, and nothing else: the files, photos and recordings sent between the two
    /// stay. Returns how many went.
    pub fn clear_chat_notes(&self, device: &DeviceId) -> Result<usize> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            owe_deletes_of(&tx, "device_id = ?1", device.as_bytes().as_slice())?;
            let cleared = tx.execute(
                "DELETE FROM timeline WHERE device_id = ?1 AND kind = 'message' AND ref_id GLOB 'chat:?*'",
                [device.as_bytes().as_slice()],
            )?;
            tx.commit()?;
            Ok(cleared)
        })
    }

    /// Keeps chat notes `days` days (`0`: no age limit of their own) and
    /// deletes the older ones at once. Returns how many went.
    pub fn set_chat_retention_days(&self, days: u32, now_unix: i64) -> Result<usize> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute(
                "INSERT INTO meta (key, value) VALUES ('chat_max_days', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [days.to_string()],
            )?;
            let removed = purge_chat_notes_conn(&tx, now_unix)?;
            tx.commit()?;
            Ok(removed)
        })
    }

    /// Deletes the chat notes older than the kept days. Returns how many went.
    pub fn purge_chat_notes(&self, now_unix: i64) -> Result<usize> {
        self.with(|c| purge_chat_notes_conn(c, now_unix))
    }

    /// How many chat notes, in every chat, keeping them `days` days would
    /// delete now: the ones older than that. `0` for `days == 0`.
    pub fn count_chat_notes_older_than(&self, days: u32, now_unix: i64) -> Result<u64> {
        if days == 0 || now_unix <= 0 {
            return Ok(0);
        }
        self.with(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM timeline WHERE kind = 'message' AND ref_id GLOB 'chat:?*'
                 AND target = '' AND timestamp < ?1 - ?2 * 86400",
                params![now_unix, i64::from(days)],
                |row| row.get::<_, i64>(0),
            )
            .map(|n| u64::try_from(n).unwrap_or(0))
        })
    }

    pub fn delete_timeline_by_ref(&self, ref_id: &str) -> Result<bool> {
        self.with(|c| c.execute("DELETE FROM timeline WHERE ref_id = ?1", [ref_id]).map(|n| n > 0))
    }

    pub fn delete_timeline_clips(&self) -> Result<usize> {
        self.with(|c| c.execute("DELETE FROM timeline WHERE kind = 'clip'", []))
    }

    /// Clears the timeline. The notes of the chats stay. Returns how many entries went.
    pub fn clear_timeline(&self) -> Result<usize> {
        self.with(|c| c.execute(&format!("DELETE FROM timeline WHERE {NOT_A_CHAT_NOTE}"), []))
    }

    #[cfg(test)]
    pub fn get_timeline(&self, id: i64) -> Result<Option<TimelineEntry>> {
        self.with(|c| {
            c.query_row(&format!("{SELECT_TIMELINE} WHERE id = ?1"), [id], row_to_timeline).optional()
        })
    }

    pub fn query_timeline(
        &self,
        query: &TimelineQuery,
        matching_clip_refs: &[String],
    ) -> Result<TimelinePage> {
        let limit = if query.limit == 0 {
            DEFAULT_TIMELINE_PAGE_LIMIT
        } else {
            query.limit.min(MAX_TIMELINE_PAGE_LIMIT)
        };
        let search_trimmed = query.search.as_deref().map(str::trim).filter(|s| !s.is_empty());
        self.with(|c| {
            let mut clauses: Vec<String> = Vec::new();
            let mut values: Vec<rusqlite::types::Value> = Vec::new();

            if let Some(kind) = query.kind {
                values.push(rusqlite::types::Value::Text(kind.as_str().to_owned()));
                clauses.push(format!("kind = ?{}", values.len()));
            }
            if let Some(device) = &query.device {
                values.push(rusqlite::types::Value::Blob(device.as_bytes().to_vec()));
                clauses.push(format!("device_id = ?{}", values.len()));
            }
            if let Some(search) = search_trimmed {
                let pattern = format!("%{}%", escape_like(&search.to_lowercase()));
                values.push(rusqlite::types::Value::Text(pattern));
                let idx = values.len();
                let mut search_or = format!(
                    "(ulower(title) LIKE ?{idx} ESCAPE '\\' \
                     OR ulower(detail) LIKE ?{idx} ESCAPE '\\' \
                     OR ulower(device_name) LIKE ?{idx} ESCAPE '\\'"
                );
                if !matching_clip_refs.is_empty() {
                    let mut placeholders = Vec::with_capacity(matching_clip_refs.len());
                    for r in matching_clip_refs {
                        values.push(rusqlite::types::Value::Text(r.clone()));
                        placeholders.push(format!("?{}", values.len()));
                    }
                    search_or.push_str(&format!(" OR ref_id IN ({})", placeholders.join(", ")));
                }
                search_or.push(')');
                clauses.push(search_or);
            }

            let where_sql = if clauses.is_empty() {
                String::new()
            } else {
                format!(" WHERE {}", clauses.join(" AND "))
            };

            let total_sql = format!("SELECT COUNT(*) FROM timeline{where_sql}");
            let total: i64 = c.query_row(
                &total_sql,
                rusqlite::params_from_iter(values.iter()),
                |r| r.get(0),
            )?;
            let total = u32::try_from(total.max(0)).unwrap_or(u32::MAX);

            values.push(rusqlite::types::Value::Integer(i64::from(limit)));
            let limit_idx = values.len();
            values.push(rusqlite::types::Value::Integer(i64::from(query.offset)));
            let offset_idx = values.len();

            let page_sql = format!(
                "{SELECT_TIMELINE}{where_sql} ORDER BY timestamp DESC, id DESC LIMIT ?{limit_idx} OFFSET ?{offset_idx}"
            );
            let mut stmt = c.prepare_cached(&page_sql)?;
            let entries: Vec<TimelineEntry> = stmt
                .query_map(rusqlite::params_from_iter(values.iter()), row_to_timeline)?
                .collect::<rusqlite::Result<Vec<_>>>()?;

            let loaded = query.offset.saturating_add(entries.len() as u32);
            Ok(TimelinePage {
                entries,
                total,
                has_more: loaded < total,
            })
        })
    }

    pub fn delete_timeline_kind(&self, kind: TimelineKind) -> Result<u64> {
        self.with(|c| c.execute("DELETE FROM timeline WHERE kind = ?1", [kind.as_str()]).map(|n| n as u64))
    }

    pub fn timeline_count_by_kind(&self, kind: TimelineKind) -> Result<u32> {
        self.with(|c| {
            let n: i64 =
                c.query_row("SELECT COUNT(*) FROM timeline WHERE kind = ?1", [kind.as_str()], |r| r.get(0))?;
            Ok(u32::try_from(n.max(0)).unwrap_or(u32::MAX))
        })
    }

    pub fn timeline_total_count(&self) -> Result<u32> {
        self.with(|c| {
            let n: i64 = c.query_row("SELECT COUNT(*) FROM timeline", [], |r| r.get(0))?;
            Ok(u32::try_from(n.max(0)).unwrap_or(u32::MAX))
        })
    }

    pub fn chat_cache_counts(&self) -> Result<(u32, u32)> {
        self.with(|c| {
            let threads: i64 = c.query_row("SELECT COUNT(*) FROM chat_threads", [], |r| r.get(0))?;
            let msgs: i64 = c.query_row("SELECT COUNT(*) FROM chat_messages", [], |r| r.get(0))?;
            Ok((
                u32::try_from(threads.max(0)).unwrap_or(u32::MAX),
                u32::try_from(msgs.max(0)).unwrap_or(u32::MAX),
            ))
        })
    }

    pub fn clear_all_history_and_cache(&self) -> Result<()> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            owe_deletes_of(&tx, "?1", true)?;
            tx.execute("DELETE FROM timeline", [])?;
            clear_chat_threads_conn(&tx)?;
            tx.commit()?;
            let _ = c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            Ok(())
        })
    }

    /// Deletes what `what` names, all of it or nothing, as the app starts. The clips
    /// themselves aren't here (`ClipboardHistoryStore::start_empty`). A note that hasn't
    /// gone out stays with its state, as with an age limit, and so does the send queue.
    pub fn start_empty(&self, what: StartEmpty) -> Result<()> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            if what.transfers {
                tx.execute("DELETE FROM timeline WHERE kind = 'file'", [])?;
            }
            if what.timeline {
                tx.execute(&format!("DELETE FROM timeline WHERE kind != 'file' AND {NOT_A_CHAT_NOTE}"), [])?;
            }
            if what.chats {
                tx.execute(
                    "DELETE FROM timeline
                     WHERE kind = 'message' AND ref_id GLOB 'chat:?*' AND target = ''",
                    [],
                )?;
                clear_chat_threads_conn(&tx)?;
            }
            tx.commit()?;
            let _ = c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            Ok(())
        })
    }
}

pub(super) fn read_retention_conn(c: &Connection) -> rusqlite::Result<TimelineRetention> {
    let mut retention = TimelineRetention::default();
    if let Some(raw) = c
        .query_row("SELECT value FROM meta WHERE key = 'timeline_max_days'", [], |r| r.get::<_, String>(0))
        .optional()?
        && let Ok(v) = raw.parse::<u32>()
    {
        retention.max_days = v;
    }
    if let Some(raw) = c
        .query_row("SELECT value FROM meta WHERE key = 'timeline_max_entries'", [], |r| r.get::<_, String>(0))
        .optional()?
        && let Ok(v) = raw.parse::<u32>()
    {
        retention.max_entries = v;
    }
    Ok(retention)
}

fn purge_timeline_conn(c: &Connection, now_unix: i64, retention: TimelineRetention) -> rusqlite::Result<()> {
    purge_chat_notes_conn(c, now_unix)?;
    if retention.max_days > 0 && now_unix > 0 {
        let cutoff = now_unix.saturating_sub(i64::from(retention.max_days) * 86_400);
        c.execute(&format!("DELETE FROM timeline WHERE timestamp < ?1 AND {NOT_A_CHAT_NOTE}"), [cutoff])?;
    }
    if retention.max_entries > 0 {
        let boundary: Option<(i64, i64)> = c
            .query_row(
                &format!(
                    "SELECT timestamp, id FROM timeline WHERE {NOT_A_CHAT_NOTE}
                     ORDER BY timestamp DESC, id DESC LIMIT 1 OFFSET ?1"
                ),
                [i64::from(retention.max_entries)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((ts, id)) = boundary {
            c.execute(
                &format!(
                    "DELETE FROM timeline
                     WHERE (timestamp < ?1 OR (timestamp = ?1 AND id <= ?2)) AND {NOT_A_CHAT_NOTE}"
                ),
                params![ts, id],
            )?;
        }
    }
    Ok(())
}

/// Deletes the chat notes older than `chat_max_days` (none while it's `0` or
/// unset), but never one that hasn't gone out. Its cutoff is `count_chat_notes_older_than`'s.
fn purge_chat_notes_conn(c: &Connection, now_unix: i64) -> rusqlite::Result<usize> {
    if now_unix <= 0 {
        return Ok(0);
    }
    c.execute(
        "DELETE FROM timeline WHERE kind = 'message' AND ref_id GLOB 'chat:?*'
         AND target = '' AND timestamp < (SELECT ?1 - CAST(value AS INTEGER) * 86400 FROM meta
                          WHERE key = 'chat_max_days' AND CAST(value AS INTEGER) > 0)",
        [now_unix],
    )
}

fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}
