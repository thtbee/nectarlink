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
//! version that's here: a file deleted there while it was away may be the last copy. A kept file
//! that changes on the phone stays as it was until all of the new version is here ([`newer`]).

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
/// What files that are kept here leave free on the drive, of all phones together. It runs with
/// nobody watching, and Windows and other programs need room too.
const ROOM_LEFT_GB: u64 = 10;

/// One download at a time for all phones, so that each sees the room the last one left.
pub(super) static DOWNLOADS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// It was said that there's no room, and there hasn't been since.
static TOLD_NO_ROOM: AtomicBool = AtomicBool::new(false);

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

/// Whether there's a downloaded copy of the phone's at `path` or in it.
pub(super) fn has_copies(path: &Path) -> bool {
    let Ok(data) = std::fs::symlink_metadata(path) else { return false };
    if !data.is_dir() {
        return is_copy(path, &data);
    }
    // A folder nobody opened has none, and listing it would ask the phone.
    listed_here(path)
        && std::fs::read_dir(path).is_ok_and(|inside| inside.flatten().any(|child| has_copies(&child.path())))
}

/// The downloaded copies in the folder at `path`, by their place on the phone (`rel`: the folder's).
pub(super) fn copies_at(path: &Path, rel: &str) -> HashSet<String> {
    let mut found = HashSet::new();
    let mut folders = vec![(path.to_owned(), rel.to_owned())];
    while let Some((folder, rel)) = folders.pop() {
        if !listed_here(&folder) {
            continue;
        }
        for child in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let (path, rel) = (child.path(), format!("{rel}/{}", child.file_name().to_string_lossy()));
            if path.is_dir() {
                folders.push((path, rel));
            } else if has_copies(&path) {
                found.insert(rel);
            }
        }
    }
    found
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
        let mut same = Vec::new();
        for rel in files {
            let there = there.get(rel.rsplit('/').next().unwrap_or(&rel)).copied();
            if holds_the_same(root, &node, &rel, there).await {
                same.push((rel, there));
            } else {
                left = true;
            }
        }
        let here = root.clone();
        let freed = tokio::task::spawn_blocking(move || {
            let mut other_version = false;
            let mut left = false;
            for (rel, there) in same {
                match free_file(&here, &rel, there) {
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

/// Whether nothing but the size and date has to tell that the copy at `rel` is the phone's file
/// (`there`), or both hold the same. Up to 0.1.7 a change that kept both could count as the phone's:
/// such a copy doesn't say which version it is. One with something else in it is sent beside the
/// phone's.
async fn holds_the_same(
    root: &Arc<ActiveRoot>,
    node: &nectarlink_core::Node,
    rel: &str,
    there: Option<PhoneVersion>,
) -> bool {
    let path = local_path(&root.root_path, rel);
    let (look, listed) = (path.clone(), there);
    let looked = tokio::task::spawn_blocking(move || {
        let says_so = placeholder_version(&look).is_some() || local_state(&look) != LocalState::Mirror;
        let same_look =
            std::fs::symlink_metadata(&look).is_ok_and(|data| Some(version_here(&data)) == listed);
        // What isn't alike by its look is told apart when it's freed.
        (says_so || !same_look, file_stamp(&look))
    });
    let (settled, before) = looked.await.unwrap_or((false, None));
    if settled {
        return true;
    }
    if there.is_none_or(|there| there.size > MOST_COMPARED) || !may_download(root) {
        return false;
    }
    let compared = node.storage_same_content(root.device, rel, &path).await;
    if before.is_none() || file_stamp(&path) != before {
        return false;
    }
    match compared {
        Ok(Some(same)) => {
            let same = PhoneVersion { size: same.size, modified: same.modified.max(0) };
            // Compared once: from now on it says which version it is.
            if Some(same) == there {
                set_version(&path, same);
            }
            Some(same) == there
        }
        Ok(None) => {
            if mark_not_from_phone(&path) {
                lock(&root.known).forget(rel);
                queue_upload(root, rel.to_owned());
            }
            false
        }
        Err(error) => {
            tracing::debug!(%error, "couldn't compare a file with the phone's before freeing it");
            false
        }
    }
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
    // Nothing starts to leave the folder until this file is done.
    let _freeing = lock(&root.freeing);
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
    unread: Vec<String>,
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
                found.unread.push(rel.to_owned());
            }
        } else if data.len() > 0 && file_data_at(path) == FileData::OnPhone {
            found.files.push((path.to_owned(), rel.to_owned(), data.len()));
        }
    });
    found
}

/// Downloads what the user keeps on this PC and isn't here. Whether some of it is left for later.
async fn keep(root: &Arc<ActiveRoot>) -> bool {
    let newer = std::mem::take(&mut *lock(&root.newer));
    let mut left = false;
    for (rel, version) in newer {
        if root.stop_watcher.load(Ordering::Relaxed) {
            return false;
        }
        if replace_kept(root, &rel, version).await {
            left = true;
            // Unless a later one was listed meanwhile.
            lock(&root.newer).entry(rel).or_insert(version);
        }
    }
    let left = keep_missing(root).await || left;
    if !left && lock(&root.newer).is_empty() {
        newer::clear_all(root.device);
    }
    left
}

/// Downloads what's marked to be kept and has no data here.
async fn keep_missing(root: &Arc<ActiveRoot>) -> bool {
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
            let path = local_path(&root.root_path, &folder);
            // One that can't be read would be found again each time.
            if !read_unopened(root, &folder).await {
                return true;
            }
            let _ = tokio::task::spawn_blocking(move || {
                let children = std::fs::read_dir(path).into_iter().flatten().flatten();
                pin_new(children.map(|child| child.path()));
            })
            .await;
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
        let _turn = DOWNLOADS.lock().await;
        if !has_room(root, size).await {
            left = true;
            continue;
        }
        if download(path).await {
            newer::clear(root.device, &rel, None);
        } else {
            left = true;
        }
    }
    left
}

/// Has Windows bring all of the file at `path`. Whether it's here.
async fn download(path: PathBuf) -> bool {
    let downloaded = tokio::task::spawn_blocking(move || {
        // Windows brings all of a file before it hands out any of it.
        let read = std::fs::File::open(&path)
            .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut [0u8; 1]));
        (read.is_ok() || std::fs::metadata(&path).is_ok_and(|data| data.len() == 0))
            && file_data_at(&path) == FileData::Here
    });
    downloaded.await.unwrap_or(false)
}

/// Whether `size` bytes more leave enough free on this PC. If not, the user hears it once.
async fn has_room(root: &ActiveRoot, size: u64) -> bool {
    let drives = [Some(root.root_path.clone()), core_host::try_data_dir().map(Path::to_path_buf)];
    let free = tokio::task::spawn_blocking(move || {
        drives.into_iter().flatten().filter_map(|drive| free_on(&drive)).min()
    });
    // When it can't be told, it's tried.
    let enough = free.await.ok().flatten().is_none_or(|free| fits(free, size));
    if enough {
        TOLD_NO_ROOM.store(false, Ordering::Relaxed);
    } else if !TOLD_NO_ROOM.swap(true, Ordering::Relaxed) {
        tracing::warn!("no room on this PC for the phones' files that are to be kept here");
        tell_no_room(&root.name);
    }
    enough
}

/// Whether a copy of `size` bytes in `folder` leaves enough free. Like a download, it waits for its
/// turn, which the caller holds ([`DOWNLOADS`]).
pub(super) fn room_for_copy(folder: &Path, size: u64) -> bool {
    free_on(folder).is_none_or(|free| fits(free, size))
}

fn fits(free: u64, size: u64) -> bool {
    free >= size.saturating_add(ROOM_LEFT_GB << 30)
}

fn free_on(drive: &Path) -> Option<u64> {
    #[cfg(test)]
    if let Some(free) = *lock(&PRETEND_FREE) {
        return Some(free);
    }
    platform::free_space(drive)
}

/// What a test says is free.
#[cfg(test)]
pub(super) static PRETEND_FREE: Mutex<Option<u64>> = Mutex::new(None);

#[cfg(test)]
pub(super) fn told_no_room() -> bool {
    TOLD_NO_ROOM.load(Ordering::Relaxed)
}

fn tell_no_room(phone: &str) {
    platform::toast::show(platform::toast::Toast {
        device: crate::transfers::TOAST_GROUP.into(),
        key: "storage-no-room".into(),
        title: tr!("Storage", "No room to keep files from %1 on this PC", phone),
        body: tr!(
            "Storage",
            "“Always keep on this device” leaves %1 GB free for Windows and goes on once there's more room. What's here stays.",
            ROOM_LEFT_GB
        ),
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

/// Brings the phone's new `version` of a file that's kept here, and only then has the file show
/// it. Whether that's left for later.
async fn replace_kept(root: &Arc<ActiveRoot>, rel: &str, version: PhoneVersion) -> bool {
    let path = local_path(&root.root_path, rel);
    let look = path.clone();
    let here = tokio::task::spawn_blocking(move || {
        let data = std::fs::symlink_metadata(&look).ok()?;
        let old = pin_at(&look) == Pin::Keep && is_copy(&look, &data) && version_here(&data) != version;
        old.then_some(data.len())
    });
    // Gone, changed here, or not kept any more: the next listing says what becomes of it.
    let Ok(Some(old)) = here.await else { return false };
    let _turn = DOWNLOADS.lock().await;
    if newer::ready(root.device, rel, version).is_none() {
        if !may_download(root) {
            return true;
        }
        newer::clear(root.device, rel, None);
        // It comes beside the old one, and Windows then makes a copy of it while the old one is gone.
        let most = version.size.max(version.size.saturating_mul(2).saturating_sub(old));
        if !has_room(root, most).await || !newer::bring(root, rel, version).await {
            return true;
        }
    }
    let (show_root, show, name) = (root.clone(), path.clone(), rel.to_owned());
    let shown = tokio::task::spawn_blocking(move || {
        let _freeing = lock(&show_root.freeing);
        if is_removing(&show_root, &name) {
            return Err(NotShown::InUse);
        }
        show_kept(&show, version)
    });
    match shown.await.unwrap_or(Err(NotShown::InUse)) {
        Ok(()) => {}
        // What came stays for the next try.
        Err(NotShown::InUse) => return true,
        Err(NotShown::Kept) => return false,
    }
    lock(&root.known).note(rel, version);
    if !download(path).await {
        return true;
    }
    newer::clear(root.device, rel, None);
    false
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

/// Shows the phone's new `version` of a file that's kept on this PC, once all of it came
/// ([`newer`]). Its data is handed to Windows right after.
fn show_kept(path: &Path, version: PhoneVersion) -> Result<(), NotShown> {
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
    fn kept_files_leave_ten_gigabytes_free() {
        const GB: u64 = 1 << 30;
        assert!(fits(15 * GB, 5 * GB));
        assert!(!fits(15 * GB - 1, 5 * GB));
        assert!(!fits(9 * GB, 0));
        assert!(!fits(u64::MAX - 1, u64::MAX));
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
