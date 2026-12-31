// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Maximum active (`Waiting` + `Sending`) items in `send_queue` across all peers.
pub const MAX_QUEUE_ACTIVE_ITEMS: usize = 200;
/// Maximum bytes NectarLink holds copies of for active (`Waiting` + `Sending`) queue items (10 GiB):
/// files copied into `queue_staging` (shared from a content URI or file descriptor) and clipboard
/// images. A file sent from its path is read from where it is, takes no space, and isn't counted,
/// so one file can be any size.
pub const MAX_QUEUE_ACTIVE_BYTES: u64 = 10 * 1024 * 1024 * 1024;
/// Maximum size in bytes of a single queued clipboard image (`payload_blob`) (50 MiB).
pub const MAX_QUEUE_CLIPBOARD_IMAGE_BYTES: usize = 50 * 1024 * 1024;
/// How long cancelled transfer IDs are remembered on disk so a reconnect or
/// restart never revives a cancelled transfer (30 days; queued file sends expire
/// and partial downloads after 7 days).
pub const CANCELLED_TRANSFER_RETENTION_SECS: i64 = 30 * 24 * 60 * 60;
/// How long a received transfer's ID is remembered: as long as its sender keeps trying
/// to send it ([`QueueKind::ttl_ms`] of files), and a day.
const FINISHED_TRANSFER_RETENTION_SECS: i64 = 8 * 24 * 60 * 60;
/// Finished transfers remembered for one device, newest first.
const MAX_FINISHED_TRANSFERS: i64 = 500;
/// The note on a waiting row that can't be read now ([`QueueHead::Unreadable`]). Such a
/// row is put off without holding up the ones behind it.
pub(super) const UNREADABLE: &str = "Can't be read right now";
/// How long an unreadable row is put off, one try after the other. A key store can be
/// locked or busy for a while, so a good send isn't given up at once.
const UNREADABLE_RETRY_MS: [i64; 6] = [60_000, 120_000, 240_000, 480_000, 900_000, 1_800_000];
/// Cap on persisted cancelled transfer records to keep the table bounded.
const MAX_CANCELLED_TRANSFERS: usize = 4096;
/// Cancelled transfers remembered for one device, newest first; those it still has to
/// be told about come on top.
pub(crate) const MAX_CANCELLED_PER_PEER: usize = 1024;

/// Whether a row of `send_queue` is a paused send ([`Store::pause_send`]).
pub(super) const IS_PAUSED: &str =
    "EXISTS (SELECT 1 FROM meta WHERE meta.key = 'paused_send:' || send_queue.id)";

impl Store {
    /// Keeps that the queued send `id` of files is paused, or isn't any more. In `meta`, which
    /// older versions leave alone: a column of its own would keep them from opening the
    /// database. Whether that changed anything.
    pub(crate) fn pause_send(&self, id: &str, on: bool) -> Result<bool> {
        self.with(|c| {
            let changed = if on {
                c.execute(
                    &format!(
                        "INSERT OR IGNORE INTO meta (key, value)
                         SELECT 'paused_send:' || id, '1' FROM send_queue
                         WHERE id = ?1 AND status IN ('waiting', 'sending') AND {}",
                        QueueLane::Files.kind_sql()
                    ),
                    [id],
                )?
            } else {
                c.execute("DELETE FROM meta WHERE key = 'paused_send:' || ?1", [id])?
            };
            Ok(changed > 0)
        })
    }

    pub(crate) fn is_send_paused(&self, id: &str) -> Result<bool> {
        self.with(|c| {
            c.query_row(
                &format!("SELECT EXISTS (SELECT 1 FROM send_queue WHERE id = ?1 AND {IS_PAUSED})"),
                [id],
                |r| r.get(0),
            )
        })
    }

    /// The sends that were paused when the app ended. Forgets the pauses of those that are over.
    pub(crate) fn paused_sends(&self) -> Result<Vec<String>> {
        self.with(|c| {
            c.execute(
                "DELETE FROM meta WHERE key GLOB 'paused_send:*'
                 AND substr(key, length('paused_send:') + 1) NOT IN (SELECT id FROM send_queue)",
                [],
            )?;
            let mut stmt = c.prepare(&format!(
                "SELECT id FROM send_queue WHERE status IN ('waiting', 'sending') AND {IS_PAUSED} ORDER BY seq ASC"
            ))?;
            let ids = stmt.query_map([], |r| r.get::<_, String>(0))?;
            ids.collect()
        })
    }

    /// Seals queued content with `protector` from now on, and seals what
    /// earlier versions left in the queue unsealed. Call once, at startup.
    pub fn seal_queue_with(&self, protector: Arc<dyn crate::identity::KeyProtector>) -> Result<usize> {
        let _ = self.queue_seal.0.set(protector);
        self.with(|c| {
            let rows: Vec<(String, String, Option<Vec<u8>>)> = {
                let mut stmt = c.prepare(
                    "SELECT id, payload_json, payload_blob FROM send_queue
                     WHERE kind IN ('clipboard', 'clipboard_image', 'link', 'task_notify')
                       AND payload_json NOT LIKE 'sealed1:%'",
                )?;
                stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            };
            let mut sealed = 0;
            for (id, json, blob) in rows {
                let Some(payload) = serde_json::from_str::<QueuePayload>(&json).ok() else { continue };
                let (title, detail) = payload.stored_title_and_detail();
                let Ok(stored) = self.queue_seal.seal_json(&json) else { continue };
                let blob = match blob.map(|b| self.queue_seal.seal(&b)).transpose() {
                    Ok(blob) => blob,
                    Err(_) => continue,
                };
                c.execute(
                    "UPDATE send_queue SET title = ?1, detail = ?2, payload_json = ?3, payload_blob = ?4
                     WHERE id = ?5",
                    params![title, detail, stored, blob, id],
                )?;
                sealed += 1;
            }
            if sealed > 0 {
                // The old rows shouldn't linger in the log or in free pages.
                let _ = c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;");
            }
            Ok(sealed)
        })
    }

    /// This device gets a new key: what the old one sealed in the queue and the chats
    /// can't be read any more, and a phone's part of unlocking was made for the old one.
    pub fn forget_device_key(&self) -> Result<()> {
        self.with(|c| {
            c.execute_batch(
                "BEGIN;
                 DELETE FROM send_queue WHERE payload_json LIKE 'sealed1:%';
                 DELETE FROM chat_messages WHERE EXISTS (SELECT 1 FROM chat_threads t
                     WHERE t.peer = chat_messages.peer AND t.thread_id = chat_messages.thread_id
                       AND t.sealed_id IS NOT NULL);
                 DELETE FROM chat_threads WHERE sealed_id IS NOT NULL;
                 DELETE FROM chat_pictures
                     WHERE id NOT IN (SELECT avatar FROM chat_messages WHERE avatar IS NOT NULL);
                 DELETE FROM unlock_vault;
                 DELETE FROM unlock_forget_pending;
                 COMMIT;",
            )
        })
    }

    /// Removes queued items of `kinds` whatever their state, for clearing
    /// what the user asked to forget. Returns how many went.
    pub fn remove_queue_items_of_kinds(&self, kinds: &[QueueKind]) -> Result<usize> {
        self.with(|c| {
            let mut removed = 0;
            for kind in kinds {
                removed += c.execute("DELETE FROM send_queue WHERE kind = ?1", [kind.as_str()])?;
            }
            if removed > 0 {
                let _ = c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            }
            Ok(removed)
        })
    }

    /// Whether a queue item is still there: it may have been cleared while it was being sent.
    pub fn has_queue_item(&self, id: &str) -> bool {
        self.with(|c| {
            c.query_row("SELECT 1 FROM send_queue WHERE id = ?1", [id], |_| Ok(()))
                .optional()
                .map(|r| r.is_some())
        })
        .unwrap_or(false)
    }

    // ---- Persistent Outgoing Send Queue ----

    /// On node startup, resets any items left in `'sending'` state back to `'waiting'`
    /// (`next_retry_ms = 0`) so they resume cleanly when the peer reconnects.
    pub fn reset_interrupted_sending(&self) -> Result<usize> {
        self.with(|c| {
            c.execute(
                "UPDATE send_queue
                 SET status = 'waiting', next_retry_ms = 0, error_msg = NULL
                 WHERE status = 'sending'",
                [],
            )
        })
    }

    /// Resets `next_retry_ms = 0` on all `'waiting'` queue items for `peer` when the peer disconnects.
    pub fn clear_send_queue_retry_delays(&self, peer: &DeviceId) -> Result<usize> {
        let peer_str = peer.to_string();
        self.with(|c| {
            c.execute(
                "UPDATE send_queue
                 SET next_retry_ms = 0
                 WHERE peer_id = ?1 AND status = 'waiting' AND next_retry_ms != 0
                   AND error_msg IS NOT ?2",
                params![peer_str, UNREADABLE],
            )
        })
    }

    /// Reassigns queued outgoing items from `from` to `to` when deduplicating a re-paired device.
    pub fn reassign_send_queue_peer(&self, from: &DeviceId, to: &DeviceId) -> Result<usize> {
        let from_str = from.to_string();
        let to_str = to.to_string();
        self.with(|c| {
            c.execute("UPDATE send_queue SET peer_id = ?1 WHERE peer_id = ?2", params![to_str, from_str])
        })
    }

    // ---- Persisted Cancelled Transfers ----

    /// Persists that `(peer, transfer_id)` was cancelled so neither a restart nor
    /// a reconnect can resume or accept it again. `notify_peer` is `true` for
    /// locally initiated cancels that should be sent to `peer` if offline.
    pub fn record_cancelled_transfer(
        &self,
        peer: &DeviceId,
        transfer_id: &str,
        now_unix: i64,
        notify_peer: bool,
    ) -> Result<()> {
        if transfer_id.is_empty() {
            return Ok(());
        }
        let peer_str = peer.to_string();
        let notify = i64::from(notify_peer);
        self.with(|c| {
            c.execute(
                "INSERT INTO cancelled_transfers (peer_id, transfer_id, cancelled_at, notify_peer)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(peer_id, transfer_id) DO UPDATE SET
                    cancelled_at = MAX(cancelled_at, excluded.cancelled_at),
                    notify_peer = excluded.notify_peer",
                params![peer_str, transfer_id, now_unix, notify],
            )?;
            c.execute(
                "DELETE FROM cancelled_transfers
                 WHERE peer_id = ?1 AND notify_peer = 0 AND rowid NOT IN (
                     SELECT rowid FROM cancelled_transfers WHERE peer_id = ?1
                     ORDER BY cancelled_at DESC, rowid DESC LIMIT ?2
                 )",
                params![peer_str, MAX_CANCELLED_PER_PEER as i64],
            )?;
            Ok(())
        })
    }

    /// Returns whether `(peer, transfer_id)` was persisted as cancelled.
    #[cfg(test)]
    pub fn is_transfer_cancelled(&self, peer: &DeviceId, transfer_id: &str) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            let found: Option<i64> = c
                .query_row(
                    "SELECT 1 FROM cancelled_transfers WHERE peer_id = ?1 AND transfer_id = ?2",
                    params![peer_str, transfer_id],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(found.is_some())
        })
    }

    /// Notes that everything of `(peer, transfer_id)` is received and saved.
    pub fn record_finished_transfer(&self, peer: &DeviceId, transfer_id: &str, now_unix: i64) -> Result<()> {
        let peer_str = peer.to_string();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute(
                "INSERT OR REPLACE INTO finished_transfers (peer_id, transfer_id, finished_at)
                 VALUES (?1, ?2, ?3)",
                params![peer_str, transfer_id, now_unix],
            )?;
            tx.execute(
                "DELETE FROM finished_transfers WHERE finished_at < ?1",
                [now_unix.saturating_sub(FINISHED_TRANSFER_RETENTION_SECS)],
            )?;
            tx.execute(
                "DELETE FROM finished_transfers WHERE peer_id = ?1 AND transfer_id NOT IN (
                     SELECT transfer_id FROM finished_transfers WHERE peer_id = ?1
                     ORDER BY finished_at DESC, rowid DESC LIMIT ?2
                 )",
                params![peer_str, MAX_FINISHED_TRANSFERS],
            )?;
            tx.commit()
        })
    }

    /// Whether `(peer, transfer_id)` was received and saved already.
    pub fn is_transfer_finished(&self, peer: &DeviceId, transfer_id: &str) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            c.query_row(
                "SELECT 1 FROM finished_transfers WHERE peer_id = ?1 AND transfer_id = ?2",
                params![peer_str, transfer_id],
                |_| Ok(()),
            )
            .optional()
            .map(|found| found.is_some())
        })
    }

    /// Lists all persisted cancelled `(peer, transfer_id)` pairs (loaded on node start).
    pub fn list_cancelled_transfers(&self) -> Result<Vec<(DeviceId, String)>> {
        self.with(|c| {
            let mut stmt = c.prepare_cached("SELECT peer_id, transfer_id FROM cancelled_transfers")?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut out = Vec::with_capacity(rows.len());
            for (peer_str, transfer_id) in rows {
                if let Ok(peer) = peer_str.parse::<DeviceId>() {
                    out.push((peer, transfer_id));
                }
            }
            Ok(out)
        })
    }

    /// Lists transfer IDs cancelled locally for `peer` whose `files.cancel` has
    /// not yet been sent on a live connection.
    pub fn pending_cancel_notifications(&self, peer: &DeviceId) -> Result<Vec<String>> {
        let peer_str = peer.to_string();
        self.with(|c| {
            let mut stmt = c.prepare_cached(
                "SELECT transfer_id FROM cancelled_transfers
                 WHERE peer_id = ?1 AND notify_peer != 0
                 ORDER BY cancelled_at ASC",
            )?;
            let mapped = stmt.query_map([&peer_str], |r| r.get(0))?;
            mapped.collect::<rusqlite::Result<Vec<String>>>()
        })
    }

    /// Marks `files.cancel` for `(peer, transfer_id)` as delivered to `peer`.
    pub fn clear_cancel_notification(&self, peer: &DeviceId, transfer_id: &str) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            c.execute(
                "UPDATE cancelled_transfers
                 SET notify_peer = 0
                 WHERE peer_id = ?1 AND transfer_id = ?2 AND notify_peer != 0",
                params![peer_str, transfer_id],
            )
            .map(|n| n > 0)
        })
    }

    /// Drops cancelled transfer records older than `cutoff_unix` and caps the table size.
    pub fn prune_cancelled_transfers(&self, cutoff_unix: i64) -> Result<usize> {
        self.with(|c| {
            let mut removed =
                c.execute("DELETE FROM cancelled_transfers WHERE cancelled_at < ?1", [cutoff_unix])?;
            let count: i64 = c.query_row("SELECT COUNT(*) FROM cancelled_transfers", [], |r| r.get(0))?;
            let count_usize = usize::try_from(count.max(0)).unwrap_or(0);
            if count_usize > MAX_CANCELLED_TRANSFERS {
                let excess = (count_usize - MAX_CANCELLED_TRANSFERS) as i64;
                removed += c.execute(
                    "DELETE FROM cancelled_transfers
                     WHERE rowid IN (
                         SELECT rowid FROM cancelled_transfers
                         ORDER BY cancelled_at ASC
                         LIMIT ?1
                     )",
                    [excess],
                )?;
            }
            Ok(removed)
        })
    }

    /// Reassigns persisted cancelled transfer records when deduplicating a re-paired device.
    pub fn reassign_cancelled_transfers_peer(&self, from: &DeviceId, to: &DeviceId) -> Result<usize> {
        let from_str = from.to_string();
        let to_str = to.to_string();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let moved = tx.execute(
                "UPDATE OR IGNORE cancelled_transfers SET peer_id = ?1 WHERE peer_id = ?2",
                params![to_str, from_str],
            )?;
            tx.execute("DELETE FROM cancelled_transfers WHERE peer_id = ?1", [&from_str])?;
            tx.commit()?;
            Ok(moved)
        })
    }

    /// Checks whether adding one active item that stages `staged_bytes` fits
    /// within [`MAX_QUEUE_ACTIVE_ITEMS`] and [`MAX_QUEUE_ACTIVE_BYTES`].
    /// Returns the remaining staging byte budget on success, or records and
    /// returns [`Error::QueueFull`] without copying anything first.
    pub fn check_queue_capacity(&self, kind: QueueKind, staged_bytes: u64) -> Result<u64> {
        let (active_count, current_bytes) = self.with(|c| {
            let count: i64 = c.query_row(
                "SELECT COUNT(*) FROM send_queue WHERE status IN ('waiting', 'sending')",
                [],
                |r| r.get(0),
            )?;
            let bytes: i64 = c.query_row(
                "SELECT COALESCE(SUM(staged_bytes), 0) FROM send_queue
                 WHERE status IN ('waiting', 'sending')
                   AND kind IN ('files', 'folder', 'handoff_document', 'recording', 'clipboard_image')",
                [],
                |r| r.get(0),
            )?;
            Ok((
                usize::try_from(count.max(0)).unwrap_or(usize::MAX),
                u64::try_from(bytes.max(0)).unwrap_or(u64::MAX),
            ))
        })?;
        if active_count >= MAX_QUEUE_ACTIVE_ITEMS {
            return Err(record_queue_full(
                kind,
                QueueFullError {
                    kind: QueueFullKind::TooManyItems,
                    requested: 1,
                    used: active_count as u64,
                    limit: MAX_QUEUE_ACTIVE_ITEMS as u64,
                },
            ));
        }
        if staged_bytes > 0 && current_bytes.saturating_add(staged_bytes) > MAX_QUEUE_ACTIVE_BYTES {
            return Err(record_queue_full(
                kind,
                QueueFullError {
                    kind: QueueFullKind::BytesLimit,
                    requested: staged_bytes,
                    used: current_bytes,
                    limit: MAX_QUEUE_ACTIVE_BYTES,
                },
            ));
        }
        Ok(MAX_QUEUE_ACTIVE_BYTES.saturating_sub(current_bytes))
    }

    /// Enqueues a new outgoing item for `peer` in `send_queue`.
    ///
    /// - Enforces `MAX_QUEUE_ACTIVE_ITEMS` (200), `MAX_QUEUE_ACTIVE_BYTES` (10 GiB of copies; see
    ///   [`QueuePayload::staged_bytes`]), and
    ///   `MAX_QUEUE_CLIPBOARD_IMAGE_BYTES` (50 MiB) across active (`waiting` + `sending`) items,
    ///   returning `Error::QueueFull` if exceeded.
    /// - If `payload` is `Clipboard` or `ClipboardImage` and there is already a `waiting`
    ///   clipboard item for `peer`, replaces it and assigns a new `seq = MAX(seq) + 1` so it
    ///   moves to the end of the queue.
    pub fn enqueue_send_item(
        &self,
        id: &str,
        peer: &DeviceId,
        payload: &QueuePayload,
        payload_blob: Option<&[u8]>,
        now_ms: i64,
    ) -> Result<QueueItem> {
        self.enqueue_send_item_with_expiry(id, peer, payload, payload_blob, now_ms, None)
    }

    /// Like [`Self::enqueue_send_item`], optionally overriding `expires_at`
    /// (`Some(0)` means never expire until sent, #1300).
    pub fn enqueue_send_item_with_expiry(
        &self,
        id: &str,
        peer: &DeviceId,
        payload: &QueuePayload,
        payload_blob: Option<&[u8]>,
        now_ms: i64,
        custom_expires_at: Option<i64>,
    ) -> Result<QueueItem> {
        self.enqueue_send_item_inner(id, peer, payload, payload_blob, now_ms, custom_expires_at, false)
            .map(|(item, _)| item)
    }

    /// Enqueues an outgoing file item unless an identical active (`waiting` or
    /// `sending`) item for the same `peer` is already queued; returns
    /// `(item, true)` when newly inserted or `(existing, false)` when matched.
    pub fn enqueue_send_item_or_existing(
        &self,
        id: &str,
        peer: &DeviceId,
        payload: &QueuePayload,
        payload_blob: Option<&[u8]>,
        now_ms: i64,
    ) -> Result<(QueueItem, bool)> {
        self.enqueue_send_item_inner(id, peer, payload, payload_blob, now_ms, None, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn enqueue_send_item_inner(
        &self,
        id: &str,
        peer: &DeviceId,
        payload: &QueuePayload,
        payload_blob: Option<&[u8]>,
        now_ms: i64,
        custom_expires_at: Option<i64>,
        dedupe_active_files: bool,
    ) -> Result<(QueueItem, bool)> {
        let kind = payload.kind();
        if kind == QueueKind::ClipboardImage {
            let blob_len = payload_blob.map_or(0, <[u8]>::len);
            if blob_len > MAX_QUEUE_CLIPBOARD_IMAGE_BYTES
                || bytes_from_len(blob_len) > MAX_QUEUE_CLIPBOARD_IMAGE_BYTES as u64
            {
                return Err(record_queue_full(
                    kind,
                    QueueFullError {
                        kind: QueueFullKind::ClipboardImageTooLarge,
                        requested: bytes_from_len(blob_len),
                        used: 0,
                        limit: MAX_QUEUE_CLIPBOARD_IMAGE_BYTES as u64,
                    },
                ));
            }
        }
        let ttl_ms = kind.ttl_ms_for(self.peer(peer)?.is_some_and(|p| crate::node::peer_sleeps(&p)));
        let expires_at = custom_expires_at.unwrap_or_else(|| now_ms.saturating_add(ttl_ms));
        let (title, detail) = payload.title_and_detail();
        let (bytes_total, files_total) = payload.totals(payload_blob);
        let staged_bytes = payload.staged_bytes(payload_blob);
        let payload_json = serde_json::to_string(payload).map_err(|e| Error::Internal(e.to_string()))?;
        // Sealed content goes to disk under a plain label: the real title is
        // worked out from the payload when it's read back.
        let sealed_blob;
        let (stored_title, stored_detail, stored_json, stored_blob) = if kind.is_sealed() {
            let (t, d) = payload.stored_title_and_detail();
            sealed_blob = payload_blob.map(|b| self.queue_seal.seal(b)).transpose()?;
            (t, d, self.queue_seal.seal_json(&payload_json)?, sealed_blob.as_deref())
        } else {
            (title.clone(), detail.clone(), payload_json, payload_blob)
        };
        let peer_str = peer.to_string();
        let files = payload.files_vec();

        let conn = self.lock_conn()?;
        let tx = conn.unchecked_transaction()?;
        let peer_name = lookup_peer_name_conn(&tx, peer);

        if kind.is_clipboard() {
            let existing: Option<(String, i64)> = tx
                .query_row(
                    "SELECT id, seq FROM send_queue
                     WHERE peer_id = ?1 AND status = 'waiting'
                       AND kind IN ('clipboard', 'clipboard_image')
                     ORDER BY seq ASC LIMIT 1",
                    [&peer_str],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((old_id, _old_seq)) = existing {
                tx.execute(
                    "DELETE FROM send_queue
                     WHERE peer_id = ?1 AND status = 'waiting'
                       AND kind IN ('clipboard', 'clipboard_image')
                       AND id != ?2",
                    params![peer_str, old_id],
                )?;
                if kind == QueueKind::ClipboardImage {
                    let active_file_bytes: i64 = tx.query_row(
                        "SELECT COALESCE(SUM(staged_bytes), 0) FROM send_queue
                         WHERE status IN ('waiting', 'sending')
                           AND kind IN ('files', 'folder', 'handoff_document', 'recording', 'clipboard_image')
                           AND id != ?1",
                        [&old_id],
                        |r| r.get(0),
                    )?;
                    let current_bytes = u64::try_from(active_file_bytes.max(0)).unwrap_or(u64::MAX);
                    if current_bytes.saturating_add(staged_bytes) > MAX_QUEUE_ACTIVE_BYTES {
                        return Err(record_queue_full(
                            kind,
                            QueueFullError {
                                kind: QueueFullKind::BytesLimit,
                                requested: staged_bytes,
                                used: current_bytes,
                                limit: MAX_QUEUE_ACTIVE_BYTES,
                            },
                        ));
                    }
                }
                let new_seq: i64 =
                    tx.query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM send_queue", [], |r| r.get(0))?;
                tx.execute(
                    "UPDATE send_queue
                     SET id = ?1, seq = ?2, kind = ?3, created_at = ?4, expires_at = ?5,
                         next_retry_ms = 0, attempts = 0, title = ?6, detail = ?7,
                         payload_json = ?8, payload_blob = ?9,
                         bytes_total = ?10, bytes_done = 0, files_total = 0, files_done = 0,
                         error_msg = NULL, staged_bytes = ?12
                     WHERE id = ?11",
                    params![
                        id,
                        new_seq,
                        kind.as_str(),
                        now_ms,
                        expires_at,
                        stored_title,
                        stored_detail,
                        stored_json,
                        stored_blob,
                        bytes_total as i64,
                        old_id,
                        staged_bytes as i64
                    ],
                )?;
                tx.commit()?;
                return Ok((
                    QueueItem {
                        id: id.to_owned(),
                        seq: new_seq,
                        peer: *peer,
                        peer_name,
                        kind,
                        status: QueueStatus::Waiting,
                        created_at: now_ms,
                        expires_at,
                        attempts: 0,
                        title,
                        detail,
                        bytes_total,
                        bytes_done: 0,
                        files_total: 0,
                        files_done: 0,
                        files: Vec::new(),
                        started: false,
                    },
                    true,
                ));
            }
        }

        if dedupe_active_files && kind.is_file_based() {
            let active_rows: Vec<RawQueueRow> = {
                let mut stmt = tx.prepare_cached(&format!(
                    "{SELECT_SEND_QUEUE}
                     WHERE peer_id = ?1 AND kind = ?2 AND status IN ('waiting', 'sending')
                       AND NOT EXISTS (
                           SELECT 1 FROM cancelled_transfers ct
                           WHERE ct.peer_id = send_queue.peer_id AND ct.transfer_id = send_queue.id
                       )
                     ORDER BY seq ASC"
                ))?;
                let mapped = stmt.query_map(params![&peer_str, kind.as_str()], raw_queue_row)?;
                mapped.collect::<rusqlite::Result<Vec<_>>>()?
            };
            for mut raw in active_rows {
                if let Some((existing_item, existing_payload, _, _)) =
                    decode_queue_row(&tx, &self.queue_seal, &mut raw, false)
                    && same_active_file_payload(&existing_payload, payload)
                {
                    return Ok((existing_item, false));
                }
            }
        }

        let active_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM send_queue WHERE status IN ('waiting', 'sending')",
            [],
            |r| r.get(0),
        )?;
        let active_count_usize = usize::try_from(active_count.max(0)).unwrap_or(usize::MAX);
        if active_count_usize >= MAX_QUEUE_ACTIVE_ITEMS {
            return Err(record_queue_full(
                kind,
                QueueFullError {
                    kind: QueueFullKind::TooManyItems,
                    requested: 1,
                    used: active_count_usize as u64,
                    limit: MAX_QUEUE_ACTIVE_ITEMS as u64,
                },
            ));
        }

        if staged_bytes > 0 {
            let active_file_bytes: i64 = tx.query_row(
                "SELECT COALESCE(SUM(staged_bytes), 0) FROM send_queue
                 WHERE status IN ('waiting', 'sending')
                   AND kind IN ('files', 'folder', 'handoff_document', 'recording', 'clipboard_image')",
                [],
                |r| r.get(0),
            )?;
            let current_bytes = u64::try_from(active_file_bytes.max(0)).unwrap_or(u64::MAX);
            if current_bytes.saturating_add(staged_bytes) > MAX_QUEUE_ACTIVE_BYTES {
                return Err(record_queue_full(
                    kind,
                    QueueFullError {
                        kind: QueueFullKind::BytesLimit,
                        requested: staged_bytes,
                        used: current_bytes,
                        limit: MAX_QUEUE_ACTIVE_BYTES,
                    },
                ));
            }
        }

        let seq: i64 = tx.query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM send_queue", [], |r| r.get(0))?;
        tx.execute(
            "INSERT INTO send_queue (
                id, seq, peer_id, kind, status, created_at, expires_at, next_retry_ms, attempts,
                title, detail, payload_json, payload_blob, bytes_total, bytes_done, files_total, files_done, error_msg,
                staged_bytes
            ) VALUES (?1, ?2, ?3, ?4, 'waiting', ?5, ?6, 0, 0, ?7, ?8, ?9, ?10, ?11, 0, ?12, 0, NULL, ?13)",
            params![
                id,
                seq,
                peer_str,
                kind.as_str(),
                now_ms,
                expires_at,
                stored_title,
                stored_detail,
                stored_json,
                stored_blob,
                bytes_total as i64,
                i64::from(files_total),
                staged_bytes as i64,
            ],
        )?;
        tx.commit()?;

        Ok((
            QueueItem {
                id: id.to_owned(),
                seq,
                peer: *peer,
                peer_name,
                kind,
                status: QueueStatus::Waiting,
                created_at: now_ms,
                expires_at,
                attempts: 0,
                title,
                detail,
                bytes_total,
                bytes_done: 0,
                files_total,
                files_done: 0,
                files,
                started: false,
            },
            true,
        ))
    }

    /// Marks any `'waiting'` queue items whose `expires_at <= now_ms` as `'expired'`
    /// with the appropriate per-type expiry message and deletes any staged files.
    /// Returns them as they were; one that can't be read is left out.
    pub(crate) fn expire_queue_items(&self, now_ms: i64) -> Result<Vec<ExpiredItem>> {
        // Staged files stay, as for a failed item, so Retry still has them;
        // clearing finished items removes them.
        self.with(|c| {
            let stale: Vec<RawQueueRow> = {
                let mut stmt = c.prepare_cached(&format!(
                    "{SELECT_SEND_QUEUE}
                     WHERE status = 'waiting' AND expires_at > 0 AND expires_at <= ?1 ORDER BY seq ASC"
                ))?;
                stmt.query_map([now_ms], raw_queue_row)?.collect::<rusqlite::Result<Vec<_>>>()?
            };
            if stale.is_empty() {
                return Ok(Vec::new());
            }
            let tx = c.unchecked_transaction()?;
            let mut out = Vec::with_capacity(stale.len());
            for mut raw in stale {
                let kind = QueueKind::from_str_opt(raw.kind()).unwrap_or(QueueKind::Files);
                let sleeps = peer_sleeps_conn(&tx, raw.peer())?;
                let read = decode_queue_row(&tx, &self.queue_seal, &mut raw, false);
                let link = match &read {
                    Some((_, QueuePayload::Link { url, .. }, ..)) => Some(url.clone()),
                    _ => None,
                };
                let item = read.map(|(item, ..)| item).or_else(|| plain_queue_item(&tx, &raw));
                // Nothing keeps a clip or link past its deadline, not even for Retry.
                let gone = if kind.is_sealed() {
                    tx.execute("DELETE FROM send_queue WHERE id = ?1", [raw.id()])?
                } else {
                    tx.execute(
                        "UPDATE send_queue
                         SET status = 'expired', next_retry_ms = 0, error_msg = ?2
                         WHERE id = ?1 AND status = 'waiting'",
                        params![raw.id(), kind.expired_for(sleeps).to_string()],
                    )?
                };
                if gone > 0
                    && let Some(mut item) = item
                {
                    item.status = QueueStatus::Expired { why: kind.expired_for(sleeps) };
                    out.push(ExpiredItem { item, link, sleeps });
                }
            }
            tx.commit()?;
            Ok(out)
        })
    }

    /// [`Self::expire_queue_items`], returning how many expired.
    #[cfg(test)]
    pub fn expire_stale_queue_items(&self, now_ms: i64) -> Result<usize> {
        Ok(self.expire_queue_items(now_ms)?.len())
    }

    /// Reapplies `policy` to waiting clipboard items in `send_queue` (#1300):
    /// drops them when `Never` or past the new deadline, clears expiry when
    /// `UntilSent`, or updates `expires_at` relative to each item's `created_at`.
    pub fn apply_clipboard_queue_expiry(&self, policy: OfflineClipboardExpiry, now_ms: i64) -> Result<usize> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let changed = match policy {
                OfflineClipboardExpiry::Never => tx.execute(
                    "DELETE FROM send_queue WHERE status = 'waiting' AND kind IN ('clipboard', 'clipboard_image')",
                    [],
                )?,
                OfflineClipboardExpiry::UntilSent => tx.execute(
                    "UPDATE send_queue SET expires_at = 0
                     WHERE status = 'waiting' AND kind IN ('clipboard', 'clipboard_image') AND expires_at != 0",
                    [],
                )?,
                OfflineClipboardExpiry::ExpireAfterMs(ttl_ms) => {
                    let mut stmt = tx.prepare_cached(
                        "SELECT id, created_at FROM send_queue
                         WHERE status = 'waiting' AND kind IN ('clipboard', 'clipboard_image')",
                    )?;
                    let rows: Vec<(String, i64)> = stmt
                        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    drop(stmt);
                    let mut count = 0usize;
                    for (id, created_at) in rows {
                        let next_exp = created_at.saturating_add(ttl_ms);
                        if OfflineClipboardExpiry::is_expired(next_exp, now_ms) {
                            count += tx.execute("DELETE FROM send_queue WHERE id = ?1", [&id])?;
                        } else {
                            count += tx.execute(
                                "UPDATE send_queue SET expires_at = ?2 WHERE id = ?1 AND expires_at != ?2",
                                params![id, next_exp],
                            )?;
                        }
                    }
                    count
                }
            };
            tx.commit()?;
            Ok(changed)
        })
    }

    /// Lists items in `send_queue` (for `peer` when `Some`, or all peers when `None`),
    /// ordered by `seq ASC`.
    pub fn list_send_queue(&self, peer: Option<&DeviceId>) -> Result<Vec<QueueItem>> {
        self.with(|c| {
            let rows: Vec<RawQueueRow> = if let Some(p) = peer {
                let peer_str = p.to_string();
                let mut stmt =
                    c.prepare_cached(&format!("{SELECT_SEND_QUEUE} WHERE peer_id = ?1 ORDER BY seq ASC"))?;
                let mapped = stmt.query_map([&peer_str], raw_queue_row)?;
                mapped.collect::<rusqlite::Result<Vec<_>>>()?
            } else {
                let mut stmt = c.prepare_cached(&format!("{SELECT_SEND_QUEUE} ORDER BY seq ASC"))?;
                let mapped = stmt.query_map([], raw_queue_row)?;
                mapped.collect::<rusqlite::Result<Vec<_>>>()?
            };
            let mut out = Vec::with_capacity(rows.len());
            for mut raw in rows {
                let decoded = decode_queue_row(c, &self.queue_seal, &mut raw, false);
                out.extend(decoded.map(|(item, ..)| item).or_else(|| plain_queue_item(c, &raw)));
            }
            Ok(out)
        })
    }

    /// Whether files wait or are on their way to `peer`; with `before`, only those
    /// that go before that item. Paused ones hold up no other, so they don't count.
    pub(crate) fn has_active_files_for_peer(&self, peer: &DeviceId, before: Option<&str>) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            c.query_row(
                &format!(
                    "SELECT EXISTS (SELECT 1 FROM send_queue WHERE peer_id = ?1 AND status IN ('waiting', 'sending') AND {}
                     AND NOT {IS_PAUSED} AND (?2 IS NULL OR seq < (SELECT seq FROM send_queue WHERE id = ?2)))",
                    QueueLane::Files.kind_sql()
                ),
                params![&peer_str, before],
                |r| r.get(0),
            )
        })
    }

    /// Returns whether `peer` has any `'waiting'` or `'sending'` items in `send_queue`.
    pub fn has_active_queue_for_peer(&self, peer: &DeviceId) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            let count: i64 = c.query_row(
                "SELECT COUNT(*) FROM send_queue WHERE peer_id = ?1 AND status IN ('waiting', 'sending')",
                [&peer_str],
                |r| r.get(0),
            )?;
            Ok(count > 0)
        })
    }

    /// Whether `peer` has clipboard items, links, alerts or camera requests
    /// waiting or on their way: a new one queues behind them to keep their
    /// order. Files don't count; they have a lane of their own ([`QueueLane`]).
    pub fn has_active_messages_for_peer(&self, peer: &DeviceId) -> Result<bool> {
        let peer_str = peer.to_string();
        self.with(|c| {
            let found: Option<i64> = c
                .query_row(
                    &format!(
                        "SELECT 1 FROM send_queue WHERE peer_id = ?1 AND status IN ('waiting', 'sending') AND {} LIMIT 1",
                        QueueLane::Messages.kind_sql()
                    ),
                    [&peer_str],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(found.is_some())
        })
    }

    /// The head of the line (lowest `seq`) among `'waiting'` items in `lane` for `peer`.
    /// One that couldn't be read is passed over until it's looked at again.
    pub(crate) fn head_waiting_item_for_peer(
        &self,
        peer: &DeviceId,
        lane: QueueLane,
        now_ms: i64,
        aside: &std::collections::HashSet<String>,
    ) -> Result<Option<QueueHead>> {
        let peer_str = peer.to_string();
        self.with(|c| {
            let mut stmt = c.prepare_cached(&format!(
                "{SELECT_SEND_QUEUE_WITH_BLOB}
                 WHERE peer_id = ?1 AND status = 'waiting' AND {}
                   AND NOT (error_msg IS ?2 AND next_retry_ms > ?3)
                 ORDER BY seq ASC",
                lane.kind_sql()
            ))?;
            let mut rows = stmt.query(params![peer_str, UNREADABLE, now_ms])?;
            let mut raw = None;
            while let Some(row) = rows.next()? {
                if !aside.contains(&row.get::<_, String>("id")?) {
                    raw = Some(raw_queue_row_with_blob(row)?);
                    break;
                }
            }
            Ok(raw.map(|raw| raw.into_head(c, &self.queue_seal)))
        })
    }

    /// Puts off a row that can't be read, tried `attempts` times before this one, or
    /// marks it failed when that's enough. It stays in the list, where the user can
    /// remove or retry it.
    pub(crate) fn put_off_unreadable(&self, id: &str, attempts: u32, now_ms: i64) -> Result<()> {
        match UNREADABLE_RETRY_MS.get(attempts as usize) {
            Some(wait) => {
                tracing::warn!(%id, attempts, "can't read a queued send; trying again later");
                self.mark_queue_retry_or_wait(
                    id,
                    attempts + 1,
                    now_ms.saturating_add(*wait),
                    Some(UNREADABLE),
                )
            }
            None => {
                tracing::warn!(%id, "giving up on a queued send that can't be read");
                self.mark_queue_failed(id, &NotSent::Failed)
            }
        }
        .map(|_| ())
    }

    /// Returns a specific queue item by `id` along with its `QueuePayload`, `payload_blob`, and `next_retry_ms`.
    pub fn get_queue_item(&self, id: &str) -> Result<Option<DecodedQueueRow>> {
        self.with(|c| {
            let raw = c
                .query_row(
                    &format!("{SELECT_SEND_QUEUE_WITH_BLOB} WHERE id = ?1"),
                    [id],
                    raw_queue_row_with_blob,
                )
                .optional()?;
            Ok(raw.and_then(|mut r| decode_queue_row(c, &self.queue_seal, &mut r, true)))
        })
    }

    /// Each device and lane with an item waiting, unless it's only one that can't be
    /// read and isn't due yet.
    /// Those `aside` don't count: they're paused, and their own worker has them.
    pub(crate) fn lanes_with_waiting_items(
        &self,
        now_ms: i64,
        aside: &std::collections::HashSet<String>,
    ) -> Result<Vec<(DeviceId, QueueLane)>> {
        self.with(|c| {
            let mut stmt = c.prepare_cached(
                "SELECT peer_id, kind, id FROM send_queue
                 WHERE status = 'waiting' AND NOT (error_msg IS ?1 AND next_retry_ms > ?2)",
            )?;
            let rows = stmt
                .query_map(params![UNREADABLE, now_ms], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut lanes = Vec::new();
            for (peer, kind, _) in rows.into_iter().filter(|(_, _, id)| !aside.contains(id)) {
                let (Ok(peer), Some(kind)) = (peer.parse::<DeviceId>(), QueueKind::from_str_opt(&kind))
                else {
                    continue;
                };
                if !lanes.contains(&(peer, kind.lane())) {
                    lanes.push((peer, kind.lane()));
                }
            }
            Ok(lanes)
        })
    }

    /// Computes the earliest wakeup timestamp (`expires_at` across all waiting items, or
    /// `next_retry_ms` across waiting items for `online_peers`), or `None` if no items are waiting.
    ///
    /// Retries in a lane listed in `busy_lanes` are left out: that lane's worker is already
    /// on it and wakes the coordinator when it stops, so counting them would only make the
    /// coordinator spin while the worker is busy with something else in the same lane.
    pub(crate) fn next_queue_wake_ms(
        &self,
        online_peers: &[DeviceId],
        busy_lanes: &std::collections::HashSet<(DeviceId, QueueLane)>,
        aside: &std::collections::HashSet<String>,
    ) -> Result<Option<i64>> {
        self.with(|c| {
            let min_expire: Option<i64> = c
                .query_row(
                    "SELECT MIN(expires_at) FROM send_queue WHERE status = 'waiting' AND expires_at > 0",
                    [],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            let min_retry: Option<i64> = if online_peers.is_empty() {
                None
            } else {
                let mut stmt = c.prepare_cached(
                    "SELECT peer_id, kind, next_retry_ms, id FROM send_queue
                     WHERE status = 'waiting' AND next_retry_ms > 0",
                )?;
                let rows = stmt.query_map([], |r| {
                    let (peer, kind) = (r.get::<_, String>(0)?, r.get::<_, String>(1)?);
                    Ok((peer, kind, r.get::<_, i64>(2)?, r.get::<_, String>(3)?))
                })?;
                let mut best: Option<i64> = None;
                for row in rows {
                    let (peer_str, kind, retry_ms, id) = row?;
                    if aside.contains(&id) {
                        continue;
                    }
                    let Ok(peer) = peer_str.parse::<DeviceId>() else { continue };
                    if !online_peers.contains(&peer) {
                        continue;
                    }
                    if let Some(kind) = QueueKind::from_str_opt(&kind)
                        && busy_lanes.contains(&(peer, kind.lane()))
                    {
                        continue;
                    }
                    best = Some(best.map_or(retry_ms, |b| b.min(retry_ms)));
                }
                best
            };
            Ok(match (min_expire, min_retry) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            })
        })
    }

    /// [`Self::mark_queue_sending`] for a send of `files` files, whose sending begins now.
    /// `false` also when it has another number of them by now: one was taken out
    /// ([`Self::drop_queued_file`]), so what's about to go isn't what's wanted any more.
    ///
    /// That it began is a byte in `payload_blob`, which no file kind uses otherwise: a
    /// column of its own would keep older versions from opening the database. After it comes
    /// how often it began anew ([`Self::note_changed_files`]).
    pub(crate) fn mark_files_sending(&self, id: &str, files: usize) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "UPDATE send_queue SET status = 'sending', error_msg = NULL,
                     payload_blob = COALESCE(payload_blob, x'01')
                 WHERE id = ?1 AND status IN ('waiting', 'sending') AND files_total = ?2",
                params![id, i64::try_from(files).unwrap_or(i64::MAX)],
            )
            .map(|n| n > 0)
        })
    }

    /// Takes file `index`, called `name`, out of a send that hasn't begun, so the others
    /// go without it. Its staged copy is deleted.
    pub(crate) fn drop_queued_file(&self, id: &str, index: usize, name: &str) -> Result<DroppedFile> {
        let conn = self.lock_conn()?;
        let tx = conn.unchecked_transaction()?;
        let raw =
            tx.query_row(&format!("{SELECT_SEND_QUEUE} WHERE id = ?1"), [id], raw_queue_row).optional()?;
        let Some((item, mut payload, _, _)) =
            raw.and_then(|mut raw| decode_queue_row(&tx, &self.queue_seal, &mut raw, false))
        else {
            return Ok(DroppedFile::TooLate);
        };
        let (QueuePayload::Files { files, .. } | QueuePayload::Folder { files, .. }) = &mut payload else {
            return Ok(DroppedFile::TooLate);
        };
        if item.started
            || item.status == QueueStatus::Sending
            || files.get(index).is_none_or(|file| file.name != name)
        {
            return Ok(DroppedFile::TooLate);
        }
        if files.len() == 1 {
            return Ok(DroppedFile::Last);
        }
        let dropped = files.remove(index);
        let (title, detail) = payload.title_and_detail();
        let (bytes_total, files_total) = payload.totals(None);
        let json = serde_json::to_string(&payload).map_err(|e| Error::Internal(e.to_string()))?;
        tx.execute(
            "UPDATE send_queue SET title = ?2, detail = ?3, payload_json = ?4, bytes_total = ?5,
                    files_total = ?6, staged_bytes = ?7
             WHERE id = ?1",
            params![
                id,
                title,
                detail,
                json,
                i64::try_from(bytes_total).unwrap_or(i64::MAX),
                i64::from(files_total),
                i64::try_from(payload.staged_bytes(None)).unwrap_or(i64::MAX),
            ],
        )?;
        tx.commit()?;
        drop(conn);
        // Once nothing refers to it any more.
        remove_staged_copy(self.data_dir.as_deref(), id, &dropped);
        Ok(DroppedFile::Dropped)
    }

    /// Transitions a queue item from `'waiting'` to `'sending'`.
    pub fn mark_queue_sending(&self, id: &str) -> Result<bool> {
        self.with(|c| {
            // Only a live item: one that just expired or failed stays that way.
            c.execute(
                "UPDATE send_queue SET status = 'sending', error_msg = NULL
                 WHERE id = ?1 AND status IN ('waiting', 'sending')",
                [id],
            )
            .map(|n| n > 0)
        })
    }

    /// Keeps the digests worked out for a send of files, so the next try doesn't read
    /// all of them again first.
    pub(crate) fn note_queue_digests(&self, id: &str, payload: &QueuePayload) -> Result<()> {
        if payload.kind().is_sealed() {
            return Ok(());
        }
        let json = serde_json::to_string(payload).map_err(|e| Error::Internal(e.to_string()))?;
        self.with(|c| {
            c.execute("UPDATE send_queue SET payload_json = ?2 WHERE id = ?1", params![id, json]).map(|_| ())
        })
    }

    /// Files of a waiting send changed since they were queued: `payload` has them as they
    /// are now. With `anew` it had begun, and does so once more: the other device may hold a
    /// part of the old files, so it hears another ID from now on ([`Self::begun_anew`]).
    /// `false` when it isn't waiting any more, or has another number of files by now.
    pub(crate) fn note_changed_files(&self, id: &str, payload: &QueuePayload, anew: bool) -> Result<bool> {
        let json = serde_json::to_string(payload).map_err(|e| Error::Internal(e.to_string()))?;
        let (bytes_total, files_total) = payload.totals(None);
        let begun = if anew { Some(vec![1, self.begun_anew(id)?.saturating_add(1)]) } else { None };
        self.with(|c| {
            c.execute(
                "UPDATE send_queue
                 SET payload_json = ?2, bytes_total = ?3, bytes_done = 0,
                     files_done = 0, payload_blob = COALESCE(?5, payload_blob)
                 WHERE id = ?1 AND files_total = ?4 AND status IN ('waiting', 'sending')",
                params![
                    id,
                    json,
                    i64::try_from(bytes_total).unwrap_or(i64::MAX),
                    i64::from(files_total),
                    begun
                ],
            )
            .map(|n| n > 0)
        })
    }

    /// How often the send `id` of files began anew, as they had changed.
    pub(crate) fn begun_anew(&self, id: &str) -> Result<u8> {
        self.with(|c| {
            let begun: Option<Option<Vec<u8>>> = c
                .query_row(
                    // Of the other kinds it's what they send.
                    &format!(
                        "SELECT payload_blob FROM send_queue WHERE id = ?1 AND {}",
                        QueueLane::Files.kind_sql()
                    ),
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(begun.flatten().and_then(|begun| begun.get(1).copied()).unwrap_or(0))
        })
    }

    /// Updates byte and file progress for an in-flight queue item.
    pub fn update_queue_progress(&self, id: &str, bytes_done: u64, files_done: u32) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "UPDATE send_queue SET bytes_done = ?2, files_done = ?3 WHERE id = ?1",
                params![id, bytes_done as i64, i64::from(files_done)],
            )
            .map(|n| n > 0)
        })
    }

    /// Removes a completed queue item from `send_queue` and returns its decoded `QueuePayload`
    /// after cleaning up any staged files.
    pub fn complete_queue_item(&self, id: &str) -> Result<Option<QueuePayload>> {
        let payload = self.with(|c| {
            let payload_json: Option<String> = c
                .query_row("SELECT payload_json FROM send_queue WHERE id = ?1", [id], |r| r.get(0))
                .optional()?;
            c.execute("DELETE FROM send_queue WHERE id = ?1", [id])?;
            Ok(payload_json.and_then(|j| self.queue_seal.payload(&j)))
        })?;
        cleanup_staged_payload(self.data_dir.as_deref(), id, payload.as_ref());
        Ok(payload)
    }

    /// Transitions a queue item back to `'waiting'` after a disconnect or transient error,
    /// recording `attempts` and `next_retry_ms`.
    pub fn mark_queue_retry_or_wait(
        &self,
        id: &str,
        attempts: u32,
        next_retry_ms: i64,
        last_error: Option<&str>,
    ) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "UPDATE send_queue
                 SET status = 'waiting', attempts = ?2, next_retry_ms = ?3, error_msg = ?4
                 WHERE id = ?1 AND status IN ('waiting', 'sending')",
                params![id, i64::from(attempts), next_retry_ms, last_error],
            )
            .map(|n| n > 0)
        })
    }

    /// Marks a queue item as permanently `'failed'`, and `why`.
    pub fn mark_queue_failed(&self, id: &str, why: &NotSent) -> Result<bool> {
        self.with(|c| {
            c.execute(
                "UPDATE send_queue
                 SET status = 'failed', next_retry_ms = 0, error_msg = ?2
                 WHERE id = ?1",
                params![id, why.to_string()],
            )
            .map(|n| n > 0)
        })
    }

    /// Resets a `'failed'` or `'expired'` queue item back to `'waiting'` with `attempts = 0`,
    /// `next_retry_ms = 0`, and a fresh `expires_at` window starting at `now_ms`.
    pub fn retry_queue_item(&self, id: &str, now_ms: i64) -> Result<bool> {
        let conn = self.lock_conn()?;
        let tx = conn.unchecked_transaction()?;
        let row: Option<(String, String, String, i64)> = tx
            .query_row(
                "SELECT peer_id, kind, status, staged_bytes FROM send_queue WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((peer_str, kind_str, status_str, bytes_total_raw)) = row else {
            return Ok(false);
        };
        if status_str != "failed" && status_str != "expired" {
            return Ok(false);
        }
        let kind = QueueKind::from_str_opt(&kind_str).unwrap_or(QueueKind::Files);
        let staged_bytes = u64::try_from(bytes_total_raw.max(0)).unwrap_or(0);
        if kind.is_clipboard() {
            tx.execute(
                "DELETE FROM send_queue
                 WHERE peer_id = ?1 AND status = 'waiting'
                   AND kind IN ('clipboard', 'clipboard_image')
                   AND id != ?2",
                params![peer_str, id],
            )?;
        }
        let active_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM send_queue WHERE status IN ('waiting', 'sending')",
            [],
            |r| r.get(0),
        )?;
        let active_count_usize = usize::try_from(active_count.max(0)).unwrap_or(usize::MAX);
        if active_count_usize >= MAX_QUEUE_ACTIVE_ITEMS {
            return Err(record_queue_full(
                kind,
                QueueFullError {
                    kind: QueueFullKind::TooManyItems,
                    requested: 1,
                    used: active_count_usize as u64,
                    limit: MAX_QUEUE_ACTIVE_ITEMS as u64,
                },
            ));
        }
        if staged_bytes > 0 {
            let active_file_bytes: i64 = tx.query_row(
                "SELECT COALESCE(SUM(staged_bytes), 0) FROM send_queue
                 WHERE status IN ('waiting', 'sending')
                   AND kind IN ('files', 'folder', 'handoff_document', 'recording', 'clipboard_image')",
                [],
                |r| r.get(0),
            )?;
            let current_bytes = u64::try_from(active_file_bytes.max(0)).unwrap_or(u64::MAX);
            if current_bytes.saturating_add(staged_bytes) > MAX_QUEUE_ACTIVE_BYTES {
                return Err(record_queue_full(
                    kind,
                    QueueFullError {
                        kind: QueueFullKind::BytesLimit,
                        requested: staged_bytes,
                        used: current_bytes,
                        limit: MAX_QUEUE_ACTIVE_BYTES,
                    },
                ));
            }
        }
        let expires_at = now_ms.saturating_add(kind.ttl_ms_for(peer_sleeps_conn(&tx, &peer_str)?));
        let updated = tx.execute(
            "UPDATE send_queue
             SET status = 'waiting', attempts = 0, next_retry_ms = 0,
                 expires_at = ?2, error_msg = NULL, bytes_done = 0, files_done = 0
             WHERE id = ?1",
            params![id, expires_at],
        )?;
        tx.execute("DELETE FROM meta WHERE key = 'paused_send:' || ?1", [id])?;
        tx.commit()?;
        Ok(updated > 0)
    }

    /// Resets all `'failed'` and `'expired'` items (for `peer` when `Some`, or all peers when `None`)
    /// back to `'waiting'` with fresh TTLs. Returns the count of reset items.
    pub fn retry_all_failed_queue_items(&self, peer: Option<&DeviceId>, now_ms: i64) -> Result<u32> {
        let conn = self.lock_conn()?;
        let rows: Vec<(String, String, String, i64)> = if let Some(p) = peer {
            let peer_str = p.to_string();
            let mut stmt = conn.prepare_cached(
                "SELECT id, peer_id, kind, staged_bytes FROM send_queue
                 WHERE peer_id = ?1 AND status IN ('failed', 'expired')
                 ORDER BY seq ASC",
            )?;
            let mapped = stmt.query_map([&peer_str], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            mapped.collect::<rusqlite::Result<Vec<_>>>()?
        } else {
            let mut stmt = conn.prepare_cached(
                "SELECT id, peer_id, kind, staged_bytes FROM send_queue
                 WHERE status IN ('failed', 'expired')
                 ORDER BY seq ASC",
            )?;
            let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            mapped.collect::<rusqlite::Result<Vec<_>>>()?
        };
        if rows.is_empty() {
            return Ok(0);
        }
        let tx = conn.unchecked_transaction()?;
        let mut count = 0u32;
        for (id, peer_str, kind_str, bytes_total_raw) in rows {
            let kind = QueueKind::from_str_opt(&kind_str).unwrap_or(QueueKind::Files);
            let staged_bytes = u64::try_from(bytes_total_raw.max(0)).unwrap_or(0);
            if kind.is_clipboard() {
                tx.execute(
                    "DELETE FROM send_queue
                     WHERE peer_id = ?1 AND status = 'waiting'
                       AND kind IN ('clipboard', 'clipboard_image')
                       AND id != ?2",
                    params![peer_str, id],
                )?;
            }
            let active_count: i64 = tx.query_row(
                "SELECT COUNT(*) FROM send_queue WHERE status IN ('waiting', 'sending')",
                [],
                |r| r.get(0),
            )?;
            let active_count_u64 = u64::try_from(active_count.max(0)).unwrap_or(u64::MAX);
            if usize::try_from(active_count.max(0)).unwrap_or(usize::MAX) >= MAX_QUEUE_ACTIVE_ITEMS {
                let _ = record_queue_full(
                    kind,
                    QueueFullError {
                        kind: QueueFullKind::TooManyItems,
                        requested: 1,
                        used: active_count_u64,
                        limit: MAX_QUEUE_ACTIVE_ITEMS as u64,
                    },
                );
                break;
            }
            if staged_bytes > 0 {
                let active_file_bytes: i64 = tx.query_row(
                    "SELECT COALESCE(SUM(staged_bytes), 0) FROM send_queue
                     WHERE status IN ('waiting', 'sending')
                       AND kind IN ('files', 'folder', 'handoff_document', 'recording', 'clipboard_image')",
                    [],
                    |r| r.get(0),
                )?;
                let current_bytes = u64::try_from(active_file_bytes.max(0)).unwrap_or(u64::MAX);
                if current_bytes.saturating_add(staged_bytes) > MAX_QUEUE_ACTIVE_BYTES {
                    let _ = record_queue_full(
                        kind,
                        QueueFullError {
                            kind: QueueFullKind::BytesLimit,
                            requested: staged_bytes,
                            used: current_bytes,
                            limit: MAX_QUEUE_ACTIVE_BYTES,
                        },
                    );
                    continue;
                }
            }
            let expires_at = now_ms.saturating_add(kind.ttl_ms_for(peer_sleeps_conn(&tx, &peer_str)?));
            let updated = tx.execute(
                "UPDATE send_queue
                 SET status = 'waiting', attempts = 0, next_retry_ms = 0,
                     expires_at = ?2, error_msg = NULL, bytes_done = 0, files_done = 0
                 WHERE id = ?1",
                params![id, expires_at],
            )?;
            tx.execute("DELETE FROM meta WHERE key = 'paused_send:' || ?1", [&id])?;
            count = count.saturating_add(u32::try_from(updated).unwrap_or(0));
        }
        tx.commit()?;
        Ok(count)
    }

    /// Deletes a queue item by `id`, cleans up any staged files, and returns its `(QueueItem, QueuePayload)`.
    pub fn remove_queue_item(&self, id: &str) -> Result<Option<(QueueItem, QueuePayload)>> {
        let removed = self.with(|c| {
            let raw =
                c.query_row(&format!("{SELECT_SEND_QUEUE} WHERE id = ?1"), [id], raw_queue_row).optional()?;
            let Some(mut raw) = raw else {
                return Ok(None);
            };
            c.execute("DELETE FROM send_queue WHERE id = ?1", [id])?;
            Ok(decode_queue_row(c, &self.queue_seal, &mut raw, false)
                .map(|(item, payload, _, _)| (item, payload)))
        })?;
        if let Some((_, ref payload)) = removed {
            cleanup_staged_payload(self.data_dir.as_deref(), id, Some(payload));
        } else {
            cleanup_staged_payload(self.data_dir.as_deref(), id, None);
        }
        Ok(removed)
    }

    /// Deletes a queue item by `id` only if it belongs to `peer`, cleans up any
    /// staged files for that item, and returns its `(QueueItem, QueuePayload)`.
    pub fn remove_queue_item_for_peer(
        &self,
        id: &str,
        peer: &DeviceId,
    ) -> Result<Option<(QueueItem, QueuePayload)>> {
        let peer_str = peer.to_string();
        let (existed, removed) = self.with(|c| {
            let raw = c
                .query_row(
                    &format!("{SELECT_SEND_QUEUE} WHERE id = ?1 AND peer_id = ?2"),
                    params![id, peer_str],
                    raw_queue_row,
                )
                .optional()?;
            let Some(mut raw) = raw else {
                return Ok((false, None));
            };
            c.execute("DELETE FROM send_queue WHERE id = ?1 AND peer_id = ?2", params![id, peer_str])?;
            Ok((
                true,
                decode_queue_row(c, &self.queue_seal, &mut raw, false)
                    .map(|(item, payload, _, _)| (item, payload)),
            ))
        })?;
        if existed {
            cleanup_staged_payload(self.data_dir.as_deref(), id, removed.as_ref().map(|(_, p)| p));
        }
        Ok(removed)
    }

    /// Removes all `'failed'` and `'expired'` items (for `peer` when `Some`, or all peers when `None`),
    /// cleans up their staged files, and returns their `(id, payload)` pairs.
    pub fn clear_finished_queue_items(&self, peer: Option<&DeviceId>) -> Result<Vec<(String, QueuePayload)>> {
        let rows: Vec<(String, String)> = self.with(|c| {
            let rows: Vec<(String, String)> = if let Some(p) = peer {
                let peer_str = p.to_string();
                let mut stmt = c.prepare_cached(
                    "SELECT id, payload_json FROM send_queue
                     WHERE peer_id = ?1 AND status IN ('failed', 'expired')",
                )?;
                let mapped = stmt.query_map([&peer_str], |r| Ok((r.get(0)?, r.get(1)?)))?;
                mapped.collect::<rusqlite::Result<Vec<_>>>()?
            } else {
                let mut stmt = c.prepare_cached(
                    "SELECT id, payload_json FROM send_queue
                     WHERE status IN ('failed', 'expired')",
                )?;
                let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                mapped.collect::<rusqlite::Result<Vec<_>>>()?
            };
            if rows.is_empty() {
                return Ok(Vec::new());
            }
            if let Some(p) = peer {
                c.execute(
                    "DELETE FROM send_queue WHERE peer_id = ?1 AND status IN ('failed', 'expired')",
                    [p.to_string()],
                )?;
            } else {
                c.execute("DELETE FROM send_queue WHERE status IN ('failed', 'expired')", [])?;
            }
            Ok(rows)
        })?;
        Ok(self.drop_staged(rows))
    }

    /// The payloads of queue rows just deleted, `(id, payload_json)`, once
    /// their staged copies are removed. Each row's staging folder goes even
    /// when its payload can't be read back; that row is left out of the list.
    pub(super) fn drop_staged(&self, rows: Vec<(String, String)>) -> Vec<(String, QueuePayload)> {
        let mut dropped = Vec::with_capacity(rows.len());
        // After the commit: files are only removed once nothing refers to them.
        for (id, json) in rows {
            let payload = self.queue_seal.payload(&json);
            cleanup_staged_payload(self.data_dir.as_deref(), &id, payload.as_ref());
            if let Some(payload) = payload {
                dropped.push((id, payload));
            }
        }
        dropped
    }
}

/// Records a send-queue refusal in health diagnostics and logs (without file
/// names) and wraps it in [`Error::QueueFull`].
pub(crate) fn record_queue_full(kind: QueueKind, err: QueueFullError) -> Error {
    let feature = if kind.is_clipboard() {
        crate::diag::health::Feature::Clipboard
    } else {
        crate::diag::health::Feature::Files
    };
    crate::diag::health::count(feature, crate::diag::health::Code::QueueFull);
    tracing::warn!(
        kind = ?err.kind,
        requested = err.requested,
        used = err.used,
        limit = err.limit,
        "send queue refused item"
    );
    Error::QueueFull(err)
}

pub(super) const fn bytes_from_len(len: usize) -> u64 {
    len as u64
}

/// How often, and how many times, a staged copy that couldn't be removed is tried again.
const STAGE_CLEANUP_EVERY: std::time::Duration = std::time::Duration::from_millis(100);
const STAGE_CLEANUP_TRIES: u32 = 100;

pub(super) fn cleanup_staged_payload(data_dir: Option<&Path>, id: &str, payload: Option<&QueuePayload>) {
    // Staged copies live in `<data_dir>/queue_staging/<id>/` and nowhere else,
    // so nothing outside it is deleted, whatever a (damaged) row says.
    let Some(dir) = data_dir else { return };
    if id.is_empty() || id == "." || id == ".." || id.contains(['/', '\\']) {
        return;
    }
    let stage = dir.join("queue_staging").join(id);
    if std::fs::remove_dir_all(&stage).is_err() && stage.exists() {
        // On Windows a file still open (the send that just finished letting go
        // of it) can't be deleted yet: try again for a while, off this thread,
        // so the copy isn't left behind for good.
        let stage = stage.clone();
        let _ = std::thread::Builder::new().name("queue-cleanup".into()).spawn(move || {
            for _ in 0..STAGE_CLEANUP_TRIES {
                std::thread::sleep(STAGE_CLEANUP_EVERY);
                if std::fs::remove_dir_all(&stage).is_ok() || !stage.exists() {
                    return;
                }
            }
            tracing::debug!("a staged copy couldn't be removed");
        });
    }
    if let Some(p) = payload {
        for spec in p.files_vec() {
            remove_staged_copy(data_dir, id, &spec);
        }
    }
}

/// Deletes the copy made of one file of send `id`, if there is one in its own folder.
fn remove_staged_copy(data_dir: Option<&Path>, id: &str, spec: &QueuedFileSpec) {
    let Some(dir) = data_dir else { return };
    let inside = spec.path.starts_with(dir.join("queue_staging").join(id))
        && !spec.path.components().any(|c| matches!(c, std::path::Component::ParentDir));
    if spec.staged && inside {
        let _ = std::fs::remove_file(&spec.path);
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum FileIdentityKey<'a> {
    Uri { uri: &'a str, folder: Option<&'a str>, size: u64, mtime_ms: i64 },
    Path { path: &'a Path, folder: Option<&'a str>, size: u64, mtime_ms: i64 },
    Staged { name: &'a str, folder: Option<&'a str>, size: u64, blake3: &'a str },
}

fn file_identity_key(spec: &QueuedFileSpec) -> Option<FileIdentityKey<'_>> {
    if let Some(uri) = spec.uri.as_deref().filter(|u| !u.is_empty()) {
        return Some(FileIdentityKey::Uri {
            uri,
            folder: spec.folder.as_deref(),
            size: spec.size,
            mtime_ms: spec.mtime_ms,
        });
    }
    if !spec.staged && !spec.path.as_os_str().is_empty() {
        return Some(FileIdentityKey::Path {
            path: spec.path.as_path(),
            folder: spec.folder.as_deref(),
            size: spec.size,
            mtime_ms: spec.mtime_ms,
        });
    }
    if spec.staged {
        return spec.blake3.as_deref().filter(|h| !h.is_empty()).map(|blake3| FileIdentityKey::Staged {
            name: spec.name.as_str(),
            folder: spec.folder.as_deref(),
            size: spec.size,
            blake3,
        });
    }
    None
}

fn same_file_specs(a: &[QueuedFileSpec], b: &[QueuedFileSpec]) -> bool {
    if a.is_empty() || a.len() != b.len() {
        return false;
    }
    let (Some(mut keys_a), Some(mut keys_b)) = (
        a.iter().map(file_identity_key).collect::<Option<Vec<_>>>(),
        b.iter().map(file_identity_key).collect::<Option<Vec<_>>>(),
    ) else {
        return false;
    };
    keys_a.sort();
    keys_b.sort();
    keys_a == keys_b
}

/// Whether two file-backed outgoing queue payloads represent the exact same send.
fn same_active_file_payload(existing: &QueuePayload, incoming: &QueuePayload) -> bool {
    match (existing, incoming) {
        (
            QueuePayload::Files { files: a, share_on_arrival: sa },
            QueuePayload::Files { files: b, share_on_arrival: sb },
        ) => sa == sb && same_file_specs(a, b),
        (
            QueuePayload::Folder { root_name: ra, files: a, share_on_arrival: sa },
            QueuePayload::Folder { root_name: rb, files: b, share_on_arrival: sb },
        ) => ra == rb && sa == sb && same_file_specs(a, b),
        (QueuePayload::HandoffDocument { file: a, .. }, QueuePayload::HandoffDocument { file: b, .. }) => {
            same_file_specs(std::slice::from_ref(a), std::slice::from_ref(b))
        }
        (QueuePayload::Recording { file: a, .. }, QueuePayload::Recording { file: b, .. }) => {
            same_file_specs(std::slice::from_ref(a), std::slice::from_ref(b))
        }
        _ => false,
    }
}
