// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What happens to downloaded files when the phone's folder goes: the phone is turned off here or
//! unpaired, it gets another name, or NectarLink is uninstalled.
//!
//! They become normal files and stay. `CfUnregisterSyncRoot` is documented to do that with
//! every file that's all here, and to delete the others. The page of the call the app uses
//! (`StorageProviderSyncRootManager.Unregister`) doesn't say, so each file is made a normal one
//! first, and what's removed afterwards is only what has no data here.
//!
//! Which version of the phone's each was is noted, and whether the user keeps it here. When the
//! phone's folder is back, a file that's still the same is the phone's copy again, without being
//! read or sent, and still kept.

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
}

impl Copies {
    pub(super) fn load(device: DeviceId) -> Self {
        file_for(COPIES, device).map(|file| read_json(&file)).unwrap_or_default()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.files.is_empty() && self.kept_folders.is_empty()
    }

    /// Whether there's a copy at `rel` or in it.
    pub(super) fn any_in(&self, rel: &str) -> bool {
        self.files
            .range(rel.to_owned()..)
            .take_while(|(at, _)| at.starts_with(rel))
            .any(|(at, _)| is_within(at, rel))
    }

    pub(super) fn keeps_folder(&self, rel: &str) -> bool {
        self.kept_folders.contains(rel)
    }

    /// The copy at `rel`, if the normal file at `path` still is it.
    fn unchanged(&self, rel: &str, path: &Path, now: FileStamp) -> Option<Downloaded> {
        let copy = self.files.get(rel)?;
        let same = copy.size == now.size && copy.written == now.written && file_id(path) == Some(copy.id);
        same.then(|| copy.clone())
    }
}

/// What the folder of a phone that goes had in it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct LetGo {
    /// Files that never reached the phone.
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
    fn walk(path: &Path, rel: &str, found: &mut Copies, gone: &mut LetGo) {
        if space::pin_at(path) == space::Pin::Keep {
            found.kept_folders.insert(rel.to_owned());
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
            let Ok(data) = child.metadata() else { continue };
            if data.is_dir() {
                walk(&path, &rel, found, gone);
                continue;
            }
            if local_state(&path) != LocalState::Mirror {
                gone.unsent += 1;
                continue;
            }
            if file_data_at(&path) != FileData::Here {
                continue;
            }
            let version = shown_version(&path, version_here(&data));
            let kept = space::pin_at(&path) == space::Pin::Keep;
            gone.copies += 1;
            if let Err(error) = revert_placeholder(&path, false) {
                // Windows gets to it when the folder is unregistered.
                tracing::warn!(%error, "couldn't make a downloaded file a normal one");
            }
            if let (Some(version), Some(id), Some(stamp)) = (version, file_id(&path), file_stamp(&path)) {
                let (size, written) = (stamp.size, stamp.written);
                found.files.insert(
                    rel,
                    Downloaded { id, size, written, version: (version.size, version.modified), kept },
                );
            }
        }
    }
    let (mut found, mut gone) = (Copies::default(), LetGo::default());
    walk(root_path, "", &mut found, &mut gone);
    let Some(file) = device.and_then(|device| file_for(COPIES, device)) else { return gone };
    if found.files.is_empty() && found.kept_folders.is_empty() {
        return gone;
    }
    // Those of an earlier time that are still normal files.
    let before: Copies = read_json(&file);
    for (rel, copy) in before.files {
        found.files.entry(rel).or_insert(copy);
    }
    found.kept_folders.extend(before.kept_folders);
    if let Err(error) = write_json(&file, &found) {
        tracing::warn!(%error, "the phone's files left here are compared with the phone's when it's back");
    }
    gone
}

/// Makes the normal file at `path` the phone's copy again, if it's one that [`let_go`] left and
/// the phone still has a file there (`there`). One the phone has a newer version of shows that
/// after the folder is read again. `None` when it has to be sent or compared like any other: also
/// one that's gone from the phone, as this may be the last.
pub(super) fn take_back(
    root: &Arc<ActiveRoot>,
    rel: &str,
    path: &Path,
    before: FileStamp,
    there: Option<PhoneVersion>,
) -> Option<Sent> {
    let there = there?;
    if placeholder_state(path).is_none_or(is_placeholder) {
        return None;
    }
    let copy = lock(&root.copies).unchanged(rel, path, before)?;
    let version = PhoneVersion { size: copy.version.0, modified: copy.version.1 };
    if mark_sent(path, before, Some(version)) != Marked::Yes {
        return None;
    }
    lock(&root.known).note(rel, version);
    if copy.kept {
        space::set_pin(path, CF_PIN_STATE_PINNED);
    }
    if version != there {
        core_host::spawn(reread_changed(root.clone(), parent_of(rel).to_owned()));
    }
    Some(Sent::Done)
}

/// Moves what's left of a phone's folder to its new name. Whether it's there.
pub(super) fn move_folder(old: &Path, new: &Path) -> bool {
    if !old.exists() {
        return true;
    }
    // An empty one is in the way. One with something in it stays, and so does the old.
    let _ = std::fs::remove_dir(new);
    for _ in 0..20 {
        // The one who watched it may still have it open.
        match std::fs::rename(old, new) {
            Ok(()) => return true,
            Err(error) if new.exists() => {
                tracing::warn!(%error, "a phone's new name is taken; its downloaded files stay in the old folder");
                return false;
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    tracing::warn!("couldn't rename a phone's folder; its downloaded files stay in the old one");
    false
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
        assert!(copies.any_in("DCIM") && copies.any_in("DCIM/a.jpg"));
        assert!(!copies.any_in("DCI") && !copies.any_in("Download"));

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
    fn a_folder_moves_only_where_nothing_is() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("Pixel"), dir.path().join("Bee's Pixel"));
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("a.txt"), b"a").unwrap();
        std::fs::create_dir(&new).unwrap();
        assert!(move_folder(&old, &new), "an empty one makes way");
        assert_eq!(std::fs::read(new.join("a.txt")).unwrap(), b"a");
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("b.txt"), b"b").unwrap();
        assert!(!move_folder(&old, &new));
        assert!(old.join("b.txt").exists() && new.join("a.txt").exists());
    }
}
