// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Schema migrations, applied in order. Index + 1 is the schema version.
pub(super) const MIGRATIONS: &[&str] = &[
    // v1: trust store
    "CREATE TABLE peers (
        id          BLOB PRIMARY KEY NOT NULL CHECK (length(id) = 32),
        name        TEXT NOT NULL,
        kind        TEXT NOT NULL,
        os          TEXT NOT NULL,
        os_ver      TEXT NOT NULL,
        model       TEXT,
        accent      INTEGER,
        paired_at   INTEGER NOT NULL,
        last_seen   INTEGER,
        last_addrs  TEXT NOT NULL DEFAULT ''
    ) STRICT;",
    // v2: last known capabilities and power level (for the capability matrix
    // while a device is offline), and per-device toggles.
    "ALTER TABLE peers ADD COLUMN caps TEXT NOT NULL DEFAULT '';
     ALTER TABLE peers ADD COLUMN power TEXT NOT NULL DEFAULT 'basic';
     CREATE TABLE peer_toggles (
        peer        BLOB NOT NULL REFERENCES peers(id) ON DELETE CASCADE,
        toggle      TEXT NOT NULL,
        enabled     INTEGER NOT NULL CHECK (enabled IN (0, 1)),
        PRIMARY KEY (peer, toggle)
     ) STRICT;",
    // v3: Wake-on-LAN adapter MAC and subnet broadcast addresses per paired PC.
    "ALTER TABLE peers ADD COLUMN wake_info TEXT NOT NULL DEFAULT '';",
    // v4: measured phone/tablet front-screen geometry (`DeviceInfo.screen`).
    "ALTER TABLE peers ADD COLUMN screen TEXT NOT NULL DEFAULT '';",
    // v5: local timeline of items shared between devices (files/folders, clips
    // linked by ID without content duplication, links, saved photos, voice
    // recordings, and mirroring/webcam sessions) and key-value settings.
    "CREATE TABLE timeline (
        id            INTEGER PRIMARY KEY AUTOINCREMENT,
        kind          TEXT NOT NULL,
        device_id     BLOB NOT NULL CHECK (length(device_id) = 32),
        device_name   TEXT NOT NULL,
        incoming      INTEGER NOT NULL CHECK (incoming IN (0, 1)),
        timestamp     INTEGER NOT NULL,
        title         TEXT NOT NULL DEFAULT '',
        detail        TEXT NOT NULL DEFAULT '',
        target        TEXT NOT NULL DEFAULT '',
        size_bytes    INTEGER NOT NULL DEFAULT 0,
        duration_secs INTEGER NOT NULL DEFAULT 0,
        ref_id        TEXT
     ) STRICT;
     CREATE INDEX idx_timeline_time ON timeline(timestamp DESC, id DESC);
     CREATE INDEX idx_timeline_ref ON timeline(ref_id) WHERE ref_id IS NOT NULL;
     CREATE TABLE meta (
        key           TEXT PRIMARY KEY NOT NULL,
        value         TEXT NOT NULL
     ) STRICT;",
    // v6: unified conversations persisted from MessagingStyle notifications.
    "CREATE TABLE IF NOT EXISTS chat_threads (
        peer             TEXT NOT NULL,
        thread_id        TEXT NOT NULL,
        app              TEXT NOT NULL,
        app_name         TEXT NOT NULL,
        notification_key TEXT NOT NULL,
        reply_action_id  TEXT,
        title            TEXT NOT NULL,
        is_group         INTEGER NOT NULL DEFAULT 0,
        snippet          TEXT NOT NULL DEFAULT '',
        last_sender      TEXT,
        updated_ms       INTEGER NOT NULL,
        unread           INTEGER NOT NULL DEFAULT 0,
        active           INTEGER NOT NULL DEFAULT 1,
        avatar           BLOB,
        app_icon         BLOB,
        PRIMARY KEY (peer, thread_id)
    );
    CREATE INDEX IF NOT EXISTS idx_chat_threads_peer_updated
        ON chat_threads (peer, updated_ms DESC);

    CREATE TABLE IF NOT EXISTS chat_messages (
        id         INTEGER PRIMARY KEY AUTOINCREMENT,
        peer       TEXT NOT NULL,
        thread_id  TEXT NOT NULL,
        sender     TEXT,
        text       TEXT NOT NULL,
        time_ms    INTEGER NOT NULL,
        self_sent  INTEGER NOT NULL DEFAULT 0,
        avatar     BLOB
    );
    CREATE INDEX IF NOT EXISTS idx_chat_messages_thread_time
        ON chat_messages (peer, thread_id, time_ms DESC, id DESC);",
    // v7: persistent bidirectional outgoing send queue.
    "CREATE TABLE IF NOT EXISTS send_queue (
        id              TEXT PRIMARY KEY,
        seq             INTEGER NOT NULL,
        peer_id         TEXT NOT NULL,
        kind            TEXT NOT NULL,
        status          TEXT NOT NULL,
        created_at      INTEGER NOT NULL,
        expires_at      INTEGER NOT NULL,
        next_retry_ms   INTEGER NOT NULL DEFAULT 0,
        attempts        INTEGER NOT NULL DEFAULT 0,
        title           TEXT NOT NULL,
        detail          TEXT NOT NULL,
        payload_json    TEXT NOT NULL,
        payload_blob    BLOB,
        bytes_total     INTEGER NOT NULL DEFAULT 0,
        bytes_done      INTEGER NOT NULL DEFAULT 0,
        files_total     INTEGER NOT NULL DEFAULT 0,
        files_done      INTEGER NOT NULL DEFAULT 0,
        error_msg       TEXT
    );
    CREATE INDEX IF NOT EXISTS idx_send_queue_peer_fifo
        ON send_queue(peer_id, status, seq ASC);
    CREATE INDEX IF NOT EXISTS idx_send_queue_status_wake
        ON send_queue(status, next_retry_ms ASC, expires_at ASC);",
    // v8: a device's install-stable ID, the only key used to merge re-paired entries
    "ALTER TABLE peers ADD COLUMN install_id TEXT;",
    // v9: unlock the PC with a phone (ADR 0009): per phone and Windows user, the
    // password sealed under a key only the phone holds, and that key as the
    // phone wrapped it. Neither opens anything on its own.
    "CREATE TABLE unlock_vault (
        peer        BLOB NOT NULL REFERENCES peers(id) ON DELETE CASCADE,
        user        TEXT NOT NULL,
        user_name   TEXT NOT NULL,
        nonce       BLOB NOT NULL,
        sealed      BLOB NOT NULL,
        wrapped     BLOB NOT NULL,
        enrolled_at INTEGER NOT NULL,
        PRIMARY KEY (peer, user)
    ) STRICT;",
    // v10: chat messages deleted on the PC stay as hidden rows, so the
    // notification that repeats them doesn't bring them back.
    "ALTER TABLE chat_messages ADD COLUMN deleted INTEGER NOT NULL DEFAULT 0;",
    // v11: the bytes NectarLink holds copies of for each queued item, the only bytes
    // the 10 GiB cap counts. Items queued before this count in full until they finish.
    "ALTER TABLE send_queue ADD COLUMN staged_bytes INTEGER NOT NULL DEFAULT 0;
     UPDATE send_queue SET staged_bytes = bytes_total
      WHERE status IN ('waiting', 'sending', 'failed', 'expired')
        AND kind IN ('files', 'folder', 'handoff_document', 'recording', 'clipboard_image');",
    // v12: unlock forgets a device couldn't be told when they happened (it was
    // away), sent at its next connection. `kind` is FORGET_UNLOCK or
    // FORGET_LINUX; `user` is a Windows SID or a Linux uid, '' for everyone.
    // `id` is never reused, so a delivery finishing late can only remove the
    // forget it sent, never one noted again since.
    "CREATE TABLE unlock_forget_pending (
        id   INTEGER PRIMARY KEY AUTOINCREMENT,
        peer BLOB NOT NULL REFERENCES peers(id) ON DELETE CASCADE,
        kind TEXT NOT NULL,
        user TEXT NOT NULL,
        UNIQUE (peer, kind, user)
    ) STRICT;",
    // v13: transfer IDs cancelled by either side, persisted across restarts and
    // reconnects so a lost `files.cancel` or late `files.offer` never restarts
    // a cancelled transfer. `notify_peer = 1` marks locally initiated cancels
    // that still need to be sent when the peer next connects.
    "CREATE TABLE IF NOT EXISTS cancelled_transfers (
        peer_id      TEXT NOT NULL,
        transfer_id  TEXT NOT NULL,
        cancelled_at INTEGER NOT NULL,
        notify_peer  INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (peer_id, transfer_id)
    );
    CREATE INDEX IF NOT EXISTS idx_cancelled_transfers_time
        ON cancelled_transfers(cancelled_at ASC);
    CREATE INDEX IF NOT EXISTS idx_cancelled_transfers_notify
        ON cancelled_transfers(peer_id, notify_peer) WHERE notify_peer != 0;",
    // v14: up to 0.1.6 a device gave everyone the same install ID, so one of
    // those doesn't tell who is pairing again. The IDs of pairings from before
    // 0.1.7 (2026-12-14) go; what 0.1.7 gives is made for each peer, so none
    // of these would match one again anyway.
    "UPDATE peers SET install_id = NULL WHERE paired_at < 1797206400;",
    // v15: which chat a thread is, beyond its name: the phone's own ID for it (NULL
    // from a phone that sends none), and its number among chats of the same name.
    "ALTER TABLE chat_threads ADD COLUMN conversation_id TEXT;
     ALTER TABLE chat_threads ADD COLUMN ordinal INTEGER NOT NULL DEFAULT 1;",
    // v16: received transfers that are saved. A sender whose confirmation got lost
    // offers the same ID again, and is told it's done instead of saved a second time.
    "CREATE TABLE finished_transfers (
        peer_id      TEXT NOT NULL,
        transfer_id  TEXT NOT NULL,
        finished_at  INTEGER NOT NULL,
        PRIMARY KEY (peer_id, transfer_id)
    ) STRICT;",
    // v17: a sender's picture once, however many of their messages are kept. Each of
    // those had a copy of its own; `chat_messages.avatar` is the picture's ID now.
    "CREATE TABLE chat_pictures (
        id    BLOB PRIMARY KEY NOT NULL,
        data  BLOB NOT NULL
    ) STRICT;
    INSERT OR IGNORE INTO chat_pictures (id, data)
        SELECT picture_id(avatar), avatar FROM chat_messages WHERE avatar IS NOT NULL;
    UPDATE chat_messages SET avatar = picture_id(avatar) WHERE avatar IS NOT NULL;",
    // v18: a sealed chat's ID, while `thread_id` is a hash of it (`chat_seal.rs`). NULL
    // for one from before, which is sealed in the background.
    "ALTER TABLE chat_threads ADD COLUMN sealed_id BLOB;",
];

/// The versions that only add tables or columns, which a statement of a version before them
/// neither needs nor trips over (a new column of an old table has a default). A version that
/// knows the schema before one of these opens the database as it is, so going back to it loses
/// nothing. **Leave a new one out when in doubt**: then the older version puts its copy back
/// ([`put_copy_back`]). Out are the ones that change, move or reinterpret what's there.
const ONLY_ADDS: &[usize] = &[13, 15, 16];

/// The `meta` key with the oldest schema version whose app can still use the database. An older
/// app reads it, so its name and meaning never change.
const READABLE_FROM: &str = "readable_from";

/// The oldest schema version whose app can use a database of `schema`.
pub(super) fn readable_from(schema: usize) -> usize {
    (1..=schema).rev().find(|version| !ONLY_ADDS.contains(version)).unwrap_or(1)
}

/// Whether this version can use a database of the newer `schema` as it is.
pub(super) fn reads_newer(conn: &Connection) -> bool {
    let from =
        conn.query_row("SELECT value FROM meta WHERE key = ?1", [READABLE_FROM], |r| r.get::<_, String>(0));
    // Without it (0.1.7 and older wrote none) nobody knows.
    from.ok().and_then(|from| from.parse::<usize>().ok()).is_some_and(|from| from <= MIGRATIONS.len())
}

/// The functions statements here use beyond SQLite's own.
pub(super) fn register_functions(conn: &Connection) -> rusqlite::Result<()> {
    use rusqlite::functions::FunctionFlags;
    let flags =
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_INNOCUOUS;
    // SQLite's `lower` knows only A to Z, so a search for "привет" or "über" missed
    // the same word with a capital.
    conn.create_scalar_function("ulower", 1, flags, |ctx| {
        Ok(ctx.get::<Option<String>>(0)?.map(|text| text.to_lowercase()))
    })?;
    conn.create_scalar_function(
        "picture_id",
        1,
        flags,
        |ctx| Ok(picture_id(&ctx.get::<Vec<u8>>(0)?).to_vec()),
    )
}

/// The ID of a picture in `chat_pictures`: its digest.
pub(super) fn picture_id(data: &[u8]) -> [u8; 32] {
    *blake3::hash(data).as_bytes()
}

/// Removes pictures no message shows any more.
pub(super) fn drop_unused_pictures(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM chat_pictures
         WHERE id NOT IN (SELECT avatar FROM chat_messages WHERE avatar IS NOT NULL)",
        [],
    )
    .map(|_| ())
}

/// Makes the file smaller when more than half of it, and more than 8 MB, is unused: a
/// copied picture that waited for an offline device (up to 50 MB) left its size behind.
pub(super) fn give_back_free_space(conn: &Connection) {
    let read = |name: &str| conn.pragma_query_value(None, name, |r| r.get::<_, i64>(0)).unwrap_or(0);
    let (free, all, page) = (read("freelist_count"), read("page_count"), read("page_size"));
    if free * 2 > all
        && free.saturating_mul(page) > 8 * 1024 * 1024
        && let Err(e) = conn.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")
    {
        tracing::debug!(error = %e, "can't make the database smaller now");
    }
}

/// Brings the database to the newest schema, all the way or not at all: cut off halfway,
/// it's still what the version before made.
pub(super) fn migrate(conn: &Connection) -> Result<(), OpenError> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let current = usize::try_from(current).unwrap_or(usize::MAX);
    if current > MIGRATIONS.len() && reads_newer(conn) {
        // Its version number and `READABLE_FROM` stay: they're the newer version's.
        tracing::info!(schema = current, "a newer NectarLink used the database; it only added to it");
        return cleanup_peers(conn, None, &[]).map(drop).map_err(OpenError::from);
    }
    if current > MIGRATIONS.len() {
        return Err(OpenError::Newer(format!(
            "the database was created by a newer NectarLink (schema {current}); please update"
        )));
    }
    if current < MIGRATIONS.len() {
        let tx = conn.unchecked_transaction()?;
        for sql in &MIGRATIONS[current..] {
            tx.execute_batch(sql)?;
        }
        // What it says is about the schema before: cut off right after this, an older version would
        // open one it doesn't know.
        tx.execute("DELETE FROM meta WHERE key = ?1", [READABLE_FROM])?;
        tx.pragma_update(None, "user_version", MIGRATIONS.len() as i64)?;
        tx.commit()?;
        tracing::info!(from = current, to = MIGRATIONS.len(), "upgraded the database");
    }
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value WHERE value != excluded.value",
        params![READABLE_FROM, readable_from(MIGRATIONS.len()).to_string()],
    )?;
    cleanup_peers(conn, None, &[])?;
    Ok(())
}

/// Merges entries for the same physical device paired again after a reinstall (which
/// creates a new identity), keeping timeline history under the current entry. Returns
/// the entries `keep_id`, the one being paired, took the place of.
///
/// Devices count as the same only when they report the same install ID. Name and model
/// never do: two family phones of the same model often share a default name, and
/// merging them would silently unpair one. On a computer the account counts too
/// ([`same_account`]).
pub(super) fn cleanup_peers(
    conn: &Connection,
    keep_id: Option<&DeviceId>,
    skip_ids: &[DeviceId],
) -> rusqlite::Result<Vec<DeviceId>> {
    let tx = conn.unchecked_transaction()?;
    let replaced = cleanup_peers_in_tx(&tx, keep_id, skip_ids)?;
    tx.commit()?;
    Ok(replaced)
}

struct PeerRow {
    id: DeviceId,
    kind: String,
    install_id: String,
    /// Which account on which computer, once it said ([`account_key`], [`computer_key`]).
    place: Place,
    paired_at: i64,
    last_seen: Option<i64>,
}

/// Whether two entries with one install ID can be told to be the same app, paired again
/// after a reinstall, and not two accounts on one computer (or an app that keeps its
/// data in another folder) or two computers with a copy of one system, which are both
/// still in use.
///
/// `None`: at least one is a computer that didn't say which account it is (0.1.7 and
/// older), or only one said which computer it is (the other is on 0.1.8 or older). Each
/// of a phone's profiles has an install ID of its own.
fn same_place(a: &PeerRow, b: &PeerRow) -> Option<bool> {
    let account = same_account(a, b);
    match (&a.place.computer, &b.place.computer) {
        (Some(a), Some(b)) if a != b => Some(false),
        (Some(_), Some(_)) | (None, None) => account,
        _ => account.filter(|same| !same),
    }
}

/// The account's part of [`same_place`].
fn same_account(a: &PeerRow, b: &PeerRow) -> Option<bool> {
    match (&a.place.account, &b.place.account) {
        (Some(a), Some(b)) => Some(a == b),
        _ if matches!(kind_from_str(&a.kind), DeviceKind::Phone | DeviceKind::Tablet) => Some(true),
        _ => None,
    }
}

pub(super) fn cleanup_peers_in_tx(
    conn: &Connection,
    keep_id: Option<&DeviceId>,
    skip_ids: &[DeviceId],
) -> rusqlite::Result<Vec<DeviceId>> {
    let rows: Vec<PeerRow> = {
        let mut stmt = conn.prepare(
            "SELECT id, kind, install_id, paired_at, last_seen FROM peers
             WHERE install_id IS NOT NULL AND install_id != ''",
        )?;
        let mapped = stmt.query_map([], |r| {
            let bytes: Vec<u8> = r.get(0)?;
            let arr: [u8; 32] = bytes.try_into().map_err(|_| {
                rusqlite::Error::InvalidColumnType(0, "id".into(), rusqlite::types::Type::Blob)
            })?;
            Ok(PeerRow {
                id: DeviceId(arr),
                kind: r.get(1)?,
                install_id: r.get(2)?,
                place: Place::default(),
                paired_at: r.get(3)?,
                last_seen: r.get(4)?,
            })
        })?;
        mapped.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut kept = conn.prepare("SELECT value FROM meta WHERE key = ?1")?;
    let rows = rows
        .into_iter()
        .map(|row| {
            let account = kept.query_row([account_key(&row.id)], |r| r.get(0)).optional()?;
            let computer = kept.query_row([computer_key(&row.id)], |r| r.get(0)).optional()?;
            Ok(PeerRow { place: Place { account, computer }, ..row })
        })
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let same_install = |a: &PeerRow, b: &PeerRow| a.install_id == b.install_id && a.kind == b.kind;

    // The one being paired takes the place of any it can be told to be, and of any that
    // can't say, as before there were accounts: a reinstalled PC must not show twice.
    let mut replaced = Vec::new();
    let keep = keep_id.and_then(|keep| rows.iter().find(|r| r.id == *keep));
    if let Some(keep) = keep {
        for old in rows.iter().filter(|r| r.id != keep.id && !skip_ids.contains(&r.id)) {
            if same_install(keep, old) && same_place(keep, old) != Some(false) {
                merge_peer(conn, &old.id, &keep.id)?;
                replaced.push(old.id);
            }
        }
    }

    // Among the rest, left from pairings made while the old entry still showed as
    // connected, only those certain to be the same app: one that can't say was
    // connected when the other was paired, so it's most likely another account.
    let mut groups: Vec<Vec<&PeerRow>> = Vec::new();
    for row in rows.iter().filter(|r| !replaced.contains(&r.id)) {
        match groups.iter_mut().find(|g| same_install(g[0], row) && same_place(g[0], row) == Some(true)) {
            Some(group) => group.push(row),
            None => groups.push(vec![row]),
        }
    }
    for group in groups {
        // What's left beside the one being paired is connected (`skip_ids`).
        if group.len() <= 1 || keep.is_some_and(|keep| group.iter().any(|r| r.id == keep.id)) {
            continue;
        }
        let winner =
            group.iter().max_by_key(|r| (r.last_seen.unwrap_or(0), r.paired_at)).expect("non-empty group").id;
        for row in group {
            if row.id != winner && !skip_ids.contains(&row.id) {
                merge_peer(conn, &row.id, &winner)?;
            }
        }
    }
    Ok(replaced)
}

/// Moves what's kept for `stale` to `winner`, its identity since a reinstall, and
/// removes `stale`.
fn merge_peer(conn: &Connection, stale: &DeviceId, winner: &DeviceId) -> rusqlite::Result<()> {
    let winner_str = winner.to_string();
    let stale_str = stale.to_string();
    // Unlocking with the phone is never carried over: the new identity is turned
    // on for it again by hand (ADR 0009).
    conn.execute(
        "INSERT OR IGNORE INTO peer_toggles (peer, toggle, enabled)
         SELECT ?1, toggle, enabled FROM peer_toggles WHERE peer = ?2 AND toggle <> 'unlock'",
        params![winner.as_bytes().as_slice(), stale.as_bytes().as_slice()],
    )?;
    conn.execute(
        "UPDATE timeline SET device_id = ?1 WHERE device_id = ?2",
        params![winner.as_bytes().as_slice(), stale.as_bytes().as_slice()],
    )?;
    conn.execute("UPDATE send_queue SET peer_id = ?1 WHERE peer_id = ?2", params![&winner_str, &stale_str])?;
    conn.execute("DELETE FROM chat_messages WHERE peer = ?1", [&stale_str])?;
    conn.execute("DELETE FROM chat_threads WHERE peer = ?1", [&stale_str])?;
    // The limits set for it go along with its switches, unless the new
    // identity has its own by now.
    for (old, new) in [
        (notify_hidden_key(stale), notify_hidden_key(winner)),
        (crate::proximity::settings_key(stale), crate::proximity::settings_key(winner)),
        (crate::proximity::away_since_key(stale), crate::proximity::away_since_key(winner)),
        (chat_seen_key(stale), chat_seen_key(winner)),
        (chat_deletes_key(stale), chat_deletes_key(winner)),
    ] {
        conn.execute("UPDATE OR IGNORE meta SET key = ?2 WHERE key = ?1", [&old, &new])?;
        conn.execute("DELETE FROM meta WHERE key = ?1", [&old])?;
    }
    // What unpairing removes of its settings too.
    conn.execute("DELETE FROM meta WHERE key = ?1", [beacon_key_key(stale)])?;
    conn.execute("DELETE FROM meta WHERE key = ?1", [sd_host_key_key(stale)])?;
    conn.execute("DELETE FROM meta WHERE key = ?1", [account_key(stale)])?;
    conn.execute("DELETE FROM meta WHERE key = ?1", [send_helper_key(stale)])?;
    conn.execute("DELETE FROM meta WHERE key = ?1", [own_send_helper_key(stale)])?;
    conn.execute("DELETE FROM meta WHERE key = ?1", [adb_reached_key(stale)])?;
    super::doorbell::forget(conn, stale)?;
    conn.execute("DELETE FROM meta WHERE key = ?1", [computer_key(stale)])?;
    conn.execute("DELETE FROM peers WHERE id = ?1", [stale.as_bytes().as_slice()])?;
    // What the app keeps for the device is still under its old identity.
    conn.execute("DELETE FROM meta WHERE key = ?1", [replaced_by_key(winner)])?;
    conn.execute(
        "UPDATE meta SET value = ?1 WHERE value = ?2 AND key GLOB 'replaced_by:*'",
        params![&winner_str, &stale_str],
    )?;
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![replaced_by_key(stale), &winner_str],
    )?;
    Ok(())
}
