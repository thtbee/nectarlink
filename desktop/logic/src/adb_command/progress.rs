// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! How far an `install`, a `push` or a `pull` is.
//!
//! adb says so only in a terminal, and prints nothing at all here until it's done. So it's
//! read where the bytes arrive: an install in the phone's own list of install sessions, a
//! push in the sizes of the files on the phone, a pull in those on this PC. What can't be
//! known that way isn't guessed.
//!
//! Nothing here runs anything: [`Plan::opening`] and [`Watch::ask`] are what to ask the
//! phone's shell, and [`Plan::open`] and [`Watch::read`] take its answers.

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use super::AdbCommand;

/// The most files and folders a copy can have to be followed: each is looked at every time.
const MAX_ENTRIES: usize = 1000;
/// How much older than the command a file on this PC can say it is: some drives keep the
/// time to two seconds.
const FILE_TIME_STEP: Duration = Duration::from_secs(2);
/// The speed is that of the last few seconds.
const SPEED_OVER: Duration = Duration::from_secs(6);
/// Less than this says little about it.
const SPEED_FROM: Duration = Duration::from_secs(2);

/// What a command is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    CopyingToPhone,
    CopyingToPc,
    /// All of it is on the phone, which now checks and installs it.
    Installing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub step: Step,
    /// Bytes that have arrived.
    pub done: u64,
    /// Of how many; `None` when that isn't known.
    pub total: Option<u64>,
}

impl Progress {
    /// More than all of it means the total was wrong.
    fn new(step: Step, done: u64, total: Option<u64>) -> Self {
        Progress { step, done, total: total.filter(|total| *total > 0 && done <= *total) }
    }
}

/// What can be followed of a command, worked out before it runs.
#[derive(Debug, PartialEq, Eq)]
pub enum Plan {
    /// This many bytes of app, which is how its session is told from others.
    Install { total: u64 },
    Push {
        total: u64,
        files: Vec<String>,
        folders: Vec<String>,
        /// Where they go on the phone.
        to: String,
    },
    Pull {
        from: Vec<String>,
        to: PathBuf,
        /// `to` is a folder already, so what's pulled goes into it.
        into: bool,
        since: SystemTime,
    },
}

impl Plan {
    /// What can be followed of `command`, run in the folder `dir` now. Looks at the files on
    /// this PC. `None` for every other command, and for one that can't be followed.
    pub fn of(command: &AdbCommand, dir: &Path) -> Option<Self> {
        let (name, args) = command.args.split_first()?;
        match name.as_str() {
            "install" => {
                // Only what changed of the app is sent.
                if args.iter().any(|arg| arg == "--fastdeploy") {
                    return None;
                }
                let app = args.last().filter(|arg| ends_with_any(arg, &[".apk", ".apex"]))?;
                Some(Plan::Install { total: size_of_file(&dir.join(app))? })
            }
            "install-multiple" => {
                let parts = [".apk", ".dm", ".sdm", ".fsv_sig", ".idsig"];
                let total = args
                    .iter()
                    .rev()
                    .take_while(|arg| ends_with_any(arg, &parts))
                    .map(|arg| size_of_file(&dir.join(arg)))
                    .sum::<Option<u64>>()?;
                (total > 0).then_some(Plan::Install { total })
            }
            "push" => {
                let (options, mut paths) = copy_args(args)?;
                // What's skipped or not sent at all can't be told from what's on its way.
                if options.iter().any(|option| matches!(*option, "--sync" | "-n")) || paths.len() < 2 {
                    return None;
                }
                let to = paths.pop()?.to_owned();
                let (mut total, mut entries) = (0, 0);
                let (mut files, mut folders) = (Vec::new(), Vec::new());
                for path in paths {
                    let local = dir.join(path);
                    let name = local.file_name()?.to_str()?.to_owned();
                    if fs::metadata(&local).ok()?.is_dir() {
                        folders.push(name);
                    } else {
                        files.push(name);
                    }
                    total += size_of(&local, &mut entries, |_| true)?;
                }
                (total > 0).then_some(Plan::Push { total, files, folders, to })
            }
            "pull" => {
                let (options, mut paths) = copy_args(args)?;
                // They get the times they have on the phone: older than the command.
                if options.contains(&"-a") {
                    return None;
                }
                let to = if paths.len() > 1 { dir.join(paths.pop()?) } else { dir.to_owned() };
                let from: Vec<String> = paths.into_iter().map(str::to_owned).collect();
                if from.is_empty() || from.iter().any(|path| base_name(path).is_none()) {
                    return None;
                }
                let into = to.is_dir();
                Some(Plan::Pull { from, to, into, since: SystemTime::now() })
            }
            _ => None,
        }
    }

    /// What the phone is asked right before the command runs, if anything: its time, so what
    /// an earlier command left isn't taken for this one's, and where a push goes.
    pub fn opening(&self) -> Option<String> {
        match self {
            Plan::Install { .. } => Some("date +%s".to_owned()),
            Plan::Push { to, .. } => Some(format!("date +%s; [ -d {} ] && echo folder", quoted(to))),
            Plan::Pull { .. } => None,
        }
    }

    /// Follows it from here, with the phone's `answer` to [`Plan::opening`].
    pub fn open(self, answer: &str) -> Option<Watch> {
        let mut lines = answer.lines().map(str::trim);
        let mut phone_time = || lines.next()?.parse::<u64>().ok();
        Some(Watch(match self {
            Plan::Install { total } => Watching::Install { total, since: phone_time()?, last: None },
            Plan::Push { total, files, folders, to } => {
                let since = phone_time()?;
                let into = lines.next() == Some("folder");
                // The same places as adb: a file is put into a folder that's there, a folder
                // too, and otherwise takes the name given.
                let place = |name: &String| {
                    if into { format!("{}/{name}", to.trim_end_matches('/')) } else { to.clone() }
                };
                let ask = ask_sizes(files.iter().map(place), folders.iter().map(place), "%Z %s");
                Watching::Push { total, since, ask }
            }
            Plan::Pull { from, to, into, since } => {
                let places = from
                    .iter()
                    .filter_map(|path| base_name(path))
                    .map(|name| if into { to.join(name) } else { to.clone() })
                    .collect();
                // Which of them are folders only the phone knows: `find` takes both.
                let ask = ask_sizes(std::iter::empty(), from.into_iter(), "%s") + "; echo all";
                Watching::Pull { ask, total: None, places, since }
            }
        }))
    }
}

/// Follows one command: ask the phone [`Watch::ask`], and hand its answer to [`Watch::read`],
/// again and again until the command has ended.
#[derive(Debug)]
pub struct Watch(Watching);

#[derive(Debug)]
enum Watching {
    Install {
        total: u64,
        since: u64,
        last: Option<Progress>,
    },
    Push {
        total: u64,
        since: u64,
        ask: String,
    },
    Pull {
        ask: String,
        /// Once the phone has said: how much it is, or that it can't be known.
        total: Option<Option<u64>>,
        places: Vec<PathBuf>,
        since: SystemTime,
    },
}

impl Watch {
    /// What to ask the phone's shell now; `None` when [`Watch::read`] needs nothing from it.
    pub fn ask(&self) -> Option<&str> {
        match &self.0 {
            Watching::Install { .. } => Some("dumpsys package installs"),
            Watching::Push { ask, .. } => Some(ask),
            Watching::Pull { total: Some(_), .. } => None,
            Watching::Pull { ask, .. } => Some(ask),
        }
    }

    /// How far it is by the phone's `answer`, if that says so. Looks at the files on this PC.
    pub fn read(&mut self, answer: &str) -> Option<Progress> {
        match &mut self.0 {
            Watching::Install { total, since, last } => {
                if let Some(session) = install_session(answer, *total, *since) {
                    let done = (session.copied.clamp(0.0, 1.0) * *total as f64) as u64;
                    let step = if session.sealed { Step::Installing } else { Step::CopyingToPhone };
                    *last = Some(Progress::new(step, done, Some(*total)));
                }
                // The phone takes it off its list a moment before adb ends.
                *last
            }
            Watching::Push { total, since, .. } => {
                let sizes = answer.lines().filter_map(|line| {
                    let (changed, size) = line.trim().split_once(' ')?;
                    Some((changed.parse::<u64>().ok()?, size.parse::<u64>().ok()?))
                });
                // One that was there before isn't what's being copied.
                let mut new =
                    sizes.filter(|(changed, _)| *changed >= *since).map(|(_, size)| size).peekable();
                new.peek()?;
                Some(Progress::new(Step::CopyingToPhone, new.sum(), Some(*total)))
            }
            Watching::Pull { total, places, since, .. } => {
                let total = *total.get_or_insert_with(|| {
                    // Not to the end when there's more than what is read of an answer.
                    let sizes = answer.trim_end().strip_suffix("all")?;
                    sizes.lines().map(|line| line.trim().parse::<u64>().ok()).sum::<Option<u64>>()
                });
                let oldest = since.checked_sub(FILE_TIME_STEP)?;
                let new = |file: &fs::Metadata| file.modified().is_ok_and(|at| at >= oldest);
                let mut entries = 0;
                let done = places
                    .iter()
                    .filter(|place| place.exists())
                    .map(|place| size_of(place, &mut entries, new))
                    .sum::<Option<u64>>()?;
                (done > 0).then(|| Progress::new(Step::CopyingToPc, done, total))
            }
        }
    }
}

/// How fast something grows, from how far it was at a few moments.
#[derive(Debug, Default)]
pub struct Meter(VecDeque<(Duration, u64)>);

impl Meter {
    /// `done` bytes at the time `at`. How many come in a second, once that's known.
    pub fn add(&mut self, at: Duration, done: u64) -> Option<u64> {
        if self.0.back().is_some_and(|(_, before)| done < *before) {
            self.0.clear();
        }
        self.0.push_back((at, done));
        // The oldest one kept is the last that's old enough.
        while self.0.get(1).is_some_and(|(then, _)| at.saturating_sub(*then) >= SPEED_OVER) {
            self.0.pop_front();
        }
        let (then, before) = *self.0.front()?;
        let took = at.saturating_sub(then);
        (took >= SPEED_FROM).then(|| ((done - before) as f64 / took.as_secs_f64()) as u64)
    }
}

struct Session {
    /// From 0 to 1.
    copied: f64,
    sealed: bool,
}

/// The session of `total` bytes begun at `since` or later, by the phone's time in seconds,
/// in what `dumpsys package installs` prints: the newest when there are more. It has been
/// written this way since Android 7.
fn install_session(dump: &str, total: u64, since: u64) -> Option<Session> {
    /// `key=value`, where a line starts with it or a space comes before it.
    fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
        text.split_whitespace().find_map(|word| word.strip_prefix(key)?.strip_prefix('='))
    }
    // Those that ended come after.
    let active = dump.split("Historical install sessions").next()?;
    active
        .split("Session ")
        .skip(1)
        .filter(|session| value(session, "sizeBytes").and_then(|size| size.parse().ok()) == Some(total))
        .filter_map(|session| {
            let created = value(session, "createdMillis")?.parse::<u64>().ok()?;
            let copied = value(session, "mClientProgress")?.parse::<f64>().ok().filter(|p| p.is_finite())?;
            let sealed = value(session, "mSealed") == Some("true");
            (created / 1000 >= since).then_some((created, Session { copied, sealed }))
        })
        .max_by_key(|(created, _)| *created)
        .map(|(_, session)| session)
}

/// The options and the paths of a `push` or a `pull`, as adb reads them; `None` for an option
/// it doesn't know.
pub(super) fn copy_args(args: &[String]) -> Option<(Vec<&str>, Vec<&str>)> {
    let (mut options, mut paths) = (Vec::new(), Vec::new());
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        match arg {
            "--" => paths.extend(args.by_ref()),
            "-z" => {
                args.next()?;
            }
            "-a" | "-n" | "-p" | "-q" | "-Z" | "--sync" => options.push(arg),
            _ if arg.starts_with('-') => return None,
            _ => paths.push(arg),
        }
    }
    Some((options, paths))
}

fn ends_with_any(name: &str, ends: &[&str]) -> bool {
    let name = name.to_ascii_lowercase();
    ends.iter().any(|end| name.ends_with(end))
}

/// The last part of a path on the phone, which is what its copy is called.
fn base_name(path: &str) -> Option<&str> {
    let name = path.trim_end_matches('/').rsplit('/').next()?;
    (!matches!(name, "" | "." | "..")).then_some(name)
}

fn size_of_file(path: &Path) -> Option<u64> {
    fs::metadata(path).ok().filter(fs::Metadata::is_file).map(|file| file.len()).filter(|size| *size > 0)
}

/// The size of the file at `path`, or of the files in the folder there, of those `counts`
/// lets through. `entries` counts all that's looked at: `None` when it's too much.
fn size_of(path: &Path, entries: &mut usize, counts: impl Fn(&fs::Metadata) -> bool) -> Option<u64> {
    let mut total = 0;
    let mut folders = Vec::new();
    // The one named is followed when it's a link, as adb does; those inside aren't.
    let first = fs::metadata(path).ok()?;
    if first.is_dir() {
        folders.push(path.to_owned());
    } else if first.is_file() && counts(&first) {
        total += first.len();
    }
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).ok()? {
            *entries += 1;
            if *entries > MAX_ENTRIES {
                return None;
            }
            let entry = entry.ok()?;
            let about = entry.metadata().ok()?;
            if about.is_dir() {
                folders.push(entry.path());
            } else if about.is_file() && counts(&about) {
                total += about.len();
            }
        }
    }
    Some(total)
}

/// A line with `format` (as `stat` has it) for each of `files`, and for each file in `folders`.
fn ask_sizes(
    files: impl Iterator<Item = String>,
    folders: impl Iterator<Item = String>,
    format: &str,
) -> String {
    let files: Vec<String> = files.map(|file| format!(" {}", quoted(&file))).collect();
    let mut asks = Vec::new();
    if !files.is_empty() {
        asks.push(format!("stat -c '{format}'{} 2>/dev/null", files.concat()));
    }
    // `-H`: one that's a link itself, such as /sdcard, is followed.
    asks.extend(folders.map(|folder| {
        format!("find -H {} -type f -exec stat -c '{format}' {{}} + 2>/dev/null", quoted(&folder))
    }));
    asks.join("; ")
}

/// `text` as one word for the phone's shell, whatever is in it.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(args: &[&str], dir: &Path) -> Option<Plan> {
        let args = args.iter().map(|arg| (*arg).to_owned()).collect();
        Plan::of(&AdbCommand { args, forward: None }, dir)
    }

    fn write(dir: &Path, name: &str, size: usize) {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![7; size]).unwrap();
    }

    fn at(step: Step, done: u64, total: u64) -> Option<Progress> {
        Some(Progress { step, done, total: Some(total) })
    }

    /// As Android 16 writes it, wrapped where it wraps, with a store's session beside it.
    fn dump(created: u64, copied: &str, sealed: bool) -> String {
        format!(
            "Active install sessions:\n  Active Session 1203:\n    userId=0 mOriginalInstallerUid=10100 \
             installerPackageName=com.android.vending\n    mInstallerUid=10100 createdMillis=1766900000000 \
             updatedMillis=1766900000000 committedMillis=0\n    mode=1 installFlags=0x400012 sizeBytes=5000 \
             appPackageName=com.example.store\n    mClientProgress=0.9 mProgress=0.72 mCommitted=false \
             mSealed=false\n\n  Active Session 77:\n    userId=0 mOriginalInstallerUid=2000 \
             mInstallerUid=2000\n    createdMillis={created} updatedMillis={created} committedMillis=0 \
             stageDir=/data/app/vmdl77.tmp stageCid=null\n    mode=1 installFlags=0x400032 installLocation=1 \
             installReason=0 installScenario=0\n    sizeBytes=4000 appPackageName=null appIcon=false \
             appLabel=null\n    mClientProgress={copied} mProgress=0.5 mCommitted={sealed} \
             mPreapprovalRequested=false mSealed={sealed}\n    mDestroyed=false mFds=0 mBridges=1\n\n\
             Historical install sessions:\n  Session 5:\n    createdMillis=1999999999000 sizeBytes=4000\n    \
             mClientProgress=1.0 mSealed=true\n"
        )
    }

    #[test]
    fn an_install_copies_and_then_installs() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "App.APK", 4000);
        let plan = plan(&["install", "-r", "App.APK"], dir.path()).unwrap();
        assert_eq!(plan, Plan::Install { total: 4000 });
        assert_eq!(plan.opening().as_deref(), Some("date +%s"));
        let mut watch = plan.open("1766920000\n").unwrap();
        assert_eq!(watch.ask(), Some("dumpsys package installs"));
        // Not there yet, or left by an install that was stopped earlier.
        assert_eq!(watch.read(""), None);
        assert_eq!(watch.read(&dump(1766919999999, "0.4", false)), None);
        let created = 1766920000400;
        assert_eq!(watch.read(&dump(created, "0.0", false)), at(Step::CopyingToPhone, 0, 4000));
        assert_eq!(watch.read(&dump(created, "0.56", false)), at(Step::CopyingToPhone, 2240, 4000));
        // Added up from many small parts, it can come out over 1.
        assert_eq!(watch.read(&dump(created, "1.0000012", false)), at(Step::CopyingToPhone, 4000, 4000));
        assert_eq!(watch.read(&dump(created, "1.0", true)), at(Step::Installing, 4000, 4000));
        assert_eq!(watch.read("Active install sessions:\n"), at(Step::Installing, 4000, 4000));
    }

    #[test]
    fn the_newest_of_two_installs_of_the_same_size_counts() {
        let one = dump(1766920001000, "0.9", false);
        let two = dump(1766920009000, "0.1", false);
        let both = one.split("Historical").next().unwrap().to_owned() + &two;
        assert_eq!(install_session(&both, 4000, 1766920000).unwrap().copied, 0.1);
        assert!(install_session(&dump(1766920001000, "NaN", false), 4000, 0).is_none());
        assert!(install_session(&dump(1766920001000, "0.1", false), 4001, 0).is_none());
    }

    #[test]
    fn an_install_that_cant_be_followed_isnt() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.apk", 10);
        write(dir.path(), "b.apk", 20);
        write(dir.path(), "empty.apk", 0);
        for args in [
            &["install", "missing.apk"][..],
            &["install", "empty.apk"],
            &["install", "--fastdeploy", "a.apk"],
            &["install", "a.apk", "-r"],
            &["install"],
            &["install-multiple", "-r"],
            &["install-multi-package", "a.apk", "b.apk"],
            &["shell", "pm install a.apk"],
            &["logcat"],
        ] {
            assert_eq!(plan(args, dir.path()), None, "{args:?}");
        }
        let both = plan(&["install-multiple", "-r", "a.apk", "b.apk"], dir.path());
        assert_eq!(both, Some(Plan::Install { total: 30 }));
        // A phone that doesn't say its time.
        assert!(both.unwrap().open("date: not found\n").is_none());
    }

    #[test]
    fn a_push_counts_what_has_arrived_and_not_what_was_there() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "it's.bin", 1000);
        write(dir.path(), "music/a/1.mp3", 300);
        write(dir.path(), "music/2.mp3", 200);
        let args = ["push", "-z", "none", "it's.bin", "music", "/sdcard/Download/"];
        let plan = plan(&args, dir.path()).unwrap();
        assert_eq!(plan.opening().unwrap(), "date +%s; [ -d '/sdcard/Download/' ] && echo folder");
        let mut watch = plan.open("500\nfolder\n").unwrap();
        assert_eq!(
            watch.ask().unwrap(),
            r"stat -c '%Z %s' '/sdcard/Download/it'\''s.bin' 2>/dev/null; find -H '/sdcard/Download/music' -type f -exec stat -c '%Z %s' {} + 2>/dev/null"
        );
        assert_eq!(watch.read(""), None);
        assert_eq!(watch.read("499 1000\n"), None, "an older copy");
        assert_eq!(watch.read("501 400\r\n"), at(Step::CopyingToPhone, 400, 1500));
        assert_eq!(watch.read("501 1000\n499 300\n502 50\n"), at(Step::CopyingToPhone, 1050, 1500));
        // More than there was to send: something else writes there.
        let more = Progress { step: Step::CopyingToPhone, done: 9000, total: None };
        assert_eq!(watch.read("501 9000\n"), Some(more));
    }

    #[test]
    fn a_push_to_a_new_name_is_looked_for_there() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.txt", 5);
        write(dir.path(), "folder/b.txt", 5);
        let ask =
            |args: &[&str]| plan(args, dir.path()).unwrap().open("5\n").unwrap().ask().unwrap().to_owned();
        assert_eq!(ask(&["push", "a.txt", "/sdcard/b.txt"]), "stat -c '%Z %s' '/sdcard/b.txt' 2>/dev/null");
        assert!(ask(&["push", "folder", "/sdcard/new"]).starts_with("find -H '/sdcard/new' "));
        for args in [
            &["push", "a.txt"][..],
            &["push", "--sync", "a.txt", "/x"],
            &["push", "-n", "a.txt", "/x"],
            &["push", "--new-option", "a.txt", "/x"],
            &["push", "missing", "/x"],
        ] {
            assert_eq!(plan(args, dir.path()), None, "{args:?}");
        }
    }

    #[test]
    fn a_pull_counts_the_files_on_this_pc() {
        let dir = tempfile::tempdir().unwrap();
        let old = SystemTime::now() - Duration::from_secs(600);
        write(dir.path(), "DCIM/old.jpg", 5000);
        let file = fs::File::options().write(true).open(dir.path().join("DCIM/old.jpg")).unwrap();
        file.set_modified(old).unwrap();
        drop(file);

        let plan = plan(&["pull", "/sdcard/DCIM/", "/sdcard/a.txt", "."], dir.path()).unwrap();
        assert_eq!(plan.opening(), None);
        let mut watch = plan.open("").unwrap();
        let ask = watch.ask().unwrap();
        assert!(ask.starts_with("find -H '/sdcard/DCIM/' -type f"), "{ask}");
        assert!(ask.ends_with("; echo all"), "{ask}");
        assert_eq!(watch.read("300\n600\n100\nall\n"), None, "nothing has come");
        assert_eq!(watch.ask(), None, "it's asked once");
        write(dir.path(), "DCIM/Camera/1.jpg", 300);
        assert_eq!(watch.read(""), at(Step::CopyingToPc, 300, 1000));
        write(dir.path(), "a.txt", 100);
        assert_eq!(watch.read(""), at(Step::CopyingToPc, 400, 1000));
    }

    #[test]
    fn a_pull_of_unknown_size_still_says_how_much_came() {
        let dir = tempfile::tempdir().unwrap();
        for answer in ["", "300\n60", "300\nfind: bad\nall\n", "all\n"] {
            let to = dir.path().join("new name");
            let mut watch = plan(&["pull", "/sdcard/a", "new name"], dir.path()).unwrap().open("").unwrap();
            assert_eq!(watch.read(answer), None);
            write(dir.path(), "new name", 70);
            let expected = Progress { step: Step::CopyingToPc, done: 70, total: None };
            assert_eq!(watch.read(""), Some(expected), "{answer:?}");
            fs::remove_file(to).unwrap();
        }
        for args in [&["pull"][..], &["pull", "/"], &["pull", "/sdcard/."], &["pull", "-a", "/x"]] {
            assert_eq!(plan(args, dir.path()), None, "{args:?}");
        }
    }

    #[test]
    fn a_folder_too_big_to_look_at_each_time_isnt_followed() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..=MAX_ENTRIES {
            write(dir.path(), &format!("many/{i}"), 1);
        }
        assert_eq!(plan(&["push", "many", "/sdcard/"], dir.path()), None);
    }

    #[test]
    fn the_speed_is_that_of_the_last_seconds() {
        let mut meter = Meter::default();
        let second = Duration::from_secs;
        assert_eq!(meter.add(second(0), 1000), None);
        assert_eq!(meter.add(second(1), 2000), None, "too soon to say");
        assert_eq!(meter.add(second(2), 3000), Some(1000));
        for at in 3..=20 {
            meter.add(second(at), 3000);
        }
        assert_eq!(meter.add(second(21), 3000), Some(0), "it stands still");
        for at in 22..=40 {
            meter.add(second(at), 3000 + (at - 21) * 500);
        }
        assert_eq!(meter.add(second(41), 13000), Some(500));
        assert_eq!(meter.add(second(42), 10), None, "it began again");
        assert!(meter.0.len() < 10);
    }
}
