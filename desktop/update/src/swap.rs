// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Puts the files of one version in the place of another's, by renaming, so no file is ever half
//! written. Cut off anywhere (a power cut, a shutdown), calling it again goes on from there.
//!
//! What's replaced goes to a folder of its own beside it, so a swap can be undone: right away
//! when a file is held, or later, to go back to the version before.

use std::{
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The app. It goes last: it knows its version, so while the old one is there the update is
/// offered again.
pub const APP_EXE: &str = "nectarlink-desktop.exe";
/// In the install folder: the version that's put in its place.
pub const NEW: &str = "new";
/// In the install folder: what was replaced.
pub const PREVIOUS: &str = "previous";
/// In the install folder: a version that didn't run, taken out for the one before.
pub const UNDONE: &str = "undone";
/// In the install folder: the names of what [`NEW`] added, one a line. Going back takes them out:
/// Qt loads every plugin it finds.
pub const ADDED: &str = "previous.added";
/// Beside the app, one of a version's own files: the names of all of them, one a line. What the
/// next version doesn't have any more is taken out by it.
pub const FILES: &str = "files.txt";
/// The same for versions before 0.1.9, which have no list.
const NO_LONGER: [&str; 3] = ["tls", "networkinformation", "Qt6Svg.dll"];
/// What the app can't start without. A virus scanner may take one of a new version's files while
/// they're swapped; without one of these the old version has to stay, or come back.
const ESSENTIAL: [&str; 2] = [APP_EXE, "Qt6Core.dll"];
/// How long to wait in all for whatever has a file open, such as a virus scanner. A DLL a program
/// has loaded can be renamed, but not a file that's held open, nor a folder with one in it.
const WAIT: Duration = Duration::from_secs(20);

/// How a swap ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swapped {
    /// All of it is in place.
    Done,
    /// A file was held: everything is as it was.
    Undone,
    /// A file was held on the way back too. Calling it again goes on with it.
    Stuck,
    /// The new version lost a file it can't start without, after it was cut off: the old one is
    /// whole again.
    OldAgain,
    /// The same, and the old one isn't there to go back to: a first install, or its files went too.
    /// Only setup can bring a whole version.
    Missing,
}

impl Swapped {
    /// The same for a swap that went on from where one was cut off (`resumed`): undoing its own
    /// steps only leads back to there, with half of each version.
    pub fn since(self, resumed: bool) -> Swapped {
        if resumed && self == Swapped::Undone { Swapped::Stuck } else { self }
    }
}

/// Puts the version in [`NEW`] in the place of the one in `live`, which goes to [`PREVIOUS`].
/// Call [`prepare`] first. `resumed`: it goes on with one that was cut off. Without the new app, or
/// the Qt it can't start without, the old version stays or comes back.
pub fn forward(live: &Path, resumed: bool) -> io::Result<Swapped> {
    if is_lost(live) {
        // Nothing has moved yet.
        return if resumed { undo(live) } else { Ok(Swapped::Undone) };
    }
    let swapped = put_in_place(live, &live.join(NEW), &live.join(PREVIOUS), &no_longer(live), WAIT)?;
    // Taken away only while the others moved.
    if swapped == Swapped::Done && is_lost(live) {
        return undo(live);
    }
    Ok(swapped.since(resumed))
}

/// Whether the new version has lost one of [`ESSENTIAL`]: it isn't in [`NEW`], and what's in its
/// place is the old one, or nothing.
fn is_lost(live: &Path) -> bool {
    // 0.1.8 swapped without a list, and set the old files aside under other names.
    if !exists(&live.join(ADDED)) {
        return false;
    }
    let (new, previous) = (live.join(NEW), live.join(PREVIOUS));
    let added = names_in(&live.join(ADDED));
    essential(live).any(|name| {
        let replaced = exists(&previous.join(name)) || added.iter().any(|added| added == name);
        !exists(&new.join(name)) && !(exists(&live.join(name)) && replaced)
    })
}

/// [`ESSENTIAL`], as far as either version has it. The app always counts: it may have gone before
/// the new version's list was written.
fn essential(live: &Path) -> impl Iterator<Item = &'static str> {
    let folders = [live.join(NEW), live.join(PREVIOUS), live.to_owned()];
    ESSENTIAL.into_iter().filter(move |name| {
        *name == APP_EXE
            || folders.iter().any(|folder| {
                exists(&folder.join(name))
                    || names_in(&folder.join(FILES)).iter().any(|listed| listed == name)
            })
    })
}

/// Takes the new version out again, from wherever its swap was cut off, and puts the old one back.
fn undo(live: &Path) -> io::Result<Swapped> {
    let (new, previous) = (live.join(NEW), live.join(PREVIOUS));
    let added = names_in(&live.join(ADDED));
    let there = |name: &'static str| {
        exists(&previous.join(name)) || exists(&live.join(name)) && !added.iter().any(|added| added == name)
    };
    if !essential(live).all(there) {
        return Ok(Swapped::Missing);
    }
    tracing::warn!("the new version isn't whole any more; putting the old one back");
    let back = put_in_place(live, &previous, &new, &added, WAIT)?;
    Ok(if back == Swapped::Done { Swapped::OldAgain } else { Swapped::Stuck })
}

/// What the version that's replaced has and the new one doesn't, by the lists of both. Cut off,
/// each of them may have moved already. Without one of them, only what's known by name.
fn no_longer(live: &Path) -> Vec<String> {
    let [new, old, here] = [live.join(NEW), live.join(PREVIOUS), live.to_owned()].map(|dir| dir.join(FILES));
    let brings = names_in(if exists(&new) { &new } else { &here });
    let mut gone = if exists(&old) {
        names_in(&old)
    } else if exists(&new) {
        names_in(&here)
    } else {
        Vec::new()
    };
    gone.extend(NO_LONGER.map(str::to_owned));
    gone.retain(|name| !brings.contains(name));
    gone
}

/// The names a list has.
fn names_in(list: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(list).unwrap_or_default();
    text.lines().filter(|name| is_plain(name)).map(str::to_owned).collect()
}

/// Puts the version in [`PREVIOUS`] back. The one in `live` goes to [`UNDONE`].
pub fn back(live: &Path) -> io::Result<Swapped> {
    put_in_place(live, &live.join(PREVIOUS), &live.join(UNDONE), &names_in(&live.join(ADDED)), WAIT)
}

/// A name in the folder itself, never a path out of it.
fn is_plain(name: &str) -> bool {
    !name.is_empty() && !matches!(name, "." | "..") && !name.contains(['/', '\\', ':'])
}

/// Writes the new version's own list ([`FILES`]), and which of its names aren't in `live` yet
/// ([`ADDED`]). Before the first file moves.
pub fn prepare(live: &Path) -> io::Result<()> {
    let new = live.join(NEW);
    std::fs::write(new.join(FILES), "")?;
    let names = std::fs::read_dir(&new)?.map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()));
    let mut names = names.collect::<io::Result<Vec<String>>>()?;
    names.sort();
    std::fs::write(new.join(FILES), names.join("\n"))?;
    names.retain(|name| !exists(&live.join(name)));
    std::fs::write(live.join(ADDED), names.join("\n"))
}

/// Puts everything in `from` in its place in `live`, and what was there in `aside`, with what's
/// `gone` in this version.
fn put_in_place(
    live: &Path,
    from: &Path,
    aside: &Path,
    gone: &[String],
    wait: Duration,
) -> io::Result<Swapped> {
    let mut names = match std::fs::read_dir(from) {
        Ok(entries) => entries.map(|e| e.map(|e| e.file_name())).collect::<io::Result<Vec<_>>>()?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Swapped::Done),
        Err(e) => return Err(e),
    };
    std::fs::create_dir_all(aside)?;
    names.sort_by_key(|name| (name.eq_ignore_ascii_case(APP_EXE), name.clone()));
    let mut waiter = Waiter { left: wait };
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut step = |from: PathBuf, to: PathBuf, moved: &mut Vec<(PathBuf, PathBuf)>| {
        waiter.rename(&from, &to).map(|()| moved.push((from, to)))
    };
    let done = (|| {
        for name in gone {
            if exists(&live.join(name)) && !exists(&from.join(name)) && !exists(&aside.join(name)) {
                step(live.join(name), aside.join(name), &mut moved)?;
            }
        }
        for name in &names {
            // Not there: cut off between the two last time.
            if exists(&live.join(name)) {
                step(live.join(name), free_name(&aside.join(name)), &mut moved)?;
            }
            step(from.join(name), live.join(name), &mut moved)?;
        }
        Ok::<(), io::Error>(())
    })();
    let Err(e) = done else {
        // Empty by now.
        let _ = std::fs::remove_dir(from);
        return Ok(Swapped::Done);
    };
    tracing::warn!(error = %e, "a file is held; putting the old ones back");
    let mut waiter = Waiter { left: wait };
    let mut result = Swapped::Undone;
    for (from, to) in moved.into_iter().rev() {
        if waiter.rename(&to, &from).is_err() {
            result = Swapped::Stuck;
        }
    }
    if result == Swapped::Undone {
        let _ = std::fs::remove_dir(aside);
    }
    Ok(result)
}

fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// `path`, or with a number after it when something has that name.
fn free_name(path: &Path) -> PathBuf {
    let numbered = (1..).map(|n| {
        let mut name = path.as_os_str().to_owned();
        name.push(format!(".{n}"));
        PathBuf::from(name)
    });
    std::iter::once(path.to_owned()).chain(numbered).find(|path| !exists(path)).unwrap_or_default()
}

/// Renames, waiting while a file is held, for so long in all.
struct Waiter {
    left: Duration,
}

impl Waiter {
    fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        #[cfg(feature = "test-feed")]
        crate::test_feed::maybe_stop();
        loop {
            match std::fs::rename(from, to) {
                Err(e) if e.kind() != io::ErrorKind::NotFound && !self.left.is_zero() => {
                    let since = Instant::now();
                    std::thread::sleep(Duration::from_millis(500).min(self.left));
                    self.left = self.left.saturating_sub(since.elapsed());
                }
                done => return done,
            }
        }
    }
}

/// What a program that made way ends in instead of `exe` ([`replace`]), maybe with a number after it.
const ASIDE: &str = "old";

/// Whether `file` is what [`replace`] made of the program `old`, and nothing that's only named alike.
pub fn is_set_aside(file: &Path, old: &Path) -> bool {
    let aside = old.with_extension(ASIDE);
    if file == aside {
        return true;
    }
    file.with_extension("") == aside
        && file.extension().is_some_and(|n| n.to_str().is_some_and(|n| n.parse::<u32>().is_ok()))
}

/// Puts the program `new` in the place of `old`, which may be running: Windows renames one that runs,
/// and only deletes it later. A virus scanner may hold the new one for a moment, as it was only just
/// written or tried: that's waited out, with the old one in its place.
pub fn replace(new: &Path, old: &Path) -> io::Result<()> {
    const HELD_FOR: Duration = Duration::from_secs(10);
    let since = Instant::now();
    loop {
        match replace_now(new, old) {
            Err(e) if e.kind() != io::ErrorKind::NotFound && since.elapsed() < HELD_FOR => {
                std::thread::sleep(Duration::from_millis(300));
            }
            done => return done,
        }
    }
}

fn replace_now(new: &Path, old: &Path) -> io::Result<()> {
    let aside = free_name(&old.with_extension(ASIDE));
    let there = exists(old);
    if there {
        std::fs::rename(old, &aside)?;
    }
    if let Err(e) = std::fs::rename(new, old) {
        if there {
            let _ = std::fs::rename(&aside, old);
        }
        return Err(e);
    }
    let _ = std::fs::remove_file(aside);
    Ok(())
}

/// Removes the folder `dir` in `live`. A file Windows still has loaded (the camera service keeps
/// the old webcam DLL) can't go: it's moved out, to `<name>.<n>.old` in `live`, and handed to
/// `later`, which has it deleted at the next restart. So the folder's name is free again.
pub fn clear(live: &Path, dir: &str, later: impl Fn(&Path)) -> io::Result<()> {
    let dir = live.join(dir);
    if std::fs::remove_dir_all(&dir).is_ok() || !exists(&dir) {
        return Ok(());
    }
    for entry in std::fs::read_dir(&dir)?.flatten() {
        let path = entry.path();
        let gone = if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if gone.is_err() {
            let mut name = entry.file_name();
            name.push(".1.old");
            let mut to = live.join(&name);
            for n in 2.. {
                if !exists(&to) {
                    break;
                }
                let mut name = entry.file_name();
                name.push(format!(".{n}.old"));
                to = live.join(name);
            }
            std::fs::rename(&path, &to)?;
            later(&to);
        }
    }
    std::fs::remove_dir_all(&dir)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// Every file below `dir`, with what's in it.
    fn files(dir: &Path) -> BTreeMap<String, String> {
        fn walk(dir: &Path, below: &str, found: &mut BTreeMap<String, String>) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let name = format!("{below}{}", entry.file_name().to_string_lossy());
                if entry.path().is_dir() {
                    walk(&entry.path(), &format!("{name}/"), found);
                } else {
                    found.insert(name, std::fs::read_to_string(entry.path()).unwrap());
                }
            }
        }
        let mut found = BTreeMap::new();
        walk(dir, "", &mut found);
        found
    }

    fn write(dir: &Path, files: &[(&str, &str)]) {
        for (name, text) in files {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
    }

    const OLD: &[(&str, &str)] =
        &[(APP_EXE, "old"), ("Qt6Core.dll", "old"), ("platforms/qwindows.dll", "old"), ("tls/a.dll", "old")];
    const NEWER: &[(&str, &str)] =
        &[(APP_EXE, "new"), ("Qt6Core.dll", "new"), ("platforms/qwindows.dll", "new"), ("Qt6New.dll", "new")];

    fn installed() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), OLD);
        write(dir.path(), &[("update.log", "kept")]);
        write(&dir.path().join(NEW), NEWER);
        let (new, previous) = (dir.path().join(NEW), dir.path().join(PREVIOUS));
        (dir, new, previous)
    }

    fn as_map(files: &[(&str, &str)]) -> BTreeMap<String, String> {
        files.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
    }

    fn forward_now(dir: &Path) -> Swapped {
        prepare(dir).unwrap();
        forward(dir, false).unwrap()
    }

    /// The list of the version [`NEWER`].
    const NEWER_FILES: &str = "Qt6Core.dll\nQt6New.dll\nfiles.txt\nnectarlink-desktop.exe\nplatforms";

    fn check_new(dir: &Path) {
        let mut all = files(dir);
        assert_eq!(all.remove(ADDED).as_deref(), Some("Qt6New.dll\nfiles.txt"));
        assert_eq!(all.remove(FILES).as_deref(), Some(NEWER_FILES));
        all.retain(|name, _| !name.starts_with("previous/"));
        assert_eq!(all.remove("update.log").as_deref(), Some("kept"));
        assert_eq!(all, as_map(NEWER));
        assert_eq!(files(&dir.join(PREVIOUS)), as_map(OLD));
        assert!(!dir.join(NEW).exists());
    }

    #[test]
    fn the_new_version_takes_the_place_of_the_old_one_which_is_kept() {
        let (dir, _, _) = installed();
        assert_eq!(forward_now(dir.path()), Swapped::Done);
        check_new(dir.path());
        // Nothing left to do.
        assert_eq!(forward(dir.path(), true).unwrap(), Swapped::Done);
        check_new(dir.path());
    }

    /// Back at the old version, with nothing of the new one but what's in [`UNDONE`].
    fn check_old(dir: &Path) {
        let mut all = files(dir);
        assert_eq!(all.remove("update.log").as_deref(), Some("kept"));
        all.remove(ADDED);
        all.retain(|name, _| !name.starts_with("undone/"));
        assert_eq!(all, as_map(OLD));
        let mut undone = files(&dir.join(UNDONE));
        assert_eq!(undone.remove(FILES).as_deref(), Some(NEWER_FILES));
        assert_eq!(undone, as_map(NEWER));
        assert!(!dir.join(PREVIOUS).exists());
    }

    #[test]
    fn going_back_leaves_exactly_the_old_version() {
        let (dir, _, _) = installed();
        forward_now(dir.path());
        assert_eq!(back(dir.path()).unwrap(), Swapped::Done);
        check_old(dir.path());
        assert_eq!(back(dir.path()).unwrap(), Swapped::Done);
        check_old(dir.path());
    }

    #[test]
    fn going_back_can_be_cut_off_after_any_step() {
        let steps = [
            ("Qt6New.dll", "undone/Qt6New.dll"),
            (FILES, "undone/files.txt"),
            ("Qt6Core.dll", "undone/Qt6Core.dll"),
            ("previous/Qt6Core.dll", "Qt6Core.dll"),
            ("platforms", "undone/platforms"),
            ("previous/platforms", "platforms"),
            ("previous/tls", "tls"),
            (APP_EXE, "undone/nectarlink-desktop.exe"),
            ("previous/nectarlink-desktop.exe", APP_EXE),
        ];
        for done in 0..=steps.len() {
            let (dir, _, _) = installed();
            forward_now(dir.path());
            std::fs::create_dir(dir.path().join(UNDONE)).unwrap();
            for (from, to) in &steps[..done] {
                std::fs::rename(dir.path().join(from), dir.path().join(to)).unwrap();
            }
            assert_eq!(back(dir.path()).unwrap(), Swapped::Done, "after {done}");
            check_old(dir.path());
        }
    }

    #[test]
    fn a_list_of_what_was_added_reaches_nothing_outside_the_folder() {
        for name in ["", ".", "..", "../x", r"..\x", "C:x", "/etc"] {
            assert!(!is_plain(name), "{name}");
        }
        assert!(is_plain("Qt6New.dll"));
    }

    /// The renames a whole swap makes, in order.
    fn renames() -> Vec<(PathBuf, PathBuf)> {
        let mut all = vec![("tls".into(), "previous/tls".into())];
        for name in ["Qt6Core.dll", "Qt6New.dll", FILES, "platforms", APP_EXE] {
            if name != "Qt6New.dll" && name != FILES {
                all.push((PathBuf::from(name), Path::new(PREVIOUS).join(name)));
            }
            all.push((Path::new(NEW).join(name), PathBuf::from(name)));
        }
        all
    }

    #[cfg(windows)]
    #[test]
    fn a_program_that_a_scanner_holds_for_a_moment_still_takes_over() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let [new, old] = ["updater-b.exe", "updater.exe"].map(|name| dir.path().join(name));
        std::fs::write(&new, "new").unwrap();
        std::fs::write(&old, "old").unwrap();
        // Others may read it meanwhile, and neither rename nor delete it.
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&new).unwrap();
        let lets_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(1));
            drop(held);
        });
        replace(&new, &old).unwrap();
        lets_go.join().unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "new");
        assert!(!new.exists() && !old.with_extension(ASIDE).exists());
    }

    #[test]
    fn cut_off_after_any_step_it_goes_on_from_there() {
        for done in 0..=renames().len() {
            let (dir, _, previous) = installed();
            prepare(dir.path()).unwrap();
            std::fs::create_dir(&previous).unwrap();
            for (from, to) in &renames()[..done] {
                std::fs::rename(dir.path().join(from), dir.path().join(to)).unwrap();
            }
            assert_eq!(forward(dir.path(), true).unwrap(), Swapped::Done, "after {done}");
            check_new(dir.path());
        }
    }

    /// `dir` cut off after `done` of the [`renames`], without what the virus scanner took.
    fn cut_off(done: usize, taken: &str) -> tempfile::TempDir {
        let (dir, new, previous) = installed();
        prepare(dir.path()).unwrap();
        std::fs::create_dir(previous).unwrap();
        for (from, to) in &renames()[..done] {
            std::fs::rename(dir.path().join(from), dir.path().join(to)).unwrap();
        }
        if std::fs::remove_file(new.join(taken)).is_err() {
            // It was in its place already.
            std::fs::remove_file(dir.path().join(taken)).unwrap();
        }
        dir
    }

    #[test]
    fn without_the_new_app_or_its_qt_the_old_version_comes_back_whole() {
        for taken in ESSENTIAL {
            for done in 0..=renames().len() {
                let dir = cut_off(done, taken);
                let swapped = forward(dir.path(), true).unwrap();
                assert_eq!(swapped, Swapped::OldAgain, "{taken} after {done}");
                let mut all = files(dir.path());
                assert_eq!(all.remove("update.log").as_deref(), Some("kept"));
                all.retain(|name, _| name != ADDED && !name.starts_with("new/"));
                assert_eq!(all, as_map(OLD), "{taken} after {done}");
                // Cut off right after it: still the old version.
                let again = forward(dir.path(), true).unwrap();
                assert_eq!(again, Swapped::OldAgain, "{taken} after {done}");
            }
        }
    }

    #[test]
    fn a_new_version_thats_not_whole_never_starts_to_move() {
        for taken in ESSENTIAL {
            let (dir, new, previous) = installed();
            prepare(dir.path()).unwrap();
            std::fs::remove_file(new.join(taken)).unwrap();
            assert_eq!(forward(dir.path(), false).unwrap(), Swapped::Undone);
            assert!(!previous.exists());
            assert_eq!(std::fs::read_to_string(dir.path().join(APP_EXE)).unwrap(), "old");
            // Gone before the list was written.
            prepare(dir.path()).unwrap();
            assert_eq!(forward(dir.path(), false).unwrap(), Swapped::Undone, "{taken}");
        }
        // Any other of its files may be missing: a scanner that always takes one mustn't end
        // updates for good.
        let (dir, new, _) = installed();
        prepare(dir.path()).unwrap();
        std::fs::remove_file(new.join("Qt6New.dll")).unwrap();
        assert_eq!(forward(dir.path(), false).unwrap(), Swapped::Done);
    }

    #[test]
    fn an_update_only_goes_back_to_a_version_that_was_there() {
        // A first install, cut off with the app in its place.
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join(NEW), NEWER);
        prepare(dir.path()).unwrap();
        for name in ["Qt6Core.dll", APP_EXE] {
            std::fs::rename(dir.path().join(NEW).join(name), dir.path().join(name)).unwrap();
        }
        assert_eq!(forward(dir.path(), true).unwrap(), Swapped::Done, "healthy, with nothing set aside");
        // The app went then, and there's no other.
        std::fs::remove_file(dir.path().join(APP_EXE)).unwrap();
        assert_eq!(forward(dir.path(), true).unwrap(), Swapped::Missing);
        // One that repairs an install without its app.
        let (dir, _, _) = installed();
        std::fs::remove_file(dir.path().join(APP_EXE)).unwrap();
        assert_eq!(forward_now(dir.path()), Swapped::Done);
        assert_eq!(forward(dir.path(), true).unwrap(), Swapped::Done);
        assert_eq!(std::fs::read_to_string(dir.path().join(APP_EXE)).unwrap(), "new");
    }

    /// `dir` with the version [`NEWER`], and one after it in [`NEW`] that left a DLL out, brought
    /// one, and brought back one the user had deleted.
    fn a_third_version(dir: &Path) {
        forward_now(dir);
        std::fs::remove_file(dir.join("Qt6Core.dll")).unwrap();
        std::fs::remove_dir_all(dir.join(PREVIOUS)).unwrap();
        write(&dir.join(NEW), &[(APP_EXE, "3"), ("Qt6Core.dll", "3"), ("Qt6Third.dll", "3")]);
        write(&dir.join(NEW), &[("platforms/qwindows.dll", "3")]);
        prepare(dir).unwrap();
    }

    #[test]
    fn what_the_new_version_left_out_goes_and_comes_back_with_the_old_one() {
        let steps = [
            ("Qt6New.dll", "previous/Qt6New.dll"),
            ("new/Qt6Core.dll", "Qt6Core.dll"),
            ("new/Qt6Third.dll", "Qt6Third.dll"),
            (FILES, "previous/files.txt"),
            ("new/files.txt", FILES),
            ("platforms", "previous/platforms"),
            ("new/platforms", "platforms"),
            (APP_EXE, "previous/nectarlink-desktop.exe"),
            ("new/nectarlink-desktop.exe", APP_EXE),
        ];
        for done in 0..=steps.len() {
            let (dir, _, previous) = installed();
            a_third_version(dir.path());
            std::fs::create_dir(&previous).unwrap();
            for (from, to) in &steps[..done] {
                std::fs::rename(dir.path().join(from), dir.path().join(to)).unwrap();
            }
            assert_eq!(forward(dir.path(), true).unwrap(), Swapped::Done, "after {done}");
            let mut names: Vec<_> =
                files(dir.path()).into_keys().filter(|name| !name.starts_with("previous")).collect();
            names.retain(|name| name != "update.log");
            let whole = ["Qt6Core.dll", "Qt6Third.dll", FILES, APP_EXE, "platforms/qwindows.dll"];
            assert_eq!(names, whole, "after {done}");
            assert_eq!(back(dir.path()).unwrap(), Swapped::Done);
            let list = std::fs::read_to_string(dir.path().join(FILES)).unwrap();
            assert_eq!(list, NEWER_FILES, "after {done}");
            assert!(dir.path().join("Qt6New.dll").exists() && !dir.path().join("Qt6Third.dll").exists());
        }
    }

    #[test]
    fn without_the_new_versions_list_nothing_else_is_taken_out() {
        let (dir, new, previous) = installed();
        write(dir.path(), &[(FILES, "Qt6Core.dll\nplatforms\nnectarlink-desktop.exe")]);
        std::fs::create_dir(&previous).unwrap();
        std::fs::remove_dir_all(new.join("platforms")).unwrap();
        assert_eq!(forward(dir.path(), true).unwrap(), Swapped::Done);
        assert!(dir.path().join("platforms/qwindows.dll").is_file() && !dir.path().join("tls").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_held_file_puts_everything_back() {
        use std::os::unix::fs::PermissionsExt;
        let lock = |path: &Path, mode| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        let (dir, new, previous) = installed();
        let before = files(dir.path());
        // A folder that can't be written can't be moved to another one: its `..` would change.
        lock(&dir.path().join("platforms"), 0o555);
        if std::fs::write(dir.path().join("platforms/x"), "").is_ok() {
            return; // Root may do anything.
        }
        let swapped = put_in_place(dir.path(), &new, &previous, &[], Duration::from_millis(20)).unwrap();
        lock(&dir.path().join("platforms"), 0o755);
        assert_eq!(swapped, Swapped::Undone);
        assert_eq!(files(dir.path()), before);
        assert!(!previous.exists());
    }

    /// Only what's there before the first step is whole: a swap that's cut off, goes on, and finds
    /// a file held is still to be finished.
    #[cfg(unix)]
    #[test]
    fn a_held_file_when_it_goes_on_leaves_it_to_be_finished() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, new, previous) = installed();
        let platforms = dir.path().join("platforms");
        prepare(dir.path()).unwrap();
        std::fs::create_dir(&previous).unwrap();
        for (from, to) in &renames()[..3] {
            std::fs::rename(dir.path().join(from), dir.path().join(to)).unwrap();
        }
        std::fs::set_permissions(&platforms, std::fs::Permissions::from_mode(0o555)).unwrap();
        if std::fs::write(platforms.join("x"), "").is_ok() {
            return; // Root may do anything.
        }
        let gone = no_longer(dir.path());
        let short = Duration::from_millis(20);
        let swapped = put_in_place(dir.path(), &new, &previous, &gone, short).unwrap();
        std::fs::set_permissions(&platforms, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!((swapped, swapped.since(false)), (Swapped::Undone, Swapped::Undone));
        assert_eq!(swapped.since(true), Swapped::Stuck);
        assert!(new.join(APP_EXE).is_file() && previous.join("Qt6Core.dll").is_file());
        // The next start finishes it.
        assert_eq!(forward(dir.path(), true).unwrap(), Swapped::Done);
        check_new(dir.path());
    }

    #[test]
    fn an_updater_takes_the_place_of_the_one_in_use_or_leaves_it() {
        let dir = tempfile::tempdir().unwrap();
        let (new, used) = (dir.path().join("updater-1.exe"), dir.path().join("updater.exe"));
        std::fs::write(&new, "1").unwrap();
        replace(&new, &used).unwrap();
        assert_eq!(files(dir.path()), as_map(&[("updater.exe", "1")]), "the first one");
        assert!(replace(&new, &used).is_err(), "gone meanwhile");
        assert_eq!(files(dir.path()), as_map(&[("updater.exe", "1")]));
        std::fs::write(&new, "2").unwrap();
        replace(&new, &used).unwrap();
        assert_eq!(files(dir.path()), as_map(&[("updater.exe", "2")]));
    }

    #[test]
    fn a_swap_0_1_8_was_cut_off_in_goes_on_forwards() {
        let (dir, new, _) = installed();
        std::fs::rename(dir.path().join("Qt6Core.dll"), dir.path().join("Qt6Core.dll.3.old")).unwrap();
        std::fs::rename(new.join("Qt6Core.dll"), dir.path().join("Qt6Core.dll")).unwrap();
        assert_eq!(forward(dir.path(), true).unwrap(), Swapped::Done);
        let all = files(dir.path());
        for name in [APP_EXE, "Qt6Core.dll", "platforms/qwindows.dll"] {
            assert_eq!(all.get(name).map(String::as_str), Some("new"), "{name}");
        }
    }

    #[test]
    fn a_folder_is_cleared_for_the_next_one() {
        let (dir, _, previous) = installed();
        forward_now(dir.path());
        clear(dir.path(), PREVIOUS, |_| panic!("nothing is held")).unwrap();
        assert!(!previous.exists());
        clear(dir.path(), PREVIOUS, |_| ()).unwrap();
        assert_eq!(files(dir.path()).get(APP_EXE).map(String::as_str), Some("new"));
    }
}
