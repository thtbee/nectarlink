// SPDX-License-Identifier: MPL-2.0
//! The backup's store on the PC: one SQLite file per phone, each row and each
//! attachment sealed on its own with AES-256-GCM under a random key, which is
//! itself kept sealed by the platform's [`KeyProtector`] (Windows DPAPI, the
//! macOS Keychain). Only a row's kind and a keyed hash that tells rows apart
//! are left in the clear. On Unix the file is the user's alone (0600).

use std::path::{Path, PathBuf};

use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::{BackupColumns, BackupRow, BackupSet};
use crate::identity::KeyProtector;

const KEY_LEN: usize = 32;
/// A row's identity: a keyed BLAKE3 hash.
pub type Identity = [u8; 32];
/// Written into every sealed value's associated data, with what it belongs to.
const AAD_PREFIX: &[u8] = b"nectarlink backup v1";
const SCHEMA_VERSION: i64 = 1;
const SCHEMA_DDL: &str = "CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v BLOB NOT NULL);
    CREATE TABLE IF NOT EXISTS items (
        id BLOB PRIMARY KEY, kind TEXT NOT NULL, sealed BLOB NOT NULL);
    CREATE INDEX IF NOT EXISTS items_kind ON items (kind);
    CREATE TABLE IF NOT EXISTS parts (
        item BLOB NOT NULL, idx INTEGER NOT NULL, sealed BLOB NOT NULL,
        PRIMARY KEY (item, idx));
    CREATE TABLE IF NOT EXISTS missing (
        item BLOB NOT NULL, idx INTEGER NOT NULL, tries INTEGER NOT NULL,
        PRIMARY KEY (item, idx)) WITHOUT ROWID;";
/// How many backups ask for a part the phone couldn't read before it's left out for good.
const PART_TRIES: i64 = 5;

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    /// The key that opens the backup can't be unsealed here (another user
    /// account, or a reset of the system's key store).
    #[error("this backup can't be opened on this account")]
    Locked,
    /// A sealed value didn't open, or a stored row didn't read back.
    #[error("the backup is damaged")]
    Damaged,
    /// The backup was created by a newer NectarLink schema version.
    #[error("the backup was created by a newer NectarLink (schema {0}); please update")]
    UnsupportedVersion(i64),
    #[error("no random numbers")]
    Random,
    /// There's no backup there (it was deleted).
    #[error("there's no backup")]
    Missing,
}

/// How many rows a backup holds, by set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub sms: u64,
    pub mms: u64,
    pub calls: u64,
}

impl Counts {
    pub fn get(&self, set: BackupSet) -> u64 {
        match set {
            BackupSet::Sms => self.sms,
            BackupSet::Mms => self.mms,
            BackupSet::Calls => self.calls,
        }
    }

    pub fn add(&mut self, set: BackupSet, n: u64) {
        let slot = match set {
            BackupSet::Sms => &mut self.sms,
            BackupSet::Mms => &mut self.mms,
            BackupSet::Calls => &mut self.calls,
        };
        *slot = slot.saturating_add(n);
    }

    pub fn total(&self) -> u64 {
        self.sms.saturating_add(self.mms).saturating_add(self.calls)
    }
}

/// A row as the backup keeps it: every column the phone gave, and for a
/// picture message its addresses and parts. The phone's own number for the
/// row isn't kept: it means nothing on another phone.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredItem {
    pub cols: BackupColumns,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addrs: Vec<BackupColumns>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<StoredPart>,
}

/// Never prints what a message says (protocol v0 §11).
impl std::fmt::Debug for StoredItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredItem")
            .field("columns", &self.cols.len())
            .field("addrs", &self.addrs.len())
            .field("parts", &self.parts.len())
            .finish()
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredPart {
    pub cols: BackupColumns,
    /// Its bytes are in the backup.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub data: bool,
}

impl std::fmt::Debug for StoredPart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredPart").field("columns", &self.cols.len()).field("data", &self.data).finish()
    }
}

impl StoredItem {
    pub fn from_row(set: BackupSet, row: &BackupRow) -> Self {
        let mms = set == BackupSet::Mms;
        StoredItem {
            cols: row.cols.clone(),
            addrs: if mms { row.addrs.clone() } else { Vec::new() },
            parts: if mms {
                row.parts.iter().map(|p| StoredPart { cols: p.cols.clone(), data: false }).collect()
            } else {
                Vec::new()
            },
        }
    }
}

/// Whether a picture message's part has bytes of its own to fetch (a picture,
/// a sound), as against text kept in the row.
pub(crate) fn part_has_data(cols: &BackupColumns) -> bool {
    cols.get("_data").is_some_and(|path| !path.trim().is_empty())
}

pub struct Vault {
    conn: Connection,
    key: LessSafeKey,
    /// Wiped when the vault closes.
    id_key: Zeroizing<[u8; 32]>,
    path: PathBuf,
}

impl std::fmt::Debug for Vault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vault").field("path", &self.path).finish_non_exhaustive()
    }
}

impl Vault {
    /// Opens the backup at `path`, making it (and a new key) the first time.
    pub fn open(path: &Path, protector: &dyn KeyProtector) -> Result<Vault, VaultError> {
        if let Some(dir) = path.parent() {
            create_private_dir(dir)?;
        }
        create_private_file(path)?;
        let conn = Connection::open(path)?;
        // A row at a time is written during a run: with a write-ahead log that's a short
        // write each, not two syncs of the whole journal. Nothing already kept is at risk.
        // Refused while an export reads it: then the next run gets it.
        if conn
            .query_row("PRAGMA journal_mode = WAL", [], |r| r.get::<_, String>(0))
            .is_ok_and(|m| m == "wal")
        {
            conn.execute_batch("PRAGMA synchronous = NORMAL")?;
        }
        Self::init(conn, path.to_path_buf(), protector, true)
    }

    /// Opens the backup at `path` only if there is one: [`VaultError::Missing`]
    /// otherwise. Never makes one, so a backup deleted meanwhile stays deleted.
    pub fn open_existing(path: &Path, protector: &dyn KeyProtector) -> Result<Vault, VaultError> {
        if !path.is_file() {
            return Err(VaultError::Missing);
        }
        let flags =
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)
            .map_err(|e| if path.is_file() { VaultError::Db(e) } else { VaultError::Missing })?;
        Self::init(conn, path.to_path_buf(), protector, false)
    }

    /// A backup held in memory only, for tests.
    pub fn in_memory(protector: &dyn KeyProtector) -> Result<Vault, VaultError> {
        Self::init(Connection::open_in_memory()?, PathBuf::new(), protector, true)
    }

    /// `create`: make a key when the backup has none; otherwise one without a
    /// key is [`VaultError::Missing`] (its file was only just made).
    fn init(
        mut conn: Connection,
        path: PathBuf,
        protector: &dyn KeyProtector,
        create: bool,
    ) -> Result<Vault, VaultError> {
        let (version, sealed_key) = if has_meta_table(&conn)? {
            let version = validate_schema_version(&conn)?;
            let sealed_key: Option<Vec<u8>> =
                conn.query_row("SELECT v FROM meta WHERE k = 'key'", [], |r| r.get(0)).optional()?;
            (version, sealed_key)
        } else {
            (None, None)
        };
        // The raw key is wiped from memory once the keys are made from it.
        let mut raw = Zeroizing::new([0u8; KEY_LEN]);
        match sealed_key {
            Some(sealed) => {
                unseal_key(protector, &sealed, &mut raw)?;
                // From before the platform had a key store: the same key, sealed now.
                if !protector.is_sealed(&sealed)
                    && let Err(e) = seal_key_again(&conn, protector, &raw)
                {
                    tracing::warn!(error = %e, "can't seal a backup's key yet");
                }
                if create {
                    conn.execute_batch(SCHEMA_DDL)?;
                }
            }
            None if !create => return Err(VaultError::Missing),
            None if version.is_some() => return Err(VaultError::Damaged),
            None => {
                SystemRandom::new().fill(&mut raw[..]).map_err(|_| VaultError::Random)?;
                let sealed = protector.protect(&raw[..])?;
                let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let (tx_version, tx_key) = if has_meta_table(&tx)? {
                    let tx_version = validate_schema_version(&tx)?;
                    let tx_key: Option<Vec<u8>> =
                        tx.query_row("SELECT v FROM meta WHERE k = 'key'", [], |r| r.get(0)).optional()?;
                    (tx_version, tx_key)
                } else {
                    (None, None)
                };
                if let Some(existing) = tx_key {
                    drop(tx);
                    unseal_key(protector, &existing, &mut raw)?;
                    conn.execute_batch(SCHEMA_DDL)?;
                } else if tx_version.is_some() {
                    return Err(VaultError::Damaged);
                } else {
                    tx.execute_batch(SCHEMA_DDL)?;
                    tx.execute("INSERT INTO meta (k, v) VALUES ('key', ?1)", params![sealed])?;
                    tx.execute(
                        "INSERT INTO meta (k, v) VALUES ('version', ?1)",
                        params![SCHEMA_VERSION.to_le_bytes().to_vec()],
                    )?;
                    tx.commit()?;
                }
            }
        }
        let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &raw[..]).map_err(|_| VaultError::Locked)?);
        let id_key = Zeroizing::new(blake3::derive_key("NectarLink backup row identity v1", &raw[..]));
        Ok(Vault { conn, key, id_key, path })
    }

    /// Has the backup at `path` keep its key sealed by `protector`, or, not `sealed`, as it
    /// is. The same key, so everything in it still opens. On the disk once this returns.
    /// Returns whether it changed; one another key store sealed, or that isn't there, is
    /// left alone.
    pub fn reseal_key(path: &Path, protector: &dyn KeyProtector, sealed: bool) -> Result<bool, VaultError> {
        if !path.is_file() {
            return Ok(false);
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)?;
        if !has_meta_table(&conn)? {
            return Ok(false);
        }
        let kept: Option<Vec<u8>> =
            conn.query_row("SELECT v FROM meta WHERE k = 'key'", [], |r| r.get(0)).optional()?;
        let Some(kept) = kept.map(Zeroizing::new).filter(|kept| protector.is_sealed(kept) != sealed) else {
            return Ok(false);
        };
        let mut raw = Zeroizing::new([0u8; KEY_LEN]);
        if unseal_key(protector, &kept, &mut raw).is_err() {
            return Ok(false);
        }
        let new = if sealed { protector.protect(&raw[..])? } else { raw.to_vec() };
        keep_key(&conn, protector, &raw, &Zeroizing::new(new))?;
        Ok(true)
    }

    /// Where the backup is kept.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What tells this row apart from every other: who, when and what, never
    /// the phone's own number for it. Read state and the like are left out,
    /// so reading a text on the phone doesn't make it a new one here, and so
    /// is where a message is on its way out: one seen while it was sending is
    /// the same row once it's sent.
    pub fn identity(&self, set: BackupSet, item: &StoredItem) -> Identity {
        let mut hasher = blake3::Hasher::new_keyed(&self.id_key);
        let mut field = |bytes: &[u8]| {
            hasher.update(&(bytes.len() as u64).to_le_bytes());
            hasher.update(bytes);
        };
        let col = |cols: &BackupColumns, name: &str| cols.get(name).cloned().unwrap_or_default();
        field(set.as_str().as_bytes());
        match set {
            BackupSet::Sms => {
                field(settled_sms_type(&col(&item.cols, "type")).as_bytes());
                for name in ["date", "body"] {
                    field(col(&item.cols, name).as_bytes());
                }
                field(normalized_address(&col(&item.cols, "address")).as_bytes());
            }
            BackupSet::Mms => {
                // Not `msg_box` (outbox, then sent) or `m_id` (the carrier's,
                // set once it's sent): `tr_id` is the message's from the start.
                for name in ["date", "m_type", "tr_id"] {
                    field(col(&item.cols, name).as_bytes());
                }
                let mut addrs: Vec<String> = item
                    .addrs
                    .iter()
                    .map(|a| format!("{}:{}", col(a, "type"), normalized_address(&col(a, "address"))))
                    .collect();
                addrs.sort();
                addrs.dedup();
                field(addrs.len().to_string().as_bytes());
                for addr in &addrs {
                    field(addr.as_bytes());
                }
                field(item.parts.len().to_string().as_bytes());
                for part in &item.parts {
                    for name in ["ct", "text", "cl", "name"] {
                        field(col(&part.cols, name).as_bytes());
                    }
                }
            }
            BackupSet::Calls => {
                for name in ["type", "date", "duration"] {
                    field(col(&item.cols, name).as_bytes());
                }
                field(normalized_address(&col(&item.cols, "number")).as_bytes());
            }
        }
        *hasher.finalize().as_bytes()
    }

    pub fn has(&self, id: &Identity) -> Result<bool, VaultError> {
        Ok(self
            .conn
            .query_row("SELECT 1 FROM items WHERE id = ?1", params![id.as_slice()], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// Keeps `item`, with the bytes of its parts in `parts` (by the part's
    /// place in the message), unless the backup has it already. Whether it
    /// was new.
    pub fn add(
        &mut self,
        set: BackupSet,
        id: &Identity,
        item: &StoredItem,
        parts: &[(usize, Vec<u8>)],
    ) -> Result<bool, VaultError> {
        let mut item = item.clone();
        for (index, _) in parts {
            if let Some(part) = item.parts.get_mut(*index) {
                part.data = true;
            }
        }
        let plain = serde_json::to_vec(&item).map_err(|_| VaultError::Damaged)?;
        let sealed = self.seal(&row_aad(set, id), &plain)?;
        let mut sealed_parts = Vec::with_capacity(parts.len());
        for (index, data) in parts.iter().filter(|(index, _)| *index < item.parts.len()) {
            sealed_parts.push((*index as i64, self.seal(&part_aad(id, *index), data)?));
        }
        let tx = self.conn.transaction()?;
        let added = tx.execute(
            "INSERT OR IGNORE INTO items (id, kind, sealed) VALUES (?1, ?2, ?3)",
            params![id.as_slice(), set.as_str(), sealed],
        )? == 1;
        if added {
            for (index, sealed) in sealed_parts {
                tx.execute(
                    "INSERT OR REPLACE INTO parts (item, idx, sealed) VALUES (?1, ?2, ?3)",
                    params![id.as_slice(), index, sealed],
                )?;
            }
        }
        tx.commit()?;
        Ok(added)
    }

    /// Notes the parts of the row `id` that the phone couldn't read this time (one more
    /// try each), to ask for them again next time.
    pub(crate) fn note_missing(&mut self, id: &Identity, parts: &[usize]) -> Result<(), VaultError> {
        if parts.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        for index in parts {
            tx.execute(
                "INSERT INTO missing (item, idx, tries) VALUES (?1, ?2, 1)
                 ON CONFLICT (item, idx) DO UPDATE SET tries = tries + 1",
                params![id.as_slice(), *index as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The parts of the row `id` to ask the phone for again.
    pub(crate) fn missing(&self, id: &Identity) -> Result<Vec<usize>, VaultError> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT idx FROM missing WHERE item = ?1 AND tries < ?2 ORDER BY idx")?;
        let rows = stmt.query_map(params![id.as_slice(), PART_TRIES], |r| r.get::<_, i64>(0))?;
        rows.map(|r| Ok(usize::try_from(r?).unwrap_or(usize::MAX))).collect()
    }

    /// Adds the bytes of parts that were missing to the row `id` of `set`.
    pub(crate) fn fill_parts(
        &mut self,
        set: BackupSet,
        id: &Identity,
        parts: &[(usize, Vec<u8>)],
    ) -> Result<(), VaultError> {
        if parts.is_empty() {
            return Ok(());
        }
        let sealed: Vec<u8> =
            self.conn
                .query_row("SELECT sealed FROM items WHERE id = ?1", params![id.as_slice()], |r| r.get(0))?;
        let plain = self.open_sealed(&row_aad(set, id), &sealed)?;
        let mut item: StoredItem = serde_json::from_slice(&plain).map_err(|_| VaultError::Damaged)?;
        let mut sealed_parts = Vec::with_capacity(parts.len());
        for (index, data) in parts {
            let Some(part) = item.parts.get_mut(*index) else { continue };
            part.data = true;
            sealed_parts.push((*index as i64, self.seal(&part_aad(id, *index), data)?));
        }
        let plain = serde_json::to_vec(&item).map_err(|_| VaultError::Damaged)?;
        let sealed = self.seal(&row_aad(set, id), &plain)?;
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE items SET sealed = ?2 WHERE id = ?1", params![id.as_slice(), sealed])?;
        for (index, sealed) in sealed_parts {
            tx.execute(
                "INSERT OR REPLACE INTO parts (item, idx, sealed) VALUES (?1, ?2, ?3)",
                params![id.as_slice(), index, sealed],
            )?;
            tx.execute("DELETE FROM missing WHERE item = ?1 AND idx = ?2", params![id.as_slice(), index])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Keeps each of `items`, rows with no attachment bytes (texts, calls),
    /// that the backup doesn't have yet, sealed as [`Vault::add`] seals them
    /// but in one transaction: a page of rows is one write to disk, not one
    /// per row. How many were new.
    pub fn add_all(&mut self, set: BackupSet, items: &[(Identity, StoredItem)]) -> Result<u64, VaultError> {
        let mut sealed = Vec::with_capacity(items.len());
        for (id, item) in items {
            let plain = serde_json::to_vec(item).map_err(|_| VaultError::Damaged)?;
            sealed.push((id, self.seal(&row_aad(set, id), &plain)?));
        }
        let tx = self.conn.transaction()?;
        let mut added = 0u64;
        {
            let mut insert =
                tx.prepare("INSERT OR IGNORE INTO items (id, kind, sealed) VALUES (?1, ?2, ?3)")?;
            for (id, sealed) in &sealed {
                added += insert.execute(params![id.as_slice(), set.as_str(), sealed])? as u64;
            }
        }
        tx.commit()?;
        Ok(added)
    }

    pub fn counts(&self) -> Result<Counts, VaultError> {
        let mut counts = Counts::default();
        let mut stmt = self.conn.prepare("SELECT kind, COUNT(*) FROM items GROUP BY kind")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (kind, n) = row?;
            if let Some(set) = BackupSet::ALL.into_iter().find(|s| s.as_str() == kind) {
                counts.add(set, u64::try_from(n).unwrap_or(0));
            }
        }
        Ok(counts)
    }

    /// When the last backup finished (Unix ms), if one has.
    pub fn last_backup(&self) -> Result<Option<i64>, VaultError> {
        let raw: Option<Vec<u8>> =
            self.conn.query_row("SELECT v FROM meta WHERE k = 'last_backup'", [], |r| r.get(0)).optional()?;
        Ok(raw.and_then(|b| <[u8; 8]>::try_from(b.as_slice()).ok()).map(i64::from_le_bytes))
    }

    pub fn set_last_backup(&self, ms: i64) -> Result<(), VaultError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO meta (k, v) VALUES ('last_backup', ?1)",
            params![ms.to_le_bytes().to_vec()],
        )?;
        Ok(())
    }

    /// The phone's name when it was last backed up, so the backup can still
    /// be named once the phone is unpaired.
    pub fn phone_name(&self) -> Result<Option<String>, VaultError> {
        let sealed: Option<Vec<u8>> =
            self.conn.query_row("SELECT v FROM meta WHERE k = 'phone'", [], |r| r.get(0)).optional()?;
        sealed
            .map(|sealed| {
                let plain = self.open_sealed(&meta_aad("phone"), &sealed)?;
                String::from_utf8(plain).map_err(|_| VaultError::Damaged)
            })
            .transpose()
    }

    /// Keeps the phone's name, sealed like the rows.
    pub fn set_phone_name(&self, name: &str) -> Result<(), VaultError> {
        let sealed = self.seal(&meta_aad("phone"), name.as_bytes())?;
        self.conn.execute("INSERT OR REPLACE INTO meta (k, v) VALUES ('phone', ?1)", params![sealed])?;
        Ok(())
    }

    /// Every row of `set`, in the order they were backed up, with its identity.
    pub fn for_each(
        &self,
        set: BackupSet,
        mut f: impl FnMut(&Identity, StoredItem) -> Result<(), VaultError>,
    ) -> Result<(), VaultError> {
        let mut stmt = self.conn.prepare("SELECT id, sealed FROM items WHERE kind = ?1 ORDER BY rowid")?;
        let mut rows = stmt.query(params![set.as_str()])?;
        while let Some(row) = rows.next()? {
            let id: Vec<u8> = row.get(0)?;
            let sealed: Vec<u8> = row.get(1)?;
            let id = Identity::try_from(id.as_slice()).map_err(|_| VaultError::Damaged)?;
            let plain = self.open_sealed(&row_aad(set, &id), &sealed)?;
            let item: StoredItem = serde_json::from_slice(&plain).map_err(|_| VaultError::Damaged)?;
            f(&id, item)?;
        }
        Ok(())
    }

    /// The bytes of the `index`th part of the row `id`, if the backup has them.
    pub fn part(&self, id: &Identity, index: usize) -> Result<Option<Vec<u8>>, VaultError> {
        let sealed: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT sealed FROM parts WHERE item = ?1 AND idx = ?2",
                params![id.as_slice(), index as i64],
                |r| r.get(0),
            )
            .optional()?;
        sealed.map(|sealed| self.open_sealed(&part_aad(id, index), &sealed)).transpose()
    }

    /// Moves the backup at `from` to `to`, whole. False, with nothing changed, when there's none, when
    /// `to` has one already, or while something else has it open.
    pub fn rename(from: &Path, to: &Path, protector: &dyn KeyProtector) -> Result<bool, VaultError> {
        if to.exists() {
            return Ok(false);
        }
        // Opened and closed, what a run that was cut off left beside it is in the one file.
        match Self::open_existing(from, protector) {
            Err(VaultError::Missing) => return Ok(false),
            opened => drop(opened?),
        }
        let left = ["-journal", "-wal", "-shm"].iter().any(|extra| {
            let mut name = from.as_os_str().to_owned();
            name.push(extra);
            Path::new(&name).exists()
        });
        if left {
            return Ok(false);
        }
        std::fs::rename(from, to)?;
        Ok(true)
    }

    /// Deletes the backup at `path`, for good.
    pub fn delete(path: &Path) -> std::io::Result<()> {
        for extra in ["-journal", "-wal", "-shm"] {
            let mut name = path.as_os_str().to_owned();
            name.push(extra);
            match std::fs::remove_file(PathBuf::from(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// `nonce || ciphertext || tag`, with a fresh random nonce every time.
    fn seal(&self, aad: &[u8], plain: &[u8]) -> Result<Vec<u8>, VaultError> {
        let mut nonce = [0u8; NONCE_LEN];
        SystemRandom::new().fill(&mut nonce).map_err(|_| VaultError::Random)?;
        let mut sealed = plain.to_vec();
        self.key
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad), &mut sealed)
            .map_err(|_| VaultError::Damaged)?;
        let mut out = Vec::with_capacity(NONCE_LEN + sealed.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    fn open_sealed(&self, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, VaultError> {
        if sealed.len() < NONCE_LEN + AES_256_GCM.tag_len() {
            return Err(VaultError::Damaged);
        }
        let (nonce, ciphertext) = sealed.split_at(NONCE_LEN);
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| VaultError::Damaged)?;
        let mut out = ciphertext.to_vec();
        let plain =
            self.key.open_in_place(nonce, Aad::from(aad), &mut out).map_err(|_| VaultError::Damaged)?;
        Ok(plain.to_vec())
    }
}

fn has_meta_table(conn: &Connection) -> Result<bool, VaultError> {
    Ok(conn
        .query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'meta'", [], |_| Ok(()))
        .optional()?
        .is_some())
}

fn validate_schema_version(conn: &Connection) -> Result<Option<i64>, VaultError> {
    let raw: Option<Vec<u8>> =
        conn.query_row("SELECT v FROM meta WHERE k = 'version'", [], |r| r.get(0)).optional()?;
    let version = raw
        .map(|bytes| {
            <[u8; 8]>::try_from(bytes.as_slice()).map(i64::from_le_bytes).map_err(|_| VaultError::Damaged)
        })
        .transpose()?;
    if let Some(v) = version {
        if v > SCHEMA_VERSION {
            return Err(VaultError::UnsupportedVersion(v));
        }
        if v <= 0 {
            return Err(VaultError::Damaged);
        }
    }
    Ok(version)
}

fn unseal_key(
    protector: &dyn KeyProtector,
    sealed: &[u8],
    raw: &mut [u8; KEY_LEN],
) -> Result<(), VaultError> {
    let unsealed = Zeroizing::new(protector.unprotect(sealed).map_err(|_| VaultError::Locked)?);
    if unsealed.len() != KEY_LEN {
        return Err(VaultError::Locked);
    }
    raw.copy_from_slice(&unsealed);
    Ok(())
}

/// Keeps the backup's key sealed by `protector`, in one step.
fn seal_key_again(
    conn: &Connection,
    protector: &dyn KeyProtector,
    raw: &[u8; KEY_LEN],
) -> Result<(), VaultError> {
    keep_key(conn, protector, raw, &protector.protect(raw)?)
}

/// Replaces the key a backup keeps by `new`, the same `raw` key in another form, in one
/// step that's on the disk when it returns.
fn keep_key(
    conn: &Connection,
    protector: &dyn KeyProtector,
    raw: &[u8; KEY_LEN],
    new: &[u8],
) -> Result<(), VaultError> {
    let gives_raw = |kept: &[u8]| -> Result<bool, VaultError> {
        let mut again = Zeroizing::new([0u8; KEY_LEN]);
        unseal_key(protector, kept, &mut again)?;
        Ok(*again == *raw)
    };
    if !gives_raw(new)? {
        return Err(VaultError::Locked);
    }
    // The old one shouldn't linger in the database's free space, or in its log. A log that
    // isn't synced at each step (NORMAL, as the backup's runs have it) could lose this one.
    conn.execute_batch("PRAGMA secure_delete = ON; PRAGMA synchronous = FULL")?;
    let tx = conn.unchecked_transaction()?;
    tx.execute("UPDATE meta SET v = ?1 WHERE k = 'key'", params![new])?;
    let kept: Vec<u8> = tx.query_row("SELECT v FROM meta WHERE k = 'key'", [], |r| r.get(0))?;
    if !gives_raw(&kept)? {
        return Err(VaultError::Damaged);
    }
    tx.commit()?;
    let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)");
    Ok(())
}

fn row_aad(set: BackupSet, id: &Identity) -> Vec<u8> {
    let mut aad = AAD_PREFIX.to_vec();
    aad.extend_from_slice(b"/row/");
    aad.extend_from_slice(set.as_str().as_bytes());
    aad.push(b'/');
    aad.extend_from_slice(id);
    aad
}

fn meta_aad(name: &str) -> Vec<u8> {
    let mut aad = AAD_PREFIX.to_vec();
    aad.extend_from_slice(b"/meta/");
    aad.extend_from_slice(name.as_bytes());
    aad
}

/// An SMS's `type` once it has gone: outbox (4), failed (5) and queued (6)
/// are a sent text (2) on its way, so they count as one.
fn settled_sms_type(kind: &str) -> &str {
    match kind.trim() {
        "4" | "5" | "6" => "2",
        other => other,
    }
}

/// The backup's folder, made only the user can open on Unix (0700).
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(dir)
    }
}

/// The backup's file, made (or kept) only the user can read on Unix (0600)
/// before SQLite opens it; its journal takes the same mode.
fn create_private_file(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        std::fs::OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(path)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

fn part_aad(id: &Identity, index: usize) -> Vec<u8> {
    let mut aad = AAD_PREFIX.to_vec();
    aad.extend_from_slice(b"/part/");
    aad.extend_from_slice(id);
    aad.extend_from_slice(&(index as u64).to_le_bytes());
    aad
}

/// A number as its digits (and a leading `+`), so "+1 555-0100" and
/// "+15550100" are one; a name ("BANK") in lowercase.
fn normalized_address(address: &str) -> String {
    let address = address.trim();
    if address.chars().any(|c| c.is_ascii_digit())
        && address.chars().all(|c| c.is_ascii_digit() || " +-().".contains(c))
    {
        let digits: String = address.chars().filter(char::is_ascii_digit).collect();
        if address.starts_with('+') { format!("+{digits}") } else { digits }
    } else {
        address.to_lowercase()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        backup::BackupPartRow,
        identity::{LateKeyProtector, PlainKeyProtector},
    };

    struct XorProtector;

    impl KeyProtector for XorProtector {
        fn id(&self) -> u8 {
            0xEE
        }
        fn protect(&self, plaintext: &[u8]) -> std::io::Result<Vec<u8>> {
            Ok(plaintext.iter().map(|b| b ^ 0x5A).collect())
        }
        fn unprotect(&self, sealed: &[u8]) -> std::io::Result<Vec<u8>> {
            Ok(sealed.iter().map(|b| b ^ 0x5A).collect())
        }
    }

    struct Refuses;

    impl KeyProtector for Refuses {
        fn id(&self) -> u8 {
            0xEF
        }
        fn protect(&self, plaintext: &[u8]) -> std::io::Result<Vec<u8>> {
            Ok(plaintext.to_vec())
        }
        fn unprotect(&self, _sealed: &[u8]) -> std::io::Result<Vec<u8>> {
            Err(std::io::Error::other("another account"))
        }
    }

    fn cols(pairs: &[(&str, &str)]) -> BackupColumns {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    fn text(id: i64, address: &str, body: &str, read: &str) -> BackupRow {
        sent_text(id, address, body, read, "1")
    }

    fn sent_text(id: i64, address: &str, body: &str, read: &str, kind: &str) -> BackupRow {
        BackupRow {
            id,
            cols: cols(&[
                ("_id", &id.to_string()),
                ("thread_id", "4"),
                ("address", address),
                ("body", body),
                ("date", "1700000000123"),
                ("type", kind),
                ("read", read),
            ]),
            addrs: Vec::new(),
            parts: Vec::new(),
        }
    }

    fn picture(id: i64) -> BackupRow {
        picture_in(id, "1", "abc")
    }

    fn picture_in(id: i64, msg_box: &str, m_id: &str) -> BackupRow {
        BackupRow {
            id,
            cols: cols(&[
                ("_id", &id.to_string()),
                ("date", "1700000000"),
                ("msg_box", msg_box),
                ("m_type", "128"),
                ("m_id", m_id),
                ("tr_id", "T1"),
            ]),
            addrs: vec![cols(&[("address", "+15550100"), ("type", "137")])],
            parts: vec![
                BackupPartRow { id: 11, cols: cols(&[("ct", "text/plain"), ("text", "look")]) },
                BackupPartRow { id: 12, cols: cols(&[("ct", "image/jpeg"), ("_data", "/data/x/PART_1")]) },
            ],
        }
    }

    #[test]
    fn a_backup_moves_whole_and_never_over_another() {
        let dir = tempfile::tempdir().unwrap();
        let [old, new, other] = ["old.db", "new.db", "other.db"].map(|name| dir.path().join(name));
        assert!(!Vault::rename(&old, &new, &XorProtector).unwrap(), "there's none");
        let name = |path: &Path| Vault::open_existing(path, &XorProtector).unwrap().phone_name().unwrap();
        for (path, phone) in [(&old, "Pixel"), (&other, "Galaxy")] {
            Vault::open(path, &XorProtector).unwrap().set_phone_name(phone).unwrap();
        }
        assert!(!Vault::rename(&old, &other, &XorProtector).unwrap());
        assert_eq!(name(&other).as_deref(), Some("Galaxy"));
        assert!(Vault::rename(&old, &new, &XorProtector).unwrap());
        assert!(!old.exists());
        assert_eq!(name(&new).as_deref(), Some("Pixel"));
    }

    #[test]
    fn a_text_is_one_row_whatever_the_phone_numbers_it_or_whether_it_was_read() {
        let vault = Vault::in_memory(&PlainKeyProtector).unwrap();
        let a = vault.identity(
            BackupSet::Sms,
            &StoredItem::from_row(BackupSet::Sms, &text(1, "+15550100", "hi", "0")),
        );
        let b = vault.identity(
            BackupSet::Sms,
            &StoredItem::from_row(BackupSet::Sms, &text(99, "+1 555-0100", "hi", "1")),
        );
        assert_eq!(a, b);
        let other = vault.identity(
            BackupSet::Sms,
            &StoredItem::from_row(BackupSet::Sms, &text(1, "+15550100", "hi!", "0")),
        );
        assert_ne!(a, other);
        // The same words as a call log row are another row.
        let call = vault.identity(
            BackupSet::Calls,
            &StoredItem::from_row(BackupSet::Calls, &text(1, "+15550100", "hi", "0")),
        );
        assert_ne!(a, call);
    }

    #[test]
    fn a_message_seen_while_sending_is_the_same_row_once_sent() {
        let vault = Vault::in_memory(&PlainKeyProtector).unwrap();
        let sms = |kind| {
            vault.identity(
                BackupSet::Sms,
                &StoredItem::from_row(BackupSet::Sms, &sent_text(1, "+15550100", "on my way", "1", kind)),
            )
        };
        let sent = sms("2");
        for sending in ["4", "5", "6"] {
            assert_eq!(sms(sending), sent, "type {sending}");
        }
        assert_ne!(sms("1"), sent, "a text received isn't one sent");

        let mms = |msg_box, m_id| {
            vault.identity(
                BackupSet::Mms,
                &StoredItem::from_row(BackupSet::Mms, &picture_in(5, msg_box, m_id)),
            )
        };
        // In the outbox with no carrier id yet, then sent with one.
        assert_eq!(mms("4", ""), mms("2", "carrier-id"));
        let mut other = picture_in(5, "2", "carrier-id");
        other.cols.insert("tr_id".into(), "T2".into());
        assert_ne!(
            vault.identity(BackupSet::Mms, &StoredItem::from_row(BackupSet::Mms, &other)),
            mms("2", "carrier-id"),
            "another transaction is another message"
        );
    }

    #[test]
    fn the_phone_name_is_kept_sealed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phone.db");
        {
            let vault = Vault::open(&path, &XorProtector).unwrap();
            assert_eq!(vault.phone_name().unwrap(), None);
            vault.set_phone_name("Zorblax phone").unwrap();
        }
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(13).any(|w| w == b"Zorblax phone"));
        let vault = Vault::open_existing(&path, &XorProtector).unwrap();
        assert_eq!(vault.phone_name().unwrap().as_deref(), Some("Zorblax phone"));
    }

    #[test]
    fn opening_an_existing_backup_never_makes_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phone.db");
        assert!(matches!(Vault::open_existing(&path, &PlainKeyProtector), Err(VaultError::Missing)));
        assert!(!path.exists());
        drop(Vault::open(&path, &PlainKeyProtector).unwrap());
        assert!(Vault::open_existing(&path, &PlainKeyProtector).is_ok());
    }

    #[test]
    fn a_backup_from_before_the_key_store_gets_its_key_sealed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phone.db");
        Vault::open(&path, &PlainKeyProtector).unwrap().set_phone_name("Pixel").unwrap();
        let stored = |vault: &Vault| -> Vec<u8> {
            vault.conn.query_row("SELECT v FROM meta WHERE k = 'key'", [], |r| r.get(0)).unwrap()
        };
        let raw = stored(&Vault::open_existing(&path, &PlainKeyProtector).unwrap());

        let vault = Vault::open_existing(&path, &LateKeyProtector).unwrap();
        assert!(LateKeyProtector.is_sealed(&stored(&vault)));
        assert_eq!(vault.phone_name().unwrap().as_deref(), Some("Pixel"));
        drop(vault);
        let vault = Vault::open(&path, &LateKeyProtector).unwrap();
        assert_eq!(vault.phone_name().unwrap().as_deref(), Some("Pixel"));
        drop(vault);
        let file = std::fs::read(&path).unwrap();
        assert!(!file.windows(raw.len()).any(|w| w == raw), "the plain key doesn't linger");

        // Out of the key store again.
        assert!(!Vault::reseal_key(&path, &LateKeyProtector, true).unwrap(), "sealed already");
        assert!(Vault::reseal_key(&path, &LateKeyProtector, false).unwrap());
        assert!(!Vault::reseal_key(&path, &LateKeyProtector, false).unwrap());
        let vault = Vault::open_existing(&path, &PlainKeyProtector).unwrap();
        assert_eq!(stored(&vault), raw);
        assert_eq!(vault.phone_name().unwrap().as_deref(), Some("Pixel"));
        drop(vault);
        assert!(Vault::reseal_key(&path, &LateKeyProtector, true).unwrap());
        assert!(!Vault::reseal_key(&dir.path().join("none.db"), &LateKeyProtector, true).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn the_backup_is_the_users_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("texts-backup").join("phone.db");
        drop(Vault::open(&path, &PlainKeyProtector).unwrap());
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let folder = std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode();
        assert_eq!(folder & 0o077, 0, "{folder:o}");
    }

    #[test]
    fn identities_are_keyed_per_backup() {
        let row = StoredItem::from_row(BackupSet::Sms, &text(1, "+15550100", "hi", "0"));
        let one = Vault::in_memory(&PlainKeyProtector).unwrap();
        let two = Vault::in_memory(&PlainKeyProtector).unwrap();
        assert_ne!(one.identity(BackupSet::Sms, &row), two.identity(BackupSet::Sms, &row));
    }

    #[test]
    fn rows_and_attachments_are_sealed_and_read_back_after_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup").join("phone.db");
        let id;
        {
            let mut vault = Vault::open(&path, &XorProtector).unwrap();
            let item = StoredItem::from_row(BackupSet::Mms, &picture(5));
            id = vault.identity(BackupSet::Mms, &item);
            assert!(vault.add(BackupSet::Mms, &id, &item, &[(1, b"JPEGBYTES".to_vec())]).unwrap());
            assert!(!vault.add(BackupSet::Mms, &id, &item, &[]).unwrap(), "kept once");
            let sms = StoredItem::from_row(BackupSet::Sms, &text(1, "+15550100", "secret words", "0"));
            let sms_id = vault.identity(BackupSet::Sms, &sms);
            assert!(vault.add(BackupSet::Sms, &sms_id, &sms, &[]).unwrap());
            vault.set_last_backup(42).unwrap();
        }
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(12).any(|w| w == b"secret words"), "rows are sealed on disk");
        assert!(!raw.windows(9).any(|w| w == b"JPEGBYTES"), "attachments are sealed on disk");
        assert!(!raw.windows(9).any(|w| w == b"+15550100"), "numbers are sealed on disk");

        let vault = Vault::open(&path, &XorProtector).unwrap();
        assert!(vault.has(&id).unwrap());
        assert_eq!(vault.counts().unwrap(), Counts { sms: 1, mms: 1, calls: 0 });
        assert_eq!(vault.last_backup().unwrap(), Some(42));
        let mut seen = Vec::new();
        vault
            .for_each(BackupSet::Mms, |row_id, item| {
                seen.push((*row_id, item));
                Ok(())
            })
            .unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, id);
        assert!(!seen[0].1.parts[0].data && seen[0].1.parts[1].data);
        assert!(!seen[0].1.cols.is_empty());
        assert_eq!(vault.part(&id, 1).unwrap().as_deref(), Some(&b"JPEGBYTES"[..]));
        assert_eq!(vault.part(&id, 0).unwrap(), None);
    }

    #[test]
    fn a_page_of_rows_is_kept_at_once_and_reads_back_like_rows_kept_one_by_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phone.db");
        let rows = [
            text(1, "+15550100", "first", "0"),
            text(2, "+15550101", "second", "1"),
            // The same text again (a second copy on the phone): kept once.
            text(3, "+1 555-0101", "second", "0"),
        ];
        {
            let mut vault = Vault::open(&path, &XorProtector).unwrap();
            let one = StoredItem::from_row(BackupSet::Sms, &rows[0]);
            let one_id = vault.identity(BackupSet::Sms, &one);
            assert!(vault.add(BackupSet::Sms, &one_id, &one, &[]).unwrap());
            let page: Vec<(Identity, StoredItem)> = rows
                .iter()
                .map(|row| {
                    let item = StoredItem::from_row(BackupSet::Sms, row);
                    (vault.identity(BackupSet::Sms, &item), item)
                })
                .collect();
            assert_eq!(vault.add_all(BackupSet::Sms, &page).unwrap(), 1, "only the second is new");
            assert_eq!(vault.add_all(BackupSet::Sms, &page).unwrap(), 0);
            assert_eq!(vault.add_all(BackupSet::Calls, &[]).unwrap(), 0);
        }
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"second"), "rows are sealed on disk");

        let vault = Vault::open_existing(&path, &XorProtector).unwrap();
        assert_eq!(vault.counts().unwrap(), Counts { sms: 2, mms: 0, calls: 0 });
        let mut bodies = Vec::new();
        vault
            .for_each(BackupSet::Sms, |id, item| {
                assert_eq!(*id, vault.identity(BackupSet::Sms, &item));
                bodies.push(item.cols.get("body").cloned().unwrap_or_default());
                Ok(())
            })
            .unwrap();
        assert_eq!(bodies, ["first", "second"]);
    }

    #[test]
    fn a_backup_whose_key_cant_be_unsealed_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phone.db");
        drop(Vault::open(&path, &Refuses).unwrap());
        assert!(matches!(Vault::open(&path, &Refuses), Err(VaultError::Locked)));
    }

    #[test]
    fn a_sealed_row_moved_to_another_identity_doesnt_open() {
        let mut vault = Vault::in_memory(&PlainKeyProtector).unwrap();
        let a = StoredItem::from_row(BackupSet::Sms, &text(1, "+15550100", "one", "0"));
        let b = StoredItem::from_row(BackupSet::Sms, &text(2, "+15550100", "two", "0"));
        let (ida, idb) = (vault.identity(BackupSet::Sms, &a), vault.identity(BackupSet::Sms, &b));
        vault.add(BackupSet::Sms, &ida, &a, &[]).unwrap();
        vault.add(BackupSet::Sms, &idb, &b, &[]).unwrap();
        vault
            .conn
            .execute(
                "UPDATE items SET sealed = (SELECT sealed FROM items WHERE id = ?1) WHERE id = ?2",
                params![ida.as_slice(), idb.as_slice()],
            )
            .unwrap();
        assert!(matches!(vault.for_each(BackupSet::Sms, |_, _| Ok(())), Err(VaultError::Damaged)));
    }

    #[test]
    fn deleting_a_backup_removes_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phone.db");
        drop(Vault::open(&path, &PlainKeyProtector).unwrap());
        assert!(path.exists());
        Vault::delete(&path).unwrap();
        assert!(!path.exists());
        Vault::delete(&path).unwrap();
    }

    #[test]
    fn numbers_are_compared_by_their_digits() {
        assert_eq!(normalized_address(" +1 (555) 010-0 "), "+15550100");
        assert_eq!(normalized_address("5550100"), "5550100");
        assert_eq!(normalized_address("BANK"), "bank");
        assert_eq!(normalized_address("Bank 24"), "bank 24");
        assert_eq!(normalized_address(""), "");
    }

    #[test]
    fn only_parts_with_a_file_have_bytes_to_fetch() {
        assert!(part_has_data(&cols(&[("_data", "/data/PART_1")])));
        assert!(!part_has_data(&cols(&[("text", "hi")])));
        assert!(!part_has_data(&cols(&[("_data", " ")])));
    }

    #[test]
    fn newer_schema_version_fails_without_writing_schema_or_recreating() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("future.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch("CREATE TABLE meta (k TEXT PRIMARY KEY, v BLOB NOT NULL);").unwrap();
            conn.execute(
                "INSERT INTO meta (k, v) VALUES ('version', ?1)",
                params![2i64.to_le_bytes().to_vec()],
            )
            .unwrap();
        }
        assert!(matches!(Vault::open(&path, &PlainKeyProtector), Err(VaultError::UnsupportedVersion(2))));
        assert!(matches!(
            Vault::open_existing(&path, &PlainKeyProtector),
            Err(VaultError::UnsupportedVersion(2))
        ));

        let conn = Connection::open(&path).unwrap();
        let key: Option<Vec<u8>> =
            conn.query_row("SELECT v FROM meta WHERE k = 'key'", [], |r| r.get(0)).optional().unwrap();
        assert_eq!(key, None, "must not recreate key on a newer schema");
        let items_table: Option<i64> = conn
            .query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'items'", [], |r| {
                r.get(0)
            })
            .optional()
            .unwrap();
        assert_eq!(items_table, None, "must not run DDL writes on a newer schema");
    }

    #[test]
    fn legacy_vault_without_version_row_remains_readable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.db");
        let id;
        {
            let mut vault = Vault::open(&path, &XorProtector).unwrap();
            let sms = StoredItem::from_row(BackupSet::Sms, &text(1, "+15550100", "hello", "0"));
            id = vault.identity(BackupSet::Sms, &sms);
            assert!(vault.add(BackupSet::Sms, &id, &sms, &[]).unwrap());
        }
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute("DELETE FROM meta WHERE k = 'version'", []).unwrap();
        }
        let existing = Vault::open_existing(&path, &XorProtector).unwrap();
        assert!(existing.has(&id).unwrap());
        drop(existing);
        let opened = Vault::open(&path, &XorProtector).unwrap();
        assert!(opened.has(&id).unwrap());
    }

    #[test]
    fn opening_empty_existing_file_returns_missing_without_writing_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("empty.db");
        drop(Connection::open(&path).unwrap());
        assert!(matches!(Vault::open_existing(&path, &PlainKeyProtector), Err(VaultError::Missing)));
        let conn = Connection::open(&path).unwrap();
        assert!(!has_meta_table(&conn).unwrap());
    }
}
