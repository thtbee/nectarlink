// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which files of the timeline's entries are on this PC, for the Timeline and
//! the chat. An entry can name thousands, on a disk that's slow or a server
//! that's away, so they're looked up on a thread of their own and never on the
//! window's: rows are made from what was found last ([`Files::of`]), and take
//! what's found since ([`Files::renew`]).

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use nectarlink_core::{TimelineEntry, TimelineKind};

use super::timeline::media_kind;
use crate::worker::Latest;

/// How long a page waits for its files before it shows without them: a local
/// disk has answered by then, and what comes later is filled in.
pub(super) const WAIT: Duration = Duration::from_millis(150);

/// What a look at an entry's files found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Found {
    /// The first of them that's there, if one is.
    pub path: Option<String>,
    /// Its `file:` URL when it's a picture the app shows, else "".
    pub picture: String,
}

/// An entry's files, as far as they were looked at.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Files {
    key: Option<u64>,
    /// `None` until they were.
    pub found: Option<Found>,
}

impl Files {
    /// What was found last for `entry`. Reads no disk.
    pub fn of(entry: &TimelineEntry) -> Self {
        let key = key_of(entry);
        Self { key, found: key.and_then(found) }
    }

    /// Whether there are files nobody has looked for yet.
    pub fn unknown(&self) -> bool {
        self.key.is_some() && self.found.is_none()
    }

    /// Takes what was found since; whether that changed anything.
    pub fn renew(&mut self) -> bool {
        let Some(now) = self.key.and_then(found) else { return false };
        let changed = self.found.as_ref() != Some(&now);
        self.found = Some(now);
        changed
    }
}

/// What was found, by the entry's files.
static FOUND: Mutex<Option<HashMap<u64, Found>>> = Mutex::new(None);
const REMEMBERED: usize = 10_000;

fn found(key: u64) -> Option<Found> {
    FOUND.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&key).cloned()
}

/// Names the files of `entry`; `None` when it's of a kind without any.
fn key_of(entry: &TimelineEntry) -> Option<u64> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    if !matches!(entry.kind, TimelineKind::File | TimelineKind::Photo | TimelineKind::Recording) {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    entry.target.hash(&mut hasher);
    Some(hasher.finish())
}

/// The files an entry names, one a line.
pub(super) fn paths(target: &str) -> impl Iterator<Item = &str> {
    target.lines().map(str::trim).filter(|path| !path.is_empty())
}

/// Looks for the first file of `target` that's there. `folders` remembers which
/// folders are: of one that's gone, or away, no other file is asked for.
fn look_for(target: &str, folders: &mut HashMap<PathBuf, bool>) -> Found {
    for name in paths(target) {
        let path = Path::new(name);
        let folder = path.parent().filter(|folder| !folder.as_os_str().is_empty());
        if folder.is_some_and(|folder| folders.get(folder) == Some(&false)) {
            continue;
        }
        if path.exists() {
            let picture =
                if media_kind(name) == "image" { crate::icons::picture_url(path) } else { String::new() };
            return Found { path: Some(name.to_owned()), picture };
        }
        if let Some(folder) = folder
            && !folders.contains_key(folder)
        {
            folders.insert(folder.to_path_buf(), folder.exists());
        }
    }
    Found { path: None, picture: String::new() }
}

/// The files to look for, named by [`key_of`].
fn wanted<'a>(entries: impl IntoIterator<Item = &'a TimelineEntry>) -> Vec<(u64, String)> {
    entries.into_iter().filter_map(|e| Some((key_of(e)?, e.target.clone()))).collect()
}

fn look_and_remember(wanted: &[(u64, String)]) {
    let mut folders = HashMap::new();
    for (key, target) in wanted {
        let now = look_for(target, &mut folders);
        let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
        let found = found.get_or_insert_default();
        if found.len() >= REMEMBERED && !found.contains_key(key) {
            found.clear();
        }
        found.insert(*key, now);
    }
}

/// How a look and whoever waits for it stand.
#[derive(Default)]
struct Turn {
    ended: bool,
    gave_up: bool,
}

/// Looks for the files of `entries` on `looks`' thread, and waits up to `wait`
/// until that's done. If it takes longer, `late` runs once it is, on that thread.
/// A look that a newer one has overtaken before its turn is left out.
pub(super) fn look<'a>(
    looks: &'static Latest,
    entries: impl IntoIterator<Item = &'a TimelineEntry>,
    wait: Duration,
    late: impl FnOnce() + Send + 'static,
) {
    let wanted = wanted(entries);
    if wanted.is_empty() {
        return;
    }
    let turn = Arc::new(Mutex::new(Turn::default()));
    let (done, waiting) = mpsc::channel::<()>();
    let its = turn.clone();
    looks.ask(
        move || look_and_remember(&wanted),
        move |()| {
            let gave_up = {
                let mut turn = its.lock().unwrap_or_else(|e| e.into_inner());
                turn.ended = true;
                turn.gave_up
            };
            if gave_up {
                late();
            }
            let _ = done.send(());
        },
    );
    if !wait.is_zero() {
        let _ = waiting.recv_timeout(wait);
    }
    let mut turn = turn.lock().unwrap_or_else(|e| e.into_inner());
    turn.gave_up = !turn.ended;
}

/// Looks for the files of `entries` here and now.
#[cfg(test)]
pub(super) fn look_now<'a>(entries: impl IntoIterator<Item = &'a TimelineEntry>) {
    look_and_remember(&wanted(entries));
}

#[cfg(test)]
mod tests {
    use super::*;
    use nectarlink_core::DeviceId;

    fn entry(kind: TimelineKind, target: String) -> TimelineEntry {
        TimelineEntry {
            id: 1,
            kind,
            device_id: DeviceId([1; 32]),
            device_name: "Pixel".into(),
            incoming: true,
            timestamp: 1,
            title: "a transfer".into(),
            detail: String::new(),
            target,
            size_bytes: 1,
            duration_secs: 0,
            ref_id: None,
            clip_available: false,
        }
    }

    #[test]
    fn the_first_file_thats_there_is_enough() {
        let dir = tempfile::tempdir().unwrap();
        let name = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        std::fs::write(name("c.txt"), b"c").unwrap();
        let away = dir.path().join("away").join("x.txt").to_string_lossy().into_owned();
        let target = [away.clone(), away, name("a.txt"), " ".into(), name("c.txt"), name("d.txt")].join("\n");
        let mut folders = HashMap::new();
        let found = look_for(&target, &mut folders);
        assert_eq!(found, Found { path: Some(name("c.txt")), picture: String::new() });
        assert_eq!(folders.get(&dir.path().join("away")), Some(&false));
        assert_eq!(folders.get(dir.path()), Some(&true), "one file gone doesn't mean its folder is");

        // Nothing more is asked of a folder known to be away.
        folders.insert(dir.path().to_path_buf(), false);
        assert_eq!(look_for(&name("c.txt"), &mut folders).path, None);
        assert_eq!(look_for("", &mut folders).path, None);
    }

    #[test]
    fn a_row_takes_what_a_look_finds_and_notices_a_file_that_went() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.pdf");
        std::fs::write(&path, b"pdf").unwrap();
        let entry = entry(TimelineKind::File, path.to_string_lossy().into_owned());
        let mut files = Files::of(&entry);
        assert!(files.unknown() && files.found.is_none(), "not looked for yet");
        assert!(!files.renew());

        look_now([&entry]);
        assert!(files.renew() && !files.unknown());
        assert_eq!(files.found.as_ref().unwrap().path.as_deref(), Some(entry.target.as_str()));
        assert!(!files.renew(), "nothing new");
        assert_eq!(Files::of(&entry), files);

        std::fs::remove_file(&path).unwrap();
        assert_eq!(Files::of(&entry), files, "a row never looks itself");
        look_now([&entry]);
        assert!(files.renew());
        assert_eq!(files.found.unwrap().path, None);
    }

    #[test]
    fn kinds_without_files_are_never_looked_for() {
        assert!(wanted([&entry(TimelineKind::Message, "waiting".into())]).is_empty());
        assert_eq!(Files::of(&entry(TimelineKind::Link, "https://a.example".into())), Files::default());
    }

    #[test]
    fn a_slow_look_is_waited_for_only_so_long_and_then_tells() {
        static LOOKS: Latest = Latest::new("test-looks");
        let entry = entry(TimelineKind::File, "no-such-file-of-a-slow-look".into());
        // In time: the answer is there, and nothing comes late.
        look(&LOOKS, [&entry], Duration::from_secs(10), || panic!("it wasn't late"));
        assert_eq!(Files::of(&entry).found.unwrap().path, None);

        // Held up by the one before it.
        let (go, held) = mpsc::channel::<()>();
        let (started, starts) = mpsc::channel::<()>();
        LOOKS.ask(
            move || {
                started.send(()).unwrap();
                let _ = held.recv_timeout(Duration::from_secs(10));
            },
            |()| {},
        );
        starts.recv_timeout(Duration::from_secs(10)).unwrap();
        let (tell, told) = mpsc::channel::<()>();
        look(&LOOKS, [&entry], Duration::from_millis(1), move || tell.send(()).unwrap());
        assert!(told.try_recv().is_err(), "still held up");
        go.send(()).unwrap();
        told.recv_timeout(Duration::from_secs(10)).unwrap();
    }
}
