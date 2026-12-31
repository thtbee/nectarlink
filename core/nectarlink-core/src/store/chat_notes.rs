// SPDX-License-Identifier: MPL-2.0
//! The notes of a chat that haven't gone out yet (`crate::chat`).
//!
//! A note waits in its own timeline row, which `target` marks (nothing else uses that
//! column of a note): its text and whether it still has to go are one row, so writing,
//! changing, deleting, clearing and moving it to a device paired again can never leave
//! one without the other. It's no table or queue of its own, so an older version still
//! opens the database: it shows the note as any other and doesn't send it, and the note
//! goes out once this version runs again.

use super::*;
use crate::timeline::{NOTE_FAILED, NOTE_SENDING, NOTE_WAITING, NoteState, note_state};

/// This device's own notes, whatever their state.
const OWN_NOTE: &str = "kind = 'message' AND incoming = 0 AND ref_id GLOB 'chat:?*'";

/// The notes the device may have already, or may not: they were on their way at least
/// once, and no answer said they arrived.
const MAYBE_THERE: &str = "target IN ('sending', 'failed')";

/// The last notes from a device that are remembered by ID. It sends one after another
/// and only repeats the one it got no answer for, so the last few are plenty.
const SEEN_NOTES: usize = 64;

/// The deletes kept for one device, newest first.
const MAX_OWED_DELETES: usize = 500;

/// Where [`Store::note_seen`] keeps the notes a device sent last.
pub(super) fn chat_seen_key(peer: &DeviceId) -> String {
    format!("chat_seen:{peer}")
}

/// Where [`Store::owed_note_deletes`] are kept.
pub(super) fn chat_deletes_key(peer: &DeviceId) -> String {
    format!("chat_deletes:{peer}")
}

/// The note to send next.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct WaitingNote {
    pub id: String,
    pub text: String,
    /// It was sent before, without an answer: the device may have it, with an older text.
    pub tried: bool,
}

/// Never prints the note's text (protocol v0 §11).
impl std::fmt::Debug for WaitingNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WaitingNote")
            .field("id", &self.id)
            .field("tried", &self.tried)
            .finish_non_exhaustive()
    }
}

/// The IDs under `key` in `meta`, oldest first. An ID has no spaces.
fn read_ids(c: &Connection, key: &str) -> rusqlite::Result<Vec<String>> {
    let kept: Option<String> =
        c.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()?;
    Ok(kept.unwrap_or_default().split_whitespace().map(str::to_owned).collect())
}

/// Keeps the last `most` of `ids` under `key`, or nothing when there are none.
fn write_ids(c: &Connection, key: &str, ids: &[String], most: usize) -> rusqlite::Result<()> {
    if ids.is_empty() {
        return c.execute("DELETE FROM meta WHERE key = ?1", [key]).map(|_| ());
    }
    c.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, ids[ids.len().saturating_sub(most)..].join(" ")],
    )
    .map(|_| ())
}

/// Notes that `device` has to be told to delete the notes `refs` (`chat:<id>`). Not one that
/// isn't paired any more: nothing would ever tell it, or take the IDs away again.
fn owe_deletes(c: &Connection, device: &DeviceId, refs: &[String]) -> rusqlite::Result<()> {
    if refs.is_empty() || !is_peer(c, device)? {
        return Ok(());
    }
    let key = chat_deletes_key(device);
    let mut ids = read_ids(c, &key)?;
    for id in refs.iter().filter_map(|r| r.strip_prefix("chat:")) {
        if !ids.iter().any(|owed| owed == id) {
            ids.push(id.to_owned());
        }
    }
    write_ids(c, &key, &ids, MAX_OWED_DELETES)
}

fn is_peer(c: &Connection, device: &DeviceId) -> rusqlite::Result<bool> {
    c.query_row("SELECT 1 FROM peers WHERE id = ?1", [device.as_bytes().as_slice()], |_| Ok(()))
        .optional()
        .map(|row| row.is_some())
}

/// Forgets the deletes owed to devices that aren't paired any more, which a version before
/// this one could note after the unpairing.
pub(super) fn forget_unpaired_deletes(c: &Connection) -> rusqlite::Result<()> {
    let keys: Vec<String> = c
        .prepare("SELECT key FROM meta WHERE key GLOB 'chat_deletes:*'")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for key in keys {
        let device = key.strip_prefix("chat_deletes:").and_then(|id| id.parse::<DeviceId>().ok());
        if !device.map_or(Ok(false), |device| is_peer(c, &device))? {
            c.execute("DELETE FROM meta WHERE key = ?1", [&key])?;
        }
    }
    Ok(())
}

/// Before the notes `which` (an SQL condition on `?1`) of any chat are deleted: owes each
/// device the deletes of those it may have got.
pub(super) fn owe_deletes_of(
    c: &Connection,
    which: &str,
    value: impl rusqlite::ToSql,
) -> rusqlite::Result<()> {
    let rows: Vec<(Vec<u8>, String)> = {
        let mut stmt = c.prepare(&format!(
            "SELECT device_id, ref_id FROM timeline WHERE {OWN_NOTE} AND {MAYBE_THERE} AND ({which})"
        ))?;
        stmt.query_map([value], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?
    };
    let mut by_device: HashMap<DeviceId, Vec<String>> = HashMap::new();
    for (device, ref_id) in rows {
        if let Ok(device) = <[u8; 32]>::try_from(device) {
            by_device.entry(DeviceId(device)).or_default().push(ref_id);
        }
    }
    for (device, refs) in &by_device {
        owe_deletes(c, device, refs)?;
    }
    Ok(())
}

/// The device is being unpaired: what never reached it stays in the chat as not sent,
/// and what was owed to it is forgotten.
pub(super) fn give_up_notes(c: &Connection, device: &DeviceId) -> rusqlite::Result<()> {
    c.execute(
        &format!(
            "UPDATE timeline SET target = '{NOTE_FAILED}'
             WHERE {OWN_NOTE} AND device_id = ?1 AND target IN ('{NOTE_WAITING}', '{NOTE_SENDING}')"
        ),
        [device.as_bytes().as_slice()],
    )?;
    c.execute("DELETE FROM meta WHERE key = ?1", [chat_seen_key(device)])?;
    c.execute("DELETE FROM meta WHERE key = ?1", [chat_deletes_key(device)])?;
    Ok(())
}

/// An older copy of the database is back: the notes that waited in it may have gone out since.
/// None goes by itself. With the newer database attached as `newer`, those that arrived show so.
pub(super) fn pause_notes(c: &Connection, newer: bool) -> rusqlite::Result<()> {
    let waiting = format!("{OWN_NOTE} AND target IN ('{NOTE_WAITING}', '{NOTE_SENDING}')");
    if newer {
        c.execute(
            &format!(
                "UPDATE main.timeline SET target = '' WHERE {waiting} AND EXISTS (
                     SELECT 1 FROM newer.timeline n WHERE n.ref_id = main.timeline.ref_id
                        AND n.device_id = main.timeline.device_id AND n.target = '')"
            ),
            [],
        )?;
    }
    c.execute(&format!("UPDATE main.timeline SET target = '{NOTE_FAILED}' WHERE {waiting}"), []).map(drop)
}

impl Store {
    /// How long the texts of the notes still to go to `device` are, in bytes, oldest first.
    pub(crate) fn waiting_note_sizes(&self, device: &DeviceId) -> Result<Vec<u64>> {
        self.with(|c| {
            let mut stmt = c.prepare(&format!(
                "SELECT length(CAST(detail AS BLOB)) FROM timeline
                 WHERE {OWN_NOTE} AND device_id = ?1 AND target IN ('{NOTE_WAITING}', '{NOTE_SENDING}')
                 ORDER BY id"
            ))?;
            stmt.query_map([device.as_bytes().as_slice()], |r| r.get::<_, i64>(0).map(i64::unsigned_abs))?
                .collect()
        })
    }

    /// When the newest note still to go to `device` was written, in Unix seconds, if that's
    /// not before `since`.
    pub(super) fn newest_waiting_note(&self, device: &DeviceId, since: i64) -> Result<Option<i64>> {
        self.with(|c| {
            c.query_row(
                &format!(
                    "SELECT MAX(timestamp) FROM timeline
                     WHERE {OWN_NOTE} AND device_id = ?1 AND timestamp >= ?2
                       AND target IN ('{NOTE_WAITING}', '{NOTE_SENDING}')"
                ),
                params![device.as_bytes().as_slice(), since],
                |r| r.get(0),
            )
        })
    }

    /// The oldest note still to go to `device`, marked as on its way in the same step: a
    /// note deleted before this is never taken, and one deleted or changed after it is
    /// known to have gone out, whatever happens to this process.
    pub(crate) fn take_waiting_note(&self, device: &DeviceId) -> Result<Option<WaitingNote>> {
        self.with(|c| {
            let found: Option<(i64, String, String, String)> = c
                .query_row(
                    &format!(
                        "SELECT id, ref_id, detail, target FROM timeline
                         WHERE {OWN_NOTE} AND device_id = ?1
                           AND target IN ('{NOTE_WAITING}', '{NOTE_SENDING}')
                         ORDER BY id LIMIT 1"
                    ),
                    [device.as_bytes().as_slice()],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            let Some((row, ref_id, text, target)) = found else { return Ok(None) };
            let tried = target == NOTE_SENDING;
            if !tried {
                c.execute("UPDATE timeline SET target = ?2 WHERE id = ?1", params![row, NOTE_SENDING])?;
            }
            let id = ref_id.strip_prefix("chat:").unwrap_or(&ref_id).to_owned();
            Ok(Some(WaitingNote { id, text, tried }))
        })
    }

    /// `device` has `note` with this text. `false` when it was changed or deleted since it
    /// was taken: then it isn't settled, and the next pass sends what's new.
    pub(crate) fn note_arrived(&self, device: &DeviceId, note: &WaitingNote) -> Result<bool> {
        self.settle_note(device, note, "")
    }

    /// `device` turned `note` down for good. `false` as in [`Self::note_arrived`].
    pub(crate) fn note_turned_down(&self, device: &DeviceId, note: &WaitingNote) -> Result<bool> {
        self.settle_note(device, note, NOTE_FAILED)
    }

    fn settle_note(&self, device: &DeviceId, note: &WaitingNote, target: &str) -> Result<bool> {
        self.with(|c| {
            c.execute(
                &format!(
                    "UPDATE timeline SET target = ?4
                     WHERE {OWN_NOTE} AND device_id = ?1 AND ref_id = ?2 AND detail = ?3
                       AND target = '{NOTE_SENDING}'"
                ),
                params![device.as_bytes().as_slice(), crate::chat::ref_id(&note.id), note.text, target],
            )
            .map(|n| n > 0)
        })
    }

    /// `device` turned out not to take notes: none of the waiting ones can go. How many.
    pub(crate) fn waiting_notes_cant_go(&self, device: &DeviceId) -> Result<usize> {
        self.with(|c| {
            c.execute(
                &format!(
                    "UPDATE timeline SET target = '{NOTE_FAILED}'
                     WHERE {OWN_NOTE} AND device_id = ?1 AND target IN ('{NOTE_WAITING}', '{NOTE_SENDING}')"
                ),
                [device.as_bytes().as_slice()],
            )
        })
    }

    /// Lets a note that couldn't be sent wait again. Whether there was one.
    pub(crate) fn retry_note(&self, device: &DeviceId, ref_id: &str) -> Result<bool> {
        self.with(|c| {
            // As on its way, not as new: an earlier try may have arrived after all.
            c.execute(
                &format!(
                    "UPDATE timeline SET target = '{NOTE_SENDING}'
                     WHERE {OWN_NOTE} AND device_id = ?1 AND ref_id = ?2 AND target = '{NOTE_FAILED}'"
                ),
                params![device.as_bytes().as_slice(), ref_id],
            )
            .map(|n| n > 0)
        })
    }

    /// Changes the text of a note this device wrote; how it stood then, or `None` when
    /// there's no such note. One that couldn't be sent waits again, with its new text.
    pub(crate) fn edit_own_note(
        &self,
        device: &DeviceId,
        ref_id: &str,
        text: &str,
    ) -> Result<Option<NoteState>> {
        self.with(|c| {
            let found: Option<(i64, String)> = c
                .query_row(
                    &format!(
                        "SELECT id, target FROM timeline WHERE {OWN_NOTE} AND device_id = ?1 AND ref_id = ?2"
                    ),
                    params![device.as_bytes().as_slice(), ref_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((row, target)) = found else { return Ok(None) };
            let next = if target == NOTE_FAILED { NOTE_SENDING } else { target.as_str() };
            c.execute(
                "UPDATE timeline SET detail = ?2, target = ?3 WHERE id = ?1",
                params![row, text, next],
            )?;
            Ok(Some(note_state(&target)))
        })
    }

    /// Deletes a note in the chat with `device`, either one's; how it stood, or `None`
    /// when there's no such note. If it was on its way, `device` is owed the delete
    /// ([`Self::owed_note_deletes`]) from the same step on.
    pub(crate) fn delete_note_here(&self, device: &DeviceId, ref_id: &str) -> Result<Option<NoteState>> {
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let target: Option<String> = tx
                .query_row(
                    "SELECT target FROM timeline WHERE kind = 'message' AND device_id = ?1 AND ref_id = ?2",
                    params![device.as_bytes().as_slice(), ref_id],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(target) = target else { return Ok(None) };
            if target == NOTE_SENDING || target == NOTE_FAILED {
                owe_deletes(&tx, device, &[ref_id.to_owned()])?;
            }
            tx.execute(
                "DELETE FROM timeline WHERE kind = 'message' AND device_id = ?1 AND ref_id = ?2",
                params![device.as_bytes().as_slice(), ref_id],
            )?;
            tx.commit()?;
            Ok(Some(note_state(&target)))
        })
    }

    /// The notes `device` may have got although they were deleted here before it said so.
    pub(crate) fn owed_note_deletes(&self, device: &DeviceId) -> Result<Vec<String>> {
        self.with(|c| read_ids(c, &chat_deletes_key(device)))
    }

    /// `device` was told to delete `ids`. Ones noted meanwhile stay.
    pub(crate) fn note_deletes_told(&self, device: &DeviceId, ids: &[String]) -> Result<()> {
        self.with(|c| {
            let key = chat_deletes_key(device);
            let mut owed = read_ids(c, &key)?;
            owed.retain(|id| !ids.contains(id));
            write_ids(c, &key, &owed, MAX_OWED_DELETES)
        })
    }

    /// Whether `device` sent note `id` before, also when it was deleted here since: sent
    /// again after a lost answer, it doesn't come back.
    pub(crate) fn note_seen(&self, device: &DeviceId, id: &str) -> Result<bool> {
        self.with(|c| Ok(read_ids(c, &chat_seen_key(device))?.iter().any(|seen| seen == id)))
    }

    /// Remembers that `device` sent note `id`.
    pub(crate) fn remember_note(&self, device: &DeviceId, id: &str) -> Result<()> {
        self.with(|c| {
            let key = chat_seen_key(device);
            let mut seen = read_ids(c, &key)?;
            if seen.iter().any(|s| s == id) {
                return Ok(());
            }
            seen.push(id.to_owned());
            write_ids(c, &key, &seen, SEEN_NOTES)
        })
    }
}
