// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What files of the phone's take on this PC, and what the user wants of them (#1866).
//!
//! A file that was opened stays downloaded. "Free up space" in File Explorer or in Settings
//! drops its data here and leaves the placeholder; "Always keep on this device" downloads it.
//! Windows only notes which of the two was picked, as the file's pin state. Doing it is the
//! app's part.
//!
//! Nothing here deletes anything on the phone, and data goes only while the phone has the very
//! version that's here: a file deleted there while it was away may be the last copy.

use windows::Win32::Storage::{
    CloudFilters::{
        CF_PIN_STATE, CF_PIN_STATE_PINNED, CF_PIN_STATE_UNSPECIFIED, CF_SET_PIN_FLAG_NONE, CfSetPinState,
    },
    FileSystem::{FILE_ATTRIBUTE_PINNED, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_UNPINNED},
};

use super::*;

/// Explorer marks a folder's files one after the other.
const GATHER: Duration = Duration::from_millis(500);
/// When to look again at what couldn't be done, such as a file that's open.
const FIRST_AGAIN: Duration = Duration::from_secs(5 * 60);
const LAST_AGAIN: Duration = Duration::from_secs(60 * 60);
/// What a file that's kept here leaves free on the drive.
const ROOM_LEFT: u64 = 1 << 30;

/// What the user picked for a file or folder in File Explorer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pin {
    /// "Always keep on this device".
    Keep,
    /// "Free up space".
    Free,
    Unset,
}

pub(super) fn pin_in(attributes: u32) -> Pin {
    if attributes & FILE_ATTRIBUTE_UNPINNED.0 != 0 {
        Pin::Free
    } else if attributes & FILE_ATTRIBUTE_PINNED.0 != 0 {
        Pin::Keep
    } else {
        Pin::Unset
    }
}

pub(super) fn pin_at(path: &Path) -> Pin {
    find_attributes(path).map_or(Pin::Unset, |(attributes, _)| pin_in(attributes))
}

/// Sets what [`pin_at`] says, only for this file or folder.
pub(super) fn set_pin(path: &Path, pin: CF_PIN_STATE) {
    let wide = wide_path(path);
    // SAFETY: wide is null-terminated; the handle is closed below. Opened like this, a file
    // isn't downloaded and a folder isn't listed.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_READ_DATA.0 | FILE_WRITE_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    };
    let Ok(handle) = handle else { return };
    // SAFETY: handle is open with the access the call asks for.
    if let Err(error) = unsafe { CfSetPinState(handle, pin, CF_SET_PIN_FLAG_NONE, None) } {
        tracing::debug!(%error, "couldn't note whether a file is kept on this PC");
    }
    // SAFETY: handle came from CreateFileW.
    let _ = unsafe { CloseHandle(handle) };
}

/// Whether the file at `path` has none of its data here, or the folder there was never read.
fn nothing_here(path: &Path) -> bool {
    placeholder_state(path).is_some_and(|state| {
        is_placeholder(state)
            && (state.0 & CF_PLACEHOLDER_STATE_PARTIAL.0) != 0
            && (state.0 & CF_PLACEHOLDER_STATE_PARTIALLY_ON_DISK.0) == 0
    })
}

/// Whether what Windows reports about `path` leaves the app something to do ([`tend`]).
pub(super) fn asks_for_something(path: &Path) -> bool {
    match pin_at(path) {
        Pin::Free => true,
        Pin::Keep => match placeholder_state(path) {
            Some(state) => is_placeholder(state) && (state.0 & CF_PLACEHOLDER_STATE_PARTIAL.0) != 0,
            None => false,
        },
        Pin::Unset => false,
    }
}

/// Runs of [`tend`] for one phone.
#[derive(Debug)]
pub(super) struct Tending {
    running: bool,
    /// Something was picked meanwhile.
    again: bool,
    /// A later look is on its way.
    waiting: bool,
    delay: Duration,
}

impl Default for Tending {
    fn default() -> Self {
        Self { running: false, again: false, waiting: false, delay: FIRST_AGAIN }
    }
}

/// What follows a run.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next {
    Again,
    After(Duration),
    Nothing,
}

impl Tending {
    /// Whether to run now: false while a run is on, which then goes once more.
    pub(super) fn begin(&mut self) -> bool {
        self.again = self.running;
        !std::mem::replace(&mut self.running, true)
    }

    /// A run is over. `left`: something couldn't be done yet.
    pub(super) fn end(&mut self, left: bool) -> Next {
        if std::mem::take(&mut self.again) {
            return Next::Again;
        }
        self.running = false;
        if !left {
            self.delay = FIRST_AGAIN;
            return Next::Nothing;
        }
        if std::mem::replace(&mut self.waiting, true) {
            return Next::Nothing;
        }
        let delay = self.delay;
        self.delay = (delay * 2).min(LAST_AGAIN);
        Next::After(delay)
    }

    pub(super) fn waited(&mut self) {
        self.waiting = false;
    }

    #[cfg(test)]
    pub(super) fn is_running(&self) -> bool {
        self.running
    }
}

/// Does what was picked for the phone's files in File Explorer, in the background.
pub(super) fn tend(root: &Arc<ActiveRoot>) {
    if !lock(&root.tending).begin() {
        return;
    }
    let root = root.clone();
    core_host::spawn(async move {
        loop {
            tokio::time::sleep(GATHER).await;
            let left = tend_once(&root).await;
            if root.stop_watcher.load(Ordering::Relaxed) {
                return;
            }
            let next = lock(&root.tending).end(left);
            match next {
                Next::Again => {}
                Next::Nothing => return,
                Next::After(delay) => {
                    tend_later(root, delay);
                    return;
                }
            }
        }
    });
}

fn tend_later(root: Arc<ActiveRoot>, delay: Duration) {
    core_host::spawn(async move {
        tokio::time::sleep(delay).await;
        lock(&root.tending).waited();
        // A phone that's away brings this along when it's back ([`refresh_known_folders`]).
        if root.online.load(Ordering::Relaxed) && !root.stop_watcher.load(Ordering::Relaxed) {
            tend(&root);
        }
    });
}

/// Visits what's in the folders read before: its path, its place on the phone and its data.
fn look_through(root: &ActiveRoot, mut visit: impl FnMut(&Path, &str, &std::fs::Metadata)) {
    const MOST_FOLDERS: usize = 10_000;
    let mut folders = vec![String::new()];
    for _ in 0..MOST_FOLDERS {
        let Some(folder) = folders.pop() else { return };
        if root.stop_watcher.load(Ordering::Relaxed) {
            return;
        }
        let Ok(children) = std::fs::read_dir(local_path(&root.root_path, &folder)) else { continue };
        for child in children.flatten() {
            // From the folder's own listing: no file is opened for this.
            let Ok(data) = child.metadata() else { continue };
            let (path, name) = (child.path(), child.file_name().to_string_lossy().into_owned());
            let rel = if folder.is_empty() { name } else { format!("{folder}/{name}") };
            visit(&path, &rel, &data);
            // Only folders already read: looking into another fetches it.
            if data.is_dir() && fully_listed(&path) {
                folders.push(rel);
            }
        }
    }
}

fn attributes_of(data: &std::fs::Metadata) -> u32 {
    std::os::windows::fs::MetadataExt::file_attributes(data)
}

/// Whether a file is a whole copy of the phone's that takes space here.
fn is_copy(path: &Path, data: &std::fs::Metadata) -> bool {
    !data.is_dir()
        && data.len() > 0
        && attributes_of(data) & FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 == 0
        && local_state(path) == LocalState::Mirror
        && file_data_at(path) == FileData::Here
}

/// The phone's files that are downloaded here, but for those the user keeps here, and their size.
fn copies_in(root: &ActiveRoot) -> (Vec<String>, u64) {
    let (mut copies, mut bytes) = (Vec::new(), 0u64);
    look_through(root, |path, rel, data| {
        if pin_in(attributes_of(data)) != Pin::Keep && is_copy(path, data) {
            copies.push(rel.to_owned());
            bytes = bytes.saturating_add(data.len());
        }
    });
    (copies, bytes)
}

fn all_roots() -> Vec<Arc<ActiveRoot>> {
    active_roots().as_ref().map(|roots| roots.values().cloned().collect()).unwrap_or_default()
}

/// How many of the phones' files are downloaded here, and their size, for Settings.
pub fn copies_here() -> (usize, u64) {
    all_roots().iter().fold((0, 0), |(files, bytes), root| {
        let (copies, size) = copies_in(root);
        (files + copies.len(), bytes.saturating_add(size))
    })
}

/// Gives back what [`copies_here`] counts. Whether all of it could go. Not for a thread of the
/// core's.
pub fn free_copies() -> bool {
    let mut all = true;
    for root in all_roots() {
        let (copies, _) = copies_in(&root);
        all &= !core_host::host().runtime.block_on(free(&root, copies));
    }
    all
}

/// One run of [`tend`]. Whether something is left to do.
async fn tend_once(root: &Arc<ActiveRoot>) -> bool {
    let walk = root.clone();
    let picked = tokio::task::spawn_blocking(move || {
        let mut files = Vec::new();
        look_through(&walk, |path, rel, data| {
            if pin_in(attributes_of(data)) != Pin::Free {
                return;
            }
            // It's picked for once: opened again later, a file stays here like any other.
            if data.is_dir() || nothing_here(path) {
                set_pin(path, CF_PIN_STATE_UNSPECIFIED);
            } else {
                files.push(rel.to_owned());
            }
        });
        files
    });
    let left = free(root, picked.await.unwrap_or_default()).await;
    // Both, whatever the first came to.
    keep(root).await || left
}

/// Drops the data of `files` here, each only if the phone has the same version now. Whether some
/// are left as they are: in use, not sent yet, or not the phone's version.
async fn free(root: &Arc<ActiveRoot>, files: Vec<String>) -> bool {
    let mut by_folder: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for rel in files {
        by_folder.entry(parent_of(&rel).to_owned()).or_default().push(rel);
    }
    if by_folder.is_empty() {
        return false;
    }
    let Some(node) = core_host::node() else { return true };
    let mut left = false;
    for (folder, files) in by_folder {
        if !root.online.load(Ordering::Relaxed) || root.stop_watcher.load(Ordering::Relaxed) {
            return true;
        }
        let entries = match list_folder(&node, root.device, &folder).await {
            Ok(entries) => entries,
            Err(error) => {
                tracing::debug!(%error, "can't ask the phone for what would be freed here");
                left = true;
                continue;
            }
        };
        let there: HashMap<String, PhoneVersion> = entries
            .into_iter()
            .filter(|entry| !entry.is_dir)
            .map(|entry| (entry.name.clone(), PhoneVersion::listed(&entry)))
            .collect();
        let here = root.clone();
        let freed = tokio::task::spawn_blocking(move || {
            let mut other_version = false;
            let mut left = false;
            for rel in files {
                let name = rel.rsplit('/').next().unwrap_or(&rel);
                match free_file(&here, &rel, there.get(name).copied()) {
                    Freed::Yes => {}
                    Freed::NotNow => left = true,
                    Freed::OtherVersion => (left, other_version) = (true, true),
                }
            }
            (left, other_version)
        });
        let (some_left, other_version) = freed.await.unwrap_or((true, false));
        left |= some_left;
        if other_version {
            reread_changed(root.clone(), folder).await;
        }
    }
    left
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Freed {
    Yes,
    /// Something has it open, or it's still to be sent.
    NotNow,
    /// The phone has another, or none.
    OtherVersion,
}

/// Drops the data of one file, of which the phone has the version `there`. Windows drops all of
/// it or nothing, and only while nobody has it open.
fn free_file(root: &ActiveRoot, rel: &str, there: Option<PhoneVersion>) -> Freed {
    let path = local_path(&root.root_path, rel);
    let Ok(data) = std::fs::symlink_metadata(&path) else { return Freed::Yes };
    if is_removing(root, rel) || root.deletes.covers(rel) || local_state(&path) != LocalState::Mirror {
        return Freed::NotNow;
    }
    let Some(there) = there.filter(|there| shown_version(&path, version_here(&data)) == Some(*there)) else {
        return Freed::OtherVersion;
    };
    if show_version(&path, there, None).is_err() {
        return Freed::NotNow;
    }
    lock(&root.known).note(rel, there);
    set_pin(&path, CF_PIN_STATE_UNSPECIFIED);
    Freed::Yes
}

/// What's to be kept here and isn't yet.
#[derive(Default)]
struct ToKeep {
    /// Folders nobody read yet.
    unread: Vec<PathBuf>,
    /// Files with their size.
    files: Vec<(PathBuf, String, u64)>,
}

fn to_keep(root: &ActiveRoot) -> ToKeep {
    let mut found = ToKeep::default();
    look_through(root, |path, rel, data| {
        if pin_in(attributes_of(data)) != Pin::Keep || local_state(path) != LocalState::Mirror {
            return;
        }
        if data.is_dir() {
            if !fully_listed(path) {
                found.unread.push(path.to_owned());
            }
        } else if data.len() > 0 && file_data_at(path) == FileData::OnPhone {
            found.files.push((path.to_owned(), rel.to_owned(), data.len()));
        }
    });
    found
}

/// Downloads what the user keeps on this PC and isn't here. Whether some of it is left for later.
async fn keep(root: &Arc<ActiveRoot>) -> bool {
    loop {
        let walk = root.clone();
        let Ok(ToKeep { unread, files }) = tokio::task::spawn_blocking(move || to_keep(&walk)).await else {
            return true;
        };
        if unread.is_empty() && files.is_empty() {
            return false;
        }
        if !may_download(root) {
            return true;
        }
        if unread.is_empty() {
            return keep_files(root, files).await;
        }
        for folder in unread {
            if !may_download(root) {
                return true;
            }
            let read = tokio::task::spawn_blocking(move || {
                // Listing it has Windows ask for what's in it.
                let children = std::fs::read_dir(&folder)?;
                pin_new(children.flatten().map(|child| child.path()));
                std::io::Result::Ok(fully_listed(&folder))
            });
            // One that can't be read would be found again each time.
            if !matches!(read.await, Ok(Ok(true))) {
                return true;
            }
        }
    }
}

/// Has what's new in a folder that's kept here kept as well.
pub(super) fn pin_new(paths: impl Iterator<Item = PathBuf>) {
    for path in paths {
        if pin_at(&path) == Pin::Unset {
            set_pin(&path, CF_PIN_STATE_PINNED);
        }
    }
}

async fn keep_files(root: &Arc<ActiveRoot>, files: Vec<(PathBuf, String, u64)>) -> bool {
    let mut left = false;
    for (path, rel, size) in files {
        if !may_download(root) {
            return true;
        }
        if is_removing(root, &rel) || pin_at(&path) != Pin::Keep {
            continue;
        }
        let drive = root.root_path.clone();
        let downloaded = tokio::task::spawn_blocking(move || {
            if platform::free_space(&drive).is_some_and(|free| free < size.saturating_add(ROOM_LEFT)) {
                tracing::warn!("no room on this PC for a phone's file that's to be kept here");
                return false;
            }
            // Windows brings all of a file before it hands out any of it.
            let read = std::fs::File::open(&path)
                .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut [0u8; 1]));
            read.is_ok() && file_data_at(&path) == FileData::Here
        });
        left |= !downloaded.await.unwrap_or(false);
    }
    left
}

/// Whether files may be downloaded without the user opening them: not over the internet, which
/// can be the phone's mobile data.
pub(super) fn may_download(root: &ActiveRoot) -> bool {
    use nectarlink_core::ConnectionPath;
    if !root.online.load(Ordering::Relaxed) || root.stop_watcher.load(Ordering::Relaxed) {
        return false;
    }
    core_host::host().hub.read(|state| {
        let device = state.devices.iter().find(|device| device.id == root.device);
        // One that isn't listed is only a test's.
        device.is_none_or(|device| match &device.link {
            LinkState::Online { path, .. } => *path != ConnectionPath::Relay,
            _ => false,
        })
    })
}

/// Shows the phone's new `version` of a file that's kept on this PC. It's downloaded again right
/// after ([`tend`]). If the app ends in between, the file is on the phone, and it's downloaded
/// when it's opened.
pub(super) fn show_kept(path: &Path, version: PhoneVersion) -> Result<(), NotShown> {
    // Windows drops nothing of a file that's kept.
    set_pin(path, CF_PIN_STATE_UNSPECIFIED);
    let shown = show_version(path, version, None);
    set_pin(path, CF_PIN_STATE_PINNED);
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pick_in_explorer_is_read_from_the_attributes() {
        const ARCHIVE: u32 = 0x20;
        assert_eq!(pin_in(ARCHIVE), Pin::Unset);
        assert_eq!(pin_in(ARCHIVE | 0x0008_0000), Pin::Keep);
        assert_eq!(pin_in(ARCHIVE | 0x0010_0000), Pin::Free);
    }

    #[test]
    fn a_file_of_the_users_own_is_no_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("made here.txt");
        std::fs::write(&path, b"mine").unwrap();
        assert!(!is_copy(&path, &std::fs::symlink_metadata(&path).unwrap()));
        assert!(!nothing_here(&path) && !asks_for_something(&path));
    }

    #[test]
    fn what_couldnt_be_done_is_looked_at_again_less_and_less_often() {
        let mut tending = Tending::default();
        assert!(tending.begin());
        assert!(!tending.begin(), "one run at a time");
        assert_eq!(tending.end(true), Next::Again, "something was picked meanwhile");
        assert_eq!(tending.end(true), Next::After(FIRST_AGAIN));
        // Another pick, while the later look is on its way.
        assert!(tending.begin());
        assert_eq!(tending.end(true), Next::Nothing);
        tending.waited();
        assert!(tending.begin());
        assert_eq!(tending.end(true), Next::After(FIRST_AGAIN * 2));
        tending.waited();
        assert!(tending.begin());
        assert_eq!(tending.end(false), Next::Nothing);
        assert!(tending.begin());
        assert_eq!(tending.end(true), Next::After(FIRST_AGAIN), "all was done in between");
    }
}
