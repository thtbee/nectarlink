// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Texts and calls backup (#755): keeps an encrypted copy of each phone's
//! texts, picture messages and call history on this PC
//! (nectarlink_core::backup, docs/protocol/backup.md), and writes it out as a
//! file when the user asks.
//!
//! Read-only: nothing is written to or deleted from the phone. It runs when a
//! phone allows it and this PC's switch for it is on (`messages.backup`), once
//! a day while the phone is connected, and when the user asks. Each run reads
//! the phone's whole lists again and keeps only what's new; attachments are
//! fetched only for new picture messages. A run that fails is tried again
//! after an hour, then less and less often, up to once a day.
//! The backup stays when the phone is unpaired: Settings still lists it, and
//! it is the user's to keep or delete.

use crate::i18n::tr;
use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use nectarlink_core::{
    DeviceId, Error, FeatureState, LinkState, NodeEvent,
    backup::{self, BackupSet, Counts, Vault, VaultError},
};
use tokio::sync::Notify;

use crate::{core_host, state::Changes};

/// The feature that says both devices allow a backup.
pub const FEATURE: &str = "messages.backup";
/// How often to look for a phone that's due.
const LOOK_EVERY: Duration = Duration::from_secs(30 * 60);
/// A phone is backed up again this long after its last backup.
const BACK_UP_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// After a run that failed, the next waits this long, doubling with each
/// failure in a row, up to [`BACK_UP_EVERY`].
const RETRY_FIRST: Duration = Duration::from_secs(60 * 60);

/// What a phone's backup is doing, for Settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Idle,
    /// Reading `set`; `seen` rows of it so far.
    Running {
        set: BackupSet,
        seen: u64,
    },
    Exporting,
    /// Saved to this file.
    Exported(PathBuf),
    /// Stopped by something the user should know; the text says what.
    Problem(String),
}

/// One phone's backup, for Settings.
#[derive(Debug, Clone, Default)]
pub struct Summary {
    /// A backup file exists.
    pub exists: bool,
    pub counts: Counts,
    /// When the last whole backup finished (Unix ms).
    pub last_backup: Option<i64>,
    /// The phone's name when it was last backed up, for a phone no longer paired.
    pub phone: Option<String>,
    pub activity: Activity,
    /// Sets the last run left out because the phone doesn't allow reading them.
    pub skipped: Vec<BackupSet>,
    /// Picture messages the last run couldn't read (tried again next time).
    pub unread: u32,
    /// Sets the last run couldn't finish (tried again later).
    pub failed: Vec<BackupSet>,
}

/// What a backup file holds.
#[derive(Debug, Clone, Default)]
struct Stored {
    counts: Counts,
    last_backup: Option<i64>,
    phone: Option<String>,
}

/// Runs that failed in a row, and when the last one was.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Attempt {
    pub(crate) at: i64,
    pub(crate) failures: u32,
}

#[derive(Default)]
struct State {
    /// What each backup on this PC holds, read from its file.
    stored: HashMap<DeviceId, Stored>,
    activity: HashMap<DeviceId, Activity>,
    skipped: HashMap<DeviceId, Vec<BackupSet>>,
    unread: HashMap<DeviceId, u32>,
    failed: HashMap<DeviceId, Vec<BackupSet>>,
    /// Phones whose last run failed, to wait before the next.
    attempts: HashMap<DeviceId, Attempt>,
    /// Phones the user asked to back up now.
    wanted: HashSet<DeviceId>,
    /// Phones being backed up, exported or deleted right now.
    busy: HashSet<DeviceId>,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static WAKE: OnceLock<Notify> = OnceLock::new();
/// Held while a backup's file is read into [`State::stored`] or deleted, so a
/// read that started before a delete can't bring the backup back. Taken
/// before [`STATE`], never while holding it.
static FILES: Mutex<()> = Mutex::new(());

fn state() -> MutexGuard<'static, State> {
    STATE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

fn files() -> MutexGuard<'static, ()> {
    FILES.lock().unwrap_or_else(|e| e.into_inner())
}

fn wake() -> &'static Notify {
    WAKE.get_or_init(Notify::new)
}

fn changed() {
    core_host::host().hub.changed(Changes::TEXTS_BACKUP);
}

fn set_activity(device: DeviceId, activity: Activity) {
    let differs = state().activity.insert(device, activity.clone()).as_ref() != Some(&activity);
    if differs {
        changed();
    }
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

// ---- Where backups are ----

fn dir() -> Option<PathBuf> {
    core_host::try_data_dir().map(dir_in)
}

/// Where the backups are in the app's data folder `data_dir`.
pub(crate) fn dir_in(data_dir: &Path) -> PathBuf {
    data_dir.join("texts-backup")
}

/// Has every backup in `data_dir` keep its key sealed by `protector`, or as it is. One
/// that can't be changed is an error: its key would be lost with the key store's.
#[cfg(target_os = "linux")]
pub fn reseal_keys(
    data_dir: &Path,
    protector: &dyn nectarlink_core::KeyProtector,
    sealed: bool,
) -> std::io::Result<()> {
    let _files = files();
    let folder = match std::fs::read_dir(data_dir.join("texts-backup")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        folder => folder?,
    };
    for file in folder {
        let path = file?.path();
        if path.extension().is_some_and(|e| e == "db") {
            Vault::reseal_key(&path, protector, sealed).map_err(std::io::Error::other)?;
        }
    }
    Ok(())
}

fn file_in(dir: &Path, device: DeviceId) -> PathBuf {
    dir.join(format!("{device}.db"))
}

/// Notes where an export of `device` is writing, so a crash's leftover is
/// swept on the next start ([`sweep_exports`]).
fn export_marker(dir: &Path, device: DeviceId) -> PathBuf {
    dir.join(format!("{device}.export"))
}

/// Opens (or makes) `path`'s backup, for a run.
fn open(path: &Path) -> Result<Vault, VaultError> {
    let protector = core_host::key_protector().ok_or(VaultError::Locked)?;
    Vault::open(path, protector.as_ref())
}

/// Opens `path`'s backup only if it's there.
fn open_existing(path: &Path) -> Result<Vault, VaultError> {
    let protector = core_host::key_protector().ok_or(VaultError::Locked)?;
    Vault::open_existing(path, protector.as_ref())
}

/// Reads what a backup holds into the summary; forgets it if there's no file.
fn load_stored(device: DeviceId) {
    let Some(dir) = dir() else { return };
    let _files = files();
    let read = open_existing(&file_in(&dir, device)).and_then(|v| {
        Ok(Stored { counts: v.counts()?, last_backup: v.last_backup()?, phone: v.phone_name()? })
    });
    let stored = match read {
        Ok(stored) => Some(stored),
        Err(VaultError::Missing) => None,
        // Still listed, so it can be deleted.
        Err(VaultError::Locked) => {
            tracing::warn!("a texts backup is locked to another account");
            set_activity(device, Activity::Problem(locked_text()));
            Some(Stored::default())
        }
        Err(e) => {
            // Left as it was: the next read may do better.
            tracing::warn!(error = %e, "can't read a texts backup");
            return;
        }
    };
    {
        let mut s = state();
        match stored {
            Some(stored) => s.stored.insert(device, stored),
            None => s.stored.remove(&device),
        };
    }
    changed();
}

fn locked_text() -> String {
    tr!(
        "TextsBackup",
        "This backup was made under another account or before the system's keys were reset, so this PC can't open it. Delete it to start a new one."
    )
}

// ---- Settings ----

pub fn summary(device: DeviceId) -> Summary {
    let s = state();
    let stored = s.stored.get(&device).cloned().unwrap_or_default();
    Summary {
        exists: s.stored.contains_key(&device),
        counts: stored.counts,
        last_backup: stored.last_backup,
        phone: stored.phone,
        activity: s.activity.get(&device).cloned().unwrap_or_default(),
        skipped: s.skipped.get(&device).cloned().unwrap_or_default(),
        unread: s.unread.get(&device).copied().unwrap_or(0),
        failed: s.failed.get(&device).cloned().unwrap_or_default(),
    }
}

/// Every phone with a backup on this PC, paired or not, in a steady order.
pub fn stored_devices() -> Vec<DeviceId> {
    let mut devices: Vec<DeviceId> = state().stored.keys().copied().collect();
    devices.sort_by_key(|d| d.to_string());
    devices
}

/// Whether both devices allow a backup of `device` now.
pub fn allowed(device: DeviceId) -> bool {
    core_host::host()
        .hub
        .read(|s| s.matrices.get(&device).and_then(|m| m.state(FEATURE)) == Some(FeatureState::Available))
}

fn online(device: DeviceId) -> bool {
    core_host::host()
        .hub
        .read(|s| s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. })))
}

/// Backs up `device` right away (if it's allowed and connected).
pub fn back_up_now(device: DeviceId) {
    state().wanted.insert(device);
    wake().notify_one();
}

/// Writes `device`'s backup to `path` as one JSON file, off the Qt thread.
pub fn export_to(device: DeviceId, path: PathBuf) {
    if !state().busy.insert(device) {
        return;
    }
    set_activity(device, Activity::Exporting);
    // An unpaired phone is named as it was when it was last backed up.
    let name = core_host::host()
        .hub
        .read(|s| s.name_of(&device))
        .or_else(|| summary(device).phone)
        .unwrap_or_default();
    let spawned = std::thread::Builder::new().name("texts-backup-export".into()).spawn(move || {
        let outcome = dir().ok_or(VaultError::Missing).and_then(|dir| {
            let marker = export_marker(&dir, device);
            if let Some(part) = backup::export_part_path(&path).to_str() {
                let _ = std::fs::write(&marker, part);
            }
            let outcome = open_existing(&file_in(&dir, device))
                .and_then(|vault| backup::export(&vault, &name, now_ms(), &path));
            let _ = std::fs::remove_file(&marker);
            outcome
        });
        state().busy.remove(&device);
        // Back up now, pressed meanwhile, runs now.
        wake().notify_one();
        match outcome {
            Ok(_) => set_activity(device, Activity::Exported(path)),
            Err(VaultError::Locked) => set_activity(device, Activity::Problem(locked_text())),
            Err(e @ VaultError::Io(_)) => {
                tracing::warn!(error = %e, "can't write a texts backup's file");
                set_activity(
                    device,
                    Activity::Problem(tr!(
                        "TextsBackup",
                        "Couldn't save the file there. Try another folder."
                    )),
                );
            }
            Err(e) => {
                tracing::warn!(error = %e, "can't read a texts backup to export it");
                set_activity(
                    device,
                    Activity::Problem(tr!(
                        "TextsBackup",
                        "Part of the backup couldn't be read, so the file wasn't saved."
                    )),
                );
            }
        }
    });
    if spawned.is_err() {
        state().busy.remove(&device);
        set_activity(device, Activity::Idle);
    }
}

/// Goes on with the backup of the phone `old`, paired again as `new`. While one of them is being
/// written it waits for the next start, and with a backup of its own `new` keeps that: the old
/// one is then listed as an unpaired phone's.
pub fn move_device(old: DeviceId, new: DeviceId) -> bool {
    let (Some(dir), Some(protector)) = (dir(), core_host::key_protector()) else { return false };
    let (from, to) = (file_in(&dir, old), file_in(&dir, new));
    if !from.is_file() {
        return false;
    }
    {
        let mut s = state();
        if s.busy.contains(&old) || s.busy.contains(&new) {
            return false;
        }
        s.busy.extend([old, new]);
    }
    let moved = {
        let _files = files();
        Vault::rename(&from, &to, protector.as_ref())
    };
    {
        let mut s = state();
        s.busy.remove(&old);
        s.busy.remove(&new);
        if matches!(moved, Ok(true)) {
            s.stored.remove(&old);
            s.activity.remove(&old);
            s.skipped.remove(&old);
            s.unread.remove(&old);
            s.failed.remove(&old);
            s.attempts.remove(&old);
            s.wanted.remove(&old);
        }
    }
    match moved {
        Ok(true) => {
            nectarlink_core::threads::spawn("texts-backup-moved", move || load_stored(new));
            true
        }
        Ok(false) => false,
        Err(e) => {
            tracing::warn!(error = %e, "can't move a texts backup to the phone's new identity");
            false
        }
    }
}

/// Deletes `device`'s backup from this PC, for good. Not while it's in use.
/// (Settings turns this PC's switch for it off too, or the next run would
/// copy it all again.)
pub fn delete(device: DeviceId) {
    let Some(dir) = dir() else { return };
    if !state().busy.insert(device) {
        return;
    }
    let result = {
        let _files = files();
        let result = Vault::delete(&file_in(&dir, device));
        let mut s = state();
        s.busy.remove(&device);
        s.wanted.remove(&device);
        s.skipped.remove(&device);
        s.unread.remove(&device);
        s.failed.remove(&device);
        s.attempts.remove(&device);
        if result.is_ok() {
            s.stored.remove(&device);
        }
        result
    };
    match result {
        Ok(()) => set_activity(device, Activity::Idle),
        Err(e) => {
            tracing::warn!(error = %e, "can't delete a texts backup");
            set_activity(
                device,
                Activity::Problem(tr!("TextsBackup", "Couldn't delete the backup. Try again.")),
            );
            load_stored(device);
        }
    }
    changed();
}

/// Removes what an export cut short by a crash left: the `.part` file each
/// marker names, then the marker.
fn sweep_exports(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for marker in entries.flatten().map(|e| e.path()) {
        if marker.extension() != Some(OsStr::new("export")) {
            continue;
        }
        if let Ok(part) = std::fs::read_to_string(&marker).map(PathBuf::from)
            && part.is_absolute()
            && part.extension() == Some(OsStr::new("part"))
        {
            match std::fs::remove_file(&part) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    tracing::warn!(error = %e, "can't remove an unfinished texts backup file");
                }
                _ => {}
            }
        }
        let _ = std::fs::remove_file(&marker);
    }
}

/// The file name offered when saving `phone`'s backup.
pub fn export_file_name(phone: &str, date: &str) -> String {
    let cleaned: String =
        phone.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let phone = cleaned.trim().trim_end_matches(['.', ' ']);
    let phone = if phone.is_empty() { "Phone" } else { phone };
    format!("{phone} texts and calls {date}.json")
}

// ---- Events ----

pub fn on_event(event: &NodeEvent) {
    match event {
        // A phone coming back may be due; a switch turned on may make one so.
        NodeEvent::LinkChanged { link: LinkState::Online { .. }, .. } | NodeEvent::Capabilities(_) => {
            wake().notify_one();
        }
        _ => {}
    }
}

// ---- The backup ----

/// Whether a phone whose last backup finished at `last`, and whose runs
/// since failed as `attempt` says, is due at `now` (ms).
pub(crate) fn due(last: Option<i64>, attempt: Option<Attempt>, now: i64) -> bool {
    let every = BACK_UP_EVERY.as_millis() as i64;
    // A time in the future (the clock was set back) counts as long ago.
    let backup_due = last.is_none_or(|last| now.saturating_sub(last) >= every || last > now);
    let retry = |a: Attempt| retry_after(a.failures).as_millis() as i64;
    backup_due && attempt.is_none_or(|a| now.saturating_sub(a.at) >= retry(a) || a.at > now)
}

/// How long to wait after `failures` failed runs in a row: an hour, then
/// twice as long each time, up to a day.
fn retry_after(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(8);
    (RETRY_FIRST * (1u32 << doublings)).min(BACK_UP_EVERY)
}

/// Starts the backup loop (once the node is up).
pub fn start() {
    core_host::spawn(async {
        let Some(node) = core_host::wait_for_node().await else { return };
        // What the backups already on this PC hold, paired or not, and what
        // an export cut short left.
        let _ = tokio::task::spawn_blocking(move || {
            let Some(dir) = dir() else { return };
            sweep_exports(&dir);
            let known: Vec<DeviceId> = std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let path = e.path();
                    (path.extension()? == "db").then_some(())?;
                    path.file_stem()?.to_str()?.parse().ok()
                })
                .collect();
            for device in known {
                load_stored(device);
            }
        })
        .await;
        loop {
            let wanted: HashSet<DeviceId> = std::mem::take(&mut state().wanted);
            let phones: Vec<DeviceId> = core_host::host()
                .hub
                .read(|s| s.devices.iter().filter(|d| !d.is_pc()).map(|d| d.id).collect());
            let now = now_ms();
            for device in phones {
                // Its file is being written: asked for again once that's done.
                if wanted.contains(&device) && state().busy.contains(&device) {
                    state().wanted.insert(device);
                    continue;
                }
                let attempt = state().attempts.get(&device).copied();
                let due_now = wanted.contains(&device) || due(summary(device).last_backup, attempt, now);
                if due_now && allowed(device) && online(device) {
                    run(&node, device).await;
                }
            }
            tokio::select! {
                _ = wake().notified() => {}
                _ = tokio::time::sleep(LOOK_EVERY) => {}
            }
        }
    });
}

/// One backup of one phone.
async fn run(node: &nectarlink_core::Node, device: DeviceId) {
    if !state().busy.insert(device) {
        return;
    }
    set_activity(device, Activity::Running { set: BackupSet::Sms, seen: 0 });
    // On a thread of its own: opening the backup and each lookup and write read or write
    // the disk.
    let (node, runtime) = (node.clone(), tokio::runtime::Handle::current());
    let outcome = tokio::task::spawn_blocking(move || runtime.block_on(back_up(&node, device)))
        .await
        .unwrap_or(Err(Problem::Failed));
    {
        let mut s = state();
        s.busy.remove(&device);
        if let Ok(report) = &outcome {
            s.skipped.insert(device, report.skipped.clone());
            s.unread.insert(device, report.unread);
            s.failed.insert(device, report.failed.clone());
        }
        // A run that failed waits longer each time; losing the phone isn't a failure.
        let failed = match &outcome {
            Ok(report) => !report.complete(),
            Err(Problem::Offline) => false,
            Err(Problem::Locked | Problem::Failed) => true,
        };
        if failed {
            let failures = s.attempts.get(&device).map_or(0, |a| a.failures).saturating_add(1);
            s.attempts.insert(device, Attempt { at: now_ms(), failures });
        } else if outcome.is_ok() {
            s.attempts.remove(&device);
        }
    }
    match outcome {
        Ok(_) | Err(Problem::Offline) => set_activity(device, Activity::Idle),
        Err(Problem::Locked) => set_activity(device, Activity::Problem(locked_text())),
        Err(Problem::Failed) => set_activity(
            device,
            Activity::Problem(tr!("TextsBackup", "The last backup didn't finish. It tries again later.")),
        ),
    }
    let _ = tokio::task::spawn_blocking(move || load_stored(device)).await;
}

enum Problem {
    Offline,
    Locked,
    Failed,
}

async fn back_up(node: &nectarlink_core::Node, device: DeviceId) -> Result<backup::RunReport, Problem> {
    let path = file_in(&dir().ok_or(Problem::Failed)?, device);
    let mut vault = match open(&path) {
        Ok(vault) => vault,
        Err(VaultError::Locked) => return Err(Problem::Locked),
        Err(e) => {
            tracing::warn!(error = %e, "can't open a texts backup");
            return Err(Problem::Failed);
        }
    };
    // Kept so the backup is still named once the phone is unpaired.
    if let Some(name) = core_host::host().hub.read(|s| s.name_of(&device)).filter(|n| !n.trim().is_empty())
        && let Err(e) = vault.set_phone_name(&name)
    {
        tracing::warn!(error = %e, "can't keep the phone's name with its texts backup");
    }
    let progress =
        move |p: backup::Progress| set_activity(device, Activity::Running { set: p.set, seen: p.seen });
    match backup::run(node, device, &mut vault, progress).await {
        Ok(report) => {
            tracing::info!(
                added = report.added.total(),
                unread = report.unread,
                failed = report.failed.len(),
                "texts backup finished"
            );
            Ok(report)
        }
        Err(Error::Offline | Error::NotPaired | Error::PhoneAway) => Err(Problem::Offline),
        Err(e) => {
            tracing::warn!(error = %e, "texts backup stopped");
            Err(Problem::Failed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_is_due_a_day_after_its_last_backup() {
        let day = BACK_UP_EVERY.as_millis() as i64;
        assert!(due(None, None, 1_000));
        assert!(!due(Some(1_000), None, 1_000 + day - 1));
        assert!(due(Some(1_000), None, 1_000 + day));
        assert!(due(Some(5 * day), None, day), "a clock set back doesn't hold it off");
    }

    #[test]
    fn a_failed_run_waits_longer_each_time_up_to_a_day() {
        let hour = 60 * 60 * 1000i64;
        assert_eq!(retry_after(1), Duration::from_secs(60 * 60));
        assert_eq!(retry_after(2), Duration::from_secs(2 * 60 * 60));
        assert_eq!(retry_after(4), Duration::from_secs(8 * 60 * 60));
        assert_eq!(retry_after(6), BACK_UP_EVERY);
        assert_eq!(retry_after(u32::MAX), BACK_UP_EVERY);

        // Never backed up whole, so due; but not again within the wait.
        let failed = |failures| Some(Attempt { at: 10 * hour, failures });
        assert!(!due(None, failed(1), 10 * hour + 30 * 60 * 1000));
        assert!(due(None, failed(1), 11 * hour));
        assert!(!due(None, failed(3), 13 * hour));
        assert!(due(None, failed(3), 14 * hour));
        assert!(due(None, failed(3), hour), "a clock set back doesn't hold it off");
    }

    #[test]
    fn an_export_cut_short_is_swept_on_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("Pixel texts and calls.json.part");
        std::fs::write(&part, b"{\"format\"").unwrap();
        let mine = dir.path().join("notes.txt");
        std::fs::write(&mine, b"keep").unwrap();
        std::fs::write(dir.path().join("a.export"), part.to_str().unwrap()).unwrap();
        // A marker naming anything but a .part file removes only itself.
        std::fs::write(dir.path().join("b.export"), mine.to_str().unwrap()).unwrap();
        sweep_exports(dir.path());
        assert!(!part.exists());
        assert!(mine.exists());
        assert!(!dir.path().join("a.export").exists() && !dir.path().join("b.export").exists());
    }

    #[test]
    fn the_export_is_named_for_the_phone_and_the_day() {
        assert_eq!(export_file_name("Pixel 8", "2026-12-12"), "Pixel 8 texts and calls 2026-12-12.json");
        assert_eq!(export_file_name("A/B: C?", "d"), "A_B_ C_ texts and calls d.json");
        assert_eq!(export_file_name("  . ", "d"), "Phone texts and calls d.json");
    }
}
