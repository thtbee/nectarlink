// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Contacts backup (#1591): keeps a phone's contacts on this PC as a vCard
//! file any address book can import (nectarlink_core::backup,
//! docs/protocol/backup.md §2.3).
//!
//! Read-only, like the texts and calls backup (crate::texts_backup), and it
//! runs at the same times: when both devices allow it (`contacts.backup`),
//! once a day while the phone is connected, and when the user asks. A phone
//! where nothing changed says so without reading a contact.
//!
//! The files are the user's, in Documents\NectarLink\<phone>, and aren't
//! encrypted. A backup with the same contacts as the last one writes nothing.
//! One with others is a new file, named for the day, so contacts deleted on the
//! phone by mistake are still in the one before; only the newest few are kept.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use nectarlink_core::{
    DeviceId, Error, FeatureState, LinkState, NodeEvent,
    backup::{self, Book},
    state_file,
};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::{
    core_host,
    i18n::tr,
    state::Changes,
    texts_backup::{Attempt, due},
};

/// The feature that says both devices allow it.
pub const FEATURE: &str = "contacts.backup";
/// How often to look for a phone that's due.
const LOOK_EVERY: Duration = Duration::from_secs(30 * 60);
/// How many files are kept for each phone.
const KEEP: usize = 5;
/// Contacts are read whole again after this long, whatever the phone says.
const READ_ALL_EVERY: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// What a phone's backup is doing, for Settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Idle,
    /// Reading the contacts; this many so far.
    Running(usize),
    /// Stopped by something the user should know; the text says what.
    Problem(String),
}

/// One phone's backup, for Settings.
#[derive(Debug, Clone, Default)]
pub struct Summary {
    /// How many contacts the last backup found; `None` before the first.
    pub contacts: Option<usize>,
    /// When the last backup finished (Unix ms).
    pub last_backup: Option<i64>,
    /// Contacts the last backup couldn't read.
    pub left_out: u32,
    /// A file was written for it. It isn't looked for here: Documents can be
    /// on a drive that's slow to answer.
    pub exists: bool,
    pub activity: Activity,
}

/// One phone's backup, saved in `<data dir>/contacts-backup/<device>.json`.
/// No contact is in it: only where the files are and what stands for them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Saved {
    /// Where its files go. Kept from the first backup on, so renaming the
    /// phone doesn't start another folder.
    folder: Option<PathBuf>,
    /// The files written, oldest first.
    files: Vec<SavedFile>,
    /// [`Book::digest`] of the newest file.
    digest: String,
    /// The phone's mark for the contacts in it.
    mark: Option<String>,
    /// When all of them were last read (Unix ms).
    read_ms: i64,
    last_backup: Option<i64>,
    contacts: usize,
    left_out: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SavedFile {
    path: PathBuf,
    /// BLAKE3 of what was written: a file the user changed isn't deleted.
    hash: String,
}

impl Saved {
    fn newest(&self) -> Option<&Path> {
        self.files.last().map(|f| f.path.as_path()).filter(|path| path.is_file())
    }

    /// The mark to send, so a phone where nothing changed reads nothing. Not
    /// when the newest file is gone, or the last whole read is long ago.
    fn seen(&self, now: i64) -> Option<String> {
        let recent = (0..READ_ALL_EVERY.as_millis() as i64).contains(&now.saturating_sub(self.read_ms));
        self.mark.clone().filter(|_| recent && self.newest().is_some())
    }

    /// Keeps `book`, read at `now`: as a new file in `folder` (the one from
    /// before, once there is one), unless the newest holds the same contacts.
    /// No contacts at all never make a file. Whether one was written.
    fn keep(&mut self, book: &Book, folder: PathBuf, name: &str, now: i64) -> std::io::Result<bool> {
        let digest = book.digest();
        let write = !book.cards.is_empty() && (digest != self.digest || self.newest().is_none());
        if write {
            let folder = self.folder.get_or_insert(folder).clone();
            std::fs::create_dir_all(&folder)?;
            let vcf = book.to_vcf();
            let path = free_path(&folder, name);
            state_file::write(&path, &vcf)?;
            self.files.push(SavedFile { path, hash: blake3::hash(&vcf).to_hex().to_string() });
            self.digest = digest;
            self.drop_oldest();
        }
        // One that couldn't be read may be next time: then all are read again.
        self.mark = book.mark.clone().filter(|_| book.left_out == 0 && !book.cards.is_empty());
        self.read_ms = now;
        self.contacts = book.cards.len();
        self.left_out = book.left_out;
        Ok(write)
    }

    /// Deletes the oldest files past [`KEEP`], each only while it's still what
    /// was written there.
    fn drop_oldest(&mut self) {
        let extra = self.files.len().saturating_sub(KEEP);
        for old in self.files.drain(..extra) {
            let ours = std::fs::read(&old.path)
                .is_ok_and(|bytes| blake3::hash(&bytes).to_hex().as_str() == old.hash);
            if ours && let Err(error) = std::fs::remove_file(&old.path) {
                tracing::warn!(%error, "can't delete an old contacts backup");
            }
        }
    }
}

/// `name.vcf` in `folder`, or the first numbered name beside it that's free.
fn free_path(folder: &Path, name: &str) -> PathBuf {
    let first = folder.join(format!("{name}.vcf"));
    if std::fs::symlink_metadata(&first).is_err() {
        return first;
    }
    (2..=10_000)
        .map(|n| folder.join(format!("{name} ({n}).vcf")))
        .find(|path| std::fs::symlink_metadata(path).is_err())
        .unwrap_or(first)
}

/// Documents\NectarLink\<phone>.
fn default_folder(phone: &str) -> PathBuf {
    let documents = dirs::document_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Documents")))
        .unwrap_or_else(|| PathBuf::from("."));
    documents.join("NectarLink").join(crate::photo_backup::folder_name(phone))
}

/// The day's file name, without its extension: `Contacts 2026-12-22`.
fn file_stem(yyyymmdd: &str) -> String {
    match (yyyymmdd.get(..4), yyyymmdd.get(4..6), yyyymmdd.get(6..)) {
        (Some(year), Some(month), Some(day)) => format!("Contacts {year}-{month}-{day}"),
        _ => format!("Contacts {yyyymmdd}"),
    }
}

// ---- State ----

#[derive(Default)]
struct State {
    loaded: bool,
    saved: HashMap<DeviceId, Saved>,
    activity: HashMap<DeviceId, Activity>,
    /// Phones whose last run failed, to wait before the next.
    attempts: HashMap<DeviceId, Attempt>,
    /// Phones the user asked to back up now.
    wanted: HashSet<DeviceId>,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static WAKE: Notify = Notify::const_new();

fn state() -> MutexGuard<'static, State> {
    let mut s = STATE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if !s.loaded
        && let Some(dir) = dir()
    {
        s.loaded = true;
        s.saved = load_from(&dir);
    }
    s
}

fn dir() -> Option<PathBuf> {
    core_host::try_data_dir().map(|d| d.join("contacts-backup"))
}

fn state_path(dir: &Path, device: DeviceId) -> PathBuf {
    dir.join(format!("{device}.json"))
}

fn load_from(dir: &Path) -> HashMap<DeviceId, Saved> {
    let Ok(entries) = std::fs::read_dir(dir) else { return HashMap::new() };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .filter_map(|path| Some((path.file_stem()?.to_str()?.parse().ok()?, path)))
        // One that can't be read only costs a new file at the next backup.
        .map(|(device, path)| (device, state_file::read::<Saved>(&path).or_default()))
        .collect()
}

fn save_to(dir: &Path, device: DeviceId, saved: &Saved) {
    let written =
        std::fs::create_dir_all(dir).and_then(|()| state_file::write_json(&state_path(dir, device), saved));
    if let Err(error) = written {
        tracing::warn!(%error, "can't save a contacts backup's state");
    }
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

// ---- Settings ----

pub fn summary(device: DeviceId) -> Summary {
    let s = state();
    let saved = s.saved.get(&device);
    Summary {
        contacts: saved.filter(|b| b.last_backup.is_some()).map(|b| b.contacts),
        last_backup: saved.and_then(|b| b.last_backup),
        left_out: saved.map_or(0, |b| b.left_out),
        exists: saved.is_some_and(|b| !b.files.is_empty()),
        activity: s.activity.get(&device).cloned().unwrap_or_default(),
    }
}

/// Whether both devices allow a backup of `device`'s contacts now.
pub fn allowed(device: DeviceId) -> bool {
    core_host::host()
        .hub
        .read(|s| s.matrices.get(&device).and_then(|m| m.state(FEATURE)) == Some(FeatureState::Available))
}

/// Backs up `device` right away (if it's allowed and connected).
pub fn back_up_now(device: DeviceId) {
    state().wanted.insert(device);
    WAKE.notify_one();
}

/// Shows the newest file in its folder, or the folder once that file is gone.
pub fn show(device: DeviceId) {
    let (newest, folder) = {
        let s = state();
        let Some(saved) = s.saved.get(&device) else { return };
        (saved.files.last().map(|f| f.path.clone()), saved.folder.clone())
    };
    // Documents can be on a drive that's slow to answer.
    let _ = std::thread::Builder::new().name("show-contacts".into()).spawn(move || {
        if let Some(file) = newest.filter(|path| path.is_file()) {
            crate::transfers::show_in_folder(&file);
        } else if let Some(folder) = folder
            && let Err(error) = crate::platform::shell::open_folder(&folder)
        {
            tracing::warn!(%error, "can't open the contacts backup folder");
        }
    });
}

/// Goes on with `old`'s files for a phone paired again as `new`.
pub fn move_device(old: DeviceId, new: DeviceId) -> bool {
    let Some(dir) = dir() else { return false };
    {
        let mut s = state();
        let Some(moved) = s.saved.remove(&old) else { return false };
        s.activity.remove(&old);
        s.attempts.remove(&old);
        s.wanted.remove(&old);
        // One made since under the new identity comes first.
        if let std::collections::hash_map::Entry::Vacant(entry) = s.saved.entry(new) {
            save_to(&dir, new, entry.insert(moved));
        }
    }
    let _ = std::fs::remove_file(state_path(&dir, old));
    changed();
    true
}

// ---- Events ----

pub fn on_event(event: &NodeEvent) {
    match event {
        // A phone coming back may be due; a switch turned on may make one so.
        NodeEvent::LinkChanged { link: LinkState::Online { .. }, .. } | NodeEvent::Capabilities(_) => {
            WAKE.notify_one();
        }
        // Its files stay: they're the user's.
        NodeEvent::DeviceRemoved(device) => {
            {
                let mut s = state();
                s.saved.remove(device);
                s.activity.remove(device);
                s.attempts.remove(device);
                s.wanted.remove(device);
            }
            if let Some(dir) = dir() {
                let _ = std::fs::remove_file(state_path(&dir, *device));
            }
        }
        _ => {}
    }
}

// ---- The backup ----

/// Starts the backup loop (once the node is up).
pub fn start() {
    core_host::spawn(async {
        let Some(node) = core_host::wait_for_node().await else { return };
        loop {
            let wanted: HashSet<DeviceId> = std::mem::take(&mut state().wanted);
            let phones: Vec<DeviceId> = core_host::host().hub.read(|s| {
                s.devices
                    .iter()
                    .filter(|d| !d.is_pc() && matches!(d.link, LinkState::Online { .. }))
                    .map(|d| d.id)
                    .collect()
            });
            for device in phones {
                let due_now = {
                    let s = state();
                    let last = s.saved.get(&device).and_then(|b| b.last_backup);
                    wanted.contains(&device) || due(last, s.attempts.get(&device).copied(), now_ms())
                };
                if due_now && allowed(device) {
                    run(&node, device).await;
                }
            }
            tokio::select! {
                () = WAKE.notified() => {}
                () = tokio::time::sleep(LOOK_EVERY) => {}
            }
        }
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Problem {
    Offline,
    NotAllowed,
    Folder,
    Failed,
}

/// One backup of one phone.
async fn run(node: &nectarlink_core::Node, device: DeviceId) {
    set_activity(device, Activity::Running(0));
    let outcome = back_up(node, device).await;
    {
        let mut s = state();
        match outcome {
            Ok(()) => {
                s.attempts.remove(&device);
            }
            // Losing the phone isn't a failure: it's due as soon as it's back.
            Err(Problem::Offline) => {}
            Err(_) => {
                let failures = s.attempts.get(&device).map_or(0, |a| a.failures).saturating_add(1);
                s.attempts.insert(device, Attempt { at: now_ms(), failures });
            }
        }
    }
    let activity = match outcome {
        Ok(()) | Err(Problem::Offline) => Activity::Idle,
        Err(Problem::NotAllowed) => {
            Activity::Problem(tr!("ContactsBackup", "The phone doesn't let NectarLink read its contacts."))
        }
        Err(Problem::Folder) => Activity::Problem(tr!(
            "ContactsBackup",
            "Couldn't save the file in Documents. It tries again later."
        )),
        Err(Problem::Failed) => {
            Activity::Problem(tr!("ContactsBackup", "The last backup didn't finish. It tries again later."))
        }
    };
    set_activity(device, activity);
}

async fn back_up(node: &nectarlink_core::Node, device: DeviceId) -> Result<(), Problem> {
    let mut saved = state().saved.get(&device).cloned().unwrap_or_default();
    let now = now_ms();
    let read = backup::read_contacts(node, device, saved.seen(now), |so_far| {
        set_activity(device, Activity::Running(so_far));
    })
    .await;
    let book = match read {
        Ok(book) => book,
        Err(Error::Offline | Error::NotPaired | Error::PhoneAway) => return Err(Problem::Offline),
        Err(Error::Denied | Error::Unsupported) => return Err(Problem::NotAllowed),
        Err(error) => {
            tracing::warn!(%error, "contacts backup stopped");
            return Err(Problem::Failed);
        }
    };
    // Not one of them could be read: that's a failure, not an empty address book.
    if book.as_ref().is_some_and(|book| book.cards.is_empty() && book.left_out > 0) {
        tracing::warn!("no contact could be read for a contacts backup");
        return Err(Problem::Failed);
    }
    let name = core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_default();
    let written = tokio::task::spawn_blocking(move || {
        let mut wrote = false;
        if let Some(book) = book {
            let stem = file_stem(&crate::folder_sync::current_date_yyyymmdd());
            wrote = saved.keep(&book, default_folder(&name), &stem, now)?;
        }
        saved.last_backup = Some(now);
        // Unpaired meanwhile: the file stays, and nothing else is kept of it.
        if core_host::host().hub.read(|s| s.devices.iter().any(|d| d.id == device)) {
            if let Some(dir) = dir() {
                save_to(&dir, device, &saved);
            }
            state().saved.insert(device, saved);
        }
        Ok::<_, std::io::Error>(wrote)
    })
    .await;
    match written {
        Ok(Ok(wrote)) => {
            tracing::info!(wrote, "contacts backup finished");
            Ok(())
        }
        Ok(Err(error)) => {
            tracing::warn!(%error, "can't write a contacts backup");
            Err(Problem::Folder)
        }
        Err(error) => {
            tracing::warn!(%error, "contacts backup stopped");
            Err(Problem::Failed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 24 * 60 * 60 * 1000;

    fn book(names: &[&str]) -> Book {
        Book {
            cards: names
                .iter()
                .map(|n| format!("BEGIN:VCARD\r\nVERSION:2.1\r\nFN:{n}\r\nEND:VCARD\r\n").into_bytes())
                .collect(),
            mark: Some(names.join("+")),
            left_out: 0,
        }
    }

    fn vcfs(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn the_same_contacts_write_no_file_and_others_write_a_new_one() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Pixel");
        let mut saved = Saved::default();
        assert!(saved.keep(&book(&["Ada", "Bo"]), folder.clone(), "Contacts 1", DAY).unwrap());
        assert_eq!(vcfs(&folder), ["Contacts 1.vcf"]);
        let first = std::fs::read(folder.join("Contacts 1.vcf")).unwrap();
        assert_eq!(first, book(&["Ada", "Bo"]).to_vcf());

        // Alike, in another order and with a new mark: nothing is written.
        assert!(!saved.keep(&book(&["Bo", "Ada"]), folder.clone(), "Contacts 2", 2 * DAY).unwrap());
        assert_eq!(vcfs(&folder), ["Contacts 1.vcf"]);
        assert_eq!(saved.mark.as_deref(), Some("Bo+Ada"));

        // One deleted on the phone: the file before still has them. The folder
        // stays the first one, whatever the phone is called now.
        assert!(saved.keep(&book(&["Ada"]), dir.path().join("Renamed"), "Contacts 1", 3 * DAY).unwrap());
        assert_eq!(vcfs(&folder), ["Contacts 1 (2).vcf", "Contacts 1.vcf"]);
        assert_eq!(std::fs::read(folder.join("Contacts 1.vcf")).unwrap(), first);
        assert_eq!(saved.newest(), Some(folder.join("Contacts 1 (2).vcf").as_path()));
    }

    #[test]
    fn a_phone_without_contacts_leaves_the_last_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut saved = Saved::default();
        saved.keep(&book(&["Ada"]), dir.path().into(), "a", DAY).unwrap();
        assert!(!saved.keep(&book(&[]), dir.path().into(), "b", 2 * DAY).unwrap());
        assert_eq!(vcfs(dir.path()), ["a.vcf"]);
        assert_eq!((saved.contacts, saved.mark.clone()), (0, None));
        // Back as they were: the file is still right.
        assert!(!saved.keep(&book(&["Ada"]), dir.path().into(), "c", 3 * DAY).unwrap());
    }

    #[test]
    fn only_the_newest_files_are_kept_and_never_one_the_user_changed() {
        let dir = tempfile::tempdir().unwrap();
        let mut saved = Saved::default();
        for n in 0..KEEP + 2 {
            if n == KEEP {
                std::fs::write(dir.path().join("1.vcf"), "mine now").unwrap();
            }
            let name = n.to_string();
            saved.keep(&book(&[name.as_str()]), dir.path().into(), &name, DAY).unwrap();
        }
        assert_eq!(saved.files.len(), KEEP);
        assert_eq!(vcfs(dir.path()), ["1.vcf", "2.vcf", "3.vcf", "4.vcf", "5.vcf", "6.vcf"]);
    }

    #[test]
    fn the_mark_is_sent_only_for_a_file_thats_there_and_not_too_old() {
        let dir = tempfile::tempdir().unwrap();
        let mut saved = Saved::default();
        assert_eq!(saved.seen(DAY), None);
        saved.keep(&book(&["Ada"]), dir.path().into(), "a", DAY).unwrap();
        assert_eq!(saved.seen(2 * DAY).as_deref(), Some("Ada"));
        assert_eq!(saved.seen(9 * DAY), None, "all are read once a week");
        assert_eq!(saved.seen(0), None, "a clock set back doesn't hold that off");
        std::fs::remove_file(dir.path().join("a.vcf")).unwrap();
        assert_eq!(saved.seen(2 * DAY), None);
        assert!(saved.keep(&book(&["Ada"]), dir.path().into(), "a", 2 * DAY).unwrap(), "written again");

        // Someone couldn't be read: the next backup tries again.
        let partly = Book { left_out: 1, ..book(&["Ada"]) };
        assert!(!saved.keep(&partly, dir.path().into(), "b", 3 * DAY).unwrap());
        assert_eq!((saved.seen(3 * DAY), saved.left_out), (None, 1));
    }

    #[test]
    fn the_state_comes_back_and_names_nobody() {
        let dir = tempfile::tempdir().unwrap();
        let device = DeviceId([9; 32]);
        let mut saved = Saved::default();
        saved.keep(&book(&["Ada"]), dir.path().join("files"), "a", DAY).unwrap();
        saved.mark = Some("m".into());
        save_to(dir.path(), device, &saved);
        assert_eq!(load_from(dir.path()).get(&device), Some(&saved));
        assert!(!std::fs::read_to_string(state_path(dir.path(), device)).unwrap().contains("Ada"));
    }

    #[test]
    fn a_file_is_named_for_its_day() {
        assert_eq!(file_stem("20261222"), "Contacts 2026-12-22");
        assert_eq!(file_stem("?"), "Contacts ?");
    }
}
