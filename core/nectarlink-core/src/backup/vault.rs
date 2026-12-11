// SPDX-License-Identifier: MPL-2.0
//! The backup's store on the PC: one SQLite file per phone, each row and each
//! attachment sealed on its own with AES-256-GCM under a random key, which is
//! itself kept sealed by the platform's [`KeyProtector`] (Windows DPAPI, the
//! macOS Keychain). Only a row's kind and a keyed hash that tells rows apart
//! are left in the clear.

use std::path::{Path, PathBuf};

use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::{BackupColumns, BackupRow, BackupSet};
use crate::identity::KeyProtector;

const KEY_LEN: usize = 32;
/// A row's identity: a keyed BLAKE3 hash.
pub type Identity = [u8; 32];
/// Written into every sealed value's associated data, with what it belongs to.
const AAD_PREFIX: &[u8] = b"nectarlink backup v1";
const SCHEMA_VERSION: i64 = 1;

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
    #[error("no random numbers")]
    Random,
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
    id_key: [u8; 32],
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
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn, path.to_path_buf(), protector)
    }

    /// A backup held in memory only, for tests.
    pub fn in_memory(protector: &dyn KeyProtector) -> Result<Vault, VaultError> {
        Self::init(Connection::open_in_memory()?, PathBuf::new(), protector)
    }

    fn init(conn: Connection, path: PathBuf, protector: &dyn KeyProtector) -> Result<Vault, VaultError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS items (
                 id BLOB PRIMARY KEY, kind TEXT NOT NULL, sealed BLOB NOT NULL);
             CREATE INDEX IF NOT EXISTS items_kind ON items (kind);
             CREATE TABLE IF NOT EXISTS parts (
                 item BLOB NOT NULL, idx INTEGER NOT NULL, sealed BLOB NOT NULL,
                 PRIMARY KEY (item, idx));",
        )?;
        let sealed_key: Option<Vec<u8>> =
            conn.query_row("SELECT v FROM meta WHERE k = 'key'", [], |r| r.get(0)).optional()?;
        let raw = match sealed_key {
            Some(sealed) => {
                let raw = protector.unprotect(&sealed).map_err(|_| VaultError::Locked)?;
                <[u8; KEY_LEN]>::try_from(raw.as_slice()).map_err(|_| VaultError::Locked)?
            }
            None => {
                let mut raw = [0u8; KEY_LEN];
                SystemRandom::new().fill(&mut raw).map_err(|_| VaultError::Random)?;
                let sealed = protector.protect(&raw)?;
                conn.execute("INSERT INTO meta (k, v) VALUES ('key', ?1)", params![sealed])?;
                conn.execute(
                    "INSERT OR REPLACE INTO meta (k, v) VALUES ('version', ?1)",
                    params![SCHEMA_VERSION.to_le_bytes().to_vec()],
                )?;
                raw
            }
        };
        let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &raw).map_err(|_| VaultError::Locked)?);
        let id_key = blake3::derive_key("NectarLink backup row identity v1", &raw);
        Ok(Vault { conn, key, id_key, path })
    }

    /// Where the backup is kept.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What tells this row apart from every other: who, when and what, never
    /// the phone's own number for it. Read state and the like are left out,
    /// so reading a text on the phone doesn't make it a new one here.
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
                for name in ["type", "date", "body"] {
                    field(col(&item.cols, name).as_bytes());
                }
                field(normalized_address(&col(&item.cols, "address")).as_bytes());
            }
            BackupSet::Mms => {
                for name in ["msg_box", "date", "m_type"] {
                    field(col(&item.cols, name).as_bytes());
                }
                let message_id =
                    item.cols.get("m_id").filter(|v| !v.is_empty()).or_else(|| item.cols.get("tr_id"));
                field(message_id.map(String::as_bytes).unwrap_or_default());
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

fn row_aad(set: BackupSet, id: &Identity) -> Vec<u8> {
    let mut aad = AAD_PREFIX.to_vec();
    aad.extend_from_slice(b"/row/");
    aad.extend_from_slice(set.as_str().as_bytes());
    aad.push(b'/');
    aad.extend_from_slice(id);
    aad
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
    use crate::{backup::BackupPartRow, identity::PlainKeyProtector};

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
        BackupRow {
            id,
            cols: cols(&[
                ("_id", &id.to_string()),
                ("thread_id", "4"),
                ("address", address),
                ("body", body),
                ("date", "1700000000123"),
                ("type", "1"),
                ("read", read),
            ]),
            addrs: Vec::new(),
            parts: Vec::new(),
        }
    }

    fn picture(id: i64) -> BackupRow {
        BackupRow {
            id,
            cols: cols(&[
                ("_id", &id.to_string()),
                ("date", "1700000000"),
                ("msg_box", "1"),
                ("m_id", "abc"),
            ]),
            addrs: vec![cols(&[("address", "+15550100"), ("type", "137")])],
            parts: vec![
                BackupPartRow { id: 11, cols: cols(&[("ct", "text/plain"), ("text", "look")]) },
                BackupPartRow { id: 12, cols: cols(&[("ct", "image/jpeg"), ("_data", "/data/x/PART_1")]) },
            ],
        }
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
}
