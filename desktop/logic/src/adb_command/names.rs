// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The file names a `push` would bring that the phone's shared storage doesn't take
//! (#1804). adb finds out in the middle of the copy, and only says that something isn't
//! permitted.

use std::{fs, path::Path};

use super::{AdbCommand, progress::copy_args};

/// What Android's shared storage takes in no name, beside control characters and `/`. Its
/// own file system could; Android goes by what an SD card and a PC can keep.
pub const NOT_IN_NAMES: &str = "\" * : < > ? \\ |";
/// How many names are kept to show.
const MAX_SHOWN: usize = 5;
/// The most files and folders looked at: the copy shouldn't wait long for this.
const MAX_ENTRIES: usize = 50_000;

/// Names the phone may not take: the first few, and how many there are in all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BadNames {
    pub shown: Vec<String>,
    pub count: usize,
}

impl BadNames {
    fn check(&mut self, name: &str) {
        if !is_refused(name) {
            return;
        }
        self.count += 1;
        if self.shown.len() < MAX_SHOWN {
            self.shown.push(name.to_owned());
        }
    }

    /// Adds what another command would bring.
    pub fn add(&mut self, other: BadNames) {
        self.count += other.count;
        let room = MAX_SHOWN.saturating_sub(self.shown.len());
        self.shown.extend(other.shown.into_iter().take(room));
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
}

/// The names `command`, run in the folder `dir`, would bring that the phone may not take.
/// Only a `push` to the shared storage has any: the rest of the phone keeps other names.
/// Looks at the files on this PC; one that isn't there is adb's to speak of.
pub fn bad_names(command: &AdbCommand, dir: &Path) -> BadNames {
    let mut bad = BadNames::default();
    let Some((name, args)) = command.args.split_first() else { return bad };
    let Some((_, mut paths)) = copy_args(args).filter(|_| name == "push") else { return bad };
    if paths.len() < 2 {
        return bad;
    }
    let Some(to) = paths.pop().filter(|to| is_shared(to)) else { return bad };
    to.split('/').for_each(|part| bad.check(part));
    // A file given another name on the way. Whether `to` is a folder only the phone knows,
    // but one is seldom called something.mp4.
    let last = to.rsplit('/').next().unwrap_or_default();
    let renamed = paths.len() == 1 && last.trim_start_matches('.').contains('.');
    let mut entries = 0;
    for path in paths {
        let local = dir.join(path);
        let Ok(about) = fs::metadata(&local) else { continue };
        if !(renamed && about.is_file())
            && let Some(name) = local.file_name()
        {
            bad.check(&name.to_string_lossy());
        }
        if about.is_dir() {
            check_folder(&local, &mut entries, &mut bad);
        }
    }
    bad
}

fn check_folder(folder: &Path, entries: &mut usize, bad: &mut BadNames) {
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            *entries += 1;
            if *entries > MAX_ENTRIES {
                return;
            }
            bad.check(&entry.file_name().to_string_lossy());
            // Not through links, which could go round in a circle.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push(entry.path());
            }
        }
    }
}

fn is_refused(name: &str) -> bool {
    name.chars().any(|c| c.is_ascii_control() || (c != ' ' && NOT_IN_NAMES.contains(c)))
}

/// Whether `path` on the phone is in its shared storage: the files its apps see.
fn is_shared(path: &str) -> bool {
    ["/sdcard", "/storage", "/mnt/sdcard"]
        .iter()
        .any(|root| path.strip_prefix(root).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bad(args: &[&str], dir: &Path) -> BadNames {
        let args = args.iter().map(|arg| (*arg).to_owned()).collect();
        bad_names(&AdbCommand { args, forward: None }, dir)
    }

    #[test]
    fn the_characters_android_refuses() {
        for name in ["a:b.mkv", "what?", "a|b", "\"x\"", "a*", "<a", "a>", "a\\b", "a\nb", "\u{7f}"] {
            assert!(is_refused(name), "{name:?}");
        }
        for name in ["a b.mkv", "日本 語.txt", "it's (1) [2] & 50% #3.jpg", ".hidden", "a;b", "ü"] {
            assert!(!is_refused(name), "{name:?}");
        }
    }

    #[test]
    fn only_the_shared_storage_is_so_particular() {
        for path in ["/sdcard", "/sdcard/", "/sdcard/Download/", "/storage/emulated/0/DCIM", "/mnt/sdcard/x"]
        {
            assert!(is_shared(path), "{path}");
        }
        for path in ["/data/local/tmp/", "/sdcardx/a", "sdcard/a", "/system/etc"] {
            assert!(!is_shared(path), "{path}");
        }
    }

    #[test]
    fn the_name_given_on_the_phone_counts() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), "a").unwrap();
        let there = bad(&["push", "a.txt", "/sdcard/Download/a:b.txt"], dir.path());
        assert_eq!(there, BadNames { shown: vec!["a:b.txt".into()], count: 1 });
        for fine in [
            &["push", "a.txt", "/sdcard/Download/"][..],
            &["push", "a.txt", "/data/local/tmp/a:b.txt"],
            &["push", "gone.txt", "/sdcard/Download/"],
            &["push", "a.txt"],
            &["push"],
            &["pull", "/sdcard/a:b.txt", "/sdcard/c:d"],
            &["shell", "ls /sdcard/a:b"],
        ] {
            assert!(bad(fine, dir.path()).is_empty(), "{fine:?}");
        }
    }

    // Windows has no such names itself.
    #[cfg(unix)]
    #[test]
    fn files_and_all_thats_in_a_folder_are_looked_at() {
        let dir = tempfile::tempdir().unwrap();
        let inside = dir.path().join("Show/Season 1");
        fs::create_dir_all(&inside).unwrap();
        for n in 1..=7 {
            fs::write(inside.join(format!("{n}: Name.mkv")), "a").unwrap();
        }
        fs::write(inside.join("fine.mkv"), "a").unwrap();
        fs::write(dir.path().join("why?.txt"), "a").unwrap();
        // Round in a circle.
        std::os::unix::fs::symlink(dir.path(), inside.join("up")).unwrap();

        let show = bad(&["push", "Show", "/sdcard/Movies/"], dir.path());
        assert_eq!((show.shown.len(), show.count), (MAX_SHOWN, 7));
        assert!(show.shown.iter().all(|name| name.ends_with(": Name.mkv")));

        let mut both = bad(&["push", "why?.txt", "/sdcard/Download"], dir.path());
        assert_eq!(both.shown, ["why?.txt"]);
        both.add(show);
        assert_eq!((both.shown.len(), both.count), (MAX_SHOWN, 8));

        // It gets another name there.
        assert!(bad(&["push", "why?.txt", "/sdcard/Download/why.txt"], dir.path()).is_empty());
    }
}
