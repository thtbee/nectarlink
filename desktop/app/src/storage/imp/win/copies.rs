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
    id: u64,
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
}

/// Has a folder nobody opened count as read, with only what's here in it.
fn dont_ask(path: &Path) {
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
pub(super) fn let_go(device: Option<DeviceId>, root_path: &Path) -> LetGo {
    let file = device.and_then(|device| file_for(COPIES, device));
    // What an earlier time left and isn't the phone's copy again yet.
    let found = file.as_deref().map(read_json).unwrap_or_default();
    let mut letting = Letting { file, found, gone: LetGo::default(), unsaved: 0 };
    letting.folder(root_path, "");
    if letting.unsaved > 0 {
        letting.save();
    }
    letting.gone
}

struct Letting {
    file: Option<PathBuf>,
    found: Copies,
    gone: LetGo,
    unsaved: usize,
}

impl Letting {
    fn save(&mut self) {
        self.unsaved = 0;
        let Some(file) = &self.file else { return };
        if let Err(error) = write_json(file, &self.found) {
            tracing::warn!(%error, "can't note which files left here are the phone's");
        }
    }

    fn folder(&mut self, path: &Path, rel: &str) {
        if space::pin_at(path) == space::Pin::Keep {
            self.found.kept_folders.insert(rel.to_owned());
            self.unsaved += 1;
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
            let (path, name) = (child.path(), child.file_name().to_string_lossy().into_owned());
            let rel = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if child.file_type().is_ok_and(|kind| kind.is_dir()) {
                if local_state(&path) == LocalState::Mirror {
                    self.found.folders.insert(rel.clone());
                    self.unsaved += 1;
                }
                self.folder(&path, &rel);
            } else {
                self.file(&path, rel);
            }
            // Cut off, the rest is noted at the next start, and nothing of this is lost.
            if self.unsaved >= 500 {
                self.save();
            }
        }
    }

    fn file(&mut self, path: &Path, rel: String) {
        // Before anything else: a change that's saved from here on doesn't pass for the phone's.
        let (Some(id), Some(before)) = (file_id(path), file_stamp(path)) else {
            self.gone.unsent += usize::from(local_state(path) != LocalState::Mirror);
            return;
        };
        if local_state(path) != LocalState::Mirror {
            // One left from an earlier time is no news.
            if self.found.unchanged(&rel, path, before).is_none() {
                self.gone.unsent += 1;
            }
            return;
        }
        if file_data_at(path) != FileData::Here {
            return;
        }
        let shown =
            PhoneVersion { size: before.size, modified: filetime_ticks_to_unix_ms(before.written as i64) };
        let version = shown_version(path, shown);
        let kept = space::pin_at(path) == space::Pin::Keep;
        if let Err(error) = revert_placeholder(path, false) {
            // Windows gets to it when the folder is unregistered.
            tracing::warn!(%error, "couldn't make a downloaded file a normal one");
        }
        if !file_stamp(path).is_some_and(|now| now.same_content(before)) {
            self.gone.unsent += 1;
            return;
        }
        self.gone.copies += 1;
        if let Some(version) = version {
            let (size, written, version) = (before.size, before.written, (version.size, version.modified));
            self.found.files.insert(rel, Downloaded { id, size, written, version, kept });
            self.unsaved += 1;
        }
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
            mark_path_in_sync(&path, true);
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
            Marked::No => return Taken::NotNow,
        }
        if self.kept {
            space::set_pin(path, CF_PIN_STATE_PINNED);
        }
        Taken::Back
    }

    fn is(&self, path: &Path, now: FileStamp) -> bool {
        self.size == now.size && self.written == now.written && file_id(path) == Some(self.id)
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
/// another file by its name now, and this may be the last. Whether it's there.
pub(super) fn set_aside(root: &ActiveRoot, rel: &str, path: &Path) -> std::io::Result<PathBuf> {
    let folder = root.root_path.file_name().unwrap_or_default().to_string_lossy();
    let base = root.root_path.with_file_name(format!("{folder} (earlier files)"));
    let to = local_path(&base, rel);
    let into = to.parent().unwrap_or(&base);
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
    copied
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
            id: file_id(&path).unwrap(),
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
}
