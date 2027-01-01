// SPDX-License-Identifier: MPL-2.0
//! Agent clients and their activity, in `agents.db` next to NectarLink's own
//! data. A token is stored only as its SHA-256; the token itself lives in a
//! file only its user can read, which the app writes when the client is made.
//! What an activity row says of a call's arguments (numbers, links, paths) is
//! sealed ([`Store::sealed_with`]).

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use nectarlink_core::{KeyProtector, PlainKeyProtector};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::def::Grant;

/// Activity is kept this many days at most.
pub const ACTIVITY_DAYS: i64 = 30;
/// And at most this many rows for each agent, so a busy one can't push out
/// what another did.
pub const ACTIVITY_ROWS: i64 = 20_000;
/// What has been done to the database once, in `PRAGMA user_version`.
/// 1: agents from before new permission areas got today's presets.
/// 2: agents always allowed to send files ask again (see [`Store::upgrade`]).
/// 3: agents always allowed to press Deck tiles ask again, for each tile.
const VERSION: i64 = 3;

/// The row of the tools that use the local automation API (docs/api.md). They share one token,
/// which isn't in here, so to the gateway they're one client.
pub const API_CLIENT: &str = "local_api";
/// What it's called; the app shows it translated.
pub const API_NAME: &str = "Local automation API";

/// A program the user was asked about showing its status in Nectar Island ([`crate::island`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IslandProgram {
    /// As it was when the user was asked.
    pub name: String,
    pub allowed: bool,
}

/// One agent installation: "Claude Code", "Cursor", "my backup script".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Client {
    pub id: String,
    /// Unique and user-visible; what `--agent` names.
    pub label: String,
    pub display_name: String,
    /// `mcp-stdio`, `cli` or `http`; `api` for [`API_CLIENT`].
    pub kind: String,
    pub grants: BTreeSet<Grant>,
    /// Paired devices it may use; `None` means all of them.
    pub devices: Option<BTreeSet<String>>,
    /// Actions with a first-use confirmation the user allowed for good.
    pub remembered: BTreeSet<String>,
    /// Paused by the user: nothing it asks for is done. Also an agent after three no's.
    pub paused: bool,
    /// [`API_CLIENT`] after three no's: only what would ask the user is refused. The API's tools
    /// are many, and one that asks too much doesn't stop another's buttons.
    pub asks_paused: bool,
    pub created: i64,
    pub last_used: Option<i64>,
}

impl Client {
    pub fn grants_text(&self) -> Vec<String> {
        self.grants.iter().map(|g| g.to_text()).collect()
    }

    /// Whether this client holds `want` (write includes read).
    pub fn holds(&self, want: Grant) -> bool {
        self.grants.iter().any(|g| {
            g.scope == want.scope && (g.access == want.access || g.access == crate::def::Access::Write)
        })
    }

    /// Whether this is the local automation API and not an agent.
    pub fn is_api(&self) -> bool {
        self.id == API_CLIENT
    }
}

/// One row of the activity log. Who and what, never the content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Activity {
    pub id: i64,
    pub ts: i64,
    pub client_id: String,
    pub client_name: String,
    pub channel: String,
    pub action: String,
    pub device: Option<String>,
    pub summary: String,
    /// `ok`, `error`, or why it didn't run (`scope_denied`, `confirm_denied`…; `confirm_late`
    /// when it was allowed after the agent had stopped waiting).
    pub decision: String,
    /// `none`, `pc` or `remembered`.
    pub confirm: String,
    pub error_code: Option<String>,
    pub duration_ms: i64,
}

#[derive(Debug, thiserror::Error)]
#[error("agent store: {0}")]
pub struct StoreError(String);

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError(e.to_string())
    }
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// A new token: 32 random bytes, as 64 hex digits.
pub fn new_token() -> String {
    let bytes: [u8; 32] = rand::random();
    data_encoding::HEXLOWER.encode(&bytes)
}

pub fn token_hash(token: &str) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(token.as_bytes()))
}

/// Whether a label can be used: short, plain, and safe in a file name.
pub fn label_ok(label: &str) -> bool {
    (2..=40).contains(&label.len())
        && label.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !label.starts_with('-')
}

/// What seals the activity's arguments, asked each time: `None` until the platform's key
/// store is known.
pub type Seal = fn() -> Option<Arc<dyn KeyProtector>>;

#[derive(Debug)]
pub struct Store {
    conn: Mutex<Connection>,
    seal: Seal,
}

impl Store {
    pub fn open(path: &Path) -> Result<Store, StoreError> {
        Store::with(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Store, StoreError> {
        // Nothing of it is on a disk.
        Ok(Store::with(Connection::open_in_memory()?)?.sealed_with(|| Some(Arc::new(PlainKeyProtector))))
    }

    /// The store with what seals the activity's arguments. Without it they aren't kept.
    pub fn sealed_with(mut self, seal: Seal) -> Store {
        self.seal = seal;
        self
    }

    fn with(conn: Connection) -> Result<Store, StoreError> {
        // NORMAL, as the core's own database: a power cut can lose the last
        // rows, never damage the file, and a call doesn't wait for the disk.
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA secure_delete = ON;
             CREATE TABLE IF NOT EXISTS agent_clients (
               id TEXT PRIMARY KEY,
               label TEXT NOT NULL UNIQUE,
               display_name TEXT NOT NULL,
               kind TEXT NOT NULL,
               token_sha256 TEXT NOT NULL UNIQUE,
               grants TEXT NOT NULL,
               devices TEXT,
               read_only INTEGER NOT NULL DEFAULT 0,
               toolsets TEXT NOT NULL DEFAULT '',
               remembered TEXT NOT NULL DEFAULT '',
               paused INTEGER NOT NULL DEFAULT 0,
               created INTEGER NOT NULL,
               last_used INTEGER
             );
             CREATE TABLE IF NOT EXISTS agent_activity (
               id INTEGER PRIMARY KEY,
               ts INTEGER NOT NULL,
               client_id TEXT NOT NULL,
               client_name TEXT NOT NULL,
               channel TEXT NOT NULL,
               action TEXT NOT NULL,
               device TEXT,
               summary TEXT NOT NULL,
               decision TEXT NOT NULL,
               confirm TEXT NOT NULL,
               error_code TEXT,
               duration_ms INTEGER NOT NULL DEFAULT 0,
               sealed BLOB
             );
             CREATE TABLE IF NOT EXISTS agent_send_folders (
               path TEXT PRIMARY KEY,
               added INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS island_programs (
               name TEXT PRIMARY KEY COLLATE NOCASE,
               allowed INTEGER NOT NULL,
               added INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS agent_activity_ts ON agent_activity(ts);
             CREATE INDEX IF NOT EXISTS agent_activity_client ON agent_activity(client_id, id);",
        )?;
        // The summary, sealed. An older version goes on writing the plain column.
        let has_sealed = conn
            .prepare("SELECT 1 FROM pragma_table_info('agent_activity') WHERE name = 'sealed'")?
            .exists([])?;
        if !has_sealed {
            conn.execute("ALTER TABLE agent_activity ADD COLUMN sealed BLOB", [])?;
        }
        let store = Store { conn: Mutex::new(conn), seal: || None };
        store.upgrade()?;
        Ok(store)
    }

    /// Agents saved with a preset from before new permission areas existed get
    /// the preset as it is now, so "Read only" still means every read. Once for
    /// a database: later, the same permissions are ones the user narrowed.
    ///
    /// "Always allow" for sending files used to mean any file on the PC. Now it's
    /// about folders, so those answers go, once: the user says which folders.
    /// The same for pressing any tile of the Deck: that is allowed tile by tile.
    fn upgrade(&self) -> Result<(), StoreError> {
        let version: i64 = self.lock().query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version >= VERSION {
            return Ok(());
        }
        for client in self.clients()? {
            let grants = (version < 1).then(|| crate::upgrade_preset(&client.grants)).flatten();
            let ends = |action: &String| {
                (version < 2 && crate::folders::SENDS.contains(&action.as_str())) || action == "deck.run"
            };
            if grants.is_some() || client.remembered.iter().any(ends) {
                self.change_client(&client.id, |c| {
                    c.remembered.retain(|action| !ends(action));
                    if let Some(grants) = grants {
                        c.grants = grants;
                    }
                })?;
            }
        }
        self.lock().pragma_update(None, "user_version", VERSION)?;
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Makes a client and returns it with its token, which isn't stored.
    pub fn create_client(
        &self,
        label: &str,
        display_name: &str,
        kind: &str,
        grants: &BTreeSet<Grant>,
    ) -> Result<(Client, String), StoreError> {
        if !label_ok(label) {
            return Err(StoreError(format!("invalid label {label:?}")));
        }
        let token = new_token();
        let id_bytes: [u8; 6] = rand::random();
        let id = format!("c_{}", data_encoding::HEXLOWER.encode(&id_bytes));
        let created = now();
        self.lock().execute(
            "INSERT INTO agent_clients (id, label, display_name, kind, token_sha256, grants, created)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, label, display_name, kind, token_hash(&token), join_grants(grants), created],
        )?;
        let client = self.client(&id)?.ok_or_else(|| StoreError("just made, now missing".into()))?;
        Ok((client, token))
    }

    /// The client the local automation API's tools are, made the first time it's needed. What
    /// it may do is up to its own switches in the app, so it holds every permission here. It has
    /// no token: only the app itself can call as this one.
    pub fn api_client(&self) -> Result<Client, StoreError> {
        let all: BTreeSet<Grant> = crate::def::Scope::ALL
            .into_iter()
            .map(|scope| Grant::new(scope, crate::def::Access::Write))
            .collect();
        if let Some(client) = self.client(API_CLIENT)? {
            if client.grants == all {
                return Ok(client);
            }
            // A permission area added since.
            return self
                .change_client(API_CLIENT, |c| c.grants = all)?
                .ok_or_else(|| StoreError("the API's client is gone".into()));
        }
        // The label has a space, which no agent's can.
        self.lock().execute(
            "INSERT OR IGNORE INTO agent_clients (id, label, display_name, kind, token_sha256, grants, created)
             VALUES (?1, 'local api', ?5, 'api', ?2, ?3, ?4)",
            params![API_CLIENT, token_hash(&new_token()), join_grants(&all), now(), API_NAME],
        )?;
        self.client(API_CLIENT)?.ok_or_else(|| StoreError("just made, now missing".into()))
    }

    /// A new token for an existing client; the old one stops working.
    pub fn rotate_token(&self, id: &str) -> Result<String, StoreError> {
        let token = new_token();
        let n = self.lock().execute(
            "UPDATE agent_clients SET token_sha256 = ?1 WHERE id = ?2",
            params![token_hash(&token), id],
        )?;
        if n == 0 {
            return Err(StoreError("no such client".into()));
        }
        Ok(token)
    }

    pub fn client(&self, id: &str) -> Result<Option<Client>, StoreError> {
        Ok(self
            .lock()
            .query_row(&format!("SELECT {COLUMNS} FROM agent_clients WHERE id = ?1"), [id], row_client)
            .optional()?)
    }

    /// The client a token belongs to. The token is hashed first, so the
    /// lookup never compares the secret itself.
    pub fn client_by_token(&self, token: &str) -> Result<Option<Client>, StoreError> {
        if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(None);
        }
        Ok(self
            .lock()
            .query_row(
                &format!("SELECT {COLUMNS} FROM agent_clients WHERE token_sha256 = ?1"),
                [token_hash(&token.to_ascii_lowercase())],
                row_client,
            )
            .optional()?)
    }

    /// The hash of the token whose agent is `who` ([`crate::hello::who`]).
    pub fn token_hash_of(&self, who: &str) -> Result<Option<String>, StoreError> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT token_sha256 FROM agent_clients")?;
        let hashes = stmt.query_map([], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
        Ok(hashes.into_iter().find(|hash| crate::hello::who(hash) == who))
    }

    pub fn clients(&self) -> Result<Vec<Client>, StoreError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM agent_clients ORDER BY created"))?;
        let rows = stmt.query_map([], row_client)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Changes the settings a user can change on a client with `change`, and
    /// returns it as it is then (`None` when it's gone). Nothing else can
    /// change it in between, so one change never undoes another.
    pub fn change_client(
        &self,
        id: &str,
        change: impl FnOnce(&mut Client),
    ) -> Result<Option<Client>, StoreError> {
        let conn = self.lock();
        let Some(mut client) = conn
            .query_row(&format!("SELECT {COLUMNS} FROM agent_clients WHERE id = ?1"), [id], row_client)
            .optional()?
        else {
            return Ok(None);
        };
        change(&mut client);
        save_client(&conn, &client)?;
        Ok(Some(client))
    }

    /// Lets the clients kept to the device `old` use `new` instead, the same
    /// device paired again. Whether any were.
    pub fn move_device(&self, old: &str, new: &str) -> Result<bool, StoreError> {
        let mut moved = false;
        for client in self.clients()? {
            if client.devices.is_some_and(|devices| devices.contains(old)) {
                self.change_client(&client.id, |c| {
                    if let Some(devices) = c.devices.as_mut()
                        && devices.remove(old)
                    {
                        devices.insert(new.to_owned());
                        moved = true;
                    }
                })?;
            }
        }
        Ok(moved)
    }

    /// Saves the settings a user can change on a client, all of them.
    pub fn update_client(&self, c: &Client) -> Result<(), StoreError> {
        save_client(&self.lock(), c)
    }

    pub fn delete_client(&self, id: &str) -> Result<bool, StoreError> {
        Ok(self.lock().execute("DELETE FROM agent_clients WHERE id = ?1", [id])? > 0)
    }

    /// The folders agents may send files from without asking, resolved
    /// ([`crate::folders`]), oldest first.
    pub fn send_folders(&self) -> Result<Vec<PathBuf>, StoreError> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT path FROM agent_send_folders ORDER BY added, path")?;
        let folders = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        Ok(folders.into_iter().map(PathBuf::from).collect())
    }

    /// Adds a folder to them. Only [`crate::folders::add`] should.
    pub(crate) fn add_send_folder(&self, folder: &Path) -> Result<(), StoreError> {
        let path = folder.to_str().ok_or_else(|| StoreError("the folder's name isn't text".into()))?;
        self.lock().execute(
            "INSERT OR IGNORE INTO agent_send_folders (path, added) VALUES (?1, ?2)",
            params![path, now()],
        )?;
        Ok(())
    }

    /// Agents ask again before they send from `folder`, one of [`Store::send_folders`].
    pub fn remove_send_folder(&self, folder: &Path) -> Result<bool, StoreError> {
        let Some(path) = folder.to_str() else { return Ok(false) };
        Ok(self.lock().execute("DELETE FROM agent_send_folders WHERE path = ?1", [path])? > 0)
    }

    /// The programs the user was asked about for Nectar Island, oldest first.
    pub fn island_programs(&self) -> Result<Vec<IslandProgram>, StoreError> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT name, allowed FROM island_programs ORDER BY added, name")?;
        let programs = stmt
            .query_map([], |r| Ok(IslandProgram { name: r.get(0)?, allowed: r.get(1)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(programs)
    }

    /// What the user said about `name`, in whatever case it's written.
    pub fn island_program(&self, name: &str) -> Result<Option<IslandProgram>, StoreError> {
        Ok(self
            .lock()
            .query_row("SELECT name, allowed FROM island_programs WHERE name = ?1", [name], |r| {
                Ok(IslandProgram { name: r.get(0)?, allowed: r.get(1)? })
            })
            .optional()?)
    }

    /// Keeps what the user says about `name`.
    pub fn set_island_program(&self, name: &str, allowed: bool) -> Result<(), StoreError> {
        self.lock().execute(
            "INSERT INTO island_programs (name, allowed, added) VALUES (?1, ?2, ?3)
             ON CONFLICT(name) DO UPDATE SET allowed = excluded.allowed",
            params![name, allowed, now()],
        )?;
        Ok(())
    }

    /// Forgets `name`: it's asked about again.
    pub fn remove_island_program(&self, name: &str) -> Result<bool, StoreError> {
        Ok(self.lock().execute("DELETE FROM island_programs WHERE name = ?1", [name])? > 0)
    }

    /// Seals the arguments an earlier version kept in plain text, and has the file hold no
    /// trace of them. Does nothing when there are none, or while nothing can seal them.
    pub fn seal_old(&self) -> Result<(), StoreError> {
        let Some(seal) = (self.seal)() else { return Ok(()) };
        let conn = self.lock();
        let tx = conn.unchecked_transaction()?;
        let old: Vec<(i64, String)> = tx
            .prepare("SELECT id, summary FROM agent_activity WHERE summary != ''")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        if old.is_empty() {
            return Ok(());
        }
        for (id, summary) in &old {
            let sealed = seal.protect(summary.as_bytes()).map_err(|e| StoreError(e.to_string()))?;
            tx.execute(
                "UPDATE agent_activity SET summary = '', sealed = ?2 WHERE id = ?1",
                params![id, sealed],
            )?;
        }
        tx.commit()?;
        conn.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    fn sealed(&self, summary: &str) -> Option<Vec<u8>> {
        if summary.is_empty() {
            return None;
        }
        match (self.seal)()?.protect(summary.as_bytes()) {
            Ok(sealed) => Some(sealed),
            Err(e) => {
                tracing::debug!(error = %e, "can't seal what an agent's call was about; left out");
                None
            }
        }
    }

    /// Appends an activity row, notes that its agent was here, and prunes that
    /// agent's old rows now and then.
    pub fn log_call(&self, a: &Activity) -> Result<(), StoreError> {
        let sealed = self.sealed(&a.summary);
        let conn = self.lock();
        let conn = conn.unchecked_transaction()?;
        conn.execute("UPDATE agent_clients SET last_used = ?2 WHERE id = ?1", params![a.client_id, a.ts])?;
        conn.execute(
            "INSERT INTO agent_activity (ts, client_id, client_name, channel, action, device, summary,
               sealed, decision, confirm, error_code, duration_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', ?7, ?8, ?9, ?10, ?11)",
            params![
                a.ts,
                a.client_id,
                a.client_name,
                a.channel,
                a.action,
                a.device,
                sealed,
                a.decision,
                a.confirm,
                a.error_code,
                a.duration_ms
            ],
        )?;
        let id = conn.last_insert_rowid();
        if id % 100 == 0 {
            conn.execute("DELETE FROM agent_activity WHERE ts < ?1", [now() - ACTIVITY_DAYS * 86_400])?;
            conn.execute(PRUNE, params![a.client_id, ACTIVITY_ROWS])?;
        }
        conn.commit()?;
        Ok(())
    }

    /// Newest first; only `client_id`'s rows when given.
    pub fn activity(&self, client_id: Option<&str>, limit: usize) -> Result<Vec<Activity>, StoreError> {
        let seal = (self.seal)();
        let summary = |plain: String, sealed: Option<Vec<u8>>| {
            let opened = sealed.zip(seal.as_ref()).and_then(|(sealed, seal)| seal.unprotect(&sealed).ok());
            opened.and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or(plain)
        };
        let conn = self.lock();
        let sql =
            "SELECT id, ts, client_id, client_name, channel, action, device, summary, decision, confirm,
                     error_code, duration_ms, sealed FROM agent_activity
                   WHERE (?1 IS NULL OR client_id = ?1) ORDER BY id DESC LIMIT ?2";
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt
            .query_map(params![client_id, limit as i64], |r| {
                Ok(Activity {
                    id: r.get(0)?,
                    ts: r.get(1)?,
                    client_id: r.get(2)?,
                    client_name: r.get(3)?,
                    channel: r.get(4)?,
                    action: r.get(5)?,
                    device: r.get(6)?,
                    summary: summary(r.get(7)?, r.get(12)?),
                    decision: r.get(8)?,
                    confirm: r.get(9)?,
                    error_code: r.get(10)?,
                    duration_ms: r.get(11)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn clear_activity(&self) -> Result<(), StoreError> {
        let conn = self.lock();
        conn.execute("DELETE FROM agent_activity", [])?;
        // What was written lately is in the log beside the file too.
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }
}

const COLUMNS: &str =
    "id, label, display_name, kind, grants, devices, remembered, paused, created, last_used";

/// Keeps the newest `?2` rows of agent `?1`.
const PRUNE: &str = "DELETE FROM agent_activity WHERE client_id = ?1 AND id <= (
       SELECT id FROM agent_activity WHERE client_id = ?1 ORDER BY id DESC LIMIT 1 OFFSET ?2)";

/// The `paused` column when only what asks is paused. An older version takes it for a pause.
const ASKS_PAUSED: i64 = 2;

fn save_client(conn: &Connection, c: &Client) -> Result<(), StoreError> {
    let paused = match (c.paused, c.asks_paused) {
        (true, _) => 1,
        (false, true) => ASKS_PAUSED,
        (false, false) => 0,
    };
    let devices = c.devices.as_ref().map(|d| d.iter().cloned().collect::<Vec<_>>().join(","));
    let remembered = c.remembered.iter().cloned().collect::<Vec<_>>().join(",");
    conn.execute(
        "UPDATE agent_clients SET display_name = ?2, grants = ?3, devices = ?4, remembered = ?5,
           paused = ?6 WHERE id = ?1",
        params![c.id, c.display_name, join_grants(&c.grants), devices, remembered, paused],
    )?;
    Ok(())
}

fn row_client(r: &rusqlite::Row<'_>) -> rusqlite::Result<Client> {
    let grants: String = r.get(4)?;
    let devices: Option<String> = r.get(5)?;
    let remembered: String = r.get(6)?;
    let paused: i64 = r.get(7)?;
    Ok(Client {
        id: r.get(0)?,
        label: r.get(1)?,
        display_name: r.get(2)?,
        kind: r.get(3)?,
        grants: grants.split(',').filter_map(Grant::parse).collect(),
        devices: devices.map(|d| d.split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect()),
        remembered: remembered.split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect(),
        paused: paused != 0 && paused != ASKS_PAUSED,
        asks_paused: paused == ASKS_PAUSED,
        created: r.get(8)?,
        last_used: r.get(9)?,
    })
}

fn join_grants(grants: &BTreeSet<Grant>) -> String {
    grants.iter().map(|g| g.to_text()).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::def::{Access, Scope};

    #[test]
    fn a_pause_of_what_asks_is_told_from_the_users_own() {
        let store = Store::in_memory().unwrap();
        store.api_client().unwrap();
        let after = |paused, asks_paused| {
            store
                .change_client(API_CLIENT, |c| {
                    c.paused = paused;
                    c.asks_paused = asks_paused;
                })
                .unwrap();
            let c = store.api_client().unwrap();
            (c.paused, c.asks_paused)
        };
        assert_eq!(after(false, true), (false, true));
        assert_eq!(after(true, true), (true, false), "the user's own is all there is to say");
        assert_eq!(after(false, false), (false, false));
    }

    #[test]
    fn the_api_has_one_row_with_every_permission_and_keeps_what_was_allowed() {
        let store = Store::in_memory().unwrap();
        let api = store.api_client().unwrap();
        assert!(api.is_api() && !label_ok(&api.label), "no agent can have its name");
        assert!(Scope::ALL.iter().all(|scope| api.holds(Grant::new(*scope, Access::Write))));
        store
            .change_client(API_CLIENT, |c| {
                c.remembered.insert("link.open".into());
                c.grants.clear();
            })
            .unwrap();
        // A permission area from a newer version is added, and the rest stays.
        let again = store.api_client().unwrap();
        assert_eq!((again.grants, again.remembered), (api.grants, ["link.open".to_owned()].into()));
        assert_eq!(store.clients().unwrap().len(), 1);
    }

    fn grants(list: &[(Scope, Access)]) -> BTreeSet<Grant> {
        list.iter().map(|(s, a)| Grant::new(*s, *a)).collect()
    }

    #[test]
    fn a_client_is_found_by_its_token_and_only_by_it() {
        let store = Store::in_memory().unwrap();
        let (client, token) = store
            .create_client(
                "claude-code",
                "Claude Code",
                "mcp-stdio",
                &grants(&[(Scope::Messages, Access::Write)]),
            )
            .unwrap();
        assert_eq!(token.len(), 64);
        assert_eq!(store.client_by_token(&token).unwrap().unwrap().id, client.id);
        assert_eq!(store.client_by_token(&token.to_uppercase()).unwrap().unwrap().id, client.id);
        assert!(store.client_by_token(&new_token()).unwrap().is_none());
        assert!(store.client_by_token("short").unwrap().is_none());
        // Write includes read.
        assert!(client.holds(Grant::new(Scope::Messages, Access::Read)));
        assert!(!client.holds(Grant::new(Scope::Calls, Access::Read)));

        let new = store.rotate_token(&client.id).unwrap();
        assert!(store.client_by_token(&token).unwrap().is_none(), "the old token stops working");
        assert!(store.client_by_token(&new).unwrap().is_some());
    }

    #[test]
    fn a_program_of_the_island_is_kept_by_its_name_in_any_case() {
        let store = Store::in_memory().unwrap();
        assert_eq!(store.island_program("CC Switch").unwrap(), None);
        store.set_island_program("CC Switch", true).unwrap();
        store.set_island_program("cc switch", false).unwrap();
        let kept = IslandProgram { name: "CC Switch".into(), allowed: false };
        assert_eq!(
            store.island_programs().unwrap(),
            std::slice::from_ref(&kept),
            "one program, as first written"
        );
        assert_eq!(store.island_program("CC SWITCH").unwrap(), Some(kept));
        assert!(store.remove_island_program("cc switch").unwrap());
        assert!(store.island_programs().unwrap().is_empty());
    }

    #[test]
    fn labels_are_plain_and_unique() {
        let store = Store::in_memory().unwrap();
        assert!(store.create_client("Bad Label", "x", "cli", &BTreeSet::new()).is_err());
        assert!(store.create_client("../x", "x", "cli", &BTreeSet::new()).is_err());
        store.create_client("cursor", "Cursor", "mcp-stdio", &BTreeSet::new()).unwrap();
        assert!(store.create_client("cursor", "Cursor", "mcp-stdio", &BTreeSet::new()).is_err());
    }

    #[test]
    fn settings_round_trip() {
        let store = Store::in_memory().unwrap();
        let (mut c, _) = store.create_client("script", "Script", "cli", &BTreeSet::new()).unwrap();
        c.grants = grants(&[(Scope::Files, Access::Write), (Scope::Devices, Access::Read)]);
        c.devices = Some(["abc".to_owned()].into());
        c.remembered = ["files.send".to_owned()].into();
        c.paused = true;
        store.update_client(&c).unwrap();
        let back = store.client(&c.id).unwrap().unwrap();
        assert_eq!(back, c);
        assert!(store.delete_client(&c.id).unwrap());
        assert!(store.client(&c.id).unwrap().is_none());
    }

    #[test]
    fn a_device_limit_follows_a_device_that_was_paired_again() {
        let store = Store::in_memory().unwrap();
        let make = |label: &str, devices: Option<&[&str]>| {
            let (client, _) = store.create_client(label, label, "cli", &BTreeSet::new()).unwrap();
            let devices = devices.map(|d| d.iter().map(|d| (*d).to_owned()).collect());
            store.change_client(&client.id, |c| c.devices = devices).unwrap();
            client.id
        };
        let kept = make("kept", Some(&["old", "other"]));
        let another = make("another", Some(&["other"]));
        let all = make("all", None);
        assert!(store.move_device("old", "new").unwrap());
        let devices = |id: &str| store.client(id).unwrap().unwrap().devices;
        assert_eq!(devices(&kept), Some(["new".to_owned(), "other".to_owned()].into()));
        assert_eq!(devices(&another), Some(["other".to_owned()].into()), "it never had this one");
        assert_eq!(devices(&all), None);
        assert!(!store.move_device("old", "new").unwrap(), "once");
    }

    fn row(client: &str, action: &str) -> Activity {
        Activity {
            id: 0,
            ts: now(),
            client_id: client.into(),
            client_name: client.into(),
            channel: "cli".into(),
            action: action.into(),
            device: None,
            summary: String::new(),
            decision: "ok".into(),
            confirm: "none".into(),
            error_code: None,
            duration_ms: 1,
        }
    }

    #[test]
    fn an_old_preset_grows_once_and_a_narrowed_one_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agents.db");
        let old: BTreeSet<Grant> = crate::preset_read_only()
            .into_iter()
            .filter(|g| {
                !matches!(
                    g.scope,
                    Scope::Photos | Scope::Storage | Scope::PhoneSettings | Scope::Mirroring | Scope::Deck
                )
            })
            .collect();
        let id = {
            let store = Store::open(&path).unwrap();
            let (client, _) = store.create_client("old", "Old", "cli", &old).unwrap();
            // As a release before the new areas left it.
            store.lock().pragma_update(None, "user_version", 0).unwrap();
            client.id
        };
        let grants = |store: &Store| store.client(&id).unwrap().unwrap().grants;
        let store = Store::open(&path).unwrap();
        assert_eq!(grants(&store), crate::preset_read_only());
        // The user takes the new areas away again: that's what they want now.
        store.change_client(&id, |c| c.grants = old.clone()).unwrap();
        drop(store);
        for _ in 0..2 {
            assert_eq!(grants(&Store::open(&path).unwrap()), old);
        }
    }

    #[test]
    fn always_allow_for_files_ends_once_and_the_rest_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agents.db");
        let id = {
            let store = Store::open(&path).unwrap();
            let (client, _) = store.create_client("old", "Old", "cli", &crate::preset_everyday()).unwrap();
            let always = ["files.send", "storage.upload", "phone.settings_set"];
            store.change_client(&client.id, |c| c.remembered = always.map(str::to_owned).into()).unwrap();
            // As 0.1.8's first Nightlies and older left it.
            store.lock().pragma_update(None, "user_version", 1).unwrap();
            client.id
        };
        let client = |store: &Store| store.client(&id).unwrap().unwrap();
        let store = Store::open(&path).unwrap();
        assert_eq!(client(&store).remembered, ["phone.settings_set".to_owned()].into());
        assert_eq!(client(&store).grants, crate::preset_everyday());
        // An answer given since is one about folders, and stays.
        store.change_client(&id, |c| c.remembered.extend(["storage.upload".to_owned()])).unwrap();
        drop(store);
        assert!(client(&Store::open(&path).unwrap()).remembered.contains("storage.upload"));
    }

    #[test]
    fn always_allow_for_the_whole_deck_ends_and_folders_stay() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agents.db");
        let id = {
            let store = Store::open(&path).unwrap();
            let (client, _) = store.create_client("old", "Old", "cli", &crate::preset_everyday()).unwrap();
            let always = ["deck.run", "deck.run#ab.cd", "storage.upload"];
            store.change_client(&client.id, |c| c.remembered = always.map(str::to_owned).into()).unwrap();
            store.lock().pragma_update(None, "user_version", 2).unwrap();
            client.id
        };
        let store = Store::open(&path).unwrap();
        let kept = ["deck.run#ab.cd", "storage.upload"].map(str::to_owned);
        assert_eq!(store.client(&id).unwrap().unwrap().remembered, kept.into());
    }

    #[test]
    fn send_folders_are_kept_in_order_and_go_one_by_one() {
        let store = Store::in_memory().unwrap();
        assert!(store.send_folders().unwrap().is_empty(), "none until the user chooses one");
        for folder in ["/a/Reports", "/a/Reports", "/b, c/Ünï"] {
            store.add_send_folder(Path::new(folder)).unwrap();
        }
        let folders = [PathBuf::from("/a/Reports"), PathBuf::from("/b, c/Ünï")];
        assert_eq!(store.send_folders().unwrap(), folders);
        assert!(store.remove_send_folder(&folders[0]).unwrap());
        assert!(!store.remove_send_folder(&folders[0]).unwrap());
        assert_eq!(store.send_folders().unwrap(), folders[1..]);
    }

    #[test]
    fn a_change_keeps_what_changed_meanwhile() {
        let store = Store::in_memory().unwrap();
        let (c, _) = store.create_client("script", "Script", "cli", &crate::preset_everyday()).unwrap();
        store.change_client(&c.id, |c| c.grants = crate::preset_read_only()).unwrap();
        let after = store.change_client(&c.id, |c| c.paused = true).unwrap().unwrap();
        assert!(after.paused);
        assert_eq!(after.grants, crate::preset_read_only());
        assert!(store.change_client("c_gone", |c| c.paused = true).unwrap().is_none());
    }

    #[test]
    fn pruning_one_agents_rows_leaves_the_others() {
        let store = Store::in_memory().unwrap();
        store.log_call(&row("quiet", "sms.send")).unwrap();
        for i in 0..20 {
            store.log_call(&row("busy", &i.to_string())).unwrap();
        }
        store.lock().execute(PRUNE, params!["busy", 5]).unwrap();
        let busy = store.activity(Some("busy"), 100).unwrap();
        assert_eq!(
            busy.iter().map(|a| a.action.as_str()).collect::<Vec<_>>(),
            ["19", "18", "17", "16", "15"]
        );
        assert_eq!(store.activity(Some("quiet"), 100).unwrap().len(), 1);
        // Fewer than are kept: nothing goes.
        store.lock().execute(PRUNE, params!["busy", 5]).unwrap();
        assert_eq!(store.activity(Some("busy"), 100).unwrap().len(), 5);
    }

    /// Stands in for the app's data key.
    #[derive(Debug)]
    struct Xor;

    impl KeyProtector for Xor {
        fn id(&self) -> u8 {
            9
        }
        fn protect(&self, plaintext: &[u8]) -> std::io::Result<Vec<u8>> {
            Ok(plaintext.iter().map(|b| b ^ 0x5a).collect())
        }
        fn unprotect(&self, sealed: &[u8]) -> std::io::Result<Vec<u8>> {
            self.protect(sealed)
        }
    }

    #[test]
    fn what_a_call_was_about_is_never_on_the_disk_in_plain() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agents.db");
        let on_disk = |text: &str| {
            std::fs::read_dir(dir.path()).unwrap().flatten().any(|e| {
                // Windows doesn't let the index beside an open database be read; it holds no rows.
                std::fs::read(e.path())
                    .is_ok_and(|bytes| bytes.windows(text.len()).any(|w| w == text.as_bytes()))
            })
        };
        let about = |summary: &str| Activity { summary: summary.into(), ..row("a", "sms.send") };
        {
            // As a version without the column left it.
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE agent_activity (id INTEGER PRIMARY KEY, ts INTEGER NOT NULL,
                   client_id TEXT NOT NULL, client_name TEXT NOT NULL, channel TEXT NOT NULL,
                   action TEXT NOT NULL, device TEXT, summary TEXT NOT NULL, decision TEXT NOT NULL,
                   confirm TEXT NOT NULL, error_code TEXT, duration_ms INTEGER NOT NULL DEFAULT 0);
                 INSERT INTO agent_activity (ts, client_id, client_name, channel, action, summary,
                   decision, confirm) VALUES (1, 'a', 'a', 'cli', 'sms.send', 'to=+15550100', 'ok', 'pc');",
            )
            .unwrap();
        }
        // No key yet: nothing new is kept in plain, and nothing is lost.
        let store = Store::open(&path).unwrap();
        store.log_call(&about("to=+15550177")).unwrap();
        store.seal_old().unwrap();
        assert!(!on_disk("15550177") && on_disk("15550100"));
        let summaries = |store: &Store| {
            store.activity(None, 10).unwrap().into_iter().map(|a| a.summary).collect::<Vec<_>>()
        };
        assert_eq!(summaries(&store), ["", "to=+15550100"]);

        let store = store.sealed_with(|| Some(Arc::new(Xor)));
        store.seal_old().unwrap();
        store.log_call(&about("url=https://example.com/x")).unwrap();
        assert_eq!(summaries(&store), ["url=https://example.com/x", "", "to=+15550100"]);
        assert!(!on_disk("15550100") && !on_disk("example.com"));

        store.clear_activity().unwrap();
        assert!(store.activity(None, 10).unwrap().is_empty());
        let sealed = Xor.protect(b"example.com").unwrap();
        assert!(!on_disk(std::str::from_utf8(&sealed).unwrap()), "nor sealed");
    }

    #[test]
    fn activity_is_listed_newest_first_and_per_client() {
        let store = Store::in_memory().unwrap();
        store.log_call(&row("a", "devices.list")).unwrap();
        store.log_call(&row("b", "sms.send")).unwrap();
        store.log_call(&row("a", "media.control")).unwrap();
        let all = store.activity(None, 10).unwrap();
        assert_eq!(
            all.iter().map(|a| a.action.as_str()).collect::<Vec<_>>(),
            ["media.control", "sms.send", "devices.list"]
        );
        assert_eq!(store.activity(Some("a"), 10).unwrap().len(), 2);
        store.clear_activity().unwrap();
        assert!(store.activity(None, 10).unwrap().is_empty());
    }
}
