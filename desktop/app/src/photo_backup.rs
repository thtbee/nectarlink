// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Photo backup: copies a phone's new photos (and, if chosen, videos) into a
//! folder on this PC, filed by year and month, over the photos service
//! (docs/protocol/photos.md). It only needs the phone's photos permission,
//! unlike Folder Sync (crate::folder_sync), which works on any folder
//! through the storage service.
//!
//! Nothing is ever deleted, here or on the phone: an item counts as backed
//! up once its file is in the folder, and stays counted if the file is later
//! moved or deleted there. Downloads are quiet (no Timeline entries, toasts
//! or transfer rows) and one item at a time, so a lost connection costs at
//! most one file, and a transfer that resumes after a restart is still
//! filed: what each download is for is saved with the backup's state.
//!
//! What's backed up is a list of its own that only grows at its end, so a
//! library of any size costs one line per photo. The settings beside it are a
//! small file. An item counts as backed up while the phone still lists it as
//! it was: a phone can give an old number to a new photo, and an edited photo
//! keeps its number.
//!
//! An item that can't be saved (the phone can't send it, or its file can't be
//! put in the folder) waits before it's tried again, longer after each try,
//! while the backup carries on with the others. The waits are saved too, so a
//! restart doesn't start them over. After a few tries the user is told once,
//! without naming the file.
//!
//! A phone may be there for minutes only (an iPhone's app is stopped soon after
//! it's left). So a pass that's cut short goes on where it was, and the next
//! ones don't take a page of copied items for the end until one pass got through.
//! A phone that shows its backup hears how it goes ([`tell_phones`]).

use crate::i18n::tr;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nectarlink_core::{
    ConnectionPath, DeviceId, Error, LinkState, NodeEvent, PhotoBackupState, PhotoBackupStep, PhotoItem,
    Transfer, TransferState,
    state_file::{self, Kept},
};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::{
    core_host,
    platform::toast::{self, Toast},
    state::Changes,
    worker::Worker,
};

/// The toast "device" for the backup's notice; its key is the phone's ID.
pub const TOAST_GROUP: &str = "photo_backup";

/// Items asked for per page while looking for new ones (the protocol's cap).
const PAGE: u32 = 200;
/// A library larger than this many pages is backed up from the newest end only.
const MAX_PAGES: usize = 2_000;
/// Looks through the whole library again after this long, to catch items
/// an earlier pass missed (one added with an old date, say).
const FULL_SCAN_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// How often to look for new photos while nothing else wakes the backup.
const LOOK_EVERY: Duration = Duration::from_secs(15 * 60);
/// A download that makes no progress for this long is left to resume later.
const STALLED_AFTER: Duration = Duration::from_secs(3 * 60);
/// Free space kept on the folder's drive besides the file itself.
const SPACE_MARGIN: u64 = 512 * 1024 * 1024;
/// How long a finished transfer is remembered before the backup claims it.
const KEEP_RECENT: Duration = Duration::from_secs(120);
/// A download with no progress for this long (or, after a restart, none
/// since) is given up, and the next pass asks for the item again.
const GIVE_UP_AFTER: Duration = Duration::from_secs(30 * 60);
/// An item that couldn't be saved waits this long before it's tried again,
/// twice as long after each further failure, up to [`RETRY_LONGEST`].
const RETRY_FIRST: Duration = Duration::from_secs(60);
const RETRY_LONGEST: Duration = Duration::from_secs(6 * 60 * 60);
/// After this many failures in a row for one item, the user is told.
const TELL_AFTER: u32 = 3;

/// A pass goes on past this many downloads that stand still; then the phone
/// can't get at its photos now, and it's tried again later.
const MOST_STALLED: usize = 3;

/// This many items in a row that the phone answers with an error for: then it's not about them.
const MOST_REFUSED: usize = 3;

/// How long a pass waits for a download to be filed before it looks whether
/// the phone is still there.
const LOOK_AT_COPY: Duration = Duration::from_millis(1_000);

/// One phone's backup settings and progress, saved in
/// `<data dir>/photo-backup/<device>.json`, and what's backed up beside it in
/// `<device>.done` ([`Line`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DeviceBackup {
    pub enabled: bool,
    /// Where files go; `None` means the default (Pictures\NectarLink\<phone>).
    pub folder: Option<PathBuf>,
    /// What the phone was called when its backup was turned on. The default
    /// folder keeps that name, so renaming the phone doesn't start another.
    pub named: Option<String>,
    pub videos: bool,
    /// Items backed up, by the phone's ID.
    #[serde(skip)]
    pub done: HashMap<String, Done>,
    /// The same as versions before 0.1.8 kept them, with only their size.
    #[serde(rename = "done", skip_serializing)]
    old_done: HashMap<String, u64>,
    /// Downloads under way: transfer ID to the item it brings.
    pub pending: HashMap<String, Pending>,
    /// When the whole library was last looked through (Unix ms).
    pub full_scan_ms: i64,
    /// A pass found items to copy and no pass got through since: some may be
    /// missing behind newer ones that are copied.
    pub behind: bool,
    /// When everything there was had last been copied (Unix ms).
    pub finished_ms: i64,
    /// Items that couldn't be saved lately, by the phone's ID.
    pub retries: HashMap<String, Retry>,
}

/// A backed-up item as the phone listed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    /// 0 when it isn't known.
    pub size: u64,
    /// Its date and name; unknown for items backed up before 0.1.8.
    pub listed: Option<(i64, String)>,
    /// When it was last edited, from a phone that says so.
    pub edited: Option<i64>,
    /// With the video of a Live Photo.
    pub live: bool,
}

impl Done {
    /// Whether `item`, under the same ID, is still what was backed up. A new
    /// date alone doesn't make another photo: Android reads dates again.
    fn is_still(&self, item: &PhotoItem) -> bool {
        let same_size = self.size == item.size || self.size == 0 || item.size == 0;
        same_size
            && self.edited == item.edited
            && self.listed.as_ref().is_none_or(|(date, name)| *date == item.date || *name == item.name)
    }
}

/// One line of `<device>.done`, as JSON. A later line for an ID replaces an
/// earlier one, and a line cut off by a crash is skipped.
#[derive(Debug, Serialize, Deserialize)]
struct Line {
    id: String,
    size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    date: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    edited: Option<i64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    live: bool,
}

/// An item that couldn't be saved, and when to try it again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Retry {
    /// Failures in a row.
    pub failures: u32,
    /// Not tried again before this (Unix ms).
    pub next_ms: i64,
    /// The user was told the backup couldn't save some items.
    pub told: bool,
    /// The photo is saved, and only a Live Photo's video is missing. Nothing to tell the user:
    /// the phone may never give it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub only_video: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pending {
    pub id: String,
    pub name: String,
    pub size: u64,
    /// When it was taken (Unix ms), for its year and month folder.
    pub date: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited: Option<i64>,
    /// Asked for with its video, being a Live Photo.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub live: bool,
}

impl From<&PhotoItem> for Pending {
    fn from(item: &PhotoItem) -> Self {
        Pending {
            id: item.id.clone(),
            name: item.name.clone(),
            size: item.size,
            date: item.date,
            edited: item.edited,
            live: false,
        }
    }
}

/// What a phone's backup is doing, for Settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Idle,
    /// Off, or the phone isn't connected.
    Waiting,
    /// Held back by "Sync on Wi-Fi only" while the phone is away.
    WaitingForWifi,
    Looking,
    Copying {
        left: usize,
    },
    /// Stopped by a problem the user can fix; the text says what, and the
    /// phone shows `step` in its own words.
    Problem {
        step: PhotoBackupStep,
        text: String,
    },
}

#[derive(Default)]
struct State {
    /// The files were read ([`read_files`]). Until then nothing's known, and nothing saved.
    loaded: bool,
    /// When this state was first used (after a restart, downloads from
    /// before have had no progress seen yet).
    since: Option<Instant>,
    devices: HashMap<DeviceId, DeviceBackup>,
    /// Phones whose files are there but couldn't be read yet: they're not
    /// written over.
    unread: HashSet<DeviceId>,
    activity: HashMap<DeviceId, Activity>,
    /// Last progress seen for each download under way.
    seen: HashMap<String, Instant>,
    /// Finished incoming transfers no one has claimed yet: one of ours may
    /// finish before its ID is known.
    recent: HashMap<String, (Instant, DeviceId, TransferState)>,
    /// Transfers being filed right now.
    filing: HashSet<String>,
    /// Phones a download is being asked for (its transfer ID not known yet),
    /// with the transfers that came from each meanwhile.
    asking: HashMap<DeviceId, HashSet<String>>,
    /// Phones whose backup should run again soon.
    wanted: HashSet<DeviceId>,
    /// Downloads that finished but couldn't be filed, and why.
    failures: HashMap<String, Failure>,
    /// Phones whose user was told, this run, that some items couldn't be saved.
    told: HashSet<DeviceId>,
    /// What a pass that was cut short still had to copy.
    rest: HashMap<DeviceId, Vec<PhotoItem>>,
    /// What a pass that got to the end left out ([`Pass::left`]).
    left_out: HashMap<DeviceId, Vec<PhotoItem>>,
    /// What each phone heard last about its backup, over the connection it has now.
    heard: HashMap<DeviceId, PhotoBackupState>,
}

/// Why a finished download wasn't filed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    /// The transfer itself failed or was cancelled: tried again later.
    Transfer,
    /// No room on the folder's drive.
    Space,
    /// The folder can't be written.
    Write,
}

impl Failure {
    /// Whether the item waits before it's tried again: not for a full drive,
    /// which is no fault of the item's and is shown until it's fixed.
    fn counts_against_item(self) -> bool {
        !matches!(self, Failure::Space)
    }
}

impl State {
    /// Whether what's kept for `device` is known, if only that there's nothing.
    fn knows(&self, device: &DeviceId) -> bool {
        self.loaded && !self.unread.contains(device)
    }
}

/// Never locked over a file: the interface waits for it, and so does everything that waits for
/// the hub, which asks [`claims`] while it's locked itself.
static STATE: OnceLock<Mutex<State>> = OnceLock::new();
/// The turn at the backup's files, taken before [`STATE`] and never while that's locked. Whoever
/// has it reads the state to save, so a slow save can't end up over a newer one.
static DISK: Mutex<()> = Mutex::new(());
/// Saves what was changed where nobody may wait for the disk.
static WRITES: Worker = Worker::new("photo-backup-save");
static WAKE: OnceLock<Notify> = OnceLock::new();
/// A download was filed, or couldn't be.
static FILED: Notify = Notify::const_new();
/// Something changed that a phone may show.
static TELL: Notify = Notify::const_new();

fn shared() -> &'static Mutex<State> {
    STATE.get_or_init(Default::default)
}

fn state() -> MutexGuard<'static, State> {
    shared().lock().unwrap_or_else(|e| e.into_inner())
}

fn disk() -> MutexGuard<'static, ()> {
    DISK.lock().unwrap_or_else(|e| e.into_inner())
}

fn wake() -> &'static Notify {
    WAKE.get_or_init(Notify::new)
}

/// Looks at every phone now instead of at the next regular look.
pub fn look_again() {
    wake().notify_one();
}

fn changed() {
    TELL.notify_one();
    core_host::host().hub.changed(Changes::PHOTO_BACKUP);
}

fn set_activity(device: DeviceId, activity: Activity) {
    let differs = {
        let mut s = state();
        let old = s.activity.insert(device, activity.clone());
        old.as_ref() != Some(&activity)
    };
    if differs {
        changed();
    }
}

// ---- Settings ----

/// One phone's settings and progress, for Settings.
#[derive(Debug, Clone)]
pub struct Summary {
    pub enabled: bool,
    pub folder: PathBuf,
    pub videos: bool,
    pub done: usize,
    pub activity: Activity,
}

pub fn summary(device: DeviceId, name: &str) -> Summary {
    let s = state();
    let backup = s.devices.get(&device);
    Summary {
        enabled: backup.is_some_and(|b| b.enabled),
        folder: backup.map_or_else(|| default_folder(name), |b| folder_of(b, name)),
        videos: backup.is_some_and(|b| b.videos),
        done: backup.map_or(0, |b| b.done.len()),
        activity: s.activity.get(&device).cloned().unwrap_or_default(),
    }
}

/// Changes what's kept for `device`, or gives `f` back while that isn't known.
fn change<F: FnOnce(&mut DeviceBackup)>(device: DeviceId, f: F) -> Option<F> {
    let mut s = state();
    if !s.knows(&device) {
        return Some(f);
    }
    f(s.devices.entry(device).or_default());
    None
}

/// Changes what the user set for `device`. Counts at once, and is saved in the background.
fn update(device: DeviceId, f: impl FnOnce(&mut DeviceBackup) + Send + 'static) {
    let Some(f) = change(device, f) else {
        save_soon(device);
        changed();
        return;
    };
    // Its files weren't read yet, or something held them.
    WRITES.run(move || {
        read_files();
        if change(device, f).is_some() {
            tracing::warn!("a photo backup's settings can't be read, so they aren't changed");
            return;
        }
        save_now(device);
        changed();
        wake().notify_one();
    });
}

/// Notes how `device`'s backup goes.
fn note(device: DeviceId, f: impl FnOnce(&mut DeviceBackup)) {
    if change(device, f).is_none() {
        save_soon(device);
        changed();
    }
}

pub fn set_enabled(device: DeviceId, on: bool) {
    update(device, move |b| b.enabled = on);
    if on {
        keep_folder(device);
        back_up_now(device);
    } else {
        set_activity(device, Activity::Waiting);
    }
}

/// Notes the name a phone's folder has, once.
fn keep_folder(device: DeviceId) {
    let Some(name) = core_host::host().hub.read(|s| s.name_of(&device)) else { return };
    if state().devices.get(&device).is_some_and(|b| b.named.is_none()) {
        update(device, |b| b.named = Some(name));
    }
}

pub fn set_videos(device: DeviceId, on: bool) {
    update(device, move |b| {
        b.videos = on;
        // Videos the earlier passes skipped are found by looking again.
        b.full_scan_ms = 0;
    });
    forget_todo(&mut state(), device);
    back_up_now(device);
}

pub fn set_folder(device: DeviceId, folder: PathBuf) {
    if !folder.is_absolute() {
        return;
    }
    update(device, |b| b.folder = Some(folder));
}

/// Forgets what passes still had to copy: the next one looks for it.
fn forget_todo(s: &mut State, device: DeviceId) {
    s.rest.remove(&device);
    s.left_out.remove(&device);
}

/// Backs up every item of `device` again, for a folder that was moved, emptied
/// or whose drive was replaced. What's still in the folder isn't copied twice.
pub fn back_up_again(device: DeviceId) {
    {
        let mut s = state();
        forget_todo(&mut s, device);
        let Some(backup) = s.devices.get_mut(&device) else { return };
        backup.done.clear();
        backup.retries.clear();
        backup.full_scan_ms = 0;
    }
    WRITES.run(move || {
        let turn = disk();
        // What was copied since is in it.
        let done = state().devices.get(&device).map(|b| b.done.clone()).unwrap_or_default();
        // The list first: if the app stops here, it's just looked at again.
        if let Err(e) = rewrite_done(&dir(), device, &done) {
            tracing::warn!(error = %e, "can't clear the photo backup's list");
        }
        save(&turn, device);
    });
    changed();
    back_up_now(device);
}

/// What's kept for `old` goes to `new`, the same phone paired again: its photos
/// are the same ones, so none are copied twice. Whether there was anything.
pub fn move_device(old: DeviceId, new: DeviceId) -> bool {
    let old_name = core_host::host().hub.read(|s| s.name_of(&old));
    read_files();
    let turn = disk();
    let (enabled, done) = {
        let mut s = state();
        if !s.knows(&old) || !s.knows(&new) || !s.devices.contains_key(&old) {
            return false;
        }
        let moved =
            merged(s.devices.remove(&old).unwrap_or_default(), s.devices.get(&new), old_name.as_deref());
        s.activity.remove(&old);
        s.wanted.remove(&old);
        forget_todo(&mut s, old);
        s.heard.remove(&old);
        let kept = (moved.enabled, moved.done.clone());
        s.devices.insert(new, moved);
        kept
    };
    // Written whole under the new name before the old one goes.
    let written = rewrite_done(&dir(), new, &done)
        .and_then(|()| save_current(&turn, shared(), new, |bytes| write_settings(&dir(), new, bytes)));
    match written {
        Ok(()) => {
            for ext in ["json", "done"] {
                let _ = std::fs::remove_file(dir().join(format!("{old}.{ext}")));
            }
        }
        // The old files stay, and move at the next start.
        Err(e) => tracing::warn!(error = %e, "can't move a photo backup to the phone's new identity"),
    }
    drop(turn);
    changed();
    if enabled {
        back_up_now(new);
    }
    true
}

/// `old`'s backup as the phone's new identity goes on with it. What the user
/// set for that one already, `new`, comes first.
fn merged(mut old: DeviceBackup, new: Option<&DeviceBackup>, old_name: Option<&str>) -> DeviceBackup {
    // Downloads under way ended with the old pairing.
    old.pending.clear();
    // Looks at everything once: a photo may have been missed in between.
    old.full_scan_ms = 0;
    // The phone may be called something else now; its folder isn't.
    old.named = old.named.or_else(|| old_name.map(str::to_owned));
    if let Some(new) = new {
        old.enabled |= new.enabled;
        old.videos |= new.videos;
        old.folder = new.folder.clone().or(old.folder);
        old.pending.clone_from(&new.pending);
        old.done.extend(new.done.iter().map(|(id, done)| (id.clone(), done.clone())));
        old.retries.extend(new.retries.iter().map(|(id, retry)| (id.clone(), retry.clone())));
    }
    old
}

/// Looks for new photos on `device` right away.
pub fn back_up_now(device: DeviceId) {
    state().wanted.insert(device);
    TELL.notify_one();
    wake().notify_one();
}

/// The folder the backup of a phone called `name` goes to.
fn folder_of(backup: &DeviceBackup, name: &str) -> PathBuf {
    backup.folder.clone().unwrap_or_else(|| default_folder(backup.named.as_deref().unwrap_or(name)))
}

pub fn default_folder(phone_name: &str) -> PathBuf {
    let pictures = dirs::picture_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Pictures")))
        .unwrap_or_else(|| PathBuf::from("."));
    pictures.join("NectarLink").join(folder_name(phone_name))
}

/// A phone's name as a folder name: nothing Windows refuses in one.
pub(crate) fn folder_name(phone_name: &str) -> String {
    let cleaned: String = phone_name
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']).to_owned();
    if trimmed.is_empty() { "Phone".into() } else { trimmed }
}

// ---- Saved state ----

fn dir() -> PathBuf {
    core_host::host().data_dir.join("photo-backup")
}

type Loaded = (HashMap<DeviceId, DeviceBackup>, HashSet<DeviceId>);

fn load_all() -> Loaded {
    let Some(data_dir) = core_host::try_data_dir() else { return Loaded::default() };
    load_from(&data_dir.join("photo-backup"))
}

/// The backups in `dir`, and the phones whose files can't be read now.
fn load_from(dir: &Path) -> Loaded {
    let mut loaded = Loaded::default();
    let Ok(entries) = std::fs::read_dir(dir) else { return loaded };
    let devices: HashSet<DeviceId> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json" || ext == "done"))
        .filter_map(|path| path.file_stem()?.to_str()?.parse().ok())
        .collect();
    for device in devices {
        match load_device(dir, device, state_file::read) {
            Some(backup) => {
                loaded.0.insert(device, backup);
            }
            None => {
                loaded.1.insert(device);
            }
        }
    }
    loaded
}

/// One phone's backup; `None` while something holds its files.
fn load_device(dir: &Path, device: DeviceId, read: fn(&Path) -> Kept<DeviceBackup>) -> Option<DeviceBackup> {
    let mut backup = match read(&dir.join(format!("{device}.json"))) {
        Kept::Read(backup) => backup,
        // Its switch is off then, but what's backed up is still known.
        Kept::Missing | Kept::Corrupt => DeviceBackup::default(),
        Kept::Unreadable(_) => return None,
    };
    let old = std::mem::take(&mut backup.old_done);
    let moving = !old.is_empty();
    backup.done = old
        .into_iter()
        .map(|(id, size)| (id, Done { size, listed: None, edited: None, live: false }))
        .collect();
    let bytes = match std::fs::read(dir.join(format!("{device}.done"))) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            tracing::warn!(error = %e, "can't read what a photo backup copied");
            return None;
        }
    };
    let mut lines = 0;
    for line in bytes.split(|&b| b == b'\n').filter(|line| !line.is_empty()) {
        lines += 1;
        if let Ok(line) = serde_json::from_slice::<Line>(line) {
            backup.done.insert(
                line.id,
                Done {
                    size: line.size,
                    listed: line.date.zip(line.name),
                    edited: line.edited,
                    live: line.live,
                },
            );
        }
    }
    // Once: from the one file of before 0.1.8, or when most lines are stale.
    if moving || lines > backup.done.len() * 2 + 1_000 {
        let written = rewrite_done(dir, device, &backup.done).and_then(|()| save_to(dir, device, &backup));
        if let Err(e) = written {
            tracing::warn!(error = %e, "can't rewrite what a photo backup copied");
        }
    }
    Some(backup)
}

/// Reads what's kept, once, and later the files that couldn't be read then, if they can be now.
/// Run before the core starts: its events ask for it.
pub fn read_files() {
    let _turn = disk();
    let (loaded, unread) = {
        let s = state();
        (s.loaded, s.unread.clone())
    };
    if !loaded {
        let (devices, unread) = load_all();
        let mut s = state();
        (s.devices, s.unread) = (devices, unread);
        s.since = Some(Instant::now());
        s.loaded = true;
        return;
    }
    for device in unread {
        if let Some(backup) = load_device(&dir(), device, state_file::read_once) {
            let mut s = state();
            s.unread.remove(&device);
            s.devices.insert(device, backup);
        }
    }
}

/// Saves `device`'s backup as it is by then, without waiting for it.
fn save_soon(device: DeviceId) {
    WRITES.run(move || save_now(device));
}

/// The same, and waits for the disk: only on a thread nobody waits for.
fn save_now(device: DeviceId) {
    save(&disk(), device);
}

/// Waits until what was changed is on the disk, for `limit` at most. For quitting. Whether it is.
pub fn flush(limit: Duration) -> bool {
    let (done, saved) = std::sync::mpsc::channel();
    WRITES.run(move || {
        let _ = done.send(());
    });
    saved.recv_timeout(limit).is_ok()
}

fn save(turn: &MutexGuard<'_, ()>, device: DeviceId) {
    if let Err(e) = save_current(turn, shared(), device, |bytes| write_settings(&dir(), device, bytes)) {
        tracing::warn!(error = %e, "can't save the photo backup's state");
    }
}

/// Has `write` save what `shared` has of `device`. It's read once it's this save's turn at the
/// files, so the newest is written last, and it isn't locked meanwhile.
fn save_current(
    _turn: &MutexGuard<'_, ()>,
    shared: &Mutex<State>,
    device: DeviceId,
    write: impl FnOnce(&[u8]) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let bytes = {
        let s = shared.lock().unwrap_or_else(|e| e.into_inner());
        let Some(backup) = s.devices.get(&device).filter(|_| s.knows(&device)) else { return Ok(()) };
        serde_json::to_vec(backup).map_err(std::io::Error::other)?
    };
    write(&bytes)
}

/// Saves the settings and what's under way, whole or not at all.
fn save_to(dir: &Path, device: DeviceId, backup: &DeviceBackup) -> std::io::Result<()> {
    write_settings(dir, device, &serde_json::to_vec(backup).map_err(std::io::Error::other)?)
}

fn write_settings(dir: &Path, device: DeviceId, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    state_file::write(&dir.join(format!("{device}.json")), bytes)
}

fn line(id: &str, done: &Done) -> std::io::Result<String> {
    let (date, name) = done.listed.clone().unzip();
    serde_json::to_string(&Line {
        id: id.to_owned(),
        size: done.size,
        date,
        name,
        edited: done.edited,
        live: done.live,
    })
    .map_err(std::io::Error::other)
}

/// Adds one item to the end of what's backed up. The line break comes first,
/// so a line cut off by a crash doesn't take the next one with it.
fn append_done(dir: &Path, device: DeviceId, id: &str, done: &Done) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{device}.done"));
    let mut file = std::fs::OpenOptions::new().append(true).create(true).open(path)?;
    file.write_all(format!("\n{}", line(id, done)?).as_bytes())
}

/// Writes what's backed up whole.
fn rewrite_done(dir: &Path, device: DeviceId, done: &HashMap<String, Done>) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut text = String::new();
    for (id, done) in done {
        text.push('\n');
        text.push_str(&line(id, done)?);
    }
    state_file::write(&dir.join(format!("{device}.done")), text.as_bytes())
}

// ---- Events ----

pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path, .. } } => {
            let resumes = {
                let s = state();
                s.devices.get(device).is_some_and(|b| b.enabled)
                    && resumes_on(core_host::link_is_news(device), *path, s.activity.get(device))
            };
            if resumes {
                back_up_now(*device);
            }
            // It may not have heard what was said before.
            state().heard.remove(device);
            TELL.notify_one();
        }
        NodeEvent::PhotoBackupWanted { device } => {
            // Asked again, it's answered again, also when nothing changed.
            state().heard.remove(device);
            if state().devices.get(device).is_some_and(|b| b.enabled) {
                back_up_now(*device);
            }
            TELL.notify_one();
        }
        NodeEvent::PhotoAdded { device, .. } | NodeEvent::PhotosChanged { device } => {
            if state().devices.get(device).is_some_and(|b| b.enabled) {
                back_up_now(*device);
            }
        }
        NodeEvent::Transfer(t) => on_transfer(t),
        _ => {}
    }
}

/// Whether a phone's link coming up or moving starts a pass: a new connection
/// does; another path on the same one only when the backup was held back
/// ("Sync on Wi-Fi only" while away, or a download cut short) and the phone
/// is now near, on Wi-Fi or a cable. A link that flips between Wi-Fi and the
/// relay doesn't look through the library each time.
fn resumes_on(news: bool, path: ConnectionPath, activity: Option<&Activity>) -> bool {
    let near = !matches!(path, ConnectionPath::Relay | ConnectionPath::Bluetooth);
    news || (near && matches!(activity, Some(Activity::WaitingForWifi | Activity::Waiting)))
}

/// Whether this transfer is (or may be) one of the backup's own downloads,
/// which aren't listed with the user's transfers or announced.
///
/// While one is asked for, its ID isn't known, so any file that comes from the
/// phone may be it. The ones that turn out not to be are given back
/// ([`give_back`]).
pub fn claims(t: &Transfer) -> bool {
    let mut s = state();
    if s.filing.contains(&t.id) || s.devices.get(&t.device).is_some_and(|b| b.pending.contains_key(&t.id)) {
        return true;
    }
    if t.direction != nectarlink_core::Direction::Incoming {
        return false;
    }
    s.asking.get_mut(&t.device).is_some_and(|came| {
        came.insert(t.id.clone());
        true
    })
}

/// Shows the transfers the user's phone sent while a download was asked for.
fn give_back(node: &nectarlink_core::Node, came: &HashSet<String>) {
    if came.is_empty() {
        return;
    }
    for event in node.latest_state() {
        if matches!(&event, NodeEvent::Transfer(t) if came.contains(&t.id)) {
            crate::notifications::apply(&event);
            crate::transfers::on_event(&event);
            crate::photos::on_event(&event);
        }
    }
}

fn on_transfer(t: &Transfer) {
    if t.direction != nectarlink_core::Direction::Incoming {
        return;
    }
    let finished =
        matches!(t.state, TransferState::Done { .. } | TransferState::Failed(_) | TransferState::Cancelled);
    let ours = {
        let mut s = state();
        let ours = s.devices.get(&t.device).is_some_and(|b| b.pending.contains_key(&t.id));
        if ours {
            s.seen.insert(t.id.clone(), Instant::now());
        } else if finished {
            let now = Instant::now();
            s.recent.retain(|_, (at, _, _)| now.duration_since(*at) < KEEP_RECENT);
            s.recent.insert(t.id.clone(), (now, t.device, t.state.clone()));
        }
        ours
    };
    if ours && finished {
        finish(t.device, t.id.clone(), t.state.clone());
    }
}

/// Files a finished download (off the event thread: it may copy a large file).
fn finish(device: DeviceId, transfer: String, outcome: TransferState) {
    let id = transfer.clone();
    start_filing(&id, move || {
        std::thread::Builder::new().name("photo-backup-file".into()).spawn(move || {
            let filed = file_download(device, &transfer, &outcome);
            let files = if let TransferState::Done { saved } = &outcome { saved.len() } else { 0 };
            let turn = disk();
            let (tell, saved) = {
                let mut s = state();
                s.filing.remove(&transfer);
                s.seen.remove(&transfer);
                if let Err(failure) = &filed {
                    s.failures.insert(transfer.clone(), *failure);
                }
                let backup = s.devices.entry(device).or_default();
                let mut tell = false;
                let mut saved = None;
                match (backup.pending.remove(&transfer), &filed) {
                    (Some(item), Ok(size)) => {
                        // A Live Photo whose phone couldn't give its video came alone: asked for
                        // again later, less and less often.
                        let live = item.live && files > 1;
                        if item.live && !live {
                            record_no_video(backup, &item.id, now_ms());
                        } else {
                            backup.retries.remove(&item.id);
                        }
                        // As it's listed, which is what it's compared with later.
                        let size = if item.size > 0 { item.size } else { *size };
                        let done =
                            Done { size, listed: Some((item.date, item.name)), edited: item.edited, live };
                        backup.done.insert(item.id.clone(), done.clone());
                        saved = Some((item.id, done));
                    }
                    (Some(item), Err(failure)) if failure.counts_against_item() => {
                        tell = record_failure(backup, &item.id, now_ms());
                    }
                    _ => {}
                }
                // Once per phone while the app runs, however many items it is.
                (tell && s.told.insert(device), saved)
            };
            // Before it stops being under way in the files: stopped in between, it's
            // filed again and found to be there.
            if let Some((id, done)) = saved
                && let Err(e) = append_done(&dir(), device, &id, &done)
            {
                tracing::warn!(error = %e, "can't note a backed-up item");
            }
            save(&turn, device);
            drop(turn);
            FILED.notify_one();
            changed();
            if tell {
                tell_some_not_saved(device);
            }
            // Only a saved item wakes the backup. One that failed waits its
            // turn rather than being asked for again straight away, which
            // went on for as long as it kept failing.
            if filed.is_ok() {
                wake().notify_one();
            }
        })
    });
}

/// Starts filing `transfer` with `start`, unless that's under way already. Where the system
/// refuses the thread it isn't under way: the item is given up on as one that stopped, and
/// asked for again ([`give_up_stalled`]).
fn start_filing<T>(transfer: &str, start: impl FnOnce() -> std::io::Result<T>) {
    if !state().filing.insert(transfer.to_owned()) {
        return;
    }
    if let Err(e) = start() {
        state().filing.remove(transfer);
        tracing::warn!(error = %e, "can't start filing a backed-up item");
    }
}

/// How long an item waits after its `failures`th failure in a row.
fn retry_wait(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    RETRY_FIRST.saturating_mul(1 << doublings).min(RETRY_LONGEST)
}

/// Notes that `id` couldn't be saved, and when to try it again. Whether the
/// user should be told now: after a few failures, once for each item.
fn record_failure(backup: &mut DeviceBackup, id: &str, now_ms: i64) -> bool {
    let retry = backup.retries.entry(id.to_owned()).or_default();
    retry.failures = retry.failures.saturating_add(1);
    let wait = i64::try_from(retry_wait(retry.failures).as_millis()).unwrap_or(i64::MAX);
    retry.next_ms = now_ms.saturating_add(wait);
    let tell = retry.failures >= TELL_AFTER && !retry.told && !retry.only_video;
    retry.told |= tell;
    tell
}

/// The same for a Live Photo that came without its video.
fn record_no_video(backup: &mut DeviceBackup, id: &str, now_ms: i64) {
    backup.retries.entry(id.to_owned()).or_default().only_video = true;
    record_failure(backup, id, now_ms);
}

/// Whether `id` is still waiting to be tried again. A wait that ends further
/// off than the longest one (the clock was set back since) is over.
fn waiting_to_retry(retries: &HashMap<String, Retry>, id: &str, now_ms: i64) -> bool {
    let longest = RETRY_LONGEST.as_millis() as i64;
    retries.get(id).is_some_and(|r| now_ms < r.next_ms && r.next_ms - now_ms <= longest)
}

/// Tells the user, calmly and without naming a file, that some items
/// couldn't be saved. The phone still has them.
fn tell_some_not_saved(device: DeviceId) {
    let name = core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_else(|| tr!("App", "your phone"));
    toast::show(Toast {
        device: TOAST_GROUP.into(),
        key: device.to_string(),
        title: tr!("PhotoBackup", "Photo backup couldn't save some items"),
        body: tr!("PhotoBackup", "They're still on %1. The backup tries them again later.", name),
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: true,
        progress: None,
        call: false,
        persistent: false,
    });
}

/// Moves a finished download into the folder; its size on success. A
/// download that can't be filed is deleted: the phone still has the item,
/// and the next pass asks for it again.
fn file_download(device: DeviceId, transfer: &str, outcome: &TransferState) -> Result<u64, Failure> {
    let TransferState::Done { saved } = outcome else {
        return Err(Failure::Transfer);
    };
    if saved.is_empty() {
        return Err(Failure::Transfer);
    }
    // Asked for first: the hub takes this state's lock while it holds its own
    // (`claims`), so the other way round the two could wait for each other.
    let name = core_host::host().hub.read(|h| h.name_of(&device)).unwrap_or_default();
    let found = {
        let s = state();
        s.devices.get(&device).and_then(|backup| {
            let item = backup.pending.get(transfer).cloned()?;
            Some((item, folder_of(backup, &name)))
        })
    };
    let Some((item, folder)) = found else {
        return Err(Failure::Transfer);
    };
    file_all(saved, &folder, &item).map_err(|e| {
        tracing::warn!(error = %e, "photo backup couldn't file a download");
        for staged in saved {
            let _ = std::fs::remove_file(staged);
        }
        if e.kind() == std::io::ErrorKind::StorageFull { Failure::Space } else { Failure::Write }
    })
}

// ---- Filing ----

/// The year and month a photo goes under, in this PC's time zone.
fn year_month(date_ms: i64) -> (i32, u32) {
    let local_ms = date_ms.saturating_add(local_offset_ms(date_ms));
    let days = local_ms.div_euclid(86_400_000);
    let (y, m, _) = civil_from_days(days);
    (y, m)
}

/// Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
}

/// How far this PC's time zone is from UTC at `at_ms` (daylight saving included).
pub(crate) fn local_offset_ms(at_ms: i64) -> i64 {
    crate::platform::local_offset_ms(at_ms)
}

/// Files a photo and, for a Live Photo, the video that came with it, which keeps
/// its own ending. The photo's size.
fn file_all(saved: &[PathBuf], folder: &Path, item: &Pending) -> std::io::Result<u64> {
    let mut size = 0;
    for (at, staged) in saved.iter().enumerate() {
        if at == 0 {
            size = place(staged, folder, item)?;
            continue;
        }
        let ending = staged.extension().map_or_else(|| "mov".into(), |e| e.to_string_lossy().into_owned());
        let name = Path::new(&item.name).with_extension(ending).to_string_lossy().into_owned();
        place(staged, folder, &Pending { name, size: 0, ..item.clone() })?;
    }
    Ok(size)
}

/// Moves `staged` into `folder\<year>\<month>`, under the item's name. A file
/// already there with the same bytes is this item (backed up before the
/// backup's list was lost); any other one keeps its name and the new file
/// gets a numbered one. Returns the file's size.
///
/// The size in the phone's list can be out of date (a photo edited or
/// re-encoded before its media index caught up), so a file of another size is
/// kept: it only gets here from a finished transfer, which brought every byte
/// the phone offered and checked them against the phone's digest.
fn place(staged: &Path, folder: &Path, item: &Pending) -> std::io::Result<u64> {
    let size = std::fs::metadata(staged)?.len();
    if item.size > 0 && size != item.size {
        tracing::debug!(size, listed = item.size, "photo backup got another size than the phone listed");
    }
    let (year, month) = year_month(item.date);
    let dir = folder.join(format!("{year:04}")).join(format!("{month:02}"));
    std::fs::create_dir_all(&dir)?;
    let name = crate::photos::sanitize_drag_filename(&item.name, "jpg");
    let same = dir.join(&name);
    // Same name and size isn't enough: another photo can share both.
    if std::fs::metadata(&same).is_ok_and(|m| m.is_file() && m.len() == size) && same_bytes(&same, staged) {
        // The try before may have ended right here. One that can't be opened was
        // there all along.
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&same) {
            on_disk(&file)?;
        }
        let _ = std::fs::remove_file(staged);
        return Ok(size);
    }
    let dest = crate::photos::free_path(&dir, &name);
    if staged != dest && std::fs::rename(staged, &dest).is_err() {
        if !has_room(&dir, size) {
            return Err(std::io::Error::from(std::io::ErrorKind::StorageFull));
        }
        crate::photos::move_or_copy(staged, &dest)?;
    }
    // The photo is there, whole. A virus scanner or a cloud folder can have it open right now, and
    // some shares let no file be changed: then it goes without its date and the wait for the disk.
    let file = match std::fs::OpenOptions::new().write(true).open(&dest) {
        Ok(file) => file,
        Err(e) => {
            tracing::debug!(error = %e, "can't open a backed-up item to flush it");
            return Ok(size);
        }
    };
    // Windows' dates end long before the phone's numbers do: one past that isn't kept.
    if let Some(when) = u64::try_from(item.date).ok().filter(|ms| *ms > 0)
        && let Some(modified) = UNIX_EPOCH.checked_add(Duration::from_millis(when))
    {
        let _ = file.set_modified(modified);
    }
    // It's noted as backed up after this and never looked at again, so it has to
    // outlast a power cut.
    if let Err(e) = on_disk(&file) {
        drop(file);
        let _ = std::fs::remove_file(&dest);
        return Err(e);
    }
    Ok(size)
}

/// Waits until `file` is on the disk. A drive that can't say so, as some network
/// ones, is taken at its word.
fn on_disk(file: &std::fs::File) -> std::io::Result<()> {
    file.sync_all().or_else(|e| if cant_flush(&e) { Ok(()) } else { Err(e) })
}

fn cant_flush(e: &std::io::Error) -> bool {
    use std::io::ErrorKind;
    // ERROR_INVALID_FUNCTION and ERROR_NOT_SUPPORTED; ENOTTY.
    let codes: &[i32] = if cfg!(windows) { &[1, 50] } else { &[25] };
    matches!(e.kind(), ErrorKind::Unsupported | ErrorKind::InvalidInput)
        || e.raw_os_error().is_some_and(|code| codes.contains(&code))
}

/// Whether two files of the same length hold the same bytes.
fn same_bytes(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let (Ok(mut a), Ok(mut b)) = (std::fs::File::open(a), std::fs::File::open(b)) else { return false };
    let (mut x, mut y) = (vec![0u8; 64 * 1024], vec![0u8; 64 * 1024]);
    loop {
        let Ok(n) = a.read(&mut x) else { return false };
        if n == 0 {
            return b.read(&mut y[..1]).is_ok_and(|rest| rest == 0);
        }
        if b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return false;
        }
    }
}

/// Whether the drive holding `dir` has room for `size` more bytes and a margin
/// (yes when it can't tell).
fn has_room(dir: &Path, size: u64) -> bool {
    crate::platform::free_space(dir).is_none_or(|free| free >= size.saturating_add(SPACE_MARGIN))
}

// ---- Looking for new items ----

/// What one page of the library adds: the items to back up (newest first)
/// and whether everything on it was backed up already. Items in `later`
/// (under way, or waiting to be tried again) are left for now and count as
/// known: one that keeps failing mustn't make every pass read the whole library.
fn new_on_page(
    page: &[PhotoItem],
    done: &HashMap<String, Done>,
    later: &HashSet<String>,
    videos: bool,
) -> (Vec<PhotoItem>, bool) {
    let mut all_known = true;
    let mut new = Vec::new();
    for item in page {
        if item.duration.is_some() && !videos {
            continue;
        }
        let copied =
            done.get(&item.id).is_some_and(|d| d.is_still(item) && (d.live || !item.live || !videos));
        if copied || later.contains(&item.id) {
            continue;
        }
        all_known = false;
        new.push(item.clone());
    }
    (new, all_known)
}

/// Whether this pass may stop at a page with nothing new: only between full
/// scans, and not while an earlier pass's items may still be missing further on.
fn may_stop_early(b: &DeviceBackup, now_ms: i64) -> bool {
    !b.behind && looked_lately(b, now_ms)
}

/// Whether the whole library was looked through within [`FULL_SCAN_EVERY`].
fn looked_lately(b: &DeviceBackup, now_ms: i64) -> bool {
    let since = now_ms.saturating_sub(b.full_scan_ms);
    b.full_scan_ms > 0 && since < FULL_SCAN_EVERY.as_millis() as i64
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

// ---- The backup ----

/// Starts the backup (once the node is up). Transfers left from before a
/// restart stay quiet and are filed when they finish.
pub fn start() {
    // Without a core nothing else reads them, and Settings shows them all the same.
    WRITES.run(|| {
        read_files();
        changed();
    });
    core_host::spawn(async {
        let Some(node) = core_host::wait_for_node().await else { return };
        let transfers: Vec<(DeviceId, String)> = {
            let s = state();
            s.devices
                .iter()
                .flat_map(|(&device, b)| b.pending.keys().map(move |id| (device, id.clone())))
                .collect()
        };
        for (device, transfer) in transfers {
            node.keep_transfer_quiet(device, &transfer);
        }
        tokio::spawn(tell_phones(node.clone()));
        loop {
            let unread = !state().unread.is_empty();
            if unread {
                let _ = tokio::task::spawn_blocking(read_files).await;
            }
            let enabled: Vec<DeviceId> = {
                let mut s = state();
                let all: Vec<DeviceId> =
                    s.devices.iter().filter(|(_, b)| b.enabled).map(|(d, _)| *d).collect();
                s.wanted.retain(|d| all.contains(d));
                if s.wanted.is_empty() { all } else { s.wanted.iter().copied().collect() }
            };
            for device in enabled {
                // Not before its turn: until then it's waiting, and says so.
                state().wanted.remove(&device);
                // One turned on before 0.1.8 has no name noted yet.
                keep_folder(device);
                run(&node, device).await;
            }
            tokio::select! {
                _ = wake().notified() => {}
                _ = tokio::time::sleep(LOOK_EVERY) => {}
            }
        }
    });
}

/// One pass for one phone: what an earlier one left, then what's new, one item
/// at a time.
async fn run(node: &nectarlink_core::Node, device: DeviceId) {
    let online = core_host::host()
        .hub
        .read(|s| s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. })));
    if !online {
        set_activity(device, Activity::Waiting);
        return;
    }
    if !crate::folder_sync::sync_allowed(device) {
        set_activity(device, Activity::WaitingForWifi);
        return;
    }
    give_up_stalled(device);
    let (mut again, left_out) = {
        let mut s = state();
        (s.rest.remove(&device).unwrap_or_default(), s.left_out.remove(&device))
    };
    let mut pass = Pass { got_through: again.is_empty() && left_out.is_some(), ..Pass::default() };
    again.extend(left_out.unwrap_or_default());
    if !copy_all(node, device, again, &mut pass).await {
        return;
    }
    set_activity(device, Activity::Looking);
    let Some(todo) = look(node, device, &mut pass).await else {
        let mut s = state();
        if pass.got_through {
            s.left_out.insert(device, pass.left);
        } else {
            s.rest.insert(device, pass.left);
        }
        return;
    };
    if !todo.is_empty() {
        note(device, |b| b.behind = true);
    }
    if !copy_all(node, device, todo, &mut pass).await {
        return;
    }
    if !pass.left.is_empty() {
        // After a restart nobody knows what they were: then everything is looked at.
        note(device, |b| b.behind = true);
        stopped(device, &if pass.no_room { no_room() } else { Error::Timeout });
        state().left_out.insert(device, pass.left);
        return;
    }
    note(device, |b| {
        b.behind = false;
        b.finished_ms = now_ms();
    });
    set_activity(device, Activity::Idle);
}

/// What a pass knows as it goes.
#[derive(Default)]
struct Pass {
    /// Items that can't be copied now, while others can: they didn't fit, or the phone didn't
    /// answer for them. The next pass tries them again and goes on to what's new all the same.
    left: Vec<PhotoItem>,
    /// Some of them didn't fit.
    no_room: bool,
    /// The smallest that didn't: larger ones aren't tried.
    too_big: Option<u64>,
    /// The pass before got to the end but for what it left, which this one tries first.
    got_through: bool,
    /// Downloads that stand still.
    stalled: usize,
    /// Errors in a row that the phone answered with.
    refused: usize,
    /// It didn't answer for the last item.
    silent: bool,
}

impl Pass {
    /// Leaves out `item` if a smaller one, or one as large, didn't fit.
    fn leaves_out(&mut self, item: &PhotoItem) -> bool {
        let too_big = self.too_big.is_some_and(|size| item.size >= size);
        if too_big {
            self.left.push(item.clone());
        }
        too_big
    }

    /// Goes by what became of `item`. An error when the pass can't go on: the phone went, say,
    /// or the folder can't be written. What's wrong with one item alone doesn't stop the others.
    fn went(&mut self, item: &PhotoItem, how: Result<Outcome, Error>) -> Option<Error> {
        let was_silent = std::mem::take(&mut self.silent);
        let refused = std::mem::take(&mut self.refused);
        match how {
            // One not saved waits to be tried again. One not found was deleted on the phone
            // since the list came.
            Ok(Outcome::Saved | Outcome::NotSaved) | Err(Error::NotFound) => None,
            Ok(Outcome::Stalled) => {
                self.stalled += 1;
                (self.stalled >= MOST_STALLED).then_some(Error::Timeout)
            }
            Err(e) if is_no_room(&e) => {
                self.no_room = true;
                self.too_big = Some(self.too_big.map_or(item.size, |size| size.min(item.size)));
                self.left.push(item.clone());
                None
            }
            Err(Error::Timeout) if !was_silent => {
                self.silent = true;
                self.left.push(item.clone());
                None
            }
            Err(e) if is_about_item(&e) => {
                self.refused = refused + 1;
                (self.refused >= MOST_REFUSED).then_some(e)
            }
            Err(e) => Some(e),
        }
    }

    /// Goes by a `page` of the library, which begins after an item of the date `after`: what was
    /// left out and changed since is new again, and what's gone isn't left any more. Those are
    /// taken out of `later` too. `last`: nothing comes after it.
    fn seen(&mut self, page: &[PhotoItem], after: Option<i64>, last: bool, later: &mut HashSet<String>) {
        if self.left.is_empty() {
            return;
        }
        let there: HashMap<&str, &PhotoItem> = page.iter().map(|item| (item.id.as_str(), item)).collect();
        let oldest = page.last().map(|item| item.date);
        self.left.retain(|item| {
            let stays = match there.get(item.id.as_str()) {
                Some(now) => *now == item,
                // Of one date some can be on the next page.
                None => {
                    let begun = after.is_none_or(|date| item.date < date);
                    !(begun && (last || oldest.is_some_and(|date| item.date > date)))
                }
            };
            if !stays {
                later.remove(&item.id);
            }
            stays
        });
    }
}

fn no_room() -> Error {
    Error::Io(std::io::ErrorKind::StorageFull.into())
}

fn is_no_room(e: &Error) -> bool {
    matches!(e, Error::Io(io) if io.kind() == std::io::ErrorKind::StorageFull)
}

/// Whether the phone answered, and only for the item it was asked for: it can't open that one, say.
fn is_about_item(e: &Error) -> bool {
    matches!(e, Error::Protocol(_) | Error::Internal(_))
}

/// What `device` has that isn't backed up, newest first, without what `pass` left out. `None`
/// when it can't be asked now.
async fn look(node: &nectarlink_core::Node, device: DeviceId, pass: &mut Pass) -> Option<Vec<PhotoItem>> {
    let mut search = Search::new(state().devices.get(&device)?, now_ms(), pass);
    while search.goes_on() {
        let page = match node.photo_list(device, None, search.before.clone(), PAGE).await {
            Ok(page) => page,
            Err(e) => {
                stopped(device, &e);
                return None;
            }
        };
        search.take(&page, state().devices.get(&device)?, pass);
    }
    if search.complete {
        note(device, |b| search.looked_at_everything(b, now_ms()));
    }
    Some(search.todo)
}

/// Going through a phone's library, page by page, for what isn't backed up.
struct Search {
    videos: bool,
    /// Whether it ends at a page where everything is backed up.
    early: bool,
    /// Items left for now ([`left_for_later`], [`Pass::left`]).
    later: HashSet<String>,
    todo: Vec<PhotoItem>,
    /// The last item of the page before.
    before: Option<(i64, String)>,
    /// Items waiting to be tried again that the phone still has.
    there: HashSet<String>,
    pages: usize,
    /// The whole library was looked at.
    complete: bool,
    over: bool,
}

impl Search {
    fn new(b: &DeviceBackup, now_ms: i64, pass: &Pass) -> Search {
        let mut later = left_for_later(b, now_ms);
        later.extend(pass.left.iter().map(|item| item.id.clone()));
        Search {
            videos: b.videos,
            early: may_stop_early(b, now_ms) || (pass.got_through && looked_lately(b, now_ms)),
            later,
            todo: Vec::new(),
            before: None,
            there: HashSet::new(),
            pages: 0,
            complete: false,
            over: false,
        }
    }

    fn goes_on(&self) -> bool {
        !self.over && self.pages < MAX_PAGES
    }

    fn take(&mut self, page: &[PhotoItem], b: &DeviceBackup, pass: &mut Pass) {
        self.pages += 1;
        self.complete = (page.len() as u32) < PAGE;
        pass.seen(page, self.before.as_ref().map(|(date, _)| *date), self.complete, &mut self.later);
        self.there.extend(page.iter().filter(|i| b.retries.contains_key(&i.id)).map(|i| i.id.clone()));
        let (new, all_known) = new_on_page(page, &b.done, &self.later, self.videos);
        self.todo.extend(new);
        if let Some(last) = page.last() {
            self.before = Some((last.date, last.id.clone()));
        }
        self.over = self.complete || (self.early && all_known);
    }

    fn looked_at_everything(&self, b: &mut DeviceBackup, now_ms: i64) {
        b.full_scan_ms = now_ms;
        // Deleted on the phone since: nothing to try again.
        b.retries.retain(|id, _| self.there.contains(id));
    }
}

/// Items under way, or waiting to be tried again.
fn left_for_later(b: &DeviceBackup, now_ms: i64) -> HashSet<String> {
    b.pending
        .values()
        .map(|p| p.id.clone())
        .chain(b.retries.keys().filter(|id| waiting_to_retry(&b.retries, id, now_ms)).cloned())
        .collect()
}

/// Copies `items`. False when that was cut short: the next pass starts with
/// what's left of them.
async fn copy_all(
    node: &nectarlink_core::Node,
    device: DeviceId,
    mut items: Vec<PhotoItem>,
    pass: &mut Pass,
) -> bool {
    // From a pass before: some may have been copied meanwhile, or failed.
    if let Some(b) = state().devices.get(&device) {
        items = new_on_page(&items, &b.done, &left_for_later(b, now_ms()), b.videos).0;
    }
    for at in 0..items.len() {
        let stop = if !state().devices.get(&device).is_some_and(|b| b.enabled) {
            Some(Activity::Waiting)
        } else if !crate::folder_sync::sync_allowed(device) {
            Some(Activity::WaitingForWifi)
        } else {
            None
        };
        if let Some(activity) = stop {
            set_activity(device, activity);
            cut_short(device, items.split_off(at), pass);
            return false;
        }
        if pass.leaves_out(&items[at]) {
            continue;
        }
        set_activity(device, Activity::Copying { left: items.len() - at });
        let how = copy_one(node, device, &items[at]).await;
        match &how {
            Err(Error::NotFound) => forget_retry(device, &items[at].id),
            Err(e) if is_about_item(e) => {
                tracing::debug!(error = %e, "the phone can't send an item for the photo backup");
                note_not_sent(device, &items[at].id);
            }
            _ => {}
        }
        if let Some(problem) = pass.went(&items[at], how) {
            stopped(device, &problem);
            cut_short(device, items.split_off(at), pass);
            return false;
        }
    }
    true
}

/// Keeps what a pass still had to copy for the next one.
fn cut_short(device: DeviceId, mut rest: Vec<PhotoItem>, pass: &mut Pass) {
    rest.append(&mut pass.left);
    state().rest.insert(device, rest);
}

/// How one item went, when nothing stopped the backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Saved,
    /// The phone couldn't send it: it waits to be tried again.
    NotSaved,
    /// It makes no progress (it's still coming to the phone from the cloud,
    /// say): it's filed when it's here.
    Stalled,
}

/// An item gone from the phone needs no more tries.
fn forget_retry(device: DeviceId, id: &str) {
    let forgot = state().devices.get_mut(&device).is_some_and(|b| b.retries.remove(id).is_some());
    if forgot {
        save_soon(device);
    }
}

/// The phone couldn't send `id`: it waits to be tried again.
fn note_not_sent(device: DeviceId, id: &str) {
    let tell = {
        let mut s = state();
        let Some(backup) = s.devices.get_mut(&device) else { return };
        let tell = record_failure(backup, id, now_ms());
        tell && s.told.insert(device)
    };
    save_soon(device);
    if tell {
        tell_some_not_saved(device);
    }
}

/// Whether the folder takes files at all. If so, one that couldn't be put there is to blame itself:
/// its name, say.
fn takes_files(folder: &Path) -> bool {
    tempfile::NamedTempFile::new_in(folder).is_ok()
}

/// Asks for one item and waits until it's filed, or stops making progress.
async fn copy_one(
    node: &nectarlink_core::Node,
    device: DeviceId,
    item: &PhotoItem,
) -> Result<Outcome, Error> {
    let name = core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_default();
    let folder =
        state().devices.get(&device).map(|b| folder_of(b, &name)).unwrap_or_else(|| default_folder(&name));
    if std::fs::create_dir_all(&folder).is_err() {
        return Err(Error::Io(std::io::Error::other("folder")));
    }
    if !has_room(&folder, item.size) {
        return Err(no_room());
    }
    state().asking.insert(device, HashSet::new());
    // A Live Photo's video goes with the videos.
    let live = item.live && state().devices.get(&device).is_some_and(|b| b.videos);
    let asked = node.fetch_photo_for_backup(device, item.id.clone(), live, folder.clone()).await;
    let (asked, mut came) = {
        let mut s = state();
        let came = s.asking.remove(&device).unwrap_or_default();
        let asked = asked.inspect(|transfer| {
            s.devices
                .entry(device)
                .or_default()
                .pending
                .insert(transfer.clone(), Pending { live, ..Pending::from(item) });
            s.seen.insert(transfer.clone(), Instant::now());
        });
        (asked, came)
    };
    if let Ok(ours) = &asked {
        came.remove(ours);
    }
    give_back(node, &came);
    let transfer = asked?;
    // Keep the restart checkpoint. If filing already finished, save its newer state.
    tokio::task::spawn_blocking(move || save_now(device))
        .await
        .map_err(|e| Error::Io(std::io::Error::other(e)))?;
    // It may have finished before its ID was known.
    let early = state().recent.remove(&transfer);
    if let Some((_, _, outcome)) = early {
        finish(device, transfer.clone(), outcome);
    }
    loop {
        let (pending, last) = {
            let s = state();
            let pending = s.devices.get(&device).is_some_and(|b| b.pending.contains_key(&transfer))
                || s.filing.contains(&transfer);
            (pending, s.seen.get(&transfer).copied())
        };
        if !pending {
            let failure = state().failures.remove(&transfer);
            return match failure {
                None => Ok(Outcome::Saved),
                Some(Failure::Transfer) => Ok(Outcome::NotSaved),
                Some(Failure::Space) => Err(no_room()),
                Some(Failure::Write) if takes_files(&folder) => Ok(Outcome::NotSaved),
                Some(Failure::Write) => Err(Error::Io(std::io::Error::other("write"))),
            };
        }
        if last.is_some_and(|at| at.elapsed() > STALLED_AFTER) {
            // Left pending: the phone resumes it, and it's filed when it finishes.
            return Ok(Outcome::Stalled);
        }
        let online = core_host::host()
            .hub
            .read(|s| s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. })));
        if !online {
            return Err(Error::Offline);
        }
        // Filed usually comes first; the rest is looked at now and then.
        tokio::select! {
            () = FILED.notified() => {}
            () = tokio::time::sleep(LOOK_AT_COPY) => {}
        }
    }
}

/// Forgets downloads that stopped without finishing (the phone restarted,
/// say), so their items are asked for again.
fn give_up_stalled(device: DeviceId) {
    {
        let mut s = state();
        let since = s.since.unwrap_or_else(Instant::now);
        let stalled: Vec<String> = s
            .devices
            .get(&device)
            .map(|b| {
                b.pending
                    .keys()
                    .filter(|t| !s.filing.contains(*t))
                    .filter(|t| gave_up(s.seen.get(*t).copied(), since))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if stalled.is_empty() {
            return;
        }
        for transfer in &stalled {
            s.seen.remove(transfer);
        }
        let backup = s.devices.entry(device).or_default();
        backup.pending.retain(|t, _| !stalled.contains(t));
    }
    save_soon(device);
    tracing::info!("photo backup gave up on downloads that stopped");
}

/// Whether a download last seen making progress at `seen` (`None`: not
/// since `since`, this run's start) has stopped for good.
fn gave_up(seen: Option<Instant>, since: Instant) -> bool {
    seen.unwrap_or(since).elapsed() > GIVE_UP_AFTER
}

fn stopped(device: DeviceId, e: &Error) {
    let (name, is_iphone) = core_host::host()
        .hub
        .read(|s| (s.name_of(&device), s.devices.iter().any(|d| d.id == device && d.info.os == "ios")));
    let name = name.unwrap_or_else(|| tr!("App", "your phone"));
    let problem = |step, text| Activity::Problem { step, text };
    let activity = match e {
        Error::Offline | Error::Timeout | Error::PhoneAway => Activity::Waiting,
        // An iPhone's app that has photos turned off doesn't offer them at all.
        Error::Denied | Error::Unsupported if is_iphone || matches!(e, Error::Denied) => problem(
            PhotoBackupStep::Denied,
            tr!("PhotoBackup", "Photos are turned off for this PC on %1.", name),
        ),
        Error::Unsupported => problem(
            PhotoBackupStep::Failed,
            tr!("PhotoBackup", "Update NectarLink on %1 to back up its photos.", name),
        ),
        Error::Io(io) if io.kind() == std::io::ErrorKind::StorageFull => {
            problem(PhotoBackupStep::Full, tr!("PhotoBackup", "The backup folder's drive is full."))
        }
        Error::Io(_) => {
            problem(PhotoBackupStep::Folder, tr!("PhotoBackup", "Can't write to the backup folder."))
        }
        other => {
            tracing::warn!(error = %other, "photo backup stopped");
            problem(
                PhotoBackupStep::Failed,
                tr!("PhotoBackup", "The backup stopped. It tries again in a few minutes."),
            )
        }
    };
    set_activity(device, activity);
}

// ---- Telling the phone ----

/// How the backup goes, for the phone it's of.
fn state_for_phone(b: Option<&DeviceBackup>, activity: Option<&Activity>, wanted: bool) -> PhotoBackupState {
    let Some(b) = b else { return PhotoBackupState::default() };
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let mut left = 0;
    let step = match activity {
        _ if !b.enabled => PhotoBackupStep::Off,
        Some(Activity::Looking) => PhotoBackupStep::Looking,
        Some(Activity::Copying { left: items }) => {
            left = count(*items);
            PhotoBackupStep::Copying
        }
        // A pass is about to start, whatever the last one came to.
        _ if wanted => PhotoBackupStep::Waiting,
        Some(Activity::Idle) => PhotoBackupStep::Done,
        Some(Activity::WaitingForWifi) => PhotoBackupStep::Wifi,
        Some(Activity::Problem { step, .. }) => *step,
        Some(Activity::Waiting) | None => PhotoBackupStep::Waiting,
    };
    PhotoBackupState {
        step,
        videos: b.videos,
        left,
        copied: count(b.done.len()),
        held: count(b.retries.values().filter(|retry| !retry.only_video).count()),
        finished: (b.finished_ms > 0).then_some(b.finished_ms / 1_000),
    }
}

/// Tells each connected phone how its backup goes, whenever that changed.
/// One after the other, so a phone never hears them out of order.
async fn tell_phones(node: nectarlink_core::Node) {
    loop {
        TELL.notified().await;
        let phones: Vec<DeviceId> = core_host::host().hub.read(|s| {
            s.devices
                .iter()
                .filter(|d| !d.is_pc() && matches!(d.link, LinkState::Online { .. }))
                .map(|d| d.id)
                .collect()
        });
        for device in phones {
            let news = {
                let mut s = state();
                let now = state_for_phone(
                    s.devices.get(&device),
                    s.activity.get(&device),
                    s.wanted.contains(&device),
                );
                (s.heard.insert(device, now.clone()).as_ref() != Some(&now)).then_some(now)
            };
            if let Some(news) = news
                && node.tell_photo_backup(device, news).await.is_err()
            {
                state().heard.remove(&device);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, date: i64, video: bool) -> PhotoItem {
        PhotoItem {
            id: id.into(),
            name: format!("{id}.jpg"),
            date,
            size: 10,
            width: 0,
            height: 0,
            duration: video.then_some(1_000),
            album: None,
            edited: None,
            live: false,
        }
    }

    #[test]
    fn an_item_the_system_refused_a_thread_for_can_be_filed_later() {
        const TRANSFER: &str = "refused-a-thread";
        let starts = std::cell::Cell::new(0);
        let start = |refuse: bool| {
            start_filing(TRANSFER, || {
                starts.set(starts.get() + 1);
                if refuse { Err(std::io::Error::from(std::io::ErrorKind::OutOfMemory)) } else { Ok(()) }
            });
        };
        start(true);
        assert!(!state().filing.contains(TRANSFER), "it isn't under way");
        start(false);
        assert_eq!(starts.get(), 2);
        assert!(state().filing.contains(TRANSFER));
        start(false);
        assert_eq!(starts.get(), 2, "only once while it's under way");
        state().filing.remove(TRANSFER);
    }

    #[test]
    fn calendar_dates_come_out_right() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29), "a leap day");
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }

    #[test]
    fn a_page_adds_only_items_not_backed_up_and_videos_when_chosen() {
        let page = [item("a", 3, false), item("b", 2, true), item("c", 1, false)];
        let mut done = HashMap::new();
        done.insert("a".to_owned(), Done { size: 10, listed: None, edited: None, live: false });
        let none = HashSet::new();
        let (new, all_known) = new_on_page(&page, &done, &none, false);
        assert_eq!(new.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["c"]);
        assert!(!all_known);
        let (new, _) = new_on_page(&page, &done, &none, true);
        assert_eq!(new.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["b", "c"]);
        let later: HashSet<String> = ["c".to_owned()].into();
        let (new, all_known) = new_on_page(&page, &done, &later, false);
        assert!(new.is_empty(), "an item under way or waiting to be tried again is left");
        assert!(all_known, "and doesn't keep a pass reading on through the library");
        done.insert(
            "c".into(),
            Done { size: 10, listed: Some((1, "c.jpg".into())), edited: None, live: false },
        );
        let (new, all_known) = new_on_page(&page, &done, &none, false);
        assert!(new.is_empty() && all_known, "a skipped video doesn't count as new");
    }

    #[test]
    fn an_item_that_fails_waits_longer_each_time_up_to_six_hours() {
        assert_eq!(retry_wait(1), Duration::from_secs(60));
        assert_eq!(retry_wait(2), Duration::from_secs(120));
        assert_eq!(retry_wait(3), Duration::from_secs(240));
        assert!(retry_wait(9) < RETRY_LONGEST, "still doubling at 4 h 16 min");
        assert_eq!(retry_wait(10), RETRY_LONGEST, "capped");
        assert_eq!(retry_wait(u32::MAX), RETRY_LONGEST);

        let mut backup = DeviceBackup::default();
        let now = 1_000_000_000;
        assert!(!record_failure(&mut backup, "media:1", now), "one failure isn't worth a word");
        assert!(waiting_to_retry(&backup.retries, "media:1", now + 59_000));
        assert!(!waiting_to_retry(&backup.retries, "media:1", now + 60_000), "its minute is up");
        assert!(!waiting_to_retry(&backup.retries, "media:2", now), "another item never failed");
        assert!(!record_failure(&mut backup, "media:1", now));
        assert!(record_failure(&mut backup, "media:1", now), "the third failure tells the user");
        assert!(!record_failure(&mut backup, "media:1", now), "only once for the item");
        assert_eq!(backup.retries["media:1"].failures, 4);
        assert_eq!(backup.retries["media:1"].next_ms, now + 480_000);

        // The clock set back by a day: the wait isn't a day longer.
        assert!(!waiting_to_retry(&backup.retries, "media:1", now - 24 * 3_600_000));
    }

    #[test]
    fn only_a_new_connection_or_a_held_back_backup_coming_near_starts_a_pass() {
        let waiting = Some(&Activity::WaitingForWifi);
        let idle = Some(&Activity::Idle);
        assert!(resumes_on(true, ConnectionPath::Relay, idle), "a new connection");
        assert!(!resumes_on(false, ConnectionPath::Lan, idle), "another path, nothing held back");
        assert!(!resumes_on(false, ConnectionPath::Relay, waiting), "still away");
        assert!(!resumes_on(false, ConnectionPath::Bluetooth, waiting), "Bluetooth carries no photos");
        assert!(resumes_on(false, ConnectionPath::Lan, waiting), "back on Wi-Fi");
        assert!(resumes_on(false, ConnectionPath::Usb, Some(&Activity::Waiting)), "a cut-short download");
        assert!(!resumes_on(false, ConnectionPath::Lan, None));
    }

    #[test]
    fn a_full_drive_is_no_fault_of_the_item() {
        assert!(Failure::Transfer.counts_against_item());
        assert!(Failure::Write.counts_against_item());
        assert!(!Failure::Space.counts_against_item());
    }

    #[test]
    fn waits_survive_a_restart_and_older_saved_state_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        let device = DeviceId([9; 32]);
        let mut backup = DeviceBackup { enabled: true, ..Default::default() };
        record_failure(&mut backup, "media:5", 42);
        save_to(dir.path(), device, &backup).unwrap();
        assert_eq!(load_from(dir.path()).0.get(&device), Some(&backup));

        // Saved by a version from before the waits: none waiting.
        std::fs::write(
            dir.path().join(format!("{device}.json")),
            br#"{"enabled":true,"done":{"media:1":3}}"#,
        )
        .unwrap();
        let loaded = load_from(dir.path()).0.remove(&device).unwrap();
        assert!(loaded.enabled && loaded.retries.is_empty());
        assert_eq!(
            loaded.done.get("media:1"),
            Some(&Done { size: 3, listed: None, edited: None, live: false })
        );
        // Its list is in a file of its own from then on.
        let settings = std::fs::read_to_string(dir.path().join(format!("{device}.json"))).unwrap();
        assert!(!settings.contains("media:1"), "{settings}");
        assert_eq!(load_from(dir.path()).0.get(&device), Some(&loaded));
    }

    #[test]
    fn a_new_photo_under_an_old_id_is_backed_up() {
        let old = item("media:7", 1_000, false);
        let done: HashMap<_, _> = [(
            "media:7".to_owned(),
            Done { size: old.size, listed: Some((old.date, old.name.clone())), edited: None, live: false },
        )]
        .into();
        let none = HashSet::new();
        let is_new =
            |item: &PhotoItem| !new_on_page(std::slice::from_ref(item), &done, &none, true).0.is_empty();
        assert!(!is_new(&old));
        // Android numbered its media afresh, or the photo was edited.
        assert!(is_new(&PhotoItem { size: 11, ..old.clone() }));
        assert!(is_new(&PhotoItem { date: 9_000, name: "IMG_9.jpg".into(), ..old.clone() }));
        assert!(!is_new(&PhotoItem { date: 9_000, ..old.clone() }), "only its date was read again");
        assert!(!is_new(&PhotoItem { size: 0, ..old.clone() }), "the phone doesn't say");
        // A phone that can't tell the size says when it was edited.
        assert!(is_new(&PhotoItem { size: 0, edited: Some(5), ..old.clone() }));
        // Kept by an older version, with only the size.
        let before: HashMap<_, _> =
            [("media:7".to_owned(), Done { size: 10, listed: None, edited: None, live: false })].into();
        assert!(new_on_page(std::slice::from_ref(&old), &before, &none, true).0.is_empty());
    }

    #[test]
    fn what_is_backed_up_grows_by_a_line_and_survives_a_cut_one() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let device = DeviceId([5; 32]);
        save_to(dir.path(), device, &DeviceBackup { enabled: true, ..Default::default() }).unwrap();
        let done =
            |n: u64| Done { size: n, listed: Some((1, format!("{n}.jpg"))), edited: None, live: false };
        append_done(dir.path(), device, "media:1", &done(1)).unwrap();
        let path = dir.path().join(format!("{device}.done"));
        let one = std::fs::metadata(&path).unwrap().len();
        append_done(dir.path(), device, "media:2", &done(2)).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), one * 2, "a line each");
        // A power cut in the middle of the next.
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"\n{\"id\":\"media:3\",\"si")
            .unwrap();
        append_done(dir.path(), device, "media:4", &done(4)).unwrap();
        // Backed up again after an edit: the later line counts.
        append_done(dir.path(), device, "media:1", &done(9)).unwrap();
        let loaded = load_from(dir.path()).0.remove(&device).unwrap();
        assert!(loaded.enabled);
        let mut ids: Vec<_> = loaded.done.iter().map(|(id, d)| (id.as_str(), d.size)).collect();
        ids.sort_unstable();
        assert_eq!(ids, [("media:1", 9), ("media:2", 2), ("media:4", 4)]);
    }

    #[test]
    fn a_backup_that_cant_be_read_isnt_taken_for_one_thats_off() {
        let dir = tempfile::tempdir().unwrap();
        let device = DeviceId([5; 32]);
        // Reading a folder fails, as reading a file someone holds does.
        let path = dir.path().join(format!("{device}.json"));
        std::fs::create_dir(&path).unwrap();
        let (loaded, unread) = load_from(dir.path());
        assert!(loaded.is_empty() && unread.contains(&device));
        let shared = Mutex::new(State { loaded: true, unread, ..State::default() });
        shared.lock().unwrap().devices.insert(device, DeviceBackup::default());
        let turn = Mutex::new(());
        let turn = turn.lock().unwrap();
        save_current(&turn, &shared, device, |_| panic!("it's written over")).unwrap();
        // Nor before anything was read.
        *shared.lock().unwrap() =
            State { devices: [(device, DeviceBackup::default())].into(), ..State::default() };
        save_current(&turn, &shared, device, |_| panic!("it's written over")).unwrap();
        assert!(path.is_dir(), "left alone");
    }

    /// A disk that takes its time: what the window and the hub ask for doesn't wait for it.
    #[test]
    fn nobody_waits_for_the_disk_while_the_backup_is_saved() {
        let device = DeviceId([6; 32]);
        state().devices.insert(device, DeviceBackup { videos: true, ..Default::default() });
        state().loaded = true;
        let (began, begins) = std::sync::mpsc::channel();
        let (go_on, waits) = std::sync::mpsc::channel::<()>();
        let slow = std::thread::spawn(move || {
            save_current(&disk(), shared(), device, |_| {
                began.send(()).unwrap();
                waits.recv().map_err(std::io::Error::other)
            })
        });
        begins.recv().unwrap();

        let (answered, answers) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            assert!(change(device, |b| b.videos = false).is_none());
            // What Settings shows, and what the hub asks for each transfer.
            let shown = summary(device, "Pixel");
            assert!(!claims(&Transfer {
                id: "another".into(),
                device,
                direction: nectarlink_core::Direction::Outgoing,
                names: Vec::new(),
                files: 1,
                total: 1,
                done: 0,
                reading: None,
                state: TransferState::Waiting,
                recording: false,
                markers: Vec::new(),
                open_on_arrival: false,
                share_on_arrival: false,
            }));
            answered.send(shown.videos).unwrap();
        });
        let shown = answers.recv_timeout(Duration::from_secs(20));
        go_on.send(()).unwrap();
        slow.join().unwrap().unwrap();
        assert_eq!(shown, Ok(false), "changed and shown while the disk was busy");
        state().devices.remove(&device);
    }

    #[test]
    fn a_phone_paired_again_goes_on_with_its_backup() {
        let done = |size| Done { size, listed: None, edited: None, live: false };
        let old = DeviceBackup {
            enabled: true,
            videos: true,
            done: [("media:1".to_owned(), done(1)), ("media:2".to_owned(), done(2))].into(),
            pending: [(
                "t".to_owned(),
                Pending { id: "x".into(), name: "x".into(), size: 1, date: 1, edited: None, live: false },
            )]
            .into(),
            full_scan_ms: 42,
            ..Default::default()
        };
        let moved = merged(old.clone(), None, Some("Pixel"));
        assert!(moved.enabled && moved.videos);
        assert_eq!(moved.done, old.done, "nothing is copied twice");
        assert_eq!(folder_of(&moved, "Bee's phone"), default_folder("Pixel"), "into the same folder");
        assert!(moved.pending.is_empty());
        assert_eq!(moved.full_scan_ms, 0, "and it looks for what it missed");

        // Turned on for the new one already, with another folder.
        let folder = Some(PathBuf::from("D:/Photos"));
        let new = DeviceBackup {
            enabled: true,
            folder: folder.clone(),
            done: [("media:2".to_owned(), done(5))].into(),
            ..Default::default()
        };
        let both = merged(DeviceBackup { enabled: false, ..old }, Some(&new), Some("Pixel"));
        assert!(both.enabled);
        assert_eq!(both.folder, folder);
        assert_eq!((both.done["media:1"].size, both.done["media:2"].size), (1, 5));
    }

    #[test]
    fn a_renamed_phone_keeps_its_folder() {
        let mut backup = DeviceBackup { enabled: true, ..Default::default() };
        assert_eq!(folder_of(&backup, "Pixel"), default_folder("Pixel"));
        backup.named = Some("Pixel".into());
        assert_eq!(folder_of(&backup, "Bee's phone"), default_folder("Pixel"));
        // Also once the phone is paired again, whatever it was called last.
        let moved = merged(backup.clone(), None, Some("Bee's phone"));
        assert_eq!(folder_of(&moved, "Another name"), default_folder("Pixel"));
        // A folder the user chose comes first.
        backup.folder = Some(PathBuf::from("D:/Photos"));
        assert_eq!(folder_of(&backup, "Pixel"), PathBuf::from("D:/Photos"));
    }

    #[test]
    fn a_pass_stops_early_only_between_full_scans() {
        let now = 10 * 24 * 3_600_000;
        let looked = |full_scan_ms, behind| DeviceBackup { full_scan_ms, behind, ..Default::default() };
        assert!(!may_stop_early(&looked(0, false), now), "never looked through everything");
        assert!(may_stop_early(&looked(now - 3_600_000, false), now));
        assert!(!may_stop_early(&looked(now - 25 * 3_600_000, false), now), "a day since the last full scan");
        assert!(!may_stop_early(&looked(now - 3_600_000, true), now), "a pass was cut short since");
    }

    /// A phone that's there for a few minutes at a time, as an iPhone is: every photo
    /// comes once, whenever the connection ends, and new and edited ones in between too.
    #[test]
    fn a_thousand_photos_over_several_days_come_once_each() {
        const MINUTE: i64 = 60_000;
        let mut library: Vec<PhotoItem> = (0..1_000).map(|n| item(&format!("p{n}"), n, false)).collect();
        let mut b = DeviceBackup { enabled: true, ..Default::default() };
        let mut copies: HashMap<(String, Option<i64>), usize> = HashMap::new();
        let mut rest: Vec<PhotoItem> = Vec::new();
        let mut pass = Pass::default();
        let mut now = 1_790_000_000_000;
        let mut added = 1_000;
        // (Minutes until the next visit, items it has time for, new photos before it.)
        let days = [(30, 7, 0), (600, 250, 3), (30, 0, 0), (900, 190, 40), (45, 400, 0), (1_500, 60, 5)];
        let visits = days.iter().chain(&[(20, 90, 12), (700, 5, 260), (30, 2_000, 1), (30, 2_000, 0)]);
        for (visit, &(wait, room, new)) in visits.enumerate() {
            now += wait * MINUTE;
            for _ in 0..new {
                library.push(item(&format!("p{added}"), added, false));
                added += 1;
            }
            if visit == 4 {
                library[0].edited = Some(now);
            }
            library.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.id.cmp(&a.id)));

            let mut room = room;
            let mut copy = |items: Vec<PhotoItem>, b: &mut DeviceBackup| -> Vec<PhotoItem> {
                let mut items = new_on_page(&items, &b.done, &left_for_later(b, now), b.videos).0;
                let cut = items.len().min(room);
                let left = items.split_off(cut);
                room -= cut;
                for item in items {
                    *copies.entry((item.id.clone(), item.edited)).or_default() += 1;
                    let listed = Some((item.date, item.name.clone()));
                    let done = Done { size: item.size, listed, edited: item.edited, live: item.live };
                    b.done.insert(item.id, done);
                }
                left
            };
            rest = copy(std::mem::take(&mut rest), &mut b);
            if !rest.is_empty() {
                // The app on the PC was closed too: what a pass still had to copy is forgotten.
                if visit == 5 {
                    rest.clear();
                }
                continue;
            }
            let mut search = Search::new(&b, now, &pass);
            while search.goes_on() {
                let page: Vec<PhotoItem> = library
                    .iter()
                    .filter(|i| search.before.as_ref().is_none_or(|(date, id)| (i.date, &i.id) < (*date, id)))
                    .take(PAGE as usize)
                    .cloned()
                    .collect();
                search.take(&page, &b, &mut pass);
            }
            if search.complete {
                search.looked_at_everything(&mut b, now);
            }
            b.behind |= !search.todo.is_empty();
            rest = copy(search.todo, &mut b);
            if rest.is_empty() {
                b.behind = false;
            }
        }
        assert!(!b.behind && rest.is_empty());
        for item in &library {
            let times = copies.get(&(item.id.clone(), item.edited)).copied();
            assert_eq!(times, Some(1), "{} of {}", item.id, item.date);
        }
        // The edited one may have come as it was before too; nothing else did.
        assert!(copies.len() <= library.len() + 1);
    }

    /// Goes through `items` as [`copy_all`] does, on a drive with room for `room` bytes each.
    fn go_through(pass: &mut Pass, items: &[PhotoItem], room: u64) -> Vec<String> {
        let mut copied = Vec::new();
        for item in items {
            if pass.leaves_out(item) {
                continue;
            }
            let how = if item.size <= room { Ok(Outcome::Saved) } else { Err(no_room()) };
            if how.is_ok() {
                copied.push(item.id.clone());
            }
            assert!(pass.went(item, how).is_none());
        }
        copied
    }

    fn ids(items: &[PhotoItem]) -> Vec<&str> {
        items.iter().map(|item| item.id.as_str()).collect()
    }

    #[test]
    fn a_video_that_doesnt_fit_doesnt_hold_up_the_others() {
        const NOW: i64 = 1_790_000_000_000;
        let sized = |id: &str, date, size| PhotoItem { size, ..item(id, date, false) };
        let film = sized("film", 3, 4_000);
        let first = [sized("new", 4, 10), film.clone(), sized("longer", 2, 5_000), sized("old", 1, 10)];
        let mut pass = Pass::default();
        assert_eq!(go_through(&mut pass, &first, 100), ["new", "old"]);
        assert_eq!(ids(&pass.left), ["film", "longer"]);
        assert!(pass.no_room);

        // The next pass tries them again, and comes to the photo taken since. A page with nothing
        // but them and copied ones is where it ends.
        let done = |size| Done { size, listed: None, edited: None, live: false };
        let mut b = DeviceBackup { enabled: true, behind: true, full_scan_ms: NOW, ..Default::default() };
        b.done.extend([("new".to_owned(), done(10)), ("old".to_owned(), done(10))]);
        let mut next = Pass { got_through: true, ..Pass::default() };
        assert!(go_through(&mut next, &pass.left, 100).is_empty());
        let mut search = Search::new(&b, NOW, &next);
        assert!(search.early);
        let mut page = vec![sized("newer", 5, 10)];
        page.extend(first.iter().cloned());
        search.take(&page, &b, &mut next);
        assert_eq!(ids(&search.todo), ["newer"]);
        assert_eq!(go_through(&mut next, &search.todo, 100), ["newer"]);
        assert_eq!(ids(&next.left), ["film", "longer"]);

        // Cut shorter on the phone, or deleted there.
        let mut last = Pass { got_through: true, left: next.left, ..Pass::default() };
        let mut search = Search::new(&b, NOW, &last);
        let short = PhotoItem { size: 50, ..film };
        search.take(&[sized("new", 4, 10), short.clone(), sized("old", 1, 10)], &b, &mut last);
        assert_eq!(search.todo, [short]);
        assert!(last.left.is_empty());
    }

    #[test]
    fn whats_wrong_with_one_item_doesnt_stop_the_others() {
        let photo = item("a", 1, false);
        let refused = || Err(Error::Protocol("INTERNAL: can't send it".into()));
        let mut pass = Pass::default();
        assert!(pass.went(&photo, refused()).is_none());
        assert!(pass.went(&photo, Err(Error::Timeout)).is_none(), "no answer for this one");
        assert_eq!(ids(&pass.left), ["a"], "it's tried again");
        assert!(matches!(pass.went(&photo, Err(Error::Timeout)), Some(Error::Timeout)), "nor for the next");

        let mut pass = Pass::default();
        for _ in 0..3 {
            assert!(pass.went(&photo, refused()).is_none());
            assert!(pass.went(&photo, refused()).is_none());
            assert!(pass.went(&photo, Ok(Outcome::Saved)).is_none());
        }
        assert!(pass.went(&photo, refused()).is_none());
        assert!(pass.went(&photo, refused()).is_none());
        assert!(pass.went(&photo, refused()).is_some(), "the phone can't send any now");

        // These are about the phone or the folder.
        for problem in
            [Error::Offline, Error::Denied, Error::Unsupported, Error::Io(std::io::Error::other("write"))]
        {
            assert!(Pass::default().went(&photo, Err(problem)).is_some());
        }
        let dir = tempfile::tempdir().unwrap();
        assert!(takes_files(dir.path()));
        assert!(!takes_files(&dir.path().join("gone")));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "nothing stays there");
    }

    #[test]
    fn deleted_photos_arent_tried_for_ever() {
        let mut b = DeviceBackup::default();
        record_failure(&mut b, "gone", 0);
        record_failure(&mut b, "there", 0);
        let mut pass = Pass::default();
        let mut search = Search::new(&b, 1, &pass);
        search.take(&[item("there", 1, false)], &b, &mut pass);
        assert!(search.complete);
        search.looked_at_everything(&mut b, 1);
        assert_eq!(b.retries.keys().collect::<Vec<_>>(), ["there"]);
    }

    #[test]
    fn a_live_photo_without_its_video_is_asked_for_again_and_isnt_held_back() {
        let mut b = DeviceBackup { enabled: true, videos: true, ..Default::default() };
        b.done.insert("a".into(), Done { size: 10, listed: None, edited: None, live: false });
        for _ in 0..=TELL_AFTER {
            record_no_video(&mut b, "a", 0);
        }
        assert!(!b.retries["a"].told, "the photo is saved");
        assert_eq!(state_for_phone(Some(&b), Some(&Activity::Idle), true).held, 0);
        assert!(waiting_to_retry(&b.retries, "a", 1));
        let page = [PhotoItem { live: true, ..item("a", 3, false) }];
        assert!(new_on_page(&page, &b.done, &left_for_later(&b, 1), true).0.is_empty(), "not yet");
        assert_eq!(new_on_page(&page, &b.done, &left_for_later(&b, i64::MAX), true).0, page);
        record_failure(&mut b, "other", 0);
        assert_eq!(state_for_phone(Some(&b), Some(&Activity::Idle), true).held, 1);
    }

    #[test]
    fn a_live_photo_brings_its_video_when_videos_are_backed_up() {
        let live = PhotoItem { live: true, ..item("a", 3, false) };
        let page = std::slice::from_ref(&live);
        let none = HashSet::new();
        let backed_up = |live| -> HashMap<String, Done> {
            [("a".to_owned(), Done { size: 10, listed: None, edited: None, live })].into()
        };
        assert!(new_on_page(page, &backed_up(false), &none, false).0.is_empty(), "photos only");
        assert_eq!(new_on_page(page, &backed_up(false), &none, true).0, page, "videos were turned on since");
        assert!(new_on_page(page, &backed_up(true), &none, true).0.is_empty());

        let dir = tempfile::tempdir().unwrap();
        let (photo, video) = (dir.path().join("x.heic"), dir.path().join("x.mov"));
        std::fs::write(&photo, b"photo").unwrap();
        std::fs::write(&video, b"video").unwrap();
        let item = Pending { name: "IMG_1.HEIC".into(), date: 1_710_500_000_000, ..Pending::from(&live) };
        let folder = dir.path().join("Backup");
        assert_eq!(file_all(&[photo, video], &folder, &item).unwrap(), 5);
        let month = folder.join("2024").join("03");
        assert_eq!(std::fs::read(month.join("IMG_1.HEIC")).unwrap(), b"photo");
        assert_eq!(std::fs::read(month.join("IMG_1.mov")).unwrap(), b"video");
    }

    #[test]
    fn the_phone_hears_how_its_backup_goes() {
        let step = |b: &DeviceBackup, activity: Option<Activity>, wanted| {
            state_for_phone(Some(b), activity.as_ref(), wanted).step
        };
        assert_eq!(state_for_phone(None, None, true), PhotoBackupState::default(), "never turned on");
        let mut b = DeviceBackup::default();
        assert_eq!(step(&b, Some(Activity::Idle), true), PhotoBackupStep::Off);
        b.enabled = true;
        assert_eq!(step(&b, None, false), PhotoBackupStep::Waiting, "not looked yet since the start");
        assert_eq!(step(&b, Some(Activity::Idle), false), PhotoBackupStep::Done);
        assert_eq!(step(&b, Some(Activity::Idle), true), PhotoBackupStep::Waiting, "asked to look again");
        assert_eq!(step(&b, Some(Activity::Looking), true), PhotoBackupStep::Looking);
        assert_eq!(step(&b, Some(Activity::WaitingForWifi), false), PhotoBackupStep::Wifi);
        let full = Activity::Problem { step: PhotoBackupStep::Full, text: "Full".into() };
        assert_eq!(step(&b, Some(full.clone()), false), PhotoBackupStep::Full);
        assert_eq!(step(&b, Some(full), true), PhotoBackupStep::Waiting);

        b.videos = true;
        b.finished_ms = 1_790_000_000_123;
        b.done.insert("media:1".into(), Done { size: 1, listed: None, edited: None, live: false });
        record_failure(&mut b, "media:2", 0);
        assert_eq!(
            state_for_phone(Some(&b), Some(&Activity::Copying { left: 7 }), false),
            PhotoBackupState {
                step: PhotoBackupStep::Copying,
                videos: true,
                left: 7,
                copied: 1,
                held: 1,
                finished: Some(1_790_000_000),
            }
        );
    }

    #[test]
    fn a_download_is_given_up_only_after_a_long_time_without_progress() {
        let now = Instant::now();
        let long_ago = now.checked_sub(GIVE_UP_AFTER + Duration::from_secs(1)).unwrap();
        assert!(!gave_up(Some(now), long_ago), "progress just now");
        assert!(gave_up(Some(long_ago), now), "no progress for long");
        assert!(!gave_up(None, now), "just restarted: it may still resume");
        assert!(gave_up(None, long_ago), "nothing since the restart, long ago");
    }

    #[test]
    fn phone_names_become_safe_folder_names() {
        assert_eq!(folder_name("Pixel 9a"), "Pixel 9a");
        assert_eq!(folder_name("Bee's: phone?"), "Bee's_ phone_");
        assert_eq!(folder_name("  ..  "), "Phone");
        assert_eq!(folder_name("Galaxy. "), "Galaxy");
    }

    #[test]
    fn a_photo_with_a_date_no_pc_has_is_still_filed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("backup");
        // Microseconds where milliseconds belong.
        let date = 1_710_504_000_000_000;
        let pending =
            Pending { id: "1".into(), name: "IMG_1.jpg".into(), size: 5, date, edited: None, live: false };
        let staged = dir.path().join("IMG_1.jpg");
        std::fs::write(&staged, b"first").unwrap();
        assert_eq!(place(&staged, &folder, &pending).unwrap(), 5);
        let (year, month) = year_month(date);
        let filed = folder.join(format!("{year:04}")).join(format!("{month:02}")).join("IMG_1.jpg");
        assert_eq!(std::fs::read(filed).unwrap(), b"first");
    }

    #[test]
    fn files_are_filed_by_month_and_never_overwrite_another() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("backup");
        let staging = dir.path().join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        // 2024-03-15 12:00 UTC: March in every time zone.
        let date = 1_710_504_000_000;
        let pending =
            Pending { id: "1".into(), name: "IMG_1.jpg".into(), size: 5, date, edited: None, live: false };

        let staged = staging.join("IMG_1.jpg");
        std::fs::write(&staged, b"first").unwrap();
        assert_eq!(place(&staged, &folder, &pending).unwrap(), 5);
        let filed = folder.join("2024").join("03").join("IMG_1.jpg");
        assert_eq!(std::fs::read(&filed).unwrap(), b"first");
        assert!(!staged.exists());
        let modified = std::fs::metadata(&filed).unwrap().modified().unwrap();
        assert_eq!(modified.duration_since(UNIX_EPOCH).unwrap().as_millis() as i64, date);

        // The same file again (the backup's list was lost): kept once.
        std::fs::write(&staged, b"first").unwrap();
        place(&staged, &folder, &pending).unwrap();
        assert_eq!(std::fs::read_dir(folder.join("2024").join("03")).unwrap().count(), 1);

        // Same name and size, other bytes: another photo, kept too.
        std::fs::write(&staged, b"fiRst").unwrap();
        place(&staged, &folder, &pending).unwrap();
        assert_eq!(std::fs::read(folder.join("2024").join("03").join("IMG_1 (2).jpg")).unwrap(), b"fiRst");
        std::fs::remove_file(folder.join("2024").join("03").join("IMG_1 (2).jpg")).unwrap();

        // A different file with that name: both kept.
        let other =
            Pending { id: "2".into(), name: "IMG_1.jpg".into(), size: 6, date, edited: None, live: false };
        std::fs::write(&staged, b"second").unwrap();
        place(&staged, &folder, &other).unwrap();
        assert_eq!(std::fs::read(folder.join("2024").join("03").join("IMG_1 (2).jpg")).unwrap(), b"second");

        // The phone's list gave another size (edited since it was indexed):
        // what the finished transfer brought is kept, at its own size.
        let stale =
            Pending { id: "3".into(), name: "IMG_3.jpg".into(), size: 100, date, edited: None, live: false };
        let edited = staging.join("IMG_3.jpg");
        std::fs::write(&edited, b"edited").unwrap();
        assert_eq!(place(&edited, &folder, &stale).unwrap(), 6);
        assert_eq!(std::fs::read(folder.join("2024").join("03").join("IMG_3.jpg")).unwrap(), b"edited");
        assert!(!edited.exists());
    }

    /// As a virus scanner or a cloud folder's sync does.
    #[cfg(windows)]
    #[test]
    fn a_photo_another_program_is_reading_counts_as_backed_up() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("backup");
        let staged = dir.path().join("IMG_1.jpg");
        std::fs::write(&staged, b"first").unwrap();
        // FILE_SHARE_READ and FILE_SHARE_DELETE: it can be moved, not written to.
        let reader = std::fs::OpenOptions::new().read(true).share_mode(1 | 4).open(&staged).unwrap();
        let pending = Pending {
            id: "1".into(),
            name: "IMG_1.jpg".into(),
            size: 5,
            date: 1_710_504_000_000,
            edited: None,
            live: false,
        };
        assert_eq!(place(&staged, &folder, &pending).unwrap(), 5);
        let filed = folder.join("2024").join("03").join("IMG_1.jpg");
        assert!(std::fs::OpenOptions::new().write(true).open(&filed).is_err(), "it's still being read");
        assert_eq!(std::fs::read(&filed).unwrap(), b"first");
        drop(reader);
    }

    #[test]
    fn only_a_drive_that_cannot_flush_is_taken_at_its_word() {
        use std::io::{Error, ErrorKind};
        assert!(cant_flush(&Error::from(ErrorKind::Unsupported)));
        assert!(cant_flush(&Error::from_raw_os_error(if cfg!(windows) { 50 } else { 25 })));
        assert!(!cant_flush(&Error::from(ErrorKind::StorageFull)));
        // ERROR_WRITE_FAULT, EIO.
        assert!(!cant_flush(&Error::from_raw_os_error(if cfg!(windows) { 29 } else { 5 })));
    }

    #[test]
    fn concurrent_saves_keep_the_latest_backup() {
        let dir = tempfile::tempdir().unwrap();
        let device = DeviceId([7; 32]);
        let shared = Mutex::new(State { loaded: true, ..State::default() });
        let turn = Mutex::new(());
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..8 {
                        shared.lock().unwrap().devices.entry(device).or_default().full_scan_ms += 1;
                        let turn = turn.lock().unwrap();
                        save_current(&turn, &shared, device, |b| write_settings(dir.path(), device, b))
                            .unwrap();
                    }
                });
            }
        });
        assert_eq!(load_from(dir.path()).0[&device].full_scan_ms, 32);
    }

    #[test]
    fn saved_state_round_trips_and_skips_strange_files() {
        let dir = tempfile::tempdir().unwrap();
        let device = DeviceId([7; 32]);
        let mut backup = DeviceBackup { enabled: true, videos: true, full_scan_ms: 42, ..Default::default() };
        let done = Done { size: 1_234, listed: Some((5, "a.jpg".into())), edited: None, live: false };
        append_done(dir.path(), device, "media:1", &done).unwrap();
        backup.done.insert("media:1".into(), done);
        backup.pending.insert(
            "t1".into(),
            Pending {
                id: "media:2".into(),
                name: "a.jpg".into(),
                size: 9,
                date: 5,
                edited: None,
                live: false,
            },
        );
        save_to(dir.path(), device, &backup).unwrap();
        std::fs::write(dir.path().join("not-a-device.json"), b"{}").unwrap();
        std::fs::write(dir.path().join("notes.txt"), b"x").unwrap();
        let loaded = load_from(dir.path()).0;
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded.get(&device), Some(&backup));
        assert!(!dir.path().join(format!("{device}.json.tmp")).exists());
    }
}
