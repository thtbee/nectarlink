// SPDX-License-Identifier: MPL-2.0
//! SQLite storage: the trust store of paired devices, their last known
//! addresses and capabilities, and per-device settings.

use std::{
    collections::{BTreeSet, HashMap},
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
};

use nectarlink_protocol::{
    DeviceId,
    messages::{DeviceInfo, DeviceKind, Notification, PcWakeInfo, PowerLevel, ScreenShape},
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    CameraCaptureMode, Error, QueueFullError, QueueFullKind, RecordingMarker, Result, StartEmpty, TaskNotify,
    timeline::{
        DEFAULT_TIMELINE_PAGE_LIMIT, MAX_TIMELINE_PAGE_LIMIT, NewTimelineEntry, TimelineEntry, TimelineKind,
        TimelinePage, TimelineQuery, TimelineRetention,
    },
};

const FILE_NAME: &str = "nectarlink.db";

/// Holds the key that seals what waits for an offline device.
pub(crate) const QUEUE_KEY_FILE: &str = "send_queue.key";

mod chat;
mod chat_notes;
mod chat_seal;
mod copies;
mod doorbell;
mod not_sent;
mod peers;
mod queue;
mod relays;
mod rows;
mod schema;
mod timeline;
mod types;
mod unlock;

pub(crate) use chat::*;
pub(crate) use chat_notes::*;
use chat_seal::*;
use copies::*;
pub use copies::{DataFit, RestoredStorage, TRIAL_FOLDER};
pub(crate) use copies::{copy_database, data_fit};
pub(crate) use doorbell::Heard;
pub use not_sent::NotSent;
pub(crate) use peers::*;
pub use queue::*;
pub use rows::*;
use schema::*;
use timeline::*;
pub use types::*;
pub use unlock::*;

/// How a sealed `payload_json` starts: the rest is base64 of the sealed JSON.
const SEALED_PREFIX: &str = "sealed1:";

/// Seals queued content with the platform's key protector, as the clipboard
/// history is, so a copied password waiting to send isn't readable in the
/// database. Chats are sealed with it too (`chat_seal.rs`). On a platform without a protector (Linux) this is only encoding.
#[derive(Default)]
struct QueueSeal(OnceLock<Arc<dyn crate::identity::KeyProtector>>);

impl std::fmt::Debug for QueueSeal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("QueueSeal")
    }
}

impl QueueSeal {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>> {
        match self.0.get() {
            Some(protector) => protector.protect(plain).map_err(|e| Error::Internal(e.to_string())),
            None => Ok(plain.to_vec()),
        }
    }

    fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        match self.0.get() {
            Some(protector) => protector.unprotect(sealed).ok(),
            None => Some(sealed.to_vec()),
        }
    }

    fn seal_json(&self, json: &str) -> Result<String> {
        let sealed = self.seal(json.as_bytes())?;
        Ok(format!("{SEALED_PREFIX}{}", data_encoding::BASE64.encode(&sealed)))
    }

    /// The payload in `stored`, sealed or from before sealing.
    fn payload(&self, stored: &str) -> Option<QueuePayload> {
        match stored.strip_prefix(SEALED_PREFIX) {
            Some(encoded) => {
                let sealed = data_encoding::BASE64.decode(encoded.as_bytes()).ok()?;
                serde_json::from_slice(&self.open(&sealed)?).ok()
            }
            None => serde_json::from_str(stored).ok(),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Store {
    conn: Mutex<Connection>,
    data_dir: Option<PathBuf>,
    queue_seal: QueueSeal,
    /// What a deleted chat message is hashed under ([`Store::key_deleted_chats`]).
    chat_key: OnceLock<[u8; 32]>,
    /// Each device's toggles as stored, read once: they're checked on every
    /// message (each touch while mirroring), and change only when the user
    /// flips one. Filled and cleared while `conn` is held, so a write never
    /// leaves an old copy behind.
    toggles: Mutex<HashMap<DeviceId, Arc<HashMap<String, bool>>>>,
    /// Every paired device, read once: checked on every input packet and API
    /// call. Loaded on first use; changed or dropped only while `conn` is held,
    /// after the write succeeded, so a reader never sees a device the database
    /// no longer has. Lock order: `conn`, then this.
    peers: Mutex<Option<HashMap<DeviceId, Arc<PeerRecord>>>>,
    /// The timeline limits, read once: every new timeline entry needs them.
    /// Filled and replaced only while `conn` is held. Lock order: `conn`, then
    /// this.
    timeline_retention: Mutex<Option<TimelineRetention>>,
}

/// The database lock as `Store::lock_conn` gives it: the plain guard, or
/// with `perf-tests` one that records how long it was held.
#[cfg(not(feature = "perf-tests"))]
type ConnGuard<'a> = MutexGuard<'a, Connection>;

#[cfg(feature = "perf-tests")]
#[derive(Debug)]
struct ConnGuard<'a> {
    conn: MutexGuard<'a, Connection>,
    taken: std::time::Instant,
}

#[cfg(feature = "perf-tests")]
impl<'a> ConnGuard<'a> {
    fn taken(conn: MutexGuard<'a, Connection>, asked: std::time::Instant) -> Self {
        let taken = std::time::Instant::now();
        lock_timing::record_wait(taken.duration_since(asked));
        ConnGuard { conn, taken }
    }
}

#[cfg(feature = "perf-tests")]
impl std::ops::Deref for ConnGuard<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        &self.conn
    }
}

#[cfg(feature = "perf-tests")]
impl Drop for ConnGuard<'_> {
    fn drop(&mut self) {
        lock_timing::record_hold(self.taken.elapsed());
    }
}

/// How long callers wait for the database lock and how long they hold it,
/// kept apart, for benchmarks only (the `perf-tests` feature; not built
/// otherwise). The figures are for the whole process: a benchmark calls
/// [`lock_timing::reset`], runs with nothing else using a store, then reads
/// [`lock_timing::snapshot`].
#[cfg(feature = "perf-tests")]
pub mod lock_timing {
    use std::{
        sync::atomic::{AtomicU64, Ordering},
        time::Duration,
    };

    static TAKEN: AtomicU64 = AtomicU64::new(0);
    static WAIT_NS: AtomicU64 = AtomicU64::new(0);
    static WAIT_MAX_NS: AtomicU64 = AtomicU64::new(0);
    static RELEASED: AtomicU64 = AtomicU64::new(0);
    static HOLD_NS: AtomicU64 = AtomicU64::new(0);
    static HOLD_MAX_NS: AtomicU64 = AtomicU64::new(0);

    /// Lock timings since the last [`reset`].
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct LockTimes {
        /// Times the lock was taken.
        pub taken: u64,
        /// Time spent waiting to take it, in all and at most once.
        pub wait_total: Duration,
        pub wait_max: Duration,
        /// Times it was let go (fewer than `taken` while a holder still has it).
        pub released: u64,
        /// Time it was held, in all and at most once.
        pub hold_total: Duration,
        pub hold_max: Duration,
    }

    /// The timings so far.
    pub fn snapshot() -> LockTimes {
        let ns = |a: &AtomicU64| Duration::from_nanos(a.load(Ordering::Relaxed));
        LockTimes {
            taken: TAKEN.load(Ordering::Relaxed),
            wait_total: ns(&WAIT_NS),
            wait_max: ns(&WAIT_MAX_NS),
            released: RELEASED.load(Ordering::Relaxed),
            hold_total: ns(&HOLD_NS),
            hold_max: ns(&HOLD_MAX_NS),
        }
    }

    /// Starts counting again from zero.
    pub fn reset() {
        for a in [&TAKEN, &WAIT_NS, &WAIT_MAX_NS, &RELEASED, &HOLD_NS, &HOLD_MAX_NS] {
            a.store(0, Ordering::Relaxed);
        }
    }

    pub(super) fn record_wait(wait: Duration) {
        TAKEN.fetch_add(1, Ordering::Relaxed);
        add(&WAIT_NS, &WAIT_MAX_NS, wait);
    }

    pub(super) fn record_hold(hold: Duration) {
        RELEASED.fetch_add(1, Ordering::Relaxed);
        add(&HOLD_NS, &HOLD_MAX_NS, hold);
    }

    fn add(total: &AtomicU64, max: &AtomicU64, d: Duration) {
        let ns = u64::try_from(d.as_nanos()).unwrap_or(u64::MAX);
        total.fetch_add(ns, Ordering::Relaxed);
        max.fetch_max(ns, Ordering::Relaxed);
    }
}

/// On Unix, takes the group's and others' access off NectarLink's data folder
/// (`dir`), so other accounts on the computer can't read chats, codes or the
/// timeline whatever the umask was. Never the home folder itself. Elsewhere the
/// folder already belongs to the user alone.
pub(crate) fn keep_private(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if home.is_some_and(|home| same_path(&home, dir)) {
            return;
        }
        if let Ok(meta) = std::fs::metadata(dir) {
            let mode = meta.permissions().mode();
            if mode & 0o077 != 0
                && let Err(e) = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode & !0o077))
            {
                tracing::warn!(error = %e, "can't make the data folder private");
            }
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
}

#[cfg(unix)]
fn same_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// On Unix, makes the database readable by this user only before SQLite opens
/// it; its `-wal` and `-shm` files take the database's mode.
fn private_database(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let _ = std::fs::OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(path);
        for suffix in ["", "-wal", "-shm"] {
            let mut file = path.as_os_str().to_owned();
            file.push(suffix);
            if let Ok(meta) = std::fs::metadata(&file)
                && meta.permissions().mode() & 0o077 != 0
            {
                let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
            }
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

impl Store {
    /// Opens the database in `dir`. A damaged one is set aside for a new one with what
    /// can be saved of it, and one a newer version changed for the copy from before that
    /// ([`Store::take_restored`] says so).
    pub fn open(dir: &Path) -> Result<Self> {
        finish_restore(dir)?;
        let store = match Self::open_file(dir) {
            Err(OpenError::Sqlite(damage)) if is_damage(&damage) => {
                tracing::error!(error = %damage, "the database is damaged");
                if let Err(e) = restore(dir) {
                    tracing::error!(error = %e, "can't put a new database in its place");
                    return Err(damage.into());
                }
                Self::open_file(dir)?
            }
            Err(OpenError::Newer(why)) => {
                match put_copy_back(dir) {
                    Ok(true) => {}
                    Ok(false) => return Err(Error::Storage(why)),
                    Err(e) => {
                        tracing::error!(error = %e, "can't go back to the copy from before the update");
                        return Err(Error::Storage(why));
                    }
                }
                Self::open_file(dir)?
            }
            // The copy from before an upgrade may have taken the room the upgrade needs.
            Err(OpenError::Sqlite(full)) if is_full(&full) && drop_copies_before_upgrade(dir) => {
                tracing::warn!(error = %full, "no room to upgrade the database with a copy; going on without");
                Self::open_file_without_copy(dir)?
            }
            opened => opened?,
        };
        drop_old(dir);
        Ok(store)
    }

    fn open_file(dir: &Path) -> Result<Self, OpenError> {
        let path = dir.join(FILE_NAME);
        private_database(&path);
        let conn = Connection::open(&path)?;
        keep_before_upgrade(dir, &conn);
        Self::init_with_dir(conn, Some(dir.to_path_buf()))
    }

    fn open_file_without_copy(dir: &Path) -> Result<Self, OpenError> {
        Self::init_with_dir(Connection::open(dir.join(FILE_NAME))?, Some(dir.to_path_buf()))
    }

    #[cfg(test)]
    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    #[cfg(test)]
    fn init(conn: Connection) -> Result<Self> {
        Ok(Self::init_with_dir(conn, None)?)
    }

    fn init_with_dir(conn: Connection, data_dir: Option<PathBuf>) -> Result<Self, OpenError> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        // The write-ahead log shrinks back after a checkpoint. Without a limit it
        // keeps the size of its busiest moment (as big as the database itself, seen
        // on a real install), and what was deleted stays readable in it.
        conn.pragma_update(None, "journal_size_limit", 1_048_576)?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        // What's deleted is overwritten, not left in free pages.
        conn.pragma_update(None, "secure_delete", "ON")?;
        register_functions(&conn)?;
        migrate(&conn)?;
        read_pairings(&conn)?;
        drop_unused_pictures(&conn)?;
        forget_unpaired_deletes(&conn)?;
        if data_dir.is_some() {
            give_back_free_space(&conn);
        }
        Ok(Store {
            conn: Mutex::new(conn),
            data_dir,
            queue_seal: QueueSeal::default(),
            chat_key: OnceLock::new(),
            toggles: Mutex::default(),
            peers: Mutex::default(),
            timeline_retention: Mutex::default(),
        })
    }

    /// Moves everything written into the database file itself and empties its log, once
    /// whatever is being written is done.
    pub fn checkpoint(&self) -> Result<()> {
        self.with(|c| c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())))
    }

    fn with<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T> {
        let conn = self.lock_conn()?;
        f(&conn).map_err(Error::from)
    }

    /// Takes the database lock. With `perf-tests`, also times the wait for it
    /// and, when the guard drops, how long it was held (`lock_timing`).
    fn lock_conn(&self) -> Result<ConnGuard<'_>> {
        #[cfg(feature = "perf-tests")]
        let asked = std::time::Instant::now();
        // A panic while it was held rolled its transaction back with it, so the database is
        // as good as before; refusing every call until a restart helped nobody.
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        #[cfg(feature = "perf-tests")]
        let conn = ConnGuard::taken(conn, asked);
        Ok(conn)
    }

    fn toggle_cache(&self) -> MutexGuard<'_, HashMap<DeviceId, Arc<HashMap<String, bool>>>> {
        self.toggles.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn peer_cache(&self) -> MutexGuard<'_, Option<HashMap<DeviceId, Arc<PeerRecord>>>> {
        self.peers.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn retention_cache(&self) -> MutexGuard<'_, Option<TimelineRetention>> {
        self.timeline_retention.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The timeline limits, from the cache or (filling it) from `c`. Call with
    /// `conn` held.
    fn cached_retention(&self, c: &Connection) -> rusqlite::Result<TimelineRetention> {
        let mut cache = self.retention_cache();
        if let Some(retention) = *cache {
            return Ok(retention);
        }
        let retention = read_retention_conn(c)?;
        *cache = Some(retention);
        Ok(retention)
    }
}

#[cfg(test)]
mod tests;
