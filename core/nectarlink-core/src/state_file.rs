// SPDX-License-Identifier: MPL-2.0
//! The small JSON files an app keeps its state in: rules, layouts, what was
//! done and seen.
//!
//! Two things lose such a file. Security software can hold it for a moment
//! when the app starts: read as "nothing there", it's written over with
//! defaults at the next change. And a power cut right after it was replaced
//! can leave it empty, unless it was flushed to the disk first. So a file that
//! can't be read is told apart from a missing one, one that isn't what it
//! should be is set aside, and a write is whole and flushed.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde::{Serialize, de::DeserializeOwned};

/// How often a file that can't be read is tried, and how long apart.
const TRIES: u32 = 10;
const BETWEEN_TRIES: Duration = Duration::from_millis(50);
/// How long after that a [`Gate`] tries again.
const TRY_AGAIN_AFTER: Duration = Duration::from_secs(5);

/// What reading a state file found.
#[derive(Debug)]
pub enum Kept<T> {
    Read(T),
    Missing,
    /// It isn't what it should be. It was moved aside, to `<name>.bad`.
    Corrupt,
    /// It's there, but can't be read now. It must not be written over.
    Unreadable(io::Error),
}

impl<T: Default> Kept<T> {
    /// What was read, or the default for anything else. For state that's only
    /// a convenience: what matters asks for [`Kept::Unreadable`].
    pub fn or_default(self) -> T {
        match self {
            Kept::Read(value) => value,
            Kept::Missing | Kept::Corrupt | Kept::Unreadable(_) => T::default(),
        }
    }
}

/// Reads the JSON file at `path`, a few times if something holds it.
pub fn read<T: DeserializeOwned>(path: &Path) -> Kept<T> {
    read_trying(path, TRIES)
}

/// [`read`], tried once: for later looks, where waiting would hold others up.
pub fn read_once<T: DeserializeOwned>(path: &Path) -> Kept<T> {
    read_trying(path, 1)
}

fn read_trying<T: DeserializeOwned>(path: &Path, tries: u32) -> Kept<T> {
    let bytes = match read_bytes_trying(path, tries) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Kept::Missing,
        Err(e) => {
            tracing::warn!(error = %e, file = %name_of(path), "can't read a state file");
            return Kept::Unreadable(e);
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Kept::Read(value),
        Err(e) => {
            // Only where: the error's own text can quote what's in the file.
            tracing::warn!(
                file = %name_of(path),
                line = e.line(),
                column = e.column(),
                "a state file isn't what it should be; set aside"
            );
            set_aside(path);
            Kept::Corrupt
        }
    }
}

/// The bytes at `path`, tried a few times if something holds the file.
pub fn read_bytes(path: &Path) -> io::Result<Vec<u8>> {
    read_bytes_trying(path, TRIES)
}

fn read_bytes_trying(path: &Path, tries: u32) -> io::Result<Vec<u8>> {
    let mut left = tries.max(1);
    loop {
        left -= 1;
        match fs::read(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound && left > 0 => std::thread::sleep(BETWEEN_TRIES),
            read => return read,
        }
    }
}

/// Moves a file that can't be used to `<name>.bad`, so it isn't written over.
pub fn set_aside(path: &Path) {
    if let Err(e) = fs::rename(path, beside(path, ".bad")) {
        tracing::warn!(error = %e, file = %name_of(path), "can't set a state file aside");
    }
}

/// Writes `bytes` to `path`, all of them or none: a new file, flushed to the
/// disk, that then takes the old one's place.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_as(path, bytes, fs::OpenOptions::new().write(true).create(true).truncate(true))
}

/// [`write`], for what only this user may read (0600 on Unix). Once it returns, a power
/// cut can't bring back a folder without the file, so what it takes over from can go.
pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // One left by a crash keeps its own permissions when it's written over.
    match fs::remove_file(beside(path, ".tmp")) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    write_as(path, bytes, &options)?;
    sync_folder_of(path);
    Ok(())
}

/// Has the disk keep the names in `path`'s folder as they are now. Windows does that with
/// the rename itself; some network folders can't at all, which costs nothing but the
/// promise.
pub(crate) fn sync_folder_of(path: &Path) {
    #[cfg(unix)]
    if let Some(folder) = path.parent()
        && let Err(e) = fs::File::open(folder).and_then(|folder| folder.sync_all())
    {
        tracing::debug!(error = %e, "can't flush a folder to the disk");
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn write_as(path: &Path, bytes: &[u8], options: &fs::OpenOptions) -> io::Result<()> {
    let partial = beside(path, ".tmp");
    let written = options
        .open(&partial)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&partial, path));
    written.inspect_err(|_| {
        let _ = fs::remove_file(&partial);
    })
}

/// [`write`]s `value` as JSON.
pub fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    write(path, &serde_json::to_vec(value).map_err(io::Error::other)?)
}

/// `path` with `suffix` after its whole name: what's written to first is at `.tmp`, and
/// what was set aside at `.bad`.
pub fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Without its folder, which has the user's name in it.
fn name_of(path: &Path) -> std::borrow::Cow<'_, str> {
    path.file_name().unwrap_or_default().to_string_lossy()
}

/// Keeps a state file from being written over before it was read.
#[derive(Debug, Default)]
pub struct Gate {
    read: bool,
    tried: Option<Instant>,
}

impl Gate {
    pub const fn new() -> Self {
        Self { read: false, tried: None }
    }

    /// What the file holds, the first time it can be read (the default when
    /// there is none). `None` once it was, and while it can't be: then it's
    /// tried again at a later call. What was done meanwhile is the caller's to
    /// put on top.
    pub fn read<T: DeserializeOwned + Default>(&mut self, path: &Path) -> Option<T> {
        if self.read || self.tried.is_some_and(|at| at.elapsed() < TRY_AGAIN_AFTER) {
            return None;
        }
        let tries = if self.tried.is_none() { TRIES } else { 1 };
        self.tried = Some(Instant::now());
        self.take(read_trying(path, tries))
    }

    /// [`Gate::read`], without waiting between tries: for right before a save.
    pub fn read_now<T: DeserializeOwned + Default>(&mut self, path: &Path) -> Option<T> {
        if self.read {
            return None;
        }
        self.take(read_trying(path, 1))
    }

    fn take<T: Default>(&mut self, kept: Kept<T>) -> Option<T> {
        self.read = !matches!(kept, Kept::Unreadable(_));
        self.read.then(|| kept.or_default())
    }

    /// Whether the file was read, so saving it loses nothing.
    pub fn may_save(&self) -> bool {
        self.read
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    type Map = BTreeMap<String, u32>;

    #[test]
    fn a_file_is_read_missing_or_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rules.json");
        assert!(matches!(read::<Map>(&path), Kept::Missing));
        write_json(&path, &Map::from([("a".into(), 1)])).unwrap();
        assert!(matches!(read::<Map>(&path), Kept::Read(map) if map["a"] == 1));

        // What a power cut leaves of a file that wasn't flushed.
        fs::write(&path, [0u8; 16]).unwrap();
        assert!(matches!(read::<Map>(&path), Kept::Corrupt));
        assert!(!path.exists());
        assert_eq!(fs::read(dir.path().join("rules.json.bad")).unwrap(), [0u8; 16]);
        assert!(matches!(read::<Map>(&path), Kept::Missing));
    }

    #[test]
    fn a_failed_write_leaves_the_file_and_no_litter() {
        let dir = tempfile::tempdir().unwrap();
        // A folder in the file's place can't be replaced.
        let path = dir.path().join("rules.json");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("inside"), b"x").unwrap();
        assert!(write(&path, b"{}").is_err());
        assert!(path.join("inside").exists());
        assert!(!dir.path().join("rules.json.tmp").exists());
    }

    #[test]
    fn a_private_file_is_whole_and_only_for_this_user() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.enc");
        // What a crash in the middle of a write left.
        fs::write(dir.path().join("history.enc.tmp"), b"half").unwrap();
        write_private(&path, b"one").unwrap();
        write_private(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert!(!dir.path().join("history.enc.tmp").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn a_file_that_cant_be_read_isnt_saved_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rules.json");
        // Reading a folder fails, as reading a file someone holds does.
        fs::create_dir(&path).unwrap();
        let mut gate = Gate::new();
        assert_eq!(gate.read::<Map>(&path), None);
        assert!(!gate.may_save());
        assert_eq!(gate.read_now::<Map>(&path), None);
        assert!(!gate.may_save());

        fs::remove_dir(&path).unwrap();
        write_json(&path, &Map::from([("a".into(), 1)])).unwrap();
        assert_eq!(gate.read_now::<Map>(&path), Some(Map::from([("a".into(), 1)])));
        assert!(gate.may_save());
        assert_eq!(gate.read::<Map>(&path), None, "read once");

        let mut none = Gate::new();
        assert_eq!(none.read::<Map>(&dir.path().join("none.json")), Some(Map::new()));
        assert!(none.may_save(), "no file: nothing to lose");
    }
}
