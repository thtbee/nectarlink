// SPDX-License-Identifier: MPL-2.0
//! The way back when the database can't be used: the pairings are in it, and without
//! them every device has to be paired again.
//!
//! - **Before an upgrade** of the schema, the database is copied to `nectarlink.db.v<n>`,
//!   `n` being the schema it has: what an older version needs to open it again. Only the
//!   last one is kept, for [`KEEP`] at most, and it goes with **Clear everything** and with
//!   unpairing a device. Chats from other apps are left out: they're sealed in the
//!   database and weren't in older ones.
//! - **Going back to an older version**: one that can't use what a newer version made of the
//!   database puts that copy back ([`put_copy_back`]). The newer database is set aside as
//!   `nectarlink.db.newer-<time>`, kept as long as a copy. Most upgrades don't need this
//!   ([`ONLY_ADDS`](super::schema)).
//! - **A damaged database** is set aside as `nectarlink.db.damaged-<time>`, kept as long as
//!   a copy, and a new one takes its place ([`restore`]). It's made whole under another name
//!   first, so the app can be cut off anywhere and the next start goes on from there.

use std::{fs, io};

use super::*;
use crate::state_file::{beside, sync_folder_of};

/// A copy's name, before the schema version it has.
const COPY: &str = "nectarlink.db.v";
/// A copy that's being written.
const COPYING: &str = "nectarlink.db.copying";
/// What a damaged database is kept as, before the time it was found.
const DAMAGED: &str = "nectarlink.db.damaged-";
/// What the database of a newer version is kept as, before the time it was set aside.
const NEWER: &str = "nectarlink.db.newer-";
/// The new database for a damaged one, while it's made.
const RESTORING: &str = "nectarlink.db.restoring";
/// The same once it's whole, until it's in place.
const RESTORED: &str = "nectarlink.db.restored";
/// Where in its data folder the desktop app has a new version try itself on a copy
/// ([`copy_database`]). It goes right after, and with [`drop_all`] when that was cut off.
pub const TRIAL_FOLDER: &str = "trial";
/// How long a copy or a damaged database is kept.
const KEEP: std::time::Duration = std::time::Duration::from_secs(30 * 86_400);
/// The `meta` key that says a database was made for a damaged one, until the user knows.
const TELL: &str = "restored";

/// What the pairings are in: the devices and what each may do, and what's kept about them.
const PAIRINGS: [&str; 3] = ["peers", "peer_toggles", "meta"];
/// Those a device can't be without: with its switches lost it would get everything again.
const NEEDED: [&str; 2] = ["peers", "peer_toggles"];
/// What else is taken out of a damaged database when it can be read: what's kept about the
/// devices, what waits to be sent, which transfers are over, the Timeline and the chats
/// between devices.
const IF_READABLE: [&str; 5] =
    ["meta", "send_queue", "cancelled_transfers", "finished_transfers", "timeline"];
/// The first schema that has them all.
const FIRST_WITH_PAIRINGS: usize = 5;

/// What a new database was made from, after the old one turned out to be damaged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoredStorage {
    /// The devices were read out of the damaged one. Some of the history may be gone.
    Pairings,
    /// The copy from before the last upgrade. What was paired or changed since is gone.
    Copy,
    /// Nothing could be read: every device has to be paired again.
    Nothing,
    /// It wasn't damaged: a newer version had changed it, and this one went back to its copy
    /// from before. What waited to be sent is paused.
    BeforeUpdate,
}

/// Whether this version can use the data in a folder that a newer one may have changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataFit {
    /// As it is.
    AsItIs,
    /// With the copy from before the newer version: what changed since isn't in it.
    FromCopy,
    /// Not at all: there's no copy.
    No,
}

impl RestoredStorage {
    const BEST_FIRST: [Self; 3] = [Self::Pairings, Self::Copy, Self::Nothing];

    fn key(self) -> &'static str {
        match self {
            RestoredStorage::Pairings => "pairings",
            RestoredStorage::Copy => "copy",
            RestoredStorage::Nothing => "nothing",
            RestoredStorage::BeforeUpdate => "before_update",
        }
    }
}

/// Why a database can't be opened.
#[derive(Debug)]
pub(super) enum OpenError {
    Sqlite(rusqlite::Error),
    /// A newer NectarLink made it.
    Newer(String),
}

impl From<rusqlite::Error> for OpenError {
    fn from(e: rusqlite::Error) -> Self {
        OpenError::Sqlite(e)
    }
}

impl From<OpenError> for Error {
    fn from(e: OpenError) -> Self {
        match e {
            OpenError::Sqlite(e) => e.into(),
            OpenError::Newer(why) => Error::Storage(why),
        }
    }
}

/// Whether `e` says that the file itself is broken. Anything else (it's locked, the disk is
/// full or fails) can be over the next time, and the database is left alone.
pub(super) fn is_damage(e: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    matches!(e.sqlite_error_code(), Some(DatabaseCorrupt | NotADatabase))
}

/// Whether `e` says that there's no room on the disk.
pub(super) fn is_full(e: &rusqlite::Error) -> bool {
    e.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull)
}

/// Removes the copies [`keep_before_upgrade`] made in `dir`. False when there was none.
pub(super) fn drop_copies_before_upgrade(dir: &Path) -> bool {
    copies(dir).into_iter().filter(|(_, path)| fs::remove_file(path).is_ok()).count() > 0
}

/// Reads the pairings through, so damage in them shows when the database is opened, not as
/// an empty list of devices later.
pub(super) fn read_pairings(conn: &Connection) -> rusqlite::Result<()> {
    for table in PAIRINGS {
        let mut stmt = conn.prepare(&format!("SELECT * FROM {table}"))?;
        let columns = stmt.column_count();
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            for column in 0..columns {
                row.get_ref(column)?;
            }
        }
    }
    Ok(())
}

pub(super) fn schema_of(conn: &Connection) -> rusqlite::Result<usize> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    Ok(usize::try_from(version).unwrap_or(usize::MAX))
}

fn as_text(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| Error::Storage("the data folder's name isn't Unicode".into()))
}

/// Makes an empty file only this user can read, in place of what was there.
fn new_private_file(path: &Path) -> io::Result<()> {
    remove(path)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path).map(drop)
}

/// Removes the file at `path`, if there is one.
fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Closes a database that's finished, as one file that's on the disk.
fn finish(conn: Connection, path: &Path) -> Result<()> {
    conn.close().map_err(|(_, e)| e)?;
    fs::OpenOptions::new().write(true).open(path)?.sync_all()?;
    Ok(())
}

/// The copies in `dir`, by the schema they have.
fn copies(dir: &Path) -> Vec<(usize, PathBuf)> {
    let names = fs::read_dir(dir).into_iter().flatten().flatten();
    names
        .filter_map(|file| {
            let name = file.file_name();
            Some((name.to_str()?.strip_prefix(COPY)?.parse().ok()?, file.path()))
        })
        .collect()
}

/// Copies the database in `dir`, open as `conn`, when it's about to be upgraded.
///
/// Without room for it on the disk the upgrade goes on: it either happens whole or not at
/// all, so the copy is only for damage later and for going back to an older version, and an
/// app that doesn't start until there's room again helps nobody.
pub(super) fn keep_before_upgrade(dir: &Path, conn: &Connection) {
    // One that can't be read shows when it's opened.
    let Ok(schema) = schema_of(conn) else { return };
    if schema == 0 || schema >= MIGRATIONS.len() {
        return;
    }
    let (partial, copy) = (dir.join(COPYING), dir.join(format!("{COPY}{schema}")));
    let written = write_copy(conn, schema, &partial).and_then(|()| Ok(fs::rename(&partial, &copy)?));
    let new = written.is_ok();
    match written {
        Ok(()) => sync_folder_of(&copy),
        Err(e) => {
            tracing::warn!(error = %e, "can't copy the database before upgrading it; going on without");
            let _ = remove(&partial);
        }
    }
    // Also without a new one: going back says that what changed since this update is missing, and
    // with an older copy it would be more than that.
    // Going back and updating again, the older one can have the same name.
    for (_, older) in copies(dir).into_iter().filter(|(_, path)| !new || *path != copy) {
        let _ = fs::remove_file(older);
    }
}

pub(super) fn write_copy(conn: &Connection, schema: usize, to: &Path) -> Result<()> {
    let devices = |conn: &Connection| -> rusqlite::Result<i64> {
        conn.query_row("SELECT COUNT(*) FROM peers", [], |r| r.get(0))
    };
    new_private_file(to)?;
    conn.execute("VACUUM INTO ?1", [as_text(to)?])?;
    let copy = Connection::open(to)?;
    // What it holds for a moment is only read again if this ends well.
    copy.pragma_update(None, "journal_mode", "OFF")?;
    copy.pragma_update(None, "secure_delete", "ON")?;
    for (since, table) in [(6, "chat_messages"), (6, "chat_threads"), (17, "chat_pictures")] {
        if schema >= since {
            copy.execute(&format!("DELETE FROM {table}"), [])?;
        }
    }
    if devices(&copy)? != devices(conn)? || schema_of(&copy)? != schema {
        return Err(Error::Storage("the copy isn't the same".into()));
    }
    finish(copy, to)
}

/// Removes copies and databases set aside in `dir` that were kept long enough.
pub(super) fn drop_old(dir: &Path) {
    let now = std::time::SystemTime::now();
    let old = |since: std::time::SystemTime| now.duration_since(since).is_ok_and(|age| age > KEEP);
    for file in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = file.file_name();
        let Some(name) = name.to_str() else { continue };
        // These were last written whenever: the name says when one was set aside.
        let since = match name.strip_prefix(DAMAGED).or_else(|| name.strip_prefix(NEWER)) {
            Some(rest) => {
                let secs = rest.split('-').next().and_then(|secs| secs.parse().ok());
                secs.and_then(|secs| std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_secs(secs)))
            }
            None if name.starts_with(COPY) => file.metadata().and_then(|m| m.modified()).ok(),
            None => None,
        };
        if since.is_some_and(old) {
            let _ = fs::remove_file(file.path());
        }
    }
}

/// Removes every copy and every database set aside in `dir`: they still have what was just deleted
/// from the database itself.
pub(super) fn drop_all(dir: &Path) -> io::Result<()> {
    let mut result = Ok(());
    for file in fs::read_dir(dir)?.flatten() {
        let name = file.file_name();
        if name.to_str().is_some_and(|name| {
            [COPY, COPYING, DAMAGED, NEWER, RESTORING].iter().any(|start| name.starts_with(start))
        }) && let Err(e) = remove(&file.path())
        {
            result = Err(e);
        }
    }
    match fs::remove_dir_all(dir.join(TRIAL_FOLDER)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => result,
    }
}

/// Puts a new database in the place of the damaged one in `dir`, made from the best there
/// is: the devices in the damaged one, else the copy from before the last upgrade, else
/// nothing.
pub(super) fn restore(dir: &Path) -> Result<()> {
    let made = RestoredStorage::BEST_FIRST
        .into_iter()
        .find(|source| match make_new(dir, *source) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!(error = %e, ?source, "can't make a new database from that");
                false
            }
        })
        .ok_or_else(|| Error::Storage("can't make a new database".into()))?;
    swap_in(dir, DAMAGED)?;
    tracing::warn!(from = ?made, "the damaged database was set aside for a new one");
    Ok(())
}

/// Sets the database aside as `prefix` and the time, and puts the whole one at [`RESTORING`]
/// in its place.
fn swap_in(dir: &Path, prefix: &str) -> Result<()> {
    let restored = dir.join(RESTORED);
    fs::rename(dir.join(RESTORING), &restored)?;
    let aside = aside(dir, prefix);
    if let Err(e) = fs::rename(dir.join(FILE_NAME), &aside) {
        let _ = remove(&restored);
        return Err(e.into());
    }
    put_in_place(dir, &aside)
}

/// Whether there's a copy this version can use.
fn has_usable_copy(dir: &Path) -> bool {
    copies(dir).into_iter().any(|(schema, _)| schema <= MIGRATIONS.len())
}

/// Whether the app of this version could use the database in `dir`, changing nothing.
pub(crate) fn data_fit(dir: &Path) -> Result<DataFit> {
    let path = dir.join(FILE_NAME);
    if !path.exists() {
        return Ok(DataFit::AsItIs);
    }
    // Not made if it's gone by now.
    let conn = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.pragma_update(None, "busy_timeout", 5000)?;
    Ok(if schema_of(&conn)? <= MIGRATIONS.len() || reads_newer(&conn) {
        DataFit::AsItIs
    } else if has_usable_copy(dir) {
        DataFit::FromCopy
    } else {
        DataFit::No
    })
}

/// Copies the database in `dir`, whole and as it is now, into the folder `to`. Other connections
/// may be using it.
pub(crate) fn copy_database(dir: &Path, to: &Path) -> Result<()> {
    let path = dir.join(FILE_NAME);
    if !path.exists() {
        return Ok(());
    }
    let conn = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.pragma_update(None, "busy_timeout", 5000)?;
    let copy = to.join(FILE_NAME);
    new_private_file(&copy)?;
    conn.execute("VACUUM INTO ?1", [as_text(&copy)?])?;
    Ok(())
}

/// A newer version changed the database in `dir` so that this one can't use it: puts the copy
/// from before in its place and sets the newer one aside. False, with nothing changed, when
/// there's no such copy.
pub(super) fn put_copy_back(dir: &Path) -> Result<bool> {
    if !has_usable_copy(dir) {
        return Ok(false);
    }
    make_new(dir, RestoredStorage::BeforeUpdate)?;
    // All of it in the one file, so nothing is lost if this is cut off before its log is moved.
    Connection::open(dir.join(FILE_NAME))?.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    swap_in(dir, NEWER)?;
    tracing::warn!("a newer version changed the database; went back to the copy from before");
    Ok(true)
}

/// Brings into the copy that's put back (`store`) what must not be undone from the `newer`
/// database: a device unpaired since stays gone, a permission taken away stays away, and what
/// was sent, received or cancelled doesn't happen again. A send of files goes on under the ID the
/// other device knows it by now ([`Store::begun_anew`]).
fn keep_what_must_stay(store: &Store, newer: &Path) -> Result<()> {
    let conn = store.lock_conn()?;
    conn.execute("ATTACH ?1 AS newer", [as_text(newer)?])?;
    drop(conn);
    let kept = keep_from_attached(store);
    store.with(|c| c.execute("DETACH newer", []))?;
    kept
}

fn keep_from_attached(store: &Store) -> Result<()> {
    let gone: Vec<DeviceId> = store.with(|c| {
        c.prepare("SELECT id FROM main.peers WHERE id NOT IN (SELECT id FROM newer.peers)")?
            .query_map([], |r| r.get::<_, [u8; 32]>(0))?
            .map(|id| id.map(DeviceId))
            .collect()
    })?;
    for device in &gone {
        store.remove_peer_with_queue(device)?;
    }
    store.with(|c| {
        let tx = c.unchecked_transaction()?;
        tx.execute_batch(
            "UPDATE main.peer_toggles SET enabled = 0 WHERE EXISTS (
                 SELECT 1 FROM newer.peer_toggles n WHERE n.peer = main.peer_toggles.peer
                    AND n.toggle = main.peer_toggles.toggle AND n.enabled = 0);
             INSERT OR IGNORE INTO main.peer_toggles (peer, toggle, enabled)
                 SELECT peer, toggle, 0 FROM newer.peer_toggles
                 WHERE enabled = 0 AND peer IN (SELECT id FROM main.peers);
             DELETE FROM main.unlock_vault WHERE NOT EXISTS (
                 SELECT 1 FROM newer.unlock_vault n WHERE n.peer = main.unlock_vault.peer
                    AND n.user = main.unlock_vault.user AND n.sealed = main.unlock_vault.sealed);
             INSERT OR IGNORE INTO main.cancelled_transfers (peer_id, transfer_id, cancelled_at, notify_peer)
                 SELECT peer_id, transfer_id, cancelled_at, notify_peer FROM newer.cancelled_transfers;
             INSERT OR IGNORE INTO main.finished_transfers (peer_id, transfer_id, finished_at)
                 SELECT peer_id, transfer_id, finished_at FROM newer.finished_transfers;
             INSERT OR REPLACE INTO main.meta (key, value)
                 SELECT key, value FROM newer.meta
                 WHERE key GLOB 'chat_seen:*' OR key GLOB 'chat_deletes:*' OR key GLOB 'notify_hidden:*';
             DELETE FROM main.send_queue WHERE status IN ('waiting', 'sending')
                 AND id NOT IN (SELECT id FROM newer.send_queue);
             UPDATE main.send_queue SET payload_blob = (
                     SELECT n.payload_blob FROM newer.send_queue n WHERE n.id = main.send_queue.id)
                 WHERE kind IN ('files', 'folder', 'handoff_document', 'recording') AND EXISTS (
                     SELECT 1 FROM newer.send_queue n
                     WHERE n.id = main.send_queue.id AND n.payload_blob IS NOT NULL);",
        )?;
        pause_notes(&tx, true)?;
        tx.commit()
    })
}

/// Without the newer database nobody knows what was turned off since, so unlocking with a phone
/// is set up again by hand, as after damage.
fn forget_unlocking(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM unlock_vault", [])?;
    conn.execute("DELETE FROM peer_toggles WHERE toggle = 'unlock'", []).map(drop)
}

/// Nobody knows what was taken away from a device since, or whether it's still paired: it may do
/// nothing until the user allows it again.
fn allow_nothing(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("UPDATE peer_toggles SET enabled = 0", [])?;
    let mut off = conn
        .prepare("INSERT OR IGNORE INTO peer_toggles (peer, toggle, enabled) SELECT id, ?1, 0 FROM peers")?;
    for (toggle, _) in crate::features::DEVICE_TOGGLES {
        off.execute([toggle])?;
    }
    Ok(())
}

/// Goes on with a [`restore`] that was cut off. Call it before the database is opened: with
/// the damaged one moved and the new one not there yet, an empty one would be made.
pub(super) fn finish_restore(dir: &Path) -> Result<()> {
    let restored = dir.join(RESTORED);
    if !restored.exists() {
        return Ok(());
    }
    if dir.join(FILE_NAME).exists() {
        // The damaged one is still there: it's found again, and this made again.
        let _ = remove(&restored);
        return Ok(());
    }
    put_in_place(dir, &aside(dir, DAMAGED))
}

/// A free name for a database that's set aside.
fn aside(dir: &Path, prefix: &str) -> PathBuf {
    let now = crate::now_unix().max(0);
    (now..).map(|at| dir.join(format!("{prefix}{at}"))).find(|path| !path.exists()).unwrap_or_default()
}

/// The last step of a [`restore`], with the old database moved to `aside` already.
fn put_in_place(dir: &Path, aside: &Path) -> Result<()> {
    let path = dir.join(FILE_NAME);
    // The old one's log mustn't be there: SQLite would write it into the new one.
    let log = beside(&path, "-wal");
    if log.exists() && fs::rename(&log, beside(aside, "-wal")).is_err() {
        remove(&log)?;
    }
    remove(&beside(&path, "-shm"))?;
    fs::rename(dir.join(RESTORED), &path)?;
    sync_folder_of(&path);
    Ok(())
}

/// Makes a whole new database at [`RESTORING`].
fn make_new(dir: &Path, from: RestoredStorage) -> Result<()> {
    let new = dir.join(RESTORING);
    for suffix in ["-wal", "-shm", "-journal"] {
        remove(&beside(&new, suffix))?;
    }
    new_private_file(&new)?;
    let conn = match from {
        RestoredStorage::Pairings => with_pairings_of(&dir.join(FILE_NAME), &new)?,
        RestoredStorage::Copy | RestoredStorage::BeforeUpdate => {
            let usable = copies(dir).into_iter().filter(|(schema, _)| *schema <= MIGRATIONS.len());
            fs::copy(usable.max().ok_or(Error::NotFound)?.1, &new)?;
            Connection::open(&new)?
        }
        RestoredStorage::Nothing => Connection::open(&new)?,
    };
    let store = Store::init_with_dir(conn, None)?;
    let kept = from == RestoredStorage::BeforeUpdate
        && keep_what_must_stay(&store, &dir.join(FILE_NAME))
            .inspect_err(|e| tracing::warn!(error = %e, "can't read what changed since the copy"))
            .is_ok();
    let conn = store.conn.into_inner().unwrap_or_else(|e| e.into_inner());
    if from == RestoredStorage::BeforeUpdate && !kept {
        allow_nothing(&conn)?;
    }
    if !kept {
        // It may have been turned off since.
        forget_unlocking(&conn)?;
    }
    if from == RestoredStorage::BeforeUpdate {
        // They may have gone out since: only the user knows whether they still should.
        conn.execute(
            "UPDATE send_queue SET status = 'failed', next_retry_ms = 0, error_msg = ?1
             WHERE status IN ('waiting', 'sending')",
            [NotSent::PausedOlder.to_string()],
        )?;
        pause_notes(&conn, false)?;
    }
    conn.execute("INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)", [TELL, from.key()])?;
    // One file, with nothing left in a log.
    conn.pragma_update(None, "journal_mode", "DELETE")?;
    finish(conn, &new)
}

/// Takes what's kept about the devices (what's hidden from one, say) from the newest copy
/// beside the `damaged` database.
fn meta_from_a_copy(conn: &Connection, damaged: &Path) -> Result<()> {
    let copies = copies(damaged.parent().ok_or(Error::NotFound)?);
    let newest = copies.into_iter().filter(|(schema, _)| *schema >= FIRST_WITH_PAIRINGS).max();
    conn.execute("ATTACH ?1 AS older", [as_text(&newest.ok_or(Error::NotFound)?.1)?])?;
    let taken = conn.execute("INSERT INTO main.meta SELECT * FROM older.meta WHERE key != ?1", [TELL]);
    conn.execute("DETACH older", [])?;
    taken?;
    Ok(())
}

/// A new database at `new`, of the same schema as the damaged one at `damaged`, with its
/// pairings and what else can be read. All devices with their switches, or none.
fn with_pairings_of(damaged: &Path, new: &Path) -> Result<Connection> {
    let schema = schema_of(&Connection::open(damaged)?)?;
    if !(FIRST_WITH_PAIRINGS..=MIGRATIONS.len()).contains(&schema) {
        return Err(Error::Storage(format!("schema {schema}")));
    }
    let conn = Connection::open(new)?;
    register_functions(&conn)?;
    for sql in &MIGRATIONS[..schema] {
        conn.execute_batch(sql)?;
    }
    conn.pragma_update(None, "user_version", schema as i64)?;
    conn.execute("ATTACH ?1 AS damaged", [as_text(damaged)?])?;
    let tx = conn.unchecked_transaction()?;
    for table in NEEDED {
        tx.execute(&format!("INSERT INTO main.{table} SELECT * FROM damaged.{table}"), [])?;
    }
    tx.commit()?;
    for table in IF_READABLE {
        // Each by itself: whole, or not at all. An older schema doesn't have them all.
        if let Err(e) = conn.execute(&format!("INSERT INTO main.{table} SELECT * FROM damaged.{table}"), []) {
            tracing::warn!(error = %e, table, "can't read that out of the damaged database");
            if table == "meta"
                && let Err(e) = meta_from_a_copy(&conn, damaged)
            {
                tracing::warn!(error = %e, "what was kept about the devices starts over");
            }
        }
    }
    conn.execute("DETACH damaged", [])?;
    Ok(conn)
}

impl Store {
    /// Says once that this database was made for a damaged one, and from what.
    pub fn take_restored(&self) -> Option<RestoredStorage> {
        let from = self.with(|c| {
            let from = c
                .query_row("SELECT value FROM meta WHERE key = ?1", [TELL], |r| r.get::<_, String>(0))
                .optional()?;
            if from.is_some() {
                c.execute("DELETE FROM meta WHERE key = ?1", [TELL])?;
            }
            Ok(from)
        });
        let from = from.unwrap_or_default()?;
        let known = RestoredStorage::BEST_FIRST.into_iter().chain([RestoredStorage::BeforeUpdate]);
        known.into_iter().find(|it| it.key() == from)
    }

    /// Removes the copies of the database kept beside it, which still have what was just
    /// deleted here.
    pub fn drop_copies(&self) -> Result<()> {
        match &self.data_dir {
            Some(dir) => Ok(drop_all(dir)?),
            None => Ok(()),
        }
    }
}
