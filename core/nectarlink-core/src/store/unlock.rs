// SPDX-License-Identifier: MPL-2.0

use super::*;

/// A pending forget of Windows unlock keys (`unlock.forget`).
pub(crate) const FORGET_UNLOCK: &str = "unlock";
/// A pending forget of Linux unlock keys (`unlock.linux.v1.forget`).
pub(crate) const FORGET_LINUX: &str = "linux";

/// An unlock forget a device still has to be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwedForget {
    pub id: i64,
    /// [`FORGET_UNLOCK`] or [`FORGET_LINUX`].
    pub kind: String,
    /// The user (a Windows SID or a Linux uid), `None` for everyone.
    pub user: Option<String>,
}

/// One Windows user enrolled to unlock with a phone (ADR 0009).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlockEntry {
    pub user: String,
    pub user_name: String,
    pub sealed: crate::unlock::Sealed,
    pub wrapped: Vec<u8>,
    pub enrolled_at: i64,
}

impl Store {
    /// Keeps `entry` for `peer`, replacing an earlier one for the same user.
    pub fn save_unlock(&self, peer: &DeviceId, entry: &UnlockEntry) -> Result<()> {
        self.with(|c| {
            c.execute(
                "INSERT INTO unlock_vault (peer, user, user_name, nonce, sealed, wrapped, enrolled_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(peer, user) DO UPDATE SET user_name = excluded.user_name,
                    nonce = excluded.nonce, sealed = excluded.sealed, wrapped = excluded.wrapped,
                    enrolled_at = excluded.enrolled_at",
                params![
                    peer.as_bytes().as_slice(),
                    entry.user,
                    entry.user_name,
                    entry.sealed.nonce.as_slice(),
                    entry.sealed.ciphertext,
                    entry.wrapped,
                    entry.enrolled_at
                ],
            )?;
            Ok(())
        })
    }

    /// What's kept to unlock `user` with `peer`.
    pub fn unlock_entry(&self, peer: &DeviceId, user: &str) -> Result<Option<UnlockEntry>> {
        Ok(self.unlock_entries_where(peer, Some(user))?.into_iter().next())
    }

    /// Every user enrolled to unlock with `peer`.
    pub fn unlock_entries(&self, peer: &DeviceId) -> Result<Vec<UnlockEntry>> {
        self.unlock_entries_where(peer, None)
    }

    fn unlock_entries_where(&self, peer: &DeviceId, user: Option<&str>) -> Result<Vec<UnlockEntry>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT user, user_name, nonce, sealed, wrapped, enrolled_at FROM unlock_vault
                 WHERE peer = ?1 AND (?2 IS NULL OR user = ?2) ORDER BY user_name",
            )?;
            let rows = stmt.query_map(params![peer.as_bytes().as_slice(), user], |r| {
                let nonce: Vec<u8> = r.get(2)?;
                Ok((r.get(0)?, r.get(1)?, nonce, r.get(3)?, r.get(4)?, r.get(5)?))
            })?;
            let mut out = Vec::new();
            for row in rows {
                let (user, user_name, nonce, ciphertext, wrapped, enrolled_at): (
                    String,
                    String,
                    Vec<u8>,
                    Vec<u8>,
                    Vec<u8>,
                    i64,
                ) = row?;
                // A row that isn't whole can't open anything: skip it.
                let Ok(nonce) = <[u8; ring::aead::NONCE_LEN]>::try_from(nonce.as_slice()) else { continue };
                out.push(UnlockEntry {
                    user,
                    user_name,
                    sealed: crate::unlock::Sealed { nonce, ciphertext },
                    wrapped,
                    enrolled_at,
                });
            }
            Ok(out)
        })
    }

    /// Drops what's kept to unlock with `peer`, for `user` or for everyone.
    /// Returns how many users it was.
    pub fn remove_unlock(&self, peer: &DeviceId, user: Option<&str>) -> Result<usize> {
        self.with(|c| {
            c.execute(
                "DELETE FROM unlock_vault WHERE peer = ?1 AND (?2 IS NULL OR user = ?2)",
                params![peer.as_bytes().as_slice(), user],
            )
        })
    }

    /// Notes that `peer` must be told to forget `user`'s unlock keys (`None`:
    /// everyone's) of `kind` at its next connection. Everyone covers, and
    /// replaces, single users. Noting one again gives it a new id, so it's
    /// sent again even if an earlier copy is on its way. An empty user is
    /// ignored: it must never read as everyone.
    pub fn add_unlock_forget_pending(&self, peer: &DeviceId, kind: &str, user: Option<&str>) -> Result<()> {
        if user.is_some_and(str::is_empty) {
            return Ok(());
        }
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let peer = peer.as_bytes().as_slice();
            let covered: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM unlock_forget_pending WHERE peer = ?1 AND kind = ?2 AND user = '')",
                params![peer, kind],
                |r| r.get(0),
            )?;
            if user.is_none() || !covered {
                tx.execute(
                    "DELETE FROM unlock_forget_pending WHERE peer = ?1 AND kind = ?2 AND (?3 IS NULL OR user = ?3)",
                    params![peer, kind, user],
                )?;
                tx.execute(
                    "INSERT INTO unlock_forget_pending (peer, kind, user) VALUES (?1, ?2, ?3)",
                    params![peer, kind, user.unwrap_or_default()],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// The forgets owed to `peer`, oldest first.
    pub fn unlock_forget_pending(&self, peer: &DeviceId) -> Result<Vec<OwedForget>> {
        self.with(|c| {
            let mut stmt =
                c.prepare("SELECT id, kind, user FROM unlock_forget_pending WHERE peer = ?1 ORDER BY id")?;
            stmt.query_map([peer.as_bytes().as_slice()], |r| {
                let user: String = r.get(2)?;
                Ok(OwedForget { id: r.get(0)?, kind: r.get(1)?, user: Some(user).filter(|u| !u.is_empty()) })
            })?
            .collect()
        })
    }

    /// Whether the owed forget `id` is still owed.
    pub fn unlock_forget_pending_has(&self, id: i64) -> Result<bool> {
        self.with(|c| {
            c.query_row("SELECT EXISTS (SELECT 1 FROM unlock_forget_pending WHERE id = ?1)", [id], |r| {
                r.get(0)
            })
        })
    }

    /// The owed forget `id` was delivered (or refused for good).
    pub fn remove_unlock_forget_pending(&self, id: i64) -> Result<()> {
        self.with(|c| {
            c.execute("DELETE FROM unlock_forget_pending WHERE id = ?1", [id])?;
            Ok(())
        })
    }

    /// `user` enrolled again with `peer`: drops owed forgets of `kind` for that
    /// user and for everyone, which would drop the new key.
    pub fn clear_unlock_forget_pending_for(&self, peer: &DeviceId, kind: &str, user: &str) -> Result<()> {
        if user.is_empty() {
            return Ok(());
        }
        self.with(|c| {
            c.execute(
                "DELETE FROM unlock_forget_pending WHERE peer = ?1 AND kind = ?2 AND user IN (?3, '')",
                params![peer.as_bytes().as_slice(), kind, user],
            )?;
            Ok(())
        })
    }

    /// Drops every forget owed to `peer` (unlocking was turned back on).
    pub fn clear_unlock_forget_pending(&self, peer: &DeviceId) -> Result<()> {
        self.with(|c| {
            c.execute("DELETE FROM unlock_forget_pending WHERE peer = ?1", [peer.as_bytes().as_slice()])?;
            Ok(())
        })
    }
}
