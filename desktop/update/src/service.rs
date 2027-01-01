// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Installing the latest release, with administrator rights: what the update task runs as SYSTEM,
//! and what the administrator prompt runs where there's no task.
//!
//! It takes nothing from the user: it reads the signed feed itself, installs only an official
//! build that's newer than the installed one and matches its SHA-256, and runs a copy of the
//! installer that only administrators can change. What it did goes to `update.log` and
//! `update-result.json` in the install folder.

use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use crate::{
    download::download_verified,
    feed, installed,
    offer::{self, Update},
    previous::{self, Why},
    result::{self, Outcome},
    shared::{self, Answer, Ask},
    swap::Swapped,
    version::{self, Channel},
    watch::Awake,
    win::{hold, http, process::Process, registry, scope},
};

/// What the task runs.
pub const SERVICE_ARG: &str = "--service";
/// What the administrator prompt runs: `--elevated <channel>`, or with what [`Ask::GoBack`] says.
pub const ELEVATED_ARG: &str = "--elevated";
/// How the folders this downloads into start.
const SERVICE_DIR_PREFIX: &str = "nectarlink-update-";
/// How long to wait for the app's answer: the trial, and copying the data for it.
const ANSWER_WITHIN: Duration = Duration::from_secs(180);
/// What setup says when it can't unpack beside the version that runs (`nectarlink.nsi`): the folder
/// has to be made new first, which ends the app.
const NO_ROOM_FOR_A_TRIAL: i32 = 4;
/// How long setup may take, each time. Longer than on any slow disk: something it started hangs.
const SETUP_WITHIN: Duration = Duration::from_secs(if cfg!(feature = "test-feed") { 100 } else { 15 * 60 });
/// Has setup install for this account only, without an administrator (`nectarlink.nsi`).
pub const ONLY_ME_SWITCH: &str = "/ONLYME";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The task's job.
pub fn run_task() -> ExitCode {
    let Some(install) = Install::here(true) else { return ExitCode::FAILURE };
    // Without a task, the app starts this itself, maybe while one runs. What's asked for stays then.
    let turn = scope::only_me().then(|| installed::take_service_turn(&install.dir));
    if matches!(turn, Some(Err(_))) {
        return ExitCode::FAILURE;
    }
    let asked = shared::take_ask();
    install.tidy();
    match asked {
        Some(Ask::RanWell(version)) => return install.ran_well(&version),
        Some(Ask::GoBack(version, why)) => return install.go_back(&version, why),
        Some(Ask::Tidy) => return ExitCode::SUCCESS,
        None => {}
    }
    if let Some(why) = shared::machine_auto().refusal() {
        install.log(why);
        // The app that asked waits to hear.
        install.note("", Outcome::Refused);
        return ExitCode::SUCCESS;
    }
    install.latest(shared::read_service_channel())
}

/// The same after the administrator prompt, on the channel the user follows.
pub fn run_elevated(channel: &str) -> ExitCode {
    if scope::only_me() {
        return ExitCode::FAILURE;
    }
    Install::here(false).map_or(ExitCode::FAILURE, |install| {
        // Without the task, nobody else does.
        install.tidy();
        install.latest(Channel::parse(channel))
    })
}

/// Going back after the administrator prompt, where there's no task.
pub fn run_elevated_ask(what: &str, version: &str) -> ExitCode {
    if scope::only_me() {
        return ExitCode::FAILURE;
    }
    match (Install::here(false), Ask::parse(&format!("{what} {version}"))) {
        (Some(install), Some(Ask::GoBack(version, why))) => install.go_back(&version, why),
        _ => ExitCode::FAILURE,
    }
}

/// The installation this program belongs to.
struct Install {
    dir: PathBuf,
    /// The version that's installed.
    version: String,
    /// The task does this, maybe for an app nobody asked: that can have it wait ([`hold`]).
    by_task: bool,
}

impl Install {
    fn here(by_task: bool) -> Option<Install> {
        let (dir, version) = (installed::own_folder()?, registry::installed_version()?);
        let install = Install { dir, version, by_task };
        http::name_as(&install.version);
        Some(install)
    }

    fn log(&self, message: &str) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let line = format!("[{}] {message}\n", now.map_or(0, |d| d.as_secs()));
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("update.log"))
            .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
    }

    fn note(&self, to: &str, outcome: Outcome) {
        if let Err(e) = result::note(&self.dir, &self.version, to, outcome) {
            self.log(&format!("couldn't note the result: {e}"));
        }
    }

    /// It stops here, with the version that's installed as it was.
    fn stopped(&self, to: &str, outcome: Outcome, why: &str) -> ExitCode {
        self.log(&if to.is_empty() { why.to_owned() } else { format!("{to} not installed: {why}") });
        self.note(to, outcome);
        ExitCode::FAILURE
    }

    /// Removes the version before once it was kept long enough, and puts an updater back where the
    /// tasks look for it when it's gone from there. Those that made way for another go.
    fn tidy(&self) {
        installed::heal(&self.dir);
        installed::sweep(&self.dir);
        if previous::read().is_some_and(|previous| previous.until <= previous::unix_now()) {
            self.log("the version before was kept long enough");
            installed::forget_previous(&self.dir);
        }
    }

    /// The installed version ran properly: nothing goes back by itself any more, and the updater
    /// that came with it takes over. Any user can say so; at worst **Go back** has to be clicked.
    fn ran_well(&self, version: &str) -> ExitCode {
        if version != self.version || previous::note_ran_well().is_err() {
            return ExitCode::FAILURE;
        }
        if installed::take_over(&self.dir) { ExitCode::SUCCESS } else { ExitCode::FAILURE }
    }

    /// Goes back to `version`, if it's the one that's kept and that's still allowed.
    fn go_back(&self, version: &str, why: Why) -> ExitCode {
        // Offline, what the feeds said before counts. The user waits for this.
        let mut again = feed::Again::soon();
        let heard = [Channel::Stable, Channel::Nightly]
            .into_iter()
            .filter_map(|channel| fetch(channel, &mut again).ok().flatten()?.oldest_ok)
            .fold(None, |oldest, heard| previous::newest(oldest, Some(heard)));
        let oldest_ok = previous::oldest_ok(heard);
        let kept = previous::read();
        let now = previous::unix_now();
        if let Err(no) = previous::may_go_back(version, why, kept.as_ref(), now, oldest_ok.as_deref()) {
            self.log(&format!("not going back to {version}: {no}"));
            self.note("", Outcome::Refused);
            return ExitCode::FAILURE;
        }
        self.log(&format!("going back to {version}"));
        match installed::go_back(&self.dir, version, why) {
            Ok(Swapped::Done) => {
                self.log(&format!("{version} is back"));
                ExitCode::SUCCESS
            }
            Ok(_) => self.stopped("", Outcome::InUse, "some files were in use"),
            Err(e) => self.stopped("", Outcome::Other, &format!("couldn't go back: {e}")),
        }
    }

    /// The newest build on `channel`, or, when neither place can be reached (a PC going to sleep, or
    /// a proxy only the user's account knows), the update whose signed feed the app left beside its
    /// download. The app waits for this with its window open, so the places get seconds at first,
    /// and the usual time only when there's nothing left to go by.
    fn find(&self, channel: Channel) -> Result<Option<Update>, String> {
        let suffixes = offer::install_suffixes();
        let latest = |again: &mut feed::Again| {
            offer::latest_for(channel, &self.version, suffixes, |channel| {
                let found = fetch(channel, again)?;
                previous::oldest_ok(found.as_ref().and_then(|found| found.oldest_ok.clone()));
                Ok(found)
            })
        };
        let left = || -> Result<Update, String> {
            let keys = nectarlink_feed_signature::PINNED;
            let (update, oldest_ok) =
                offer::left_update(&shared::staging_dir(), channel, &self.version, suffixes, keys)?;
            previous::oldest_ok(oldest_ok);
            Ok(update)
        };
        let mut again = feed::Again::soon();
        let soon = latest(&mut again);
        offer::or_left(soon, again.answered(), left, || latest(&mut feed::Again::both()))
    }

    fn latest(&self, channel: Option<Channel>) -> ExitCode {
        // The app that asked knows that this runs. Windows says it started the task either way.
        self.note("", Outcome::Unpacking);
        let channel = channel.unwrap_or_else(|| version::channel_of(&self.version));
        let update = match self.find(channel) {
            Ok(Some(update)) => update,
            Ok(None) => {
                self.log("up to date");
                self.note("", Outcome::Refused);
                return ExitCode::SUCCESS;
            }
            Err(e) => return self.stopped("", Outcome::Check, &format!("couldn't check: {e}")),
        };
        let to = &update.version;
        if previous::bad_version().as_ref() == Some(to) {
            return self.stopped(to, Outcome::Refused, "this PC went back from it; waiting for a newer one");
        }
        if let Err(why) =
            offer::service_accepts_for(&update, channel, &self.version, offer::install_suffixes())
        {
            return self.stopped(to, Outcome::Refused, why);
        }
        let dir = if scope::only_me() { own_service_dir(&shared::staging_dir()) } else { service_dir() };
        let dir = match dir {
            Ok(dir) => dir,
            Err(e) => {
                return self.stopped(to, Outcome::NoFolder, &format!("no folder for the download: {e}"));
            }
        };
        let installed = self.install(&update, &dir);
        let _ = std::fs::remove_dir_all(&dir);
        installed
    }

    fn install(&self, update: &Update, dir: &Path) -> ExitCode {
        let to = &update.version;
        // Held until setup is done with it, so what was checked is what runs, both times.
        let verified = match download_verified(update, dir) {
            Ok(verified) => verified,
            Err(e) => return self.stopped(to, Outcome::Download, &e),
        };
        if let Err(stopped) = self.unpack_and_try(&verified.path, to) {
            return stopped;
        }
        self.log(&format!("installing {to}"));
        self.note(to, Outcome::Installing);
        match setup(&verified.path, None) {
            // It wrote that it's finished.
            Ok(Some(0)) => ExitCode::SUCCESS,
            Ok(code) => self.setup_failed(to, code),
            Err(e) => self.stopped(to, Outcome::NotStarted, &format!("couldn't start the installer: {e}")),
        }
    }

    /// Setup stopped. It wrote why, unless something ended it.
    fn setup_failed(&self, to: &str, code: Option<i32>) -> ExitCode {
        let wrote = result::last(&self.dir).map(|last| last.outcome).filter(|outcome| outcome.is_final());
        let why = code.map_or_else(
            || format!("setup didn't end within {} s, so it was ended", SETUP_WITHIN.as_secs()),
            |code| format!("setup ended with {code}"),
        );
        self.stopped(to, wrote.unwrap_or(Outcome::Other), &why)
    }

    /// Has the checked installer unpack beside the version that runs, and waits until the app tried
    /// that. The error is the exit code: it's over, mostly as if there had been no update.
    fn unpack_and_try(&self, installer: &Path, to: &str) -> Result<(), ExitCode> {
        self.note(to, Outcome::Unpacking);
        match setup(installer, Some("/UNPACK")) {
            // A setup without this updater doesn't know how to unpack only, and did all of it.
            Ok(Some(0) | None) if registry::installed_version().as_deref() == Some(to) => {
                self.log(&format!("{to} is installed, and does its updates without this program"));
                self.note(to, Outcome::Worked);
                installed::clean_out(&self.dir);
                return Err(ExitCode::SUCCESS);
            }
            Ok(Some(0)) => {}
            Ok(Some(NO_ROOM_FOR_A_TRIAL)) => {
                // With a trial the app says until the last moment that it isn't a good one.
                if self.by_task && hold::update_held() {
                    return Err(self.stopped(to, Outcome::PutOff, "somebody uses the PC again"));
                }
                self.log("installing without a trial");
                return Ok(());
            }
            Ok(code) => return Err(self.setup_failed(to, code)),
            Err(e) => {
                let why = format!("couldn't start the installer: {e}");
                return Err(self.stopped(to, Outcome::NotStarted, &why));
            }
        }
        self.log(&format!("unpacked {to}; waiting for its trial"));
        self.ask_for_a_trial(to).map_err(|outcome| {
            // The room it takes, and what a setup run by hand would go on with.
            if let Err(e) = setup(installer, Some("/DISCARD")) {
                self.log(&format!("couldn't remove what was unpacked: {e}"));
            }
            let why = match outcome {
                Outcome::Trial => "it doesn't run here",
                Outcome::PutOff => "somebody uses the PC again",
                _ => "nobody tried it",
            };
            self.stopped(to, outcome, why)
        })
    }

    /// Says that `to` is unpacked and waits for the app's answer (its `updater/trial.rs`).
    fn ask_for_a_trial(&self, to: &str) -> Result<(), Outcome> {
        let file = shared::trial_file();
        // One from before isn't about this one, even for the same version.
        if file.symlink_metadata().is_ok() {
            std::fs::remove_file(&file).map_err(|_| Outcome::NoAnswer)?;
        }
        self.note(to, Outcome::Unpacked);
        let mut asked = Awake::start();
        while asked.elapsed() < ANSWER_WITHIN {
            std::thread::sleep(Duration::from_millis(500));
            match shared::read_small_file(&file).and_then(|answer| shared::read_trial_answer(&answer, to)) {
                Some(Answer::Runs) => return Ok(()),
                Some(Answer::DoesntRun) => return Err(Outcome::Trial),
                Some(Answer::Later) => return Err(Outcome::PutOff),
                None => {}
            }
        }
        Err(Outcome::NoAnswer)
    }
}

#[cfg(not(feature = "test-feed"))]
fn fetch(channel: Channel, again: &mut feed::Again) -> Result<Option<feed::Feed>, String> {
    feed::fetch(channel, http::HTTP, again)
}

#[cfg(feature = "test-feed")]
fn fetch(channel: Channel, _again: &mut feed::Again) -> Result<Option<feed::Feed>, String> {
    let Some(text) = crate::test_feed::read(channel.as_str())? else { return Ok(None) };
    feed::checked(&text, channel).map(Some)
}

/// Runs setup silently and waits for its exit code. `None`: it didn't end in time, and was ended. A
/// swap it was in is finished by the task for that. Not from the install folder: setup can't put a
/// new folder in place of one something runs in.
fn setup(installer: &Path, argument: Option<&str>) -> std::io::Result<Option<i32>> {
    let mut cmd = std::process::Command::new(installer);
    cmd.arg("/S").args(scope::only_me().then_some(ONLY_ME_SWITCH)).args(argument);
    cmd.creation_flags(CREATE_NO_WINDOW);
    if let Some(folder) = installer.parent() {
        cmd.current_dir(folder);
    }
    let setup = Process::of(cmd.spawn()?);
    let code = setup.exit_code(SETUP_WITHIN);
    if code.is_none() {
        setup.end();
    }
    Ok(code.map(|code| code as i32))
}

/// Removes the folders earlier runs downloaded into: only ours, never through
/// a link. On Windows only folders that only administrators can change, the
/// way [`service_dir`] makes them: users may add folders to Windows' `Temp`,
/// and theirs are left alone.
fn remove_old_service_dirs(parent: &Path) {
    let Ok(entries) = std::fs::read_dir(parent) else { return };
    for entry in entries.flatten() {
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink());
        if is_dir
            && entry.file_name().to_string_lossy().starts_with(SERVICE_DIR_PREFIX)
            && made_by_service(&entry.path())
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Made by [`service_dir`]: only administrators can change it.
fn made_by_service(dir: &Path) -> bool {
    crate::win::admin_folder::is_admin_only(dir)
}

/// A name for a new download folder nobody can guess.
fn new_service_dir_name() -> std::io::Result<String> {
    let mut random = [0u8; 8];
    if !crate::win::secure_random(&mut random) {
        return Err(std::io::Error::other("no secure random source"));
    }
    Ok(format!("{SERVICE_DIR_PREFIX}{}", random.iter().map(|b| format!("{b:02x}")).collect::<String>()))
}

/// Where [`service_dir`] may make its folder, best first: Windows' own
/// `SystemTemp` (Windows 11, and Windows 10 updated since 2023), then
/// Windows' `Temp`, where users may add things but can't change or remove
/// what others made there. Both under the Windows folder as Windows reports
/// it. Never the user's temp folder, which they can change, nor anywhere the
/// environment points.
fn service_parents(windows: &Path) -> [PathBuf; 2] {
    [windows.join("SystemTemp"), windows.join("Temp")]
}

/// A new, empty folder for the download that only SYSTEM and administrators
/// can change, in the first of [`service_parents`] that only they can
/// change too. None at all: the update isn't installed. Earlier runs' folders
/// there are removed first.
fn service_dir() -> std::io::Result<PathBuf> {
    use crate::win::admin_folder;
    let windows =
        admin_folder::windows_dir().ok_or_else(|| std::io::Error::other("Windows didn't say where it is"))?;
    let name = new_service_dir_name()?;
    let mut tried = Vec::new();
    for parent in service_parents(&windows) {
        if !admin_folder::is_admin_only(&parent) {
            tried.push(format!("{}: missing, or others can change it", parent.display()));
            continue;
        }
        remove_old_service_dirs(&parent);
        match admin_folder::create(&parent, &name) {
            Ok(dir) => return Ok(dir),
            Err(e) => tried.push(e.to_string()),
        }
    }
    Err(std::io::Error::other(tried.join("; ")))
}

/// The same for an installation that's only this account's, beside the app's own downloads. Other
/// programs of the account could change what's in it, but not the installer while it's held
/// ([`crate::download::Verified`]); and it gets no more rights than they have.
fn own_service_dir(staging: &Path) -> std::io::Result<PathBuf> {
    let parent = staging.parent().ok_or_else(|| std::io::Error::other("no folder for updates"))?;
    std::fs::create_dir_all(parent)?;
    for entry in std::fs::read_dir(parent)?.flatten() {
        // A link isn't a folder here, so nothing is followed.
        if entry.file_type().is_ok_and(|kind| kind.is_dir())
            && entry.file_name().to_string_lossy().starts_with(SERVICE_DIR_PREFIX)
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let dir = parent.join(new_service_dir_name()?);
    std::fs::create_dir(&dir)?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_accounts_own_download_folder_is_new_each_time_and_clears_the_last() {
        let data = tempfile::tempdir().unwrap();
        let staging = data.path().join("update").join("updates");
        let first = own_service_dir(&staging).unwrap();
        std::fs::write(first.join("setup.exe"), "x").unwrap();
        std::fs::write(data.path().join("update").join("update-channel"), "stable").unwrap();
        let second = own_service_dir(&staging).unwrap();
        assert!(!first.exists() && second.is_dir() && first != second);
        assert!(data.path().join("update").join("update-channel").is_file());
    }

    #[test]
    fn the_service_folder_is_under_the_windows_folder_and_never_the_users_temp() {
        let parents = service_parents(Path::new(r"C:\Windows"));
        assert_eq!(parents, [PathBuf::from(r"C:\Windows\SystemTemp"), PathBuf::from(r"C:\Windows\Temp")]);
        let windows = crate::win::admin_folder::windows_dir().unwrap();
        let user_temp = std::env::temp_dir();
        for parent in service_parents(&windows) {
            assert!(parent.starts_with(&windows), "{}", parent.display());
            assert!(!parent.starts_with(&user_temp), "{}", parent.display());
        }
    }

    #[test]
    fn download_folders_someone_else_made_are_left_alone() {
        let parent = tempfile::tempdir().unwrap();
        let theirs = parent.path().join(format!("{SERVICE_DIR_PREFIX}0011223344556677"));
        std::fs::create_dir(&theirs).unwrap();
        std::fs::write(theirs.join("keep.txt"), "mine").unwrap();
        remove_old_service_dirs(parent.path());
        assert!(theirs.join("keep.txt").is_file());
    }

    #[test]
    fn download_folder_names_are_new_each_time() {
        let a = new_service_dir_name().unwrap();
        let b = new_service_dir_name().unwrap();
        assert!(a.starts_with(SERVICE_DIR_PREFIX) && a.len() == SERVICE_DIR_PREFIX.len() + 16, "{a}");
        assert_ne!(a, b);
    }
}
