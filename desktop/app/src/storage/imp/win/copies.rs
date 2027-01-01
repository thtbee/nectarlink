// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What happens to downloaded files when the phone's folder goes: the phone is turned off here or
//! unpaired, or NectarLink is uninstalled.
//!
//! They become normal files and stay. `CfUnregisterSyncRoot` is documented to do that with
//! every file that's all here, and to delete the others. The page of the call the app uses
//! (`StorageProviderSyncRootManager.Unregister`) doesn't say, so each file is made a normal one
//! first, and what's removed afterwards is only what has no data here.
//!
//! Which version of the phone's each was is noted, and whether the user keeps it here. When the
//! same phone's folder is back, a file that's still the same is the phone's copy again, before
//! anything is sent or asked ([`take_all_back`]). So a file the phone no longer has isn't sent
//! there: only what was changed or made here is.

use serde::{Deserialize, Serialize};

use super::names::{file_for, read_json, write_json};
use super::*;
use windows::Win32::Storage::CloudFilters::{
    CF_PIN_STATE_PINNED, CF_UPDATE_FLAG_DISABLE_ON_DEMAND_POPULATION,
};

const COPIES: &str = "copies";

/// A copy of the phone's file, as it was when it became a normal one.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Downloaded {
    /// `None` for one that couldn't be looked at, being open in a program.
    id: Option<u64>,
    size: u64,
    written: u64,
    /// The phone's version it shows: size and date.
    version: (u64, i64),
    /// "Always keep on this device".
    kept: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Copies {
    /// By their place on the phone.
    files: std::collections::BTreeMap<String, Downloaded>,
    /// Folders the user keeps here.
    kept_folders: std::collections::BTreeSet<String>,
    /// Folders the phone had. Made here, they'd be made there too.
    #[serde(default)]
    folders: std::collections::BTreeSet<String>,
}

impl Copies {
    pub(super) fn load(device: DeviceId) -> Self {
        file_for(COPIES, device).map(|file| read_json(&file)).unwrap_or_default()
    }

    /// The copy at `rel`, if the normal file at `path` still is it.
    fn unchanged(&self, rel: &str, path: &Path, now: FileStamp) -> Option<Downloaded> {
        self.files.get(rel).filter(|copy| copy.is(path, now)).cloned()
    }
}

/// What the folder of a phone that goes had in it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct LetGo {
    /// Files that never reached the phone, or were changed since.
    pub(super) unsent: usize,
    /// Copies of the phone's, normal files now.
    pub(super) copies: usize,
    /// It couldn't be noted what they are, so some are still as they were.
    pub(super) stopped: bool,
}

/// Has a folder nobody opened count as read, with only what's here in it.
pub(super) fn dont_ask(path: &Path) {
    let Ok(handle) = open_placeholder(path, true) else { return };
    // SAFETY: handle is open with write access; nothing else is passed.
    let done = unsafe {
        CfUpdatePlaceholder(
            handle,
            None,
            None,
            0,
            None,
            CF_UPDATE_FLAG_DISABLE_ON_DEMAND_POPULATION,
            None,
            None,
        )
    };
    if let Err(error) = done {
        tracing::debug!(%error, "couldn't look into a folder nobody opened");
    }
    // SAFETY: handle came from CreateFileW.
    let _ = unsafe { CloseHandle(handle) };
}

/// Makes every downloaded file in the folder at `root_path` a normal one, and notes for `device`
/// what it was. Nothing may be connected to the folder any more.
///
/// It's noted first: a normal file nobody knows of would be sent to the phone later as a new one,
/// also if it was deleted there. So this stops where it can't be noted, unless the folder goes
/// `whatever` comes of it.
pub(super) fn let_go(device: Option<DeviceId>, root_path: &Path, whatever: bool) -> LetGo {
    let _sees = SeesPlaceholders::here();
    let file = device.and_then(|device| file_for(COPIES, device));
    // What an earlier time left and isn't the phone's copy again yet.
    let found = file.as_deref().map(read_json).unwrap_or_default();
    // Written once before anything is touched: where that fails, all of it stays as it is.
    let mut letting =
        Letting { file, found, gone: LetGo::default(), whatever, ready: Vec::new(), unsaved: true };
    letting.make_normal();
    if letting.gone.stopped {
        return letting.gone;
    }
    letting.folder(root_path, "");
    letting.make_normal();
    letting.gone
}

struct Letting {
    file: Option<PathBuf>,
    found: Copies,
    gone: LetGo,
    whatever: bool,
    /// Those to make normal once they're noted: files with their size and date, and folders after
    /// what's in them.
    ready: Vec<(PathBuf, Option<(u64, u64)>)>,
    unsaved: bool,
}

/// A file's size and date, also of one a program lets nobody else open.
fn look_of(path: &Path) -> Option<(u64, u64)> {
    file_stamp(path).map(|stamp| (stamp.size, stamp.written)).or_else(|| {
        let data = std::fs::symlink_metadata(path).ok()?;
        Some((data.len(), std::os::windows::fs::MetadataExt::last_write_time(&data)))
    })
}

impl Letting {
    /// Writes down what was found since the last time, and then makes those files normal ones.
    fn make_normal(&mut self) {
        if self.gone.stopped {
            return;
        }
        if std::mem::take(&mut self.unsaved)
            && let Some(file) = &self.file
            && let Err(error) = write_json(file, &self.found)
        {
            tracing::warn!(%error, "can't note which files left here are the phone's");
            if !self.whatever {
                self.gone.stopped = true;
                return;
            }
        }
        for (path, before) in std::mem::take(&mut self.ready) {
            if let Err(error) = revert_placeholder(&path, before.is_none()) {
                // Windows gets to it when the folder is unregistered.
                tracing::warn!(%error, "couldn't make a downloaded file or its folder a normal one");
            }
            if before.is_none() {
                continue;
            }
            // Changed since, it isn't what was noted.
            if look_of(&path) == before {
                self.gone.copies += 1;
            } else {
                told("changed since it was noted", &path.to_string_lossy());
                self.gone.unsent += 1;
            }
        }
    }

    fn folder(&mut self, path: &Path, rel: &str) {
        if space::pin_at(path) == space::Pin::Keep {
            self.found.kept_folders.insert(rel.to_owned());
            self.unsaved = true;
        }
        // One nobody opened: Windows would delete it with what a program put there since, and
        // nobody answers for the phone now.
        if never_opened(path) {
            dont_ask(path);
        }
        if !listed_here(path) {
            return;
        }
        for child in std::fs::read_dir(path).into_iter().flatten().flatten() {
            if self.gone.stopped {
                return;
            }
            let (path, name) = (child.path(), child.file_name().to_string_lossy().into_owned());
            let rel = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if child.file_type().is_ok_and(|kind| kind.is_dir()) {
                if local_state(&path) == LocalState::Mirror {
                    self.found.folders.insert(rel.clone());
                    self.unsaved = true;
                }
                self.folder(&path, &rel);
                if placeholder_state(&path).is_some_and(is_placeholder) {
                    self.ready.push((path, None));
                }
            } else {
                self.file(path, rel);
            }
            if self.ready.len() >= 500 {
                self.make_normal();
            }
        }
    }

    fn file(&mut self, path: PathBuf, rel: String) {
        // Before anything else: a change that's saved from here on doesn't pass for the phone's.
        let (id, before) = (file_id(&path), look_of(&path));
        if local_state(&path) != LocalState::Mirror {
            // One left from an earlier time is no news.
            let known = file_stamp(&path).is_some_and(|now| self.found.unchanged(&rel, &path, now).is_some());
            if !known {
                told("never sent", &rel);
                self.gone.unsent += 1;
            }
            return;
        }
        let Some((size, written)) = before.filter(|_| file_data_at(&path) == FileData::Here) else { return };
        let shown = PhoneVersion { size, modified: filetime_ticks_to_unix_ms(written as i64) };
        let version = shown_version(&path, shown).unwrap_or(shown);
        let kept = space::pin_at(&path) == space::Pin::Keep;
        let version = (version.size, version.modified);
        self.found.files.insert(rel, Downloaded { id, size, written, version, kept });
        self.unsaved = true;
        self.ready.push((path, Some((size, written))));
    }
}

/// Makes what [`let_go`] left in `root`'s folder the phone's copies again, in the same way and
/// before anything is sent. The phone isn't asked: a file it doesn't list any more stays here as
/// it is ([`names::LEFT`]), and one that was changed here is sent as made from the version it was.
pub(super) fn take_all_back(root: &ActiveRoot) {
    let copies = std::mem::take(&mut *lock(&root.copies));
    if copies.files.is_empty() && copies.folders.is_empty() && copies.kept_folders.is_empty() {
        return;
    }
    // The outer ones first.
    for rel in &copies.folders {
        let path = local_path(&root.root_path, rel);
        if path.is_dir() && local_state(&path) == LocalState::NeedsUpload {
            mark_path_in_sync(&path, None);
        }
    }
    root.folders_back.store(copies.folders.len(), Ordering::Relaxed);
    let mut left = HashSet::new();
    let mut rest = Copies::default();
    for (rel, copy) in copies.files {
        let path = local_path(&root.root_path, &rel);
        match copy.take_back(root, &rel, &path) {
            Taken::Back => {
                left.insert(rel);
            }
            Taken::Changed => {}
            Taken::NotNow => {
                rest.files.insert(rel, copy);
            }
        }
    }
    // Noted before the notes go: until the phone lists them, they aren't missing there.
    lock(&root.unlisted).extend(left.iter().cloned());
    lock(&root.left).add(left);
    for rel in &copies.kept_folders {
        let path = local_path(&root.root_path, rel);
        if placeholder_state(&path).is_some_and(is_placeholder) || rel.is_empty() {
            space::set_pin(&path, CF_PIN_STATE_PINNED);
        }
    }
    *lock(&root.copies) = rest;
    save(root);
}

/// Writes down what isn't the phone's copy again yet.
fn save(root: &ActiveRoot) {
    let Some(file) = file_for(COPIES, root.device) else { return };
    let copies = lock(&root.copies);
    let written =
        if copies.files.is_empty() { std::fs::remove_file(&file) } else { write_json(&file, &*copies) };
    if let Err(error) =
        written.or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
    {
        tracing::warn!(%error, "can't note which files left here are the phone's");
    }
}

enum Taken {
    Back,
    /// It isn't the same file any more.
    Changed,
    /// A program has it open.
    NotNow,
}

impl Downloaded {
    fn take_back(&self, root: &ActiveRoot, rel: &str, path: &Path) -> Taken {
        let version = PhoneVersion { size: self.version.0, modified: self.version.1 };
        let Some(now) = file_stamp(path) else {
            return if path.exists() { Taken::NotNow } else { Taken::Changed };
        };
        match placeholder_state(path) {
            // It never became a normal one.
            Some(state) if is_placeholder(state) && local_state(path) == LocalState::Mirror => {
                return Taken::Back;
            }
            Some(state) if !is_placeholder(state) && state != CF_PLACEHOLDER_STATE_INVALID => {}
            _ => return Taken::Changed,
        }
        // Changed here or not, it's made from this version.
        lock(&root.known).note(rel, version);
        if !self.is(path, now) {
            return Taken::Changed;
        }
        match mark_sent(path, now, Some(version)) {
            Marked::Yes => {}
            Marked::ChangedSince => return Taken::Changed,
            Marked::InUse | Marked::No => return Taken::NotNow,
        }
        if self.kept {
            space::set_pin(path, CF_PIN_STATE_PINNED);
        }
        Taken::Back
    }

    fn is(&self, path: &Path, now: FileStamp) -> bool {
        let same_file = self.id.is_none() || file_id(path) == self.id;
        same_file && self.size == now.size && self.written == now.written
    }
}

/// Tries once more to make the normal file at `rel` the phone's copy, if [`let_go`] left it: such
/// a file isn't sent. `None` for any other, and for one that was changed since.
pub(super) fn take_back(root: &ActiveRoot, rel: &str, path: &Path) -> Option<Sent> {
    let copy = lock(&root.copies).files.get(rel).cloned()?;
    let sent = match copy.take_back(root, rel, path) {
        Taken::NotNow => return Some(Sent::Busy),
        Taken::Back => {
            lock(&root.left).add(HashSet::from([rel.to_owned()]));
            Some(Sent::Done)
        }
        Taken::Changed => None,
    };
    lock(&root.copies).files.remove(rel);
    save(root);
    sent
}

/// What's at `rel` and in it was deleted or moved away here. Put back later, it's a new file.
pub(super) fn forget(root: &ActiveRoot, rel: &str) {
    lock(&root.left).forget(|name| is_within(name, rel));
    lock(&root.unlisted).retain(|name| !is_within(name, rel));
    let any = {
        let mut copies = lock(&root.copies);
        let before = copies.files.len();
        copies.files.retain(|name, _| !is_within(name, rel));
        copies.files.len() != before
    };
    if any {
        save(root);
    }
}

/// Keeps a copy of a downloaded file outside the phone's folder, as a normal file: the phone has
/// another file by its name now, and this may be the last. Where it is, or `None` if the same was
/// there before. Like files that are kept here, it leaves room on the drive.
pub(super) fn set_aside(root: &ActiveRoot, rel: &str, path: &Path) -> std::io::Result<Option<PathBuf>> {
    let folder = root.root_path.file_name().unwrap_or_default().to_string_lossy();
    let base = format!("{folder} (earlier files)");
    // A phone can be called that.
    if owners::Owners::load().has(&base) {
        return Err(std::io::Error::other("its place is a phone's folder"));
    }
    let to = local_path(&root.root_path.with_file_name(base), rel);
    let into = to.parent().unwrap_or(&to);
    if is_beside(&to, path)? {
        return Ok(None);
    }
    let _turn = space::DOWNLOADS.blocking_lock();
    if !space::room_for_copy(&root.root_path, std::fs::metadata(path)?.len()) {
        return Err(std::io::ErrorKind::StorageFull.into());
    }
    std::fs::create_dir_all(into)?;
    let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let part = into.join(format!(".nectarlink-{:016x}.part", rand_part()));
    let copied = std::fs::copy(path, &part).and_then(|_| {
        let modified = std::fs::metadata(path)?.modified()?;
        let file = std::fs::File::options().write(true).open(&part)?;
        file.set_modified(modified)?;
        file.sync_all()?;
        drop(file);
        // Under a free name.
        nectarlink_core::save_received(into, &name, &part)
    });
    if copied.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    copied.map(Some)
}

/// Whether what's in the file at `path` is at `to` already, or beside it under a name with a number.
fn is_beside(to: &Path, path: &Path) -> std::io::Result<bool> {
    let size = std::fs::metadata(path)?.len();
    let stem = to.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let Some(into) = to.parent() else { return Ok(false) };
    for child in std::fs::read_dir(into).into_iter().flatten().flatten() {
        let named = child.file_name().to_string_lossy().to_lowercase().starts_with(&stem);
        let alike = named && child.metadata().is_ok_and(|data| data.is_file() && data.len() == size);
        if alike && same_bytes(&child.path(), path)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn same_bytes(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::io::Read as _;
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (mut in_a, mut in_b) = (Vec::new(), Vec::new());
    loop {
        const PART: u64 = 1 << 20;
        in_a.clear();
        in_b.clear();
        (&mut a).take(PART).read_to_end(&mut in_a)?;
        (&mut b).take(PART).read_to_end(&mut in_b)?;
        if in_a != in_b {
            return Ok(false);
        }
        if in_a.is_empty() {
            return Ok(true);
        }
    }
}

/// So that two at once don't share a file.
fn rand_part() -> u64 {
    use std::sync::atomic::AtomicU64;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    (u64::from(std::process::id()) << 32) | NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_normal_file_is_the_phones_copy_only_while_its_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jpg");
        std::fs::write(&path, b"photo").unwrap();
        let stamp = file_stamp(&path).unwrap();
        let mut copies = Copies::default();
        let copy = Downloaded {
            id: file_id(&path),
            size: stamp.size,
            written: stamp.written,
            version: (5, 1000),
            kept: true,
        };
        copies.files.insert("DCIM/a.jpg".into(), copy);
        let copies: Copies = serde_json::from_slice(&serde_json::to_vec(&copies).unwrap()).unwrap();

        assert!(copies.unchanged("DCIM/a.jpg", &path, stamp).is_some_and(|copy| copy.kept));
        assert!(copies.unchanged("DCIM/b.jpg", &path, stamp).is_none());

        // Moved with its folder it's still that file; another one in its place isn't.
        let moved = dir.path().join("moved.jpg");
        std::fs::rename(&path, &moved).unwrap();
        assert!(copies.unchanged("DCIM/a.jpg", &moved, file_stamp(&moved).unwrap()).is_some());
        std::fs::write(&path, b"other").unwrap();
        assert!(copies.unchanged("DCIM/a.jpg", &path, file_stamp(&path).unwrap()).is_none());
        std::fs::write(&moved, b"edited here").unwrap();
        assert!(copies.unchanged("DCIM/a.jpg", &moved, file_stamp(&moved).unwrap()).is_none());
    }

    #[test]
    fn whats_kept_outside_is_there_once() {
        let dir = tempfile::tempdir().unwrap();
        let (path, into) = (dir.path().join("a.jpg"), dir.path().join("earlier"));
        std::fs::write(&path, b"photo").unwrap();
        let to = into.join("a.jpg");
        assert!(!is_beside(&to, &path).unwrap(), "no folder yet");
        std::fs::create_dir(&into).unwrap();
        std::fs::write(&to, b"other").unwrap();
        assert!(!is_beside(&to, &path).unwrap(), "as long, and another");
        std::fs::write(into.join("a (1).jpg"), b"photo").unwrap();
        assert!(is_beside(&to, &path).unwrap());
    }
}
