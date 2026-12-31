// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What was written to a phone's file and couldn't reach the phone. It goes to
//! the folder for received files under its own name, and the user is told
//! where. What the app's end didn't leave time for waits in the staging folder
//! for the next start.

use std::os::unix::fs::MetadataExt;

use serde::{Deserialize, Serialize};

use super::*;
use crate::i18n::tr;

/// Where files are written before they go to the phone, in the data folder.
const STAGE_DIR: &str = "fuse-stage";
/// What an earlier run left there, one folder for each such run.
const LEFT_PREFIX: &str = "fuse-unsaved-";
/// Takes the files when the folder for received files can't: on the disk they
/// are on already, so moving them there needs no room.
const SPARE_DIR: &str = "Unsaved files";
/// What was put away while the app was quitting, when a notification may go
/// with it: told again at the next start.
const TOLD_AT_QUIT: &str = "fuse-kept.json";
/// A copy on its way to another disk, hidden until it's whole.
const PART_PREFIX: &str = ".nectarlink-unsaved-";
/// Files put away this soon after one another share a notification.
const TOLD_TOGETHER: Duration = Duration::from_secs(60);

pub(super) fn stage_dir() -> PathBuf {
    core_host::host().data_dir.join(STAGE_DIR)
}

/// A file that was put away on this PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Kept {
    /// The phone's name, empty when it isn't known.
    pub(super) phone: String,
    pub(super) name: String,
    pub(super) at: PathBuf,
}

/// The folders to put such files in, best first.
fn places() -> Vec<PathBuf> {
    let received = core_host::downloads_dir();
    let mut places = Vec::new();
    // Not back into a phone's folder: this may be the thread that answers for it.
    if !in_a_phones_folder(&received) && !usual_base().is_some_and(|base| received.starts_with(base)) {
        places.push(received);
    }
    places.extend(core_host::try_data_dir().map(|dir| dir.join(SPARE_DIR)));
    places
}

/// Puts the files in `spools` that the phone doesn't have in the folder for
/// received files, and says so.
pub(super) fn keep_here(spools: Vec<Spool>) {
    let places = if core_host::try_host().is_some() { places() } else { Vec::new() };
    let kept: Vec<Kept> = spools.into_iter().filter_map(|spool| put_away(spool, &places)).collect();
    if SHUTTING_DOWN.load(Ordering::Acquire) {
        note_for_next_start(&kept);
    }
    tell(&kept);
}

/// Moves one file to the first of `places` that takes it. If none does, it stays
/// in the staging folder, where the next start finds it.
pub(super) fn put_away(spool: Spool, places: &[PathBuf]) -> Option<Kept> {
    let noted = spool.noted()?.clone();
    match move_to(&spool.path, &noted.name(), places) {
        Ok(at) => {
            let name = noted.name();
            spool.moved_away();
            Some(Kept { phone: noted.phone, name, at })
        }
        Err(error) => {
            tracing::error!(%error, "a file that couldn't reach the phone waits for the next start");
            None
        }
    }
}

fn move_to(from: &Path, name: &str, places: &[PathBuf]) -> std::io::Result<PathBuf> {
    let mut failed = std::io::Error::from(std::io::ErrorKind::NotFound);
    for place in places {
        match move_into(place, name, from) {
            Ok(at) => return Ok(at),
            Err(error) => {
                tracing::warn!(%error, "a folder can't take a file that couldn't reach the phone");
                failed = error;
            }
        }
    }
    Err(failed)
}

/// Moves `from` into `dir` under a free name. To another disk it's copied under
/// a hidden name first: if the app ends meanwhile, no half file is left there
/// that looks whole, and `from` is still where it was.
fn move_into(dir: &Path, name: &str, from: &Path) -> std::io::Result<PathBuf> {
    static PART: AtomicU64 = AtomicU64::new(1);
    fs::create_dir_all(dir)?;
    if fs::metadata(dir)?.dev() == fs::metadata(from)?.dev() {
        return nectarlink_core::save_received(dir, name, from);
    }
    let part = dir.join(format!(
        "{PART_PREFIX}{}-{}.part",
        std::process::id(),
        PART.fetch_add(1, Ordering::Relaxed)
    ));
    let moved = fs::copy(from, &part)
        .and_then(|_| fs::File::open(&part)?.sync_all())
        .and_then(|()| nectarlink_core::save_received(dir, name, &part));
    match &moved {
        Ok(_) => {
            let _ = fs::remove_file(from);
        }
        Err(_) => {
            let _ = fs::remove_file(&part);
        }
    }
    moved
}

/// Sets aside what an earlier run left in the staging folder, before this run
/// uses it. Returns every folder of such files.
pub(super) fn set_aside(data_dir: &Path) -> Vec<PathBuf> {
    let stage = data_dir.join(STAGE_DIR);
    let left_something = fs::read_dir(&stage).is_ok_and(|mut files| files.next().is_some());
    if left_something {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        // If this fails they stay: new files get names of their own beside them.
        if let Err(error) = fs::rename(&stage, data_dir.join(format!("{LEFT_PREFIX}{now}"))) {
            tracing::warn!(%error, "can't set aside the files an earlier run left");
        }
    }
    let mut left: Vec<PathBuf> = fs::read_dir(data_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(LEFT_PREFIX))
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect();
    left.sort();
    left
}

/// Puts what earlier runs left in `folders` away, and says so.
pub(super) fn bring_back(folders: &[PathBuf]) {
    let places = places();
    if let Some(received) = places.first() {
        clear_parts(received);
    }
    let mut kept = told_at_quit();
    kept.extend(folders.iter().flat_map(|folder| bring_back_from(folder, &places)));
    tell(&kept);
}

/// Moves the files in `folder` that the phone doesn't have to `places`. What
/// can't be moved stays for the next start.
pub(super) fn bring_back_from(folder: &Path, places: &[PathBuf]) -> Vec<Kept> {
    let mut kept = Vec::new();
    let files: Vec<PathBuf> =
        fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
    for path in files.iter().filter(|path| path.extension().is_some_and(|ext| ext == SPOOL_EXT)) {
        let Some(meta) = fs::symlink_metadata(path).ok().filter(fs::Metadata::is_file) else { continue };
        let noted = Noted::read(path);
        // The phone has it, or there's nothing in it. One with neither mark is
        // from a version that made none: nobody knows, so it's kept.
        let nothing_new = noted.is_none() && beside(path, SAVED_EXT).exists();
        if nothing_new || meta.len() == 0 {
            remove_spool(path);
            continue;
        }
        let noted = noted.unwrap_or_default();
        let name = match noted.name() {
            name if name.is_empty() => tr!("Storage", "Unsaved file"),
            name => name,
        };
        match move_to(path, &name, places) {
            Ok(at) => {
                remove_spool(path);
                kept.push(Kept { phone: noted.phone, name, at });
            }
            Err(error) => tracing::error!(%error, "a file an earlier run left stays where it is"),
        }
    }
    // Marks whose file is gone. The folder goes only once it's empty.
    for path in files.iter().filter(|path| path.extension().is_some_and(|ext| ext != SPOOL_EXT)) {
        if !path.with_extension(SPOOL_EXT).exists() {
            let _ = fs::remove_file(path);
        }
    }
    let _ = fs::remove_dir(folder);
    kept
}

/// Removes copies an earlier run didn't finish: what they were copied from is
/// still in its staging folder.
fn clear_parts(dir: &Path) {
    let ours = format!("{PART_PREFIX}{}-", std::process::id());
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(PART_PREFIX) && name.ends_with(".part") && !name.starts_with(&ours) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn note_for_next_start(kept: &[Kept]) {
    static WRITING: Mutex<()> = Mutex::new(());
    let Some(file) = core_host::try_data_dir().map(|dir| dir.join(TOLD_AT_QUIT)) else { return };
    if kept.is_empty() {
        return;
    }
    // Phones end at the same time.
    let _one_at_a_time = lock(&WRITING);
    let mut all = read_notes(&file);
    all.extend_from_slice(kept);
    let written =
        serde_json::to_vec(&all).map_err(std::io::Error::from).and_then(|text| fs::write(&file, text));
    if let Err(error) = written {
        tracing::warn!(%error, "can't note the files kept here for the next start");
    }
}

fn read_notes(file: &Path) -> Vec<Kept> {
    fs::read(file).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

/// What the last run put away as it quit and is still there.
fn told_at_quit() -> Vec<Kept> {
    let Some(file) = core_host::try_data_dir().map(|dir| dir.join(TOLD_AT_QUIT)) else { return Vec::new() };
    let notes = read_notes(&file);
    let _ = fs::remove_file(&file);
    notes.into_iter().filter(|kept| kept.at.exists()).collect()
}

/// The files the notification on screen is about.
struct Told {
    phone: String,
    count: usize,
    last: Instant,
    key: String,
}

static TOLD: Mutex<Option<Told>> = Mutex::new(None);

/// How much of what a full phone refused is kept here, for one copy.
const MOST_REFUSED: u64 = 1 << 30;

/// What was kept of files a full phone refused, since when none came for a while.
#[derive(Clone, Copy)]
pub(super) struct Refused {
    last: Instant,
    bytes: u64,
}

/// Whether a file of `len` bytes that a full phone refused is kept on this PC. A program
/// that makes its file there has it nowhere else, and may not notice the error. A large
/// copy would fill this PC, so only its first files are.
pub(super) fn keeps_refused(device: DeviceId, len: u64) -> bool {
    static KEPT: Mutex<Option<HashMap<DeviceId, Refused>>> = Mutex::new(None);
    let mut kept = lock(&KEPT);
    let kept = kept.get_or_insert_with(HashMap::new);
    let (now, keeps) = keep_more(kept.get(&device).copied(), len, Instant::now());
    kept.insert(device, now);
    keeps
}

/// The new state after a refused file of `len` bytes `now`, and whether it's kept.
pub(super) fn keep_more(before: Option<Refused>, len: u64, now: Instant) -> (Refused, bool) {
    let before = before.filter(|r| now.saturating_duration_since(r.last) < TOLD_TOGETHER);
    let bytes = before.map_or(0, |r| r.bytes);
    let keeps = bytes.saturating_add(len) <= MOST_REFUSED;
    (Refused { last: now, bytes: if keeps { bytes + len } else { bytes } }, keeps)
}

/// Says that a phone is full, once for all the files of a copy.
pub(super) fn tell_full(link: &Link) {
    use crate::platform::toast;
    static LAST: Mutex<Option<HashMap<DeviceId, Instant>>> = Mutex::new(None);
    if core_host::try_host().is_none() {
        return;
    }
    let before = lock(&LAST).get_or_insert_with(HashMap::new).insert(link.device, Instant::now());
    if before.is_some_and(|at| at.elapsed() < TOLD_TOGETHER) {
        return;
    }
    // What a click opens.
    let folder = mounted_path_for(&link.device).or_else(phones_folder).unwrap_or_default();
    let phone = if link.phone.is_empty() { tr!("App", "your phone") } else { link.phone.clone() };
    toast::show(toast::Toast {
        device: crate::transfers::TOAST_GROUP.into(),
        key: folder.to_string_lossy().into_owned(),
        title: tr!("Storage", "There's no room left on %1", phone),
        body: tr!("Storage", "Some files weren't copied. Make room on the phone, then copy them again."),
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    });
}

/// One notification for the files of a phone, also for ones that follow soon.
fn tell(kept: &[Kept]) {
    let mut rest: Vec<&Kept> = kept.iter().collect();
    while let Some(first) = rest.first().copied() {
        let (same, others): (Vec<&Kept>, Vec<&Kept>) =
            rest.into_iter().partition(|kept| kept.phone == first.phone);
        rest = others;
        tell_one_phone(&same);
    }
}

fn tell_one_phone(kept: &[&Kept]) {
    use crate::platform::toast;
    let Some(last) = kept.last() else { return };
    if core_host::try_host().is_none() {
        return;
    }
    let mut told = lock(&TOLD);
    let before = told.take().filter(|t| t.phone == last.phone && t.last.elapsed() < TOLD_TOGETHER);
    let count = kept.len() + before.as_ref().map_or(0, |t| t.count);
    let folder = last.at.parent().unwrap_or(&last.at);
    let label = core_host::folder_label(folder);
    let phone = if last.phone.is_empty() { tr!("App", "your phone") } else { last.phone.clone() };
    // What a click opens: the file, or the folder when there are several.
    let (title, body, opens) = if count == 1 {
        (
            tr!("Storage", "%1 couldn't be saved on %2", last.name, phone),
            tr!("Storage", "What you wrote is in %1 on this PC.", label),
            last.at.as_path(),
        )
    } else {
        (
            tr!("Storage", "%1 files never reached %2", count, phone),
            tr!("Storage", "Still on this PC, in %1.", label),
            folder,
        )
    };
    let key = opens.to_string_lossy().into_owned();
    if let Some(before) = before.as_ref().filter(|t| t.key != key) {
        toast::remove(crate::transfers::TOAST_GROUP, &before.key);
    }
    toast::show(toast::Toast {
        device: crate::transfers::TOAST_GROUP.into(),
        key: key.clone(),
        title,
        body,
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: before.is_some(),
        progress: None,
        call: false,
        persistent: false,
    });
    *told = Some(Told { phone: last.phone.clone(), count, last: Instant::now(), key });
}
