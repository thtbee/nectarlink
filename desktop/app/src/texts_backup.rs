// SPDX-License-Identifier: GPL-3.0-or-later
//! Texts and calls backup (#755): keeps an encrypted copy of each phone's
//! texts, picture messages and call history on this PC
//! (nectarlink_core::backup, docs/protocol/backup.md), and writes it out as a
//! file when the user asks.
//!
//! Read-only: nothing is written to or deleted from the phone. It runs when a
//! phone allows it and this PC's switch for it is on (`messages.backup`), once
//! a day while the phone is connected, and when the user asks. Each run reads
//! the phone's lists and keeps only what's new, so after the first it is quick.
//! The backup stays when the phone is unpaired: it is the user's to keep or
//! delete.

use crate::i18n::tr;
use std::{
    collections::{HashMap, HashSet},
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
    /// When the last backup finished (Unix ms).
    pub last_backup: Option<i64>,
    pub activity: Activity,
    /// Sets the last run left out because the phone doesn't allow reading them.
    pub skipped: Vec<BackupSet>,
    /// Picture messages the last run couldn't read (tried again next time).
    pub unread: u32,
}

#[derive(Default)]
struct State {
    /// What each backup holds, read from its file.
    stored: HashMap<DeviceId, (Counts, Option<i64>)>,
    activity: HashMap<DeviceId, Activity>,
    skipped: HashMap<DeviceId, Vec<BackupSet>>,
    unread: HashMap<DeviceId, u32>,
    /// Phones the user asked to back up now.
    wanted: HashSet<DeviceId>,
    /// Phones being backed up, exported or deleted right now.
    busy: HashSet<DeviceId>,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static WAKE: OnceLock<Notify> = OnceLock::new();

fn state() -> MutexGuard<'static, State> {
    STATE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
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
    core_host::try_data_dir().map(|d| d.join("texts-backup"))
}

fn file_in(dir: &Path, device: DeviceId) -> PathBuf {
    dir.join(format!("{device}.db"))
}

fn open(path: &Path) -> Result<Vault, VaultError> {
    let protector = nectarlink_core::default_protector();
    Vault::open(path, protector.as_ref())
}

/// Reads what a backup holds into the summary; forgets it if there's no file.
fn load_stored(device: DeviceId) {
    let Some(dir) = dir() else { return };
    let path = file_in(&dir, device);
    let stored = if path.exists() {
        match open(&path).and_then(|v| Ok((v.counts()?, v.last_backup()?))) {
            Ok(stored) => Some(stored),
            Err(e) => {
                tracing::warn!(error = %e, "can't read a texts backup");
                if matches!(e, VaultError::Locked) {
                    set_activity(device, Activity::Problem(locked_text()));
                }
                None
            }
        }
    } else {
        None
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
    let (counts, last_backup) = s.stored.get(&device).copied().unwrap_or_default();
    Summary {
        exists: s.stored.contains_key(&device),
        counts,
        last_backup,
        activity: s.activity.get(&device).cloned().unwrap_or_default(),
        skipped: s.skipped.get(&device).cloned().unwrap_or_default(),
        unread: s.unread.get(&device).copied().unwrap_or(0),
    }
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
    let name = core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_default();
    let spawned = std::thread::Builder::new().name("texts-backup-export".into()).spawn(move || {
        let outcome = dir()
            .ok_or(VaultError::Damaged)
            .and_then(|dir| open(&file_in(&dir, device)))
            .and_then(|vault| backup::export(&vault, &name, now_ms(), &path));
        state().busy.remove(&device);
        match outcome {
            Ok(_) => set_activity(device, Activity::Exported(path)),
            Err(VaultError::Locked) => set_activity(device, Activity::Problem(locked_text())),
            Err(e) => {
                tracing::warn!(error = %e, "can't export a texts backup");
                set_activity(
                    device,
                    Activity::Problem(tr!(
                        "TextsBackup",
                        "Couldn't save the file there. Try another folder."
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

/// Deletes `device`'s backup from this PC, for good. Not while it's in use.
pub fn delete(device: DeviceId) {
    let Some(dir) = dir() else { return };
    if !state().busy.insert(device) {
        return;
    }
    let result = Vault::delete(&file_in(&dir, device));
    {
        let mut s = state();
        s.busy.remove(&device);
        s.skipped.remove(&device);
        s.unread.remove(&device);
    }
    match result {
        Ok(()) => set_activity(device, Activity::Idle),
        Err(e) => {
            tracing::warn!(error = %e, "can't delete a texts backup");
            set_activity(
                device,
                Activity::Problem(tr!("TextsBackup", "Couldn't delete the backup. Try again.")),
            );
        }
    }
    load_stored(device);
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

/// Whether a phone whose last backup finished at `last` is due at `now` (ms).
fn due(last: Option<i64>, now: i64) -> bool {
    let every = BACK_UP_EVERY.as_millis() as i64;
    // A last backup in the future (the clock was set back) counts as long ago.
    last.is_none_or(|last| now.saturating_sub(last) >= every || last > now)
}

/// Starts the backup loop (once the node is up).
pub fn start() {
    core_host::spawn(async {
        let Some(node) = core_host::wait_for_node().await else { return };
        // What the backups already on this PC hold.
        let known: Vec<DeviceId> = dir()
            .and_then(|dir| std::fs::read_dir(dir).ok())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                (path.extension()? == "db").then_some(())?;
                path.file_stem()?.to_str()?.parse().ok()
            })
            .collect();
        let _ = tokio::task::spawn_blocking(move || {
            for device in known {
                load_stored(device);
            }
        })
        .await;
        loop {
            let wanted: HashSet<DeviceId> = state().wanted.drain().collect();
            let phones: Vec<DeviceId> = core_host::host()
                .hub
                .read(|s| s.devices.iter().filter(|d| !d.is_pc()).map(|d| d.id).collect());
            let now = now_ms();
            for device in phones {
                let due_now = wanted.contains(&device) || due(summary(device).last_backup, now);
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
    let outcome = back_up(node, device).await;
    {
        let mut s = state();
        s.busy.remove(&device);
        if let Ok(report) = &outcome {
            s.skipped.insert(device, report.skipped.clone());
            s.unread.insert(device, report.unread);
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
    let progress =
        move |p: backup::Progress| set_activity(device, Activity::Running { set: p.set, seen: p.seen });
    match backup::run(node, device, &mut vault, progress).await {
        Ok(report) => {
            tracing::info!(added = report.added.total(), unread = report.unread, "texts backup finished");
            Ok(report)
        }
        Err(Error::Offline | Error::NotPaired) => Err(Problem::Offline),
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
        assert!(due(None, 1_000));
        assert!(!due(Some(1_000), 1_000 + day - 1));
        assert!(due(Some(1_000), 1_000 + day));
        assert!(due(Some(5 * day), day), "a clock set back doesn't hold it off");
    }

    #[test]
    fn the_export_is_named_for_the_phone_and_the_day() {
        assert_eq!(export_file_name("Pixel 8", "2026-12-12"), "Pixel 8 texts and calls 2026-12-12.json");
        assert_eq!(export_file_name("A/B: C?", "d"), "A_B_ C_ texts and calls d.json");
        assert_eq!(export_file_name("  . ", "d"), "Phone texts and calls d.json");
    }
}
