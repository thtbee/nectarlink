// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Where the phones' folders are: `~/Nectarlink`, or the folder the user chose (#1835), say to
//! keep search tools that go through the home folder away from the phone.

use super::*;

/// GNOME's search leaves out a folder with a file of this name in it.
const NOT_SEARCHED: &str = ".trackerignore";
/// How many names are tried for a phone's folder in a folder with other things.
const MOST_NAMES: u32 = 20;

/// The folder the phones' are in now, and whether the chosen one was passed over.
static NOW: Mutex<Option<(PathBuf, bool)>> = Mutex::new(None);
/// A chosen folder where the system didn't let a phone be mounted.
static REFUSED: Mutex<Refusals> = Mutex::new(Refusals { folder: None, times: 0 });
/// Every place a phone was mounted at since the app started.
static MOUNTED_AT: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// How often in a row a chosen folder didn't take a phone.
#[derive(Default)]
pub(super) struct Refusals {
    folder: Option<PathBuf>,
    times: u32,
}

impl Refusals {
    /// Once can be a busy PC. Twice in a row, the folder doesn't take phones.
    const ENOUGH: u32 = 2;

    pub(super) fn add(&mut self, base: &Path) {
        if self.folder.as_deref() != Some(base) {
            *self = Self { folder: Some(base.to_owned()), times: 0 };
        }
        self.times = self.times.saturating_add(1);
    }

    /// A phone was mounted in `base`.
    pub(super) fn worked(&mut self, base: &Path) {
        if self.folder.as_deref() == Some(base) {
            *self = Self::default();
        }
    }

    pub(super) fn given_up(&self, base: &Path) -> bool {
        self.times >= Self::ENOUGH && self.folder.as_deref() == Some(base)
    }
}

/// Unless the user chose another.
pub(super) fn usual_base() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join("Nectarlink"))
}

/// The folder the phones' folders are in, as the last look found it.
pub fn phones_folder() -> Option<PathBuf> {
    let known = lock(&NOW).as_ref().map(|(base, _)| base.clone());
    known.or_else(crate::settings::phones_folder).or_else(usual_base)
}

/// Whether the folder the user chose can't be used, so the phones' are in the usual one.
pub fn phones_folder_passed_over() -> bool {
    lock(&NOW).as_ref().is_some_and(|(_, passed_over)| *passed_over)
}

/// The user chose another folder: what was found about the last one no longer counts.
pub fn phones_folder_chosen() {
    *lock(&REFUSED) = Refusals::default();
    *lock(&NOW) = None;
    sync();
}

/// Whether phones' folders can be made in `dir`.
pub fn takes_phones(dir: &Path) -> bool {
    dir.is_absolute() && !in_a_phones_folder(dir) && dir.is_dir() && may_write(dir)
}

/// Asked without writing anything: this is looked at each time a phone comes or goes.
fn may_write(dir: &Path) -> bool {
    let Ok(path) = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(dir.as_os_str())) else {
        return false;
    };
    // SAFETY: path is a null-terminated string that lives for the call.
    unsafe { libc::access(path.as_ptr(), libc::W_OK | libc::X_OK) == 0 }
}

/// Whether `path` is where a phone is, or was since the app started: asking there may ask the
/// very thread that has to answer.
pub(super) fn in_a_phones_folder(path: &Path) -> bool {
    lock(&MOUNTED_AT).as_ref().is_some_and(|places| places.iter().any(|place| path.starts_with(place)))
}

pub(super) fn note_mounted_at(path: &Path) {
    lock(&MOUNTED_AT).get_or_insert_with(HashSet::new).insert(path.to_owned());
}

/// The system didn't mount a phone at `path`. Whether that says something about the folder it's
/// in, which is then tried once more, and after that the usual one: in a chosen folder it can be
/// its drive's file system. Not without FUSE, which no folder has then, nor when another phone
/// is in there.
pub(super) fn note_refused(path: &Path) -> bool {
    let Some(base) = path.parent().filter(|base| Some(*base) != usual_base().as_deref()) else {
        return false;
    };
    let live: Vec<PathBuf> = mounts()
        .values()
        .filter(|m| m.mounted.load(Ordering::Acquire) && !m.is_dead())
        .map(|m| m.mount_path.clone())
        .collect();
    if !says_something(path, base, has_fuse(), &live) {
        return false;
    }
    lock(&REFUSED).add(base);
    true
}

/// Whether a phone not mounted at `path` is `base`'s doing. `live`: where phones are mounted.
pub(super) fn says_something(path: &Path, base: &Path, has_fuse: bool, live: &[PathBuf]) -> bool {
    has_fuse && !live.iter().any(|other| other != path && other.parent() == Some(base))
}

pub(super) fn note_worked(path: &Path) {
    if let Some(base) = path.parent() {
        lock(&REFUSED).worked(base);
    }
}

/// Where phones go: `chosen` if it can be used, else `usual`. The flag says it was passed over.
pub(super) fn pick_base(
    chosen: Option<PathBuf>,
    usual: PathBuf,
    usable: impl Fn(&Path) -> bool,
) -> (PathBuf, bool) {
    match chosen {
        Some(dir) if usable(&dir) => (dir, false),
        Some(_) => (usual, true),
        None => (usual, false),
    }
}

/// Looks where the phones' folders go now.
pub(super) fn find_base() -> Option<PathBuf> {
    let usable = |dir: &Path| !lock(&REFUSED).given_up(dir) && takes_phones(dir);
    let (base, passed_over) = pick_base(crate::settings::phones_folder(), usual_base()?, usable);
    let mut now = lock(&NOW);
    if passed_over && !now.as_ref().is_some_and(|(_, before)| *before) {
        tracing::warn!("the folder chosen for the phones' folders can't be used; using the usual one");
    }
    *now = Some((base.clone(), passed_over));
    Some(base)
}

/// Where a phone's `folder` goes in `base`. In a folder of the user's, a name with something in it
/// is theirs: mounted over, their files would be out of sight. `current` is where the phone is
/// mounted, which is asked nothing.
pub(super) fn mount_point(base: &Path, folder: &str, current: Option<&Path>) -> Option<PathBuf> {
    if usual_base().as_deref() == Some(base) {
        return Some(base.join(folder));
    }
    free_place(base, folder, current)
}

pub(super) fn free_place(base: &Path, folder: &str, current: Option<&Path>) -> Option<PathBuf> {
    let name = |n: u32| base.join(if n == 1 { folder.to_owned() } else { format!("{folder} ({n})") });
    if let Some(current) = current
        && (1..=MOST_NAMES).any(|n| name(n) == current)
    {
        return Some(current.to_owned());
    }
    (1..=MOST_NAMES).map(name).find(|name| {
        clear_stale_mount(name);
        match fs::read_dir(name) {
            Ok(mut inside) => inside.next().is_none(),
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        }
    })
}

/// Has GNOME's search leave out `base`: the usual one, or one with nothing in it but `phones`.
pub(super) fn keep_from_search(base: &Path, phones: &[PathBuf]) {
    let mark = base.join(NOT_SEARCHED);
    if mark.exists() {
        return;
    }
    // By their names alone: a phone's folder isn't asked for anything.
    let ours = usual_base().as_deref() == Some(base)
        || fs::read_dir(base).is_ok_and(|inside| inside.flatten().all(|item| phones.contains(&item.path())));
    if ours && let Err(error) = fs::File::create_new(mark) {
        tracing::debug!(%error, "can't keep search tools out of the phones' folder");
    }
}

/// Removes a folder a phone was mounted at, unless something is in it, and what the app put
/// beside it.
pub(super) fn leave_place(mount_path: &Path) {
    let _ = fs::remove_dir(mount_path);
    if let Some(base) = mount_path.parent() {
        leave_base(base);
    }
}

/// Removes [`NOT_SEARCHED`] from a folder with nothing else in it, and the usual folder itself.
pub(super) fn leave_base(base: &Path) {
    let mark = base.join(NOT_SEARCHED);
    let empty = |file: &Path| fs::metadata(file).is_ok_and(|data| data.is_file() && data.len() == 0);
    if fs::read_dir(base).is_ok_and(|inside| inside.flatten().all(|item| item.path() == mark)) {
        if empty(&mark) {
            let _ = fs::remove_file(&mark);
        }
        if usual_base().as_deref() == Some(base) {
            let _ = fs::remove_dir(base);
        }
    }
}
