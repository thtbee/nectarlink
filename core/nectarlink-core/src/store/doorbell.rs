// SPDX-License-Identifier: MPL-2.0
//! A PC's doorbell keys and counters (`crate::doorbell`), one set for each
//! paired iPhone: the key in use, a new one until it's first heard of, the last
//! counter sent and the last one heard. Keys are sealed like queued content.
//! On both sides, that the other device hasn't heard yet that it ended.

use super::*;

/// What makes a doorbell, by what it is.
const KINDS: [&str; 4] = [KEY, NEW_KEY, SENT, HEARD];
const KEY: &str = "doorbell";
const NEW_KEY: &str = "doorbell_new";
const SENT: &str = "doorbell_sent";
const HEARD: &str = "doorbell_heard";
/// The end is still to be told.
const ENDED: &str = "doorbell_ended";

/// What a hello was made with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Heard {
    KeyInUse,
    /// The key offered last: it's the one in use from now on.
    NewKey,
}

fn at(kind: &str, peer: &DeviceId) -> String {
    format!("{kind}:{peer}")
}

fn drop_kinds(conn: &Connection, kinds: &[&str], peer: &DeviceId) -> rusqlite::Result<()> {
    for kind in kinds {
        conn.execute("DELETE FROM meta WHERE key = ?1", [at(kind, peer)])?;
    }
    Ok(())
}

/// Removes everything kept for `peer`, with its pairing.
pub(super) fn forget(conn: &Connection, peer: &DeviceId) -> rusqlite::Result<()> {
    drop_kinds(conn, &KINDS, peer)?;
    drop_kinds(conn, &[ENDED], peer)
}

fn text(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()
}

fn put(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

fn counter(conn: &Connection, key: &str) -> rusqlite::Result<u64> {
    Ok(text(conn, key)?.and_then(|v| v.parse().ok()).unwrap_or(0))
}

impl Store {
    fn sealed_secret(&self, secret: &[u8; 32]) -> Result<String> {
        let sealed = self.queue_seal.seal(secret)?;
        Ok(format!("{SEALED_PREFIX}{}", data_encoding::BASE64.encode(&sealed)))
    }

    fn opened_secret(&self, value: &str) -> Option<[u8; 32]> {
        let sealed = data_encoding::BASE64.decode(value.strip_prefix(SEALED_PREFIX)?.as_bytes()).ok()?;
        self.queue_seal.open(&sealed)?.try_into().ok()
    }

    /// The key shared with `peer`, once it was heard of.
    pub(crate) fn doorbell_key(&self, peer: &DeviceId) -> Result<Option<[u8; 32]>> {
        let stored = self.with(|c| text(c, &at(KEY, peer)))?;
        Ok(stored.and_then(|value| self.opened_secret(&value)))
    }

    /// A key given to `peer`. The one before stays in use until something made
    /// with this one is heard ([`Store::take_doorbell_hello`]).
    pub(crate) fn offer_doorbell_key(&self, peer: &DeviceId, key: &[u8; 32]) -> Result<()> {
        if !self.is_paired(peer)? {
            return Ok(());
        }
        let value = self.sealed_secret(key)?;
        self.with(|c| put(c, &at(NEW_KEY, peer), &value))
    }

    /// The key for `peer` and the counter of the next ring, which counts as sent
    /// from now on.
    pub(crate) fn next_ring(&self, peer: &DeviceId) -> Result<Option<([u8; 32], u64)>> {
        let Some(key) = self.doorbell_key(peer)? else { return Ok(None) };
        let next = self.with(|c| {
            let next = crate::doorbell::next_counter(counter(c, &at(SENT, peer))?);
            put(c, &at(SENT, peer), &next.to_string())?;
            Ok(next)
        })?;
        Ok(Some((key, next)))
    }

    /// Whether a hello is `peer`'s: `check` gets a key and the last counter
    /// heard with it, and gives the counter of what was heard. The same one
    /// isn't taken twice.
    pub(crate) fn take_doorbell_hello(
        &self,
        peer: &DeviceId,
        check: impl Fn(&[u8; 32], u64) -> Option<u64>,
    ) -> Result<Option<Heard>> {
        let (key, new, heard) = self.with(|c| {
            Ok((text(c, &at(KEY, peer))?, text(c, &at(NEW_KEY, peer))?, counter(c, &at(HEARD, peer))?))
        })?;
        let open = |value: &Option<String>| value.as_deref().and_then(|v| self.opened_secret(v));
        if let Some(count) = open(&key).and_then(|key| check(&key, heard)) {
            self.with(|c| put(c, &at(HEARD, peer), &count.to_string()))?;
            return Ok(Some(Heard::KeyInUse));
        }
        let Some(count) = open(&new).and_then(|new| check(&new, 0)) else { return Ok(None) };
        let new = new.unwrap_or_default();
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            drop_kinds(&tx, &KINDS, peer)?;
            put(&tx, &at(KEY, peer), &new)?;
            put(&tx, &at(HEARD, peer), &count.to_string())?;
            tx.commit()?;
            Ok(())
        })?;
        Ok(Some(Heard::NewKey))
    }

    pub(crate) fn forget_doorbell(&self, peer: &DeviceId) -> Result<()> {
        self.with(|c| drop_kinds(c, &KINDS, peer))
    }

    /// Whether `peer` hasn't heard yet that its doorbell ended.
    pub(crate) fn owes_doorbell_end(&self, peer: &DeviceId) -> Result<bool> {
        self.with(|c| Ok(text(c, &at(ENDED, peer))?.is_some()))
    }

    pub(crate) fn owe_doorbell_end(&self, peer: &DeviceId, owed: bool) -> Result<()> {
        if owed && !self.is_paired(peer)? {
            return Ok(());
        }
        self.with(|c| if owed { put(c, &at(ENDED, peer), "1") } else { drop_kinds(c, &[ENDED], peer) })
    }

    /// When the newest thing waiting to be sent to `peer` was queued, or the newest of the
    /// chat's `notes` written, if they count.
    ///
    /// A note waits for as long as it takes, but isn't rung for longer than a link is. Its
    /// time is when it was written, so changing it is nothing new.
    pub(crate) fn newest_waiting(&self, peer: &DeviceId, notes: bool, now_ms: i64) -> Result<Option<i64>> {
        let queued: Option<i64> = self.with(|c| {
            c.query_row(
                &format!(
                    "SELECT MAX(created_at) FROM send_queue WHERE peer_id = ?1 AND status = 'waiting'
                     AND NOT (error_msg IS ?2 AND next_retry_ms > ?3) AND NOT {IS_PAUSED}"
                ),
                params![peer.to_string(), UNREADABLE, now_ms],
                |r| r.get(0),
            )
        })?;
        let note = if notes {
            let since = now_ms.saturating_sub(QueueKind::Link.ttl_ms_for(true)) / 1000;
            // Its time is a whole second: the end of it, or one written right after something
            // else would seem to be older.
            self.newest_waiting_note(peer, since)?.map(|at| at.saturating_mul(1000).saturating_add(999))
        } else {
            None
        };
        Ok(queued.max(note))
    }
}
