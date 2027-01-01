// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Where [`Store::notify_hidden`] keeps a PC's hidden apps.
pub(super) fn notify_hidden_key(peer: &DeviceId) -> String {
    format!("notify_hidden:{peer}")
}

const SEND_HELPER: &str = "send_helper:";

pub(super) fn send_helper_key(peer: &DeviceId) -> String {
    format!("{SEND_HELPER}{peer}")
}

pub(super) fn own_send_helper_key(pc: &DeviceId) -> String {
    format!("own_send_helper:{pc}")
}

/// PC side: this PC's adb reached that phone once ([`Store::adb_reached`]).
pub(super) fn adb_reached_key(phone: &DeviceId) -> String {
    format!("adb_reached:{phone}")
}

fn read_key(hex: &str) -> Option<DeviceId> {
    data_encoding::HEXLOWER.decode(hex.as_bytes()).ok()?.try_into().ok().map(DeviceId)
}

/// Phone side: the beacon secret a PC gave (`crate::beacon`).
pub(super) fn beacon_key_key(peer: &DeviceId) -> String {
    format!("beacon_key:{peer}")
}

/// Phone side: the host key of a PC's administrator-prompt helper, pinned
/// when the user typed that PC's code (`crate::secure_desktop`).
pub(super) fn sd_host_key_key(peer: &DeviceId) -> String {
    format!("sd_host_key:{peer}")
}

/// Which account on its computer a peer is, as it told this device
/// (`PairConfirmed::account`). Here and not in `peers`: a version without it can still
/// open the database.
pub(super) fn account_key(peer: &DeviceId) -> String {
    format!("account:{peer}")
}

/// Which computer a peer runs on, as it told this device (`PairConfirmed::computer`).
/// Here for the same reason as [`account_key`].
pub(super) fn computer_key(peer: &DeviceId) -> String {
    format!("computer:{peer}")
}

/// Where a peer's app runs, as far as it said: what tells it from another one with the
/// same install ID. Nothing from a phone or an older version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Place {
    /// `PairConfirmed::account`.
    pub account: Option<String>,
    /// `PairConfirmed::computer`.
    pub computer: Option<String>,
}

impl Place {
    /// What's known of it, each with where it's kept for `peer`.
    fn known(&self, peer: &DeviceId) -> impl Iterator<Item = (String, &str)> {
        [(account_key(peer), &self.account), (computer_key(peer), &self.computer)]
            .into_iter()
            .filter_map(|(key, value)| Some((key, value.as_deref()?)))
    }
}

/// The identity a device has since it was paired again after a reinstall, by
/// the one it had before ([`Store::replaced_devices`]).
pub(super) fn replaced_by_key(old: &DeviceId) -> String {
    format!("replaced_by:{old}")
}

/// PC side: this PC's own beacon secret.
const OWN_BEACON_KEY: &str = "beacon_key";

/// A paired device as stored on disk.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PeerRecord {
    pub id: DeviceId,
    pub info: DeviceInfo,
    pub paired_at: i64,
    pub last_seen: Option<i64>,
    pub last_addrs: Vec<SocketAddr>,
    /// Capabilities from the device's last `hello`.
    pub caps: BTreeSet<String>,
    pub power: PowerLevel,
    /// Wake-on-LAN addresses from a paired PC's last `pc.wake_info`.
    pub wake_info: Option<PcWakeInfo>,
}

/// Whether `now` plays the part in a pair that `was` did when it was paired.
/// One that had none (a kind and system this version didn't know) must still
/// say the same kind and system.
fn same_role(was: &DeviceInfo, now: &DeviceInfo) -> bool {
    match crate::features::role_of(was) {
        Some(role) => crate::features::role_of(now) == Some(role),
        None => now.kind == was.kind && now.os == was.os,
    }
}

impl Store {
    /// Reads `id` again into the cached peers after a write to its row. Call
    /// with `conn` held (`c`), once the write is committed. Nothing to do
    /// before the first read; if the row can't be read the copy goes, and the
    /// next read loads every device afresh.
    fn refresh_cached_peer(&self, c: &Connection, id: &DeviceId) {
        // Only a reader holding `conn` loads the cache, so it can't appear
        // between this check and the one below; readers aren't kept waiting
        // while the row is read.
        if self.peer_cache().is_none() {
            return;
        }
        let row = c
            .prepare_cached(&format!("{SELECT} WHERE id = ?1"))
            .and_then(|mut stmt| stmt.query_row([id.as_bytes().as_slice()], row_to_peer).optional());
        let mut cache = self.peer_cache();
        let Some(peers) = cache.as_mut() else { return };
        match row {
            Ok(Some(peer)) => {
                peers.insert(*id, Arc::new(peer));
            }
            Ok(None) => {
                peers.remove(id);
            }
            Err(_) => *cache = None,
        }
    }

    /// Takes `id` out of the cached peers once its row is deleted. Call with
    /// `conn` held, after the commit.
    fn forget_cached_peer(&self, id: &DeviceId) {
        if let Some(peers) = self.peer_cache().as_mut() {
            peers.remove(id);
        }
    }

    /// Adds or replaces a paired device.
    pub fn upsert_peer(&self, id: &DeviceId, info: &DeviceInfo, paired_at: i64) -> Result<()> {
        self.upsert_peer_skipping(id, info, &Place::default(), paired_at, &[]).map(drop)
    }

    /// Adds or replaces a paired device, leaving any peer in `skip_ids` (such as
    /// currently online peers) untouched during duplicate-install cleanup. `place`
    /// tells accounts on one computer, and computers with a copy of one system, apart.
    /// Returns the older identities of the same install it replaced.
    pub fn upsert_peer_skipping(
        &self,
        id: &DeviceId,
        info: &DeviceInfo,
        place: &Place,
        paired_at: i64,
        skip_ids: &[DeviceId],
    ) -> Result<Vec<DeviceId>> {
        let screen = encode_screen(info.screen.as_ref());
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute(
                "INSERT INTO peers (id, name, kind, os, os_ver, model, accent, paired_at, screen, install_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT(id) DO UPDATE SET
                    name = excluded.name, kind = excluded.kind, os = excluded.os,
                    os_ver = excluded.os_ver, model = excluded.model,
                    accent = COALESCE(excluded.accent, peers.accent),
                    paired_at = excluded.paired_at,
                    screen = CASE WHEN excluded.screen = '' THEN peers.screen ELSE excluded.screen END,
                    install_id = COALESCE(excluded.install_id, peers.install_id)",
                params![
                    id.as_bytes().as_slice(),
                    info.name,
                    kind_to_str(info.kind),
                    info.os,
                    info.os_ver,
                    info.model,
                    info.accent.map(i64::from),
                    paired_at,
                    screen,
                    valid_install_id(info)
                ],
            )?;
            for (key, value) in place.known(id) {
                tx.execute(
                    "INSERT INTO meta (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![key, value],
                )?;
            }
            let replaced = cleanup_peers_in_tx(&tx, Some(id), skip_ids)?;
            tx.commit()?;
            // A stale copy of this device may be gone, toggles and all, and
            // with it any other identity of the same install: the next read
            // loads every device again.
            self.toggle_cache().clear();
            *self.peer_cache() = None;
            Ok(replaced)
        })
    }

    /// Keeps which account on which computer a paired device is, when its pairing didn't
    /// say. Once known each stays until the device is paired again, so a paired device
    /// can't later claim to be another one.
    pub fn learn_place(&self, id: &DeviceId, place: &Place) -> Result<()> {
        self.with(|c| {
            for (key, value) in place.known(id) {
                c.execute(
                    "INSERT OR IGNORE INTO meta (key, value)
                     SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM peers WHERE id = ?3)",
                    params![key, value, id.as_bytes().as_slice()],
                )?;
            }
            Ok(())
        })
    }

    /// Reassigns timeline entries from `from` to `to` when deduplicating a
    /// re-paired physical device.
    pub fn reassign_timeline(&self, from: &DeviceId, to: &DeviceId) -> Result<usize> {
        self.with(|c| {
            c.execute(
                "UPDATE timeline SET device_id = ?1 WHERE device_id = ?2",
                params![to.as_bytes().as_slice(), from.as_bytes().as_slice()],
            )
        })
    }

    /// Updates the stored description of a device (e.g. after a rename).
    ///
    /// Never its install ID: that is recorded only when the user pairs the
    /// device, so a paired device can't later claim to be another one and
    /// take over its pairing and history. Nor whether it's a phone or a PC,
    /// which decides what it may ask for: it stays what it was when the user
    /// paired it. A phone may still turn out a tablet, or a PC a server. One
    /// that was neither, as this version saw it, stays that until it's paired
    /// again.
    pub fn update_info(&self, id: &DeviceId, info: &DeviceInfo) -> Result<()> {
        let screen = encode_screen(info.screen.as_ref());
        // The device and its timeline name change together.
        self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let paired_as = tx
                .prepare_cached(&format!("{SELECT} WHERE id = ?1"))?
                .query_row([id.as_bytes().as_slice()], row_to_peer)
                .optional()?;
            let mut info = info.clone();
            let was = paired_as.map(|p| p.info);
            if let Some(was) = &was
                && !same_role(was, &info)
            {
                tracing::warn!(peer = %id.short(), "a paired device says it's another kind of device now; ignored");
                (info.kind, info.os, info.os_ver) = (was.kind, was.os.clone(), was.os_ver.clone());
            }
            // It says all of this on every reconnect: what's there already isn't written again.
            let known = was.is_some_and(|was| {
                let shape = if screen.is_empty() { was.screen.clone() } else { decode_screen(&screen) };
                let stays = DeviceInfo {
                    accent: info.accent.or(was.accent),
                    screen: shape,
                    install_id: was.install_id.clone(),
                    ..info.clone()
                };
                stays == was
            });
            if !known {
                tx.execute(
                    "UPDATE peers SET name = ?2, kind = ?3, os = ?4, os_ver = ?5, model = ?6,
                        accent = COALESCE(?7, accent),
                        screen = CASE WHEN ?8 = '' THEN screen ELSE ?8 END
                     WHERE id = ?1",
                    params![
                        id.as_bytes().as_slice(),
                        info.name,
                        kind_to_str(info.kind),
                        info.os,
                        info.os_ver,
                        info.model,
                        info.accent.map(i64::from),
                        screen,
                    ],
                )?;
            }
            // Only rows with another name: a device says its name on every
            // reconnect, and rewriting the whole timeline each time was wasted.
            tx.execute(
                "UPDATE timeline SET device_name = ?2 WHERE device_id = ?1 AND device_name != ?2",
                params![id.as_bytes().as_slice(), info.name],
            )?;
            tx.commit()?;
            self.refresh_cached_peer(c, id);
            Ok(())
        })
    }

    /// Records a successful connection and the peer's current direct addresses.
    pub fn record_seen(&self, id: &DeviceId, at: i64, addrs: &[SocketAddr]) -> Result<()> {
        let addrs: Vec<String> = addrs.iter().map(ToString::to_string).collect();
        self.with(|c| {
            c.execute(
                "UPDATE peers SET last_seen = ?2, last_addrs = ?3 WHERE id = ?1",
                params![id.as_bytes().as_slice(), at, addrs.join(",")],
            )?;
            self.refresh_cached_peer(c, id);
            Ok(())
        })
    }

    /// Records when a device that was connected was last here.
    pub fn record_left(&self, id: &DeviceId, at: i64) -> Result<()> {
        self.with(|c| {
            c.execute(
                "UPDATE peers SET last_seen = ?2 WHERE id = ?1",
                params![id.as_bytes().as_slice(), at],
            )?;
            self.refresh_cached_peer(c, id);
            Ok(())
        })
    }

    /// Records the capabilities and power level a device last announced.
    /// `None` keeps the stored value.
    pub fn update_capabilities(
        &self,
        id: &DeviceId,
        caps: Option<&BTreeSet<String>>,
        power: Option<PowerLevel>,
    ) -> Result<()> {
        let caps = caps.map(|c| c.iter().map(String::as_str).collect::<Vec<_>>().join(","));
        self.with(|c| {
            // The same as before isn't written again: a device says it on every reconnect.
            c.execute(
                "UPDATE peers SET caps = coalesce(?2, caps), power = coalesce(?3, power) WHERE id = ?1
                 AND (caps IS NOT coalesce(?2, caps) OR power IS NOT coalesce(?3, power))",
                params![id.as_bytes().as_slice(), caps, power.map(power_to_str)],
            )?;
            self.refresh_cached_peer(c, id);
            Ok(())
        })
    }

    /// Records or clears the Wake-on-LAN addresses reported by a paired PC.
    pub fn update_wake_info(&self, id: &DeviceId, info: Option<&PcWakeInfo>) -> Result<()> {
        let encoded = info.map(PcWakeInfo::to_storage_string).unwrap_or_default();
        self.with(|c| {
            c.execute(
                "UPDATE peers SET wake_info = ?2 WHERE id = ?1 AND wake_info IS NOT ?2",
                params![id.as_bytes().as_slice(), encoded],
            )?;
            self.refresh_cached_peer(c, id);
            Ok(())
        })
    }

    /// The per-device toggles the user has set. Unset toggles are absent;
    /// callers apply the defaults.
    pub fn toggles(&self, id: &DeviceId) -> Result<HashMap<String, bool>> {
        Ok((*self.cached_toggles(id)?).clone())
    }

    /// Tests: makes every later read of `table` fail.
    #[cfg(test)]
    pub fn break_table(&self, table: &str) {
        self.with(|c| c.execute_batch(&format!("DROP TABLE {table}"))).unwrap();
    }

    /// One toggle as the user set it, or `None` if they never did.
    pub fn toggle(&self, id: &DeviceId, toggle: &str) -> Result<Option<bool>> {
        Ok(self.cached_toggles(id)?.get(toggle).copied())
    }

    fn cached_toggles(&self, id: &DeviceId) -> Result<Arc<HashMap<String, bool>>> {
        if let Some(toggles) = self.toggle_cache().get(id) {
            return Ok(toggles.clone());
        }
        self.with(|c| {
            let mut stmt = c.prepare_cached("SELECT toggle, enabled FROM peer_toggles WHERE peer = ?1")?;
            let toggles: HashMap<String, bool> = stmt
                .query_map([id.as_bytes().as_slice()], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0))
                })?
                .collect::<rusqlite::Result<_>>()?;
            let toggles = Arc::new(toggles);
            self.toggle_cache().insert(*id, toggles.clone());
            Ok(toggles)
        })
    }

    pub fn set_toggle(&self, id: &DeviceId, toggle: &str, enabled: bool) -> Result<()> {
        self.with(|c| {
            c.execute(
                "INSERT INTO peer_toggles (peer, toggle, enabled) VALUES (?1, ?2, ?3)
                 ON CONFLICT(peer, toggle) DO UPDATE SET enabled = excluded.enabled",
                params![id.as_bytes().as_slice(), toggle, i64::from(enabled)],
            )?;
            self.toggle_cache().remove(id);
            Ok(())
        })
    }

    /// Devices that were paired again under a new identity: the old one and
    /// the one each has now. Kept, so an app that stopped halfway through
    /// moving what it keeps for one can go on at its next start.
    pub fn replaced_devices(&self) -> Result<Vec<(DeviceId, DeviceId)>> {
        self.with(|c| {
            let mut stmt = c.prepare("SELECT key, value FROM meta WHERE key GLOB 'replaced_by:*'")?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows
                .iter()
                .filter_map(|(key, now)| {
                    Some((key.strip_prefix("replaced_by:")?.parse().ok()?, now.parse().ok()?))
                })
                .collect())
        })
    }

    /// PC side: this PC's beacon secret, if it made one.
    pub fn own_beacon_key(&self) -> Result<Option<[u8; 32]>> {
        self.meta_secret(OWN_BEACON_KEY)
    }

    /// PC side: keeps a new beacon secret.
    pub fn set_own_beacon_key(&self, key: &[u8; 32]) -> Result<()> {
        self.set_meta_secret(OWN_BEACON_KEY, key)
    }

    /// Phone side: the beacon secret `peer` (a PC) gave, if any.
    pub fn peer_beacon_key(&self, peer: &DeviceId) -> Result<Option<[u8; 32]>> {
        self.meta_secret(&beacon_key_key(peer))
    }

    /// Phone side: keeps the beacon secret `peer` gave. Only for a paired
    /// device, so nothing outlives its pairing.
    pub fn set_peer_beacon_key(&self, peer: &DeviceId, key: &[u8; 32]) -> Result<()> {
        if !self.is_paired(peer)? {
            return Ok(());
        }
        self.set_meta_secret(&beacon_key_key(peer), key)
    }

    /// Phone side: the pinned host key of `peer`'s administrator-prompt helper, if any.
    pub fn peer_secure_desktop_host_key(&self, peer: &DeviceId) -> Result<Option<[u8; 32]>> {
        self.meta_secret(&sd_host_key_key(peer))
    }

    /// Phone side: pins that key. Only for a paired device, so nothing
    /// outlives its pairing.
    pub fn set_peer_secure_desktop_host_key(&self, peer: &DeviceId, key: &[u8; 32]) -> Result<()> {
        if !self.is_paired(peer)? {
            return Ok(());
        }
        self.set_meta_secret(&sd_host_key_key(peer), key)
    }

    /// The share sheet's key a paired device has here (`crate::send_helper`), with when its
    /// app last sent it (Unix seconds); `None` takes it away. Kept in `meta`, not in a table
    /// of its own: an older version refuses a database with one it doesn't know.
    pub(crate) fn set_send_helper(&self, peer: &DeviceId, key: Option<(&DeviceId, i64)>) -> Result<()> {
        let value =
            key.map(|(key, renewed)| format!("{} {renewed}", data_encoding::HEXLOWER.encode(key.as_bytes())));
        self.set_meta(&send_helper_key(peer), value.as_deref())
    }

    /// Every share sheet's key: the device, the key, and when it was last sent.
    pub(crate) fn send_helpers(&self) -> Result<Vec<(DeviceId, DeviceId, i64)>> {
        let rows: Vec<(String, String)> = self.with(|c| {
            let mut stmt = c.prepare("SELECT key, value FROM meta WHERE key GLOB 'send_helper:*'")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect()
        })?;
        let read = |(name, value): (String, String)| {
            let peer = name.strip_prefix(SEND_HELPER)?.parse().ok()?;
            let (key, renewed) = value.split_once(' ')?;
            Some((peer, read_key(key)?, renewed.parse().ok()?))
        };
        Ok(rows.into_iter().filter_map(read).collect())
    }

    /// On an iPhone: the public half of the key its share sheet has for `pc`, `None` when
    /// `pc` has to hear that there's none any more, and nothing when it never had one.
    pub(crate) fn own_send_helper(&self, pc: &DeviceId) -> Result<Option<Option<DeviceId>>> {
        let key = own_send_helper_key(pc);
        let value: Option<String> = self
            .with(|c| c.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional())?;
        Ok(value.map(|value| read_key(&value)))
    }

    pub(crate) fn set_own_send_helper(&self, pc: &DeviceId, key: Option<&DeviceId>) -> Result<()> {
        let value = key.map_or_else(|| "none".into(), |key| data_encoding::HEXLOWER.encode(key.as_bytes()));
        self.set_meta(&own_send_helper_key(pc), Some(&value))
    }

    /// `pc` heard that there's no key any more. One the app made meanwhile stays.
    pub(crate) fn forget_own_send_helper(&self, pc: &DeviceId) -> Result<()> {
        let key = own_send_helper_key(pc);
        self.with(|c| c.execute("DELETE FROM meta WHERE key = ?1 AND value = 'none'", [key]).map(|_| ()))
    }

    /// PC side: whether this PC's adb ever reached the paired `phone`, which showed through
    /// it who it is.
    #[cfg_attr(not(feature = "adb"), allow(dead_code))]
    pub(crate) fn adb_reached(&self, phone: &DeviceId) -> Result<bool> {
        let key = adb_reached_key(phone);
        let kept =
            self.with(|c| c.query_row("SELECT 1 FROM meta WHERE key = ?1", [key], |_| Ok(())).optional())?;
        Ok(kept.is_some())
    }

    /// Keeps that it did. Only for a paired device, so nothing outlives its pairing.
    #[cfg_attr(not(feature = "adb"), allow(dead_code))]
    pub(crate) fn note_adb_reached(&self, phone: &DeviceId) -> Result<()> {
        if !self.is_paired(phone)? || self.adb_reached(phone)? {
            return Ok(());
        }
        self.set_meta(&adb_reached_key(phone), Some("1"))
    }

    fn set_meta(&self, key: &str, value: Option<&str>) -> Result<()> {
        self.with(|c| {
            match value {
                Some(value) => c.execute(
                    "INSERT INTO meta (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![key, value],
                )?,
                None => c.execute("DELETE FROM meta WHERE key = ?1", [key])?,
            };
            Ok(())
        })
    }

    /// A 32-byte secret kept in `meta`, sealed like queued content.
    fn meta_secret(&self, key: &str) -> Result<Option<[u8; 32]>> {
        let stored: Option<String> = self
            .with(|c| c.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional())?;
        Ok(stored.and_then(|value| {
            let encoded = value.strip_prefix(SEALED_PREFIX)?;
            let sealed = data_encoding::BASE64.decode(encoded.as_bytes()).ok()?;
            self.queue_seal.open(&sealed)?.try_into().ok()
        }))
    }

    fn set_meta_secret(&self, key: &str, secret: &[u8; 32]) -> Result<()> {
        let sealed = self.queue_seal.seal(secret)?;
        let value = format!("{SEALED_PREFIX}{}", data_encoding::BASE64.encode(&sealed));
        self.with(|c| {
            c.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?;
            Ok(())
        })
    }

    /// The apps `peer` (a PC) hides, whose notifications stay on this phone (#701).
    pub fn notify_hidden(&self, peer: &DeviceId) -> Result<BTreeSet<String>> {
        self.with(|c| {
            let json: Option<String> = c
                .query_row("SELECT value FROM meta WHERE key = ?1", [notify_hidden_key(peer)], |r| r.get(0))
                .optional()?;
            Ok(json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
        })
    }

    /// Keeps the apps `peer` hides; an empty list forgets them.
    pub fn set_notify_hidden(&self, peer: &DeviceId, apps: &BTreeSet<String>) -> Result<()> {
        self.with(|c| {
            if apps.is_empty() {
                c.execute("DELETE FROM meta WHERE key = ?1", [notify_hidden_key(peer)])?;
            } else {
                c.execute(
                    "INSERT INTO meta (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![notify_hidden_key(peer), serde_json::to_string(apps).unwrap_or_default()],
                )?;
            }
            Ok(())
        })
    }

    /// Phone side: this phone's proximity settings for `pc` (#862), all off
    /// until set.
    pub fn proximity_settings(&self, pc: &DeviceId) -> Result<crate::proximity::Settings> {
        self.with(|c| {
            let json: Option<String> = c
                .query_row(
                    "SELECT value FROM meta WHERE key = ?1",
                    [crate::proximity::settings_key(pc)],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(json.map(|j| crate::proximity::Settings::from_json(&j)).unwrap_or_default())
        })
    }

    /// Keeps this phone's proximity settings for `pc`; all off forgets them.
    pub fn set_proximity_settings(&self, pc: &DeviceId, settings: &crate::proximity::Settings) -> Result<()> {
        self.with(|c| {
            if *settings == crate::proximity::Settings::default() {
                c.execute("DELETE FROM meta WHERE key = ?1", [crate::proximity::settings_key(pc)])?;
            } else {
                c.execute(
                    "INSERT INTO meta (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![crate::proximity::settings_key(pc), settings.to_json()],
                )?;
            }
            Ok(())
        })
    }

    /// Phone side: since when (Unix ms) this phone is away from `pc`, as
    /// [`Store::set_away_since`] kept it.
    pub(crate) fn away_since(&self, pc: &DeviceId) -> Result<Option<u64>> {
        self.with(|c| {
            let since: Option<String> = c
                .query_row(
                    "SELECT value FROM meta WHERE key = ?1",
                    [crate::proximity::away_since_key(pc)],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(since.and_then(|s| s.parse().ok()))
        })
    }

    pub(crate) fn set_away_since(&self, pc: &DeviceId, since: Option<u64>) -> Result<()> {
        let key = crate::proximity::away_since_key(pc);
        self.with(|c| {
            match since {
                Some(since) => c.execute(
                    "INSERT INTO meta (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![key, since.to_string()],
                )?,
                None => c.execute("DELETE FROM meta WHERE key = ?1", [key])?,
            };
            Ok(())
        })
    }

    /// Removes a device. Returns whether it existed.
    /// The device alone; the app unpairs with [`Store::remove_peer_with_queue`].
    #[cfg(test)]
    pub fn remove_peer(&self, id: &DeviceId) -> Result<bool> {
        let peer_str = id.to_string();
        self.with(|c| {
            let _ = c.execute("DELETE FROM cancelled_transfers WHERE peer_id = ?1", [&peer_str]);
            let _ = c.execute("DELETE FROM chat_messages WHERE peer = ?1", [&peer_str]);
            let _ = c.execute("DELETE FROM chat_threads WHERE peer = ?1", [&peer_str]);
            let _ = give_up_notes(c, id);
            let _ = c.execute("DELETE FROM meta WHERE key = ?1", [notify_hidden_key(id)]);
            let _ = c.execute("DELETE FROM meta WHERE key = ?1", [beacon_key_key(id)]);
            let _ = c.execute("DELETE FROM meta WHERE key = ?1", [send_helper_key(id)]);
            let _ = c.execute("DELETE FROM meta WHERE key = ?1", [own_send_helper_key(id)]);
            let _ = c.execute("DELETE FROM meta WHERE key = ?1", [adb_reached_key(id)]);
            let _ = super::doorbell::forget(c, id);
            let _ = c.execute("DELETE FROM meta WHERE key = ?1", [sd_host_key_key(id)]);
            let _ = c.execute("DELETE FROM meta WHERE key = ?1", [account_key(id)]);
            let _ = c.execute("DELETE FROM meta WHERE key = ?1", [computer_key(id)]);
            let _ = c.execute("DELETE FROM meta WHERE key = ?1", [crate::proximity::settings_key(id)]);
            let _ = c.execute("DELETE FROM meta WHERE key = ?1", [crate::proximity::away_since_key(id)]);
            let removed = c.execute("DELETE FROM peers WHERE id = ?1", [id.as_bytes().as_slice()])? > 0;
            // Its toggles went with it.
            self.toggle_cache().remove(id);
            self.forget_cached_peer(id);
            Ok(removed)
        })
    }

    /// Removes a device and its send queue together, so unpairing never drops
    /// the queue but keeps the device (or the reverse). Returns whether it
    /// existed and the queue items that went with it.
    pub fn remove_peer_with_queue(&self, id: &DeviceId) -> Result<(bool, Vec<(String, QueuePayload)>)> {
        let peer_str = id.to_string();
        let (existed, rows) = self.with(|c| {
            let tx = c.unchecked_transaction()?;
            let rows: Vec<(String, String)> = {
                let mut stmt =
                    tx.prepare_cached("SELECT id, payload_json FROM send_queue WHERE peer_id = ?1")?;
                stmt.query_map([&peer_str], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            };
            tx.execute("DELETE FROM send_queue WHERE peer_id = ?1", [&peer_str])?;
            tx.execute("DELETE FROM cancelled_transfers WHERE peer_id = ?1", [&peer_str])?;
            tx.execute("DELETE FROM finished_transfers WHERE peer_id = ?1", [&peer_str])?;
            tx.execute("DELETE FROM chat_messages WHERE peer = ?1", [&peer_str])?;
            tx.execute("DELETE FROM chat_threads WHERE peer = ?1", [&peer_str])?;
            give_up_notes(&tx, id)?;
            drop_unused_pictures(&tx)?;
            tx.execute("DELETE FROM meta WHERE key = ?1", [notify_hidden_key(id)])?;
            tx.execute("DELETE FROM meta WHERE key = ?1", [beacon_key_key(id)])?;
            tx.execute("DELETE FROM meta WHERE key = ?1", [send_helper_key(id)])?;
            tx.execute("DELETE FROM meta WHERE key = ?1", [own_send_helper_key(id)])?;
            tx.execute("DELETE FROM meta WHERE key = ?1", [adb_reached_key(id)])?;
            super::doorbell::forget(&tx, id)?;
            tx.execute("DELETE FROM meta WHERE key = ?1", [sd_host_key_key(id)])?;
            tx.execute("DELETE FROM meta WHERE key = ?1", [account_key(id)])?;
            tx.execute("DELETE FROM meta WHERE key = ?1", [computer_key(id)])?;
            tx.execute("DELETE FROM meta WHERE key = ?1", [crate::proximity::settings_key(id)])?;
            tx.execute("DELETE FROM meta WHERE key = ?1", [crate::proximity::away_since_key(id)])?;
            let existed = tx.execute("DELETE FROM peers WHERE id = ?1", [id.as_bytes().as_slice()])? > 0;
            tx.commit()?;
            // Before `conn` is let go: an unpaired device is never paired again
            // from an old copy.
            self.forget_cached_peer(id);
            Ok((existed, rows))
        })?;
        // Its toggles went with it.
        self.toggle_cache().remove(id);
        Ok((existed, self.drop_staged(rows)))
    }

    pub fn get_peer(&self, id: &DeviceId) -> Result<Option<PeerRecord>> {
        Ok(self.peer(id)?.map(|peer| (*peer).clone()))
    }

    /// A paired device as stored, without copying it: for checks made on every
    /// packet. Read from memory once the devices are loaded.
    pub fn peer(&self, id: &DeviceId) -> Result<Option<Arc<PeerRecord>>> {
        let cached = self.peer_cache().as_ref().map(|peers| peers.get(id).cloned());
        if let Some(peer) = cached {
            return Ok(peer);
        }
        self.with(|c| {
            let mut cache = self.peer_cache();
            if cache.is_none() {
                let mut stmt = c.prepare_cached(SELECT)?;
                let peers = stmt
                    .query_map([], row_to_peer)?
                    .map(|peer| peer.map(|peer| (peer.id, Arc::new(peer))))
                    .collect::<rusqlite::Result<HashMap<_, _>>>()?;
                *cache = Some(peers);
            }
            Ok(cache.as_ref().and_then(|peers| peers.get(id).cloned()))
        })
    }

    /// Whether `id` is paired and announced `cap`.
    pub fn peer_has_cap(&self, id: &DeviceId, cap: &str) -> Result<bool> {
        Ok(self.peer(id)?.is_some_and(|peer| peer.caps.contains(cap)))
    }

    pub fn is_paired(&self, id: &DeviceId) -> Result<bool> {
        Ok(self.peer(id)?.is_some())
    }

    /// Every paired device, oldest pairing first, from the cached peers.
    pub fn list_peers(&self) -> Result<Vec<PeerRecord>> {
        fn sorted(peers: &HashMap<DeviceId, Arc<PeerRecord>>) -> Vec<PeerRecord> {
            let mut list: Vec<PeerRecord> = peers.values().map(|p| (**p).clone()).collect();
            list.sort_by(|a, b| {
                a.paired_at.cmp(&b.paired_at).then_with(|| a.id.as_bytes().cmp(b.id.as_bytes()))
            });
            list
        }
        if let Some(peers) = self.peer_cache().as_ref() {
            return Ok(sorted(peers));
        }
        self.with(|c| {
            let mut cache = self.peer_cache();
            if cache.is_none() {
                let mut stmt = c.prepare_cached(SELECT)?;
                let peers = stmt
                    .query_map([], row_to_peer)?
                    .map(|peer| peer.map(|peer| (peer.id, Arc::new(peer))))
                    .collect::<rusqlite::Result<HashMap<_, _>>>()?;
                *cache = Some(peers);
            }
            Ok(cache.as_ref().map(sorted).unwrap_or_default())
        })
    }
}
