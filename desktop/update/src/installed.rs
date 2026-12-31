// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What setup has the updater do in the install folder, with administrator rights: swap the
//! files, finish a swap that was cut off, and put a new updater into use.
//!
//! Should setup be ended while files are swapped (a shutdown, a power cut), the app may not
//! start any more. So before the first file moves, `HKLM\Software\Nectarlink` says that it's
//! under way, and the task for that ([`tasks::FINISH`]) runs this program as SYSTEM, right then and
//! after the next start or sign-in, until it's done. Only where nobody but administrators can
//! change the folder; elsewhere running setup again finishes it.
//!
//! Setup registers the tasks, once, and this program never does: they run [`IN_USE`], a file each
//! updater takes the place of. A program that registers tasks for itself looks like malware to a
//! virus scanner, and Defender said so of 0.1.8-nightly.10.
//!
//! For an installation that's only one account's all of this runs as that account, with its notes
//! under its own key and no tasks ([`crate::win::scope`]).

use std::{
    fs::File,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::GENERIC_WRITE,
        Storage::FileSystem::{FILE_FLAG_DELETE_ON_CLOSE, MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW},
    },
    core::{HSTRING, PCWSTR},
};

use crate::{
    previous,
    result::{self, Outcome},
    swap::{self, APP_EXE, PREVIOUS, Swapped},
    tasks,
    watch::Awake,
    win::{
        process,
        registry::{self, KEY, UNINSTALL_KEY},
        scope, unlock_users, update_off,
    },
};

/// `--swap --dir <folder> --to <version> --oldest-ok <version> --admin-only <0|1>`: setup's step
/// once `new` is whole.
pub const SWAP_ARG: &str = "--swap";
/// `--finish [--dir <folder>]`: goes on with a swap that was cut off.
pub const FINISH_ARG: &str = "--finish";
/// `--register --dir <folder> --admin-only <0|1>`: setup's step at its end, before the tasks.
pub const REGISTER_ARG: &str = "--register";

/// A file was held, and every file is as it was.
const UNDONE: u8 = 3;
/// A file was held, and not everything could be put back. It's finished at the next start.
const STUCK: u8 = 4;
const FAILED: u8 = 1;

/// Files are being swapped (one of [`Under`]), and the version that's put in place.
const UPDATING: &str = "Updating";
const UPDATING_TO: &str = "UpdatingTo";
/// Whether only administrators can change the folder, for whoever finishes it.
const UPDATING_ADMIN_ONLY: &str = "UpdatingAdminOnly";
/// In `updater` in the install folder, the updater in use: the app and the tasks start this one.
pub const IN_USE: &str = "nectarlink-updater.exe";
/// How the name of each starts: setup puts a new one beside it, with a hash of what's in it.
const ANY_UPDATER: &str = "nectarlink-updater";
/// Where 0.1.8-nightly.10 kept which one is in use.
const UPDATER: &str = "Updater";
/// Which tasks setup registered, for the folder (`nectarlink.nsi`, `RegisterTasks`).
const TASKS_FOR: &str = "TasksFor";

/// What an updater needs to know to watch and go back. One in use without it is replaced at once.
const UPDATER_LEVEL: &str = "UpdaterLevel";
const LEVEL: u32 = 3;

/// What's under way while files are swapped, as [`UPDATING`] has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Under {
    Update = 1,
    /// The new version never ran properly.
    WentBack = 2,
    /// The user asked for the version before.
    TakenBack = 3,
    /// The new files are in place, and setup hasn't got to its last step.
    Registering = 4,
}

impl Under {
    fn way() -> Option<Under> {
        match registry::number(KEY, UPDATING)? {
            1 => Some(Under::Update),
            2 => Some(Under::WentBack),
            3 => Some(Under::TakenBack),
            4 => Some(Under::Registering),
            _ => None,
        }
    }
}

/// The install folder this program is in: `<folder>\updater\nectarlink-updater.exe`.
pub fn own_folder() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let updater = exe.parent()?;
    updater.file_name()?.eq_ignore_ascii_case("updater").then(|| updater.parent().map(Path::to_owned))?
}

/// Whether files are being swapped, or were when that was cut off.
pub fn under_way() -> bool {
    Under::way().is_some()
}

/// Held while files are swapped, so nothing else goes on with it meanwhile. It goes by itself.
fn take_turn(dir: &Path) -> std::io::Result<File> {
    take(dir, "update.busy")
}

/// Held while the updater does what the update task does, for an installation without tasks:
/// Windows runs only one of a task.
pub fn take_service_turn(dir: &Path) -> std::io::Result<File> {
    take(dir, "service.busy")
}

fn take(dir: &Path, name: &str) -> std::io::Result<File> {
    std::fs::OpenOptions::new()
        .access_mode(GENERIC_WRITE.0)
        .write(true)
        .create(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
        .open(dir.join(name))
}

/// [`take_turn`], for what has to be done now: the task that finishes updates may look in for a
/// moment at a sign-in.
fn take_turn_soon(dir: &Path) -> Result<File, String> {
    let mut tries = 50;
    loop {
        match take_turn(dir) {
            Err(_) if tries > 0 => tries -= 1,
            turn => return turn.map_err(|e| e.to_string()),
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Has the drive of `dir` write what it still only has in memory: after a power cut a file
/// renamed into place could otherwise be there and empty.
fn flush_drive(dir: &Path) {
    use std::path::{Component, Prefix};
    if let Some(Component::Prefix(prefix)) = dir.components().next()
        && let Prefix::Disk(letter) = prefix.kind()
        && let Ok(drive) =
            std::fs::OpenOptions::new().write(true).open(format!(r"\\.\{}:", char::from(letter)))
    {
        let _ = drive.sync_all();
    }
}

/// The same for every file in `folder`: writing a whole drive takes an administrator.
fn flush_files(folder: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            flush_files(&entry.path())?;
        } else {
            std::fs::OpenOptions::new().write(true).open(entry.path())?.sync_all()?;
        }
    }
    Ok(())
}

/// Deletes a file that's still in use at the next restart.
#[allow(unsafe_code)]
pub fn delete_at_restart(path: &Path) {
    // SAFETY: a valid string; without a new name the file is deleted.
    let _ =
        unsafe { MoveFileExW(&HSTRING::from(path.as_os_str()), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
}

fn code(result: Result<Swapped, String>) -> ExitCode {
    match result {
        Ok(Swapped::Done) => ExitCode::SUCCESS,
        Ok(Swapped::Undone | Swapped::OldAgain) => ExitCode::from(UNDONE),
        Ok(Swapped::Stuck | Swapped::Missing) => ExitCode::from(STUCK),
        Err(_) => ExitCode::from(FAILED),
    }
}

/// Puts `new` in the place of what's in `dir`. The app isn't running any more. The version that
/// was there is kept, for a while.
///
/// `oldest_ok` is the oldest version that may run, as far as `version` knows: a PC that has it by
/// hand and is offline must not go back below that either.
pub fn swap(dir: &Path, version: &str, oldest_ok: &str, admin_only: bool) -> ExitCode {
    code(try_swap(dir, version, oldest_ok, admin_only))
}

fn try_swap(dir: &Path, version: &str, oldest_ok: &str, admin_only: bool) -> Result<Swapped, String> {
    let _turn = take_turn_soon(dir)?;
    not_cut_off()?;
    // The tasks run this one from here on, also should the rest be cut off. If something keeps it from
    // starting there, that's no reason not to install: the app says so, and opens the download page.
    let _ = heal(dir);
    previous::oldest_ok(previous::believable(Some(oldest_ok.to_owned()), version));
    previous::forget();
    swap::clear(dir, PREVIOUS, delete_at_restart).map_err(|e| format!("the version before last: {e}"))?;
    swap::prepare(dir).map_err(|e| format!("what's new: {e}"))?;
    if scope::only_me() {
        flush_files(&dir.join(swap::NEW)).map_err(|e| format!("what's new, on the disk: {e}"))?;
    }
    begin(dir, Under::Update, version, admin_only)?;
    go_on(dir, Under::Update, false)
}

/// One that was cut off has to be finished first: the folder has half of each version.
fn not_cut_off() -> Result<(), String> {
    Under::way().map_or(Ok(()), |under| Err(format!("{under:?} was cut off and isn't finished")))
}

/// Before the first file moves: what makes sure that it's finished.
fn begin(dir: &Path, under: Under, version: &str, admin_only: bool) -> Result<(), String> {
    registry::set_text(KEY, UPDATING_TO, version)?;
    registry::set_number(KEY, UPDATING_ADMIN_ONLY, admin_only.into())?;
    registry::set_number(KEY, UPDATING, under as u32)?;
    registry::flush();
    flush_drive(dir);
    if admin_only {
        // It waits beside this one: setup may be ended with no start or sign-in for weeks.
        tasks::start(tasks::FINISH);
    }
    Ok(())
}

/// Where Windows keeps what it runs once at the account's next sign-in, and the name setup gives
/// ours (`nectarlink.nsi`, `SIGN_IN`).
const RUN_ONCE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
const SIGN_IN: &str = "NectarLink Update";

/// For a copy that's only one account's, which has no tasks: at the next sign-in the updater goes on
/// with what was cut off, and with watching a new version. Setup sees to that for the first sign-in
/// after an update, and the app, with this, for going back and for any later one. Never this
/// program for itself: that looks like malware to a virus scanner, as with tasks.
pub fn go_on_at_next_sign_in(dir: &Path) -> Result<(), String> {
    if !scope::only_me() {
        return Ok(());
    }
    registry::set_text(RUN_ONCE_KEY, SIGN_IN, &sign_in_command(dir))
}

fn sign_in_command(dir: &Path) -> String {
    format!("\"{}\" {}", dir.join("updater").join(IN_USE).display(), crate::watch::SIGN_IN_ARG)
}

/// Swaps the files, also when that was cut off before (`resumed`), and then notes what's there now.
fn go_on(dir: &Path, under: Under, resumed: bool) -> Result<Swapped, String> {
    let swapped = match under {
        Under::Update => swap::forward(dir, resumed),
        Under::WentBack | Under::TakenBack => swap::back(dir).map(|swapped| swapped.since(resumed)),
        Under::Registering => return Ok(Swapped::Done),
    };
    let swapped = swapped.map_err(|e| e.to_string())?;
    if matches!(swapped, Swapped::Stuck | Swapped::Missing) {
        return Ok(swapped);
    }
    flush_drive(dir);
    if swapped == Swapped::Done {
        match under {
            Under::Update => {
                #[cfg(feature = "test-feed")]
                crate::test_feed::maybe_break(&dir.join(APP_EXE));
                updated(dir);
                registry::set_number(KEY, UPDATING, Under::Registering as u32)?;
                registry::flush();
                return Ok(swapped);
            }
            Under::WentBack => is_back(dir, Outcome::WentBack),
            Under::TakenBack => is_back(dir, Outcome::TakenBack),
            Under::Registering => {}
        }
    }
    all_done();
    if under == Under::Update {
        // The version that's there stays, and this was about the new one. Only now: with the files
        // of the new one gone, a swap that's still under way would look finished.
        let _ = std::fs::remove_file(dir.join(swap::ADDED));
        if swapped == Swapped::OldAgain {
            let _ = swap::clear(dir, swap::NEW, delete_at_restart);
        }
    }
    Ok(swapped)
}

/// Nothing is left to finish.
fn all_done() {
    registry::remove(KEY, UPDATING);
    registry::remove(KEY, UPDATING_TO);
    registry::remove(KEY, UPDATING_ADMIN_ONLY);
    registry::flush();
}

/// Setup turned automatic updates off for a version before 0.1.8 after it failed a few times
/// (`HoldAutoUpdates` in `nectarlink.nsi`). A new one is in place, so they're on again. Setup's "off"
/// has a line end, so 5 bytes: one somebody chose has 3, and stays.
fn lift_hold() {
    if registry::number(KEY, "AutoUpdatesHeld") == Some(1) {
        let off = crate::shared::legacy_auto_file();
        if crate::shared::is_regular_file(&off) && off.metadata().is_ok_and(|meta| meta.len() == 5) {
            let _ = std::fs::remove_file(off);
        }
        registry::remove(KEY, "AutoUpdatesHeld");
    }
    registry::remove(KEY, "FailedUpdates");
}

/// A new version is in place, and Windows' list names it: from here on it's watched, and setup may
/// not get to its end. What it replaced stays, to go back to, when it can be gone back to.
fn updated(dir: &Path) {
    lift_hold();
    let before = registry::installed_version().unwrap_or_default();
    let Some(to) = registry::text(KEY, UPDATING_TO) else { return };
    previous::forgive(&to);
    // Cut off right after this was done.
    if before == to && previous::read().is_some() {
        let _ = previous::set_put_in_place(&to);
        return;
    }
    // Not the same version over itself, a repair: that says nothing about whether it runs. Nor a
    // first install, which left nothing.
    let put = previous::put_in_place();
    let whole = dir.join(PREVIOUS).join(APP_EXE).is_file();
    let kept = whole
        && before != to
        && previous::worth_keeping(&before, put.as_deref(), previous::oldest_known().as_deref())
        && previous::keep(&before).is_ok();
    if !kept {
        forget_previous(dir);
    }
    let _ = registry::set_text(UNINSTALL_KEY, "DisplayVersion", &to);
    let _ = previous::set_put_in_place(&to);
}

/// The version that was kept goes. With nothing kept, the task that watches finds nothing to do.
pub fn forget_previous(dir: &Path) {
    previous::forget();
    let _ = swap::clear(dir, PREVIOUS, delete_at_restart);
    let _ = std::fs::remove_file(dir.join(swap::ADDED));
}

/// A version without this updater was installed over the one that had it, and has a task of its own
/// again: what's left of this one goes. The program that runs now goes at the next restart.
pub fn clean_out(dir: &Path) {
    forget_previous(dir);
    previous::forget_put_in_place();
    let _ = std::fs::remove_file(dir.join(swap::FILES));
    tasks::remove(tasks::WATCH);
    tasks::remove(tasks::FINISH);
    // It runs a program that goes too.
    tasks::remove(tasks::PROMPTS);
    for name in [UPDATER, UPDATER_LEVEL, TASKS_FOR] {
        registry::remove(KEY, name);
    }
    for file in std::fs::read_dir(dir.join("updater")).into_iter().flatten().flatten() {
        if std::fs::remove_file(file.path()).is_err() {
            delete_at_restart(&file.path());
        }
    }
    let folder = dir.join("updater");
    if std::fs::remove_dir(&folder).is_err() {
        delete_at_restart(&folder);
    }
}

/// The version before is back in place: Windows' list names it again, and the one it replaced
/// isn't installed any more.
fn is_back(dir: &Path, outcome: Outcome) {
    let bad = registry::installed_version().unwrap_or_default();
    let version = registry::text(KEY, UPDATING_TO).unwrap_or_default();
    // Cut off right after this was done.
    if bad != version {
        // First: with its name gone from the list, nobody would know it any more.
        let _ = previous::set_bad_version(&bad);
        let _ = previous::set_put_in_place(&version);
        let _ = registry::set_text(UNINSTALL_KEY, "DisplayVersion", &version);
        let _ = result::note(dir, &version, &bad, outcome);
    }
    let _ = swap::clear(dir, swap::UNDONE, delete_at_restart);
    forget_previous(dir);
}

/// How long setup may take from the last file to its last step, in seconds.
const SETUP_REGISTERS_WITHIN: u32 = if cfg!(feature = "test-feed") { 5 } else { 60 };

/// `--make-way --dir <folder> --for <Update|Quit>`: setup has copies quit that way when it installs
/// for one account, without the rights to ask or end anybody else's.
pub const MAKE_WAY_ARG: &str = "--make-way";

pub fn make_way(dir: &Path, why: &str) -> ExitCode {
    let why = match why {
        "Update" => process::For::Update,
        "Quit" => process::For::Quit,
        _ => return ExitCode::from(DOESNT_KNOW),
    };
    process::make_way(dir, APP_EXE, why);
    ExitCode::SUCCESS
}

/// Goes back to the version that's kept, `version`: whoever calls this checked that it may
/// ([`previous::may_go_back`]). The app is asked to quit first, in every account.
pub fn go_back(dir: &Path, version: &str, why: previous::Why) -> Result<Swapped, String> {
    // Setup may still get to it.
    let mut left = SETUP_REGISTERS_WITHIN;
    while Under::way() == Some(Under::Registering) && left > 0 {
        std::thread::sleep(Duration::from_secs(1));
        left -= 1;
    }
    let _turn = take_turn_soon(dir)?;
    if Under::way() == Some(Under::Registering) {
        // It ended before that. The files are whole.
        finish_registering(dir);
    }
    not_cut_off()?;
    if !dir.join(PREVIOUS).join(APP_EXE).is_file() {
        return Err("it isn't there any more".into());
    }
    let _ = swap::clear(dir, swap::UNDONE, delete_at_restart);
    process::make_way(dir, APP_EXE, process::For::Update);
    let under = if why == previous::Why::Asked { Under::TakenBack } else { Under::WentBack };
    begin(dir, under, version, tasks::exists(tasks::UPDATE))?;
    go_on(dir, under, false)
}

/// How long the task goes on with it. After that it's the next start or sign-in's turn.
const FINISHES_WITHIN: Duration = Duration::from_secs(3600);
/// Between two looks.
const LOOK_EVERY: Duration = Duration::from_secs(if cfg!(feature = "test-feed") { 1 } else { 5 });
/// Between two tries while a file is held: each waits for that too.
const TRY_EVERY: Duration = Duration::from_secs(30);

/// [`finish`] for the task, in the folder this program is in. Started before the first file moves,
/// it waits until setup is over, whichever way, and after a start or a sign-in it goes on at once.
/// While a file is held it tries again: a PC that only sleeps may not be started for weeks.
pub fn finish_here() -> ExitCode {
    let Some(dir) = own_folder() else { return ExitCode::from(FAILED) };
    let mut since = Awake::start();
    let mut next_try = Duration::ZERO;
    loop {
        #[cfg(feature = "test-feed")]
        if crate::test_feed::finish_held() {
            return ExitCode::from(FAILED);
        }
        // Before looking: setup ends with nothing under way, or was ended.
        let setup_runs = process::setup_runs();
        let Some(under) = Under::way() else {
            sweep(&dir);
            return ExitCode::SUCCESS;
        };
        let now = since.elapsed();
        if !setup_runs && now >= next_try {
            match finish_once(&dir, under) {
                Some(Ok(Swapped::Done | Swapped::OldAgain)) => {
                    sweep(&dir);
                    return ExitCode::SUCCESS;
                }
                // Only setup can help with that.
                Some(Ok(Swapped::Missing)) => return ExitCode::from(STUCK),
                // Somebody else is at it, a file is held, or the drive has a fault.
                None | Some(Ok(Swapped::Undone | Swapped::Stuck) | Err(_)) => next_try = now + TRY_EVERY,
            }
        }
        if now >= FINISHES_WITHIN {
            return ExitCode::from(FAILED);
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// One try of the task's. `None`: something else swaps files right now.
fn finish_once(dir: &Path, under: Under) -> Option<Result<Swapped, String>> {
    let to = registry::text(KEY, UPDATING_TO).unwrap_or_default();
    let from = result::last(dir).map(|last| last.from).unwrap_or_default();
    let done = {
        let _turn = take_turn(dir).ok()?;
        go_on_with(dir, under)
    };
    // Setup didn't get to say how it ended.
    if matches!(under, Under::Update | Under::Registering) && !to.is_empty() {
        match done {
            Ok(Swapped::Done) => _ = result::note(dir, &from, &to, Outcome::Worked),
            Ok(Swapped::OldAgain) => _ = result::note(dir, &from, &to, Outcome::Other),
            _ => {}
        }
    }
    Some(done)
}

/// Goes on with a swap that was cut off in `dir`, if one was: setup's first step. It brings a whole
/// version of its own, so one that lost its app is no reason to stop.
pub fn finish(dir: &Path) -> ExitCode {
    // Another one is at it, or the task.
    let Ok(_turn) = take_turn_soon(dir) else { return ExitCode::from(FAILED) };
    let Some(under) = Under::way() else { return ExitCode::SUCCESS };
    match go_on_with(dir, under) {
        Ok(Swapped::Missing) => {
            all_done();
            ExitCode::SUCCESS
        }
        Ok(Swapped::OldAgain) => ExitCode::SUCCESS,
        done => code(done),
    }
}

/// [`go_on`] with what was cut off, and setup's last step after it.
fn go_on_with(dir: &Path, under: Under) -> Result<Swapped, String> {
    let done = go_on(dir, under, true);
    if done == Ok(Swapped::Done) && matches!(under, Under::Update | Under::Registering) {
        finish_registering(dir);
    }
    done
}

/// Setup's last step, when setup didn't get to it. The files are whole either way: that's no reason
/// to hold up every later setup. The tasks are there, or the next setup registers them.
fn finish_registering(dir: &Path) {
    let admin_only = registry::number(KEY, UPDATING_ADMIN_ONLY)
        .map_or_else(|| tasks::exists(tasks::UPDATE), |admin_only| admin_only == 1);
    let _ = register_updater(dir, admin_only);
    all_done();
}

/// The updaters in `dir`, the one to use at the end.
fn updaters(dir: &Path) -> Vec<PathBuf> {
    let registered = registry::text(KEY, UPDATER).map(PathBuf::from);
    updaters_in(dir, registered.as_deref())
}

/// [`updaters`]. One beside the one in use is there to take its place, whatever their times say: a
/// file that gets another's name can get its time too. Of several, the one setup wrote last. Not the
/// one 0.1.8-nightly.10 had `registered`, which goes with that version.
fn updaters_in(dir: &Path, registered: Option<&Path>) -> Vec<PathBuf> {
    let mut found: Vec<(bool, std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir.join("updater"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|file| {
            let name = file.file_name();
            let name = name.to_string_lossy();
            name.starts_with(ANY_UPDATER) && name.ends_with(".exe")
        })
        .filter(|file| registered != Some(file.path().as_path()))
        .filter_map(|file| {
            Some((file.file_name() != IN_USE, file.metadata().ok()?.modified().ok()?, file.path()))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, _, path)| path).collect()
}

/// The updater that belongs to the installation in `dir`: the one in use, or the newest that's
/// there when that is gone.
pub fn updater(dir: &Path) -> Option<PathBuf> {
    in_use(dir).or_else(|| newest_that_works(dir))
}

/// The updater the tasks run, if it's there.
pub fn in_use(dir: &Path) -> Option<PathBuf> {
    Some(dir.join("updater").join(IN_USE)).filter(|updater| updater.is_file())
}

fn newest_that_works(dir: &Path) -> Option<PathBuf> {
    updaters(dir).into_iter().rev().find(|updater| works(updater))
}

/// Puts the newest updater into use when there's none, or one that Windows doesn't start. Whether
/// there's one now. The others stay: the version that's installed may still go by one of them.
pub fn heal(dir: &Path) -> bool {
    in_use(dir).is_some_and(|updater| works(&updater)) || use_newest(dir)
}

/// Gives the newest updater in `dir` that Windows starts the name the tasks have. That may be the
/// one that has it already.
fn use_newest(dir: &Path) -> bool {
    let place = dir.join("updater").join(IN_USE);
    let used = newest_that_works(dir)
        .is_some_and(|newest| newest == place || swap::replace(&newest, &place).is_ok());
    flush_drive(dir);
    used
}

/// Removes the updaters that made way for another ([`swap::replace`]) and still ran then. At each start
/// and whenever the update task runs. Not while there's none in use: one of them may have to be.
///
/// After most setups there's one: the task that waits beside setup ([`begin`]) runs the updater that
/// was in use, and that's the one that makes way. No program can delete its own file, so it stays
/// until the next start, the next update or the next setup.
pub fn sweep(dir: &Path) {
    let Some(used) = in_use(dir) else { return };
    for file in std::fs::read_dir(dir.join("updater")).into_iter().flatten().flatten() {
        if swap::is_set_aside(&file.path(), &used) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// What the updater answers to anything it doesn't know. [`works`] of every version asks for it.
pub const DOESNT_KNOW: u8 = 64;

/// Whether Windows starts the updater at `exe`: a scanner may block it, or it isn't whole.
pub fn works(exe: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = std::process::Command::new(exe);
    cmd.current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    process::start_quietly(&mut cmd).is_ok_and(|asked| {
        let answer = process::Process::of(asked).exit_code(Duration::from_secs(30));
        answer == Some(DOESNT_KNOW.into())
    })
}

/// Setup's last step here. In a folder only administrators can change, each account can turn
/// automatic updates off (`update_off`); elsewhere updates ask for an administrator.
///
/// While the version before is kept, the updater that knows it stays in use: the new one takes
/// over once the new version ran properly ([`take_over`]).
pub fn register(dir: &Path, admin_only: bool) -> ExitCode {
    #[cfg(feature = "test-feed")]
    crate::test_feed::maybe_hold();
    let done = register_updater(dir, admin_only);
    // Otherwise the task that finishes updates tries it once more.
    if done && Under::way() == Some(Under::Registering) {
        all_done();
    }
    if done { ExitCode::SUCCESS } else { ExitCode::from(FAILED) }
}

fn register_updater(dir: &Path, admin_only: bool) -> bool {
    // Without the place for their choices the task installs nothing.
    let choices = !admin_only || scope::only_me() || update_off::set_up().is_ok();
    // Without it, unlocking with a phone ends for every account with the first that turns it off.
    // A copy that's only one account's never has that, and no say in it.
    if admin_only && !scope::only_me() {
        let _ = unlock_users::set_up_after_install();
    }
    let keeps = admin_only
        && previous::read().is_some()
        && registry::number(KEY, UPDATER_LEVEL).is_some_and(|level| level >= LEVEL)
        && in_use(dir).is_some_and(|updater| works(&updater));
    (keeps || take_over(dir)) && choices
}

/// The newest updater in `dir` that Windows starts is the one in use from now on, and the only one.
pub fn take_over(dir: &Path) -> bool {
    if !use_newest(dir) {
        return false;
    }
    let _ = registry::set_number(KEY, UPDATER_LEVEL, LEVEL);
    registry::remove(KEY, UPDATER);
    // The one before mostly runs this very step, and can't delete itself: [`sweep`] does later.
    for file in std::fs::read_dir(dir.join("updater")).into_iter().flatten().flatten() {
        if !file.file_name().eq_ignore_ascii_case(IN_USE) {
            let _ = std::fs::remove_file(file.path());
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_of_a_new_version_is_written_out_also_in_its_folders() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("platforms")).unwrap();
        std::fs::write(dir.path().join("platforms").join("a.dll"), "a").unwrap();
        std::fs::write(dir.path().join("b.dll"), "b").unwrap();
        flush_files(dir.path()).unwrap();
        assert_eq!(std::fs::read(dir.path().join("platforms").join("a.dll")).unwrap(), b"a");
        assert!(flush_files(&dir.path().join("missing")).is_err());
    }

    #[test]
    fn the_next_sign_in_is_noted_as_setup_does_it() {
        let setup = include_str!("../../installer/nectarlink.nsi");
        assert!(setup.contains(r#"!define DISPLAY "NectarLink""#));
        assert!(setup.contains(r#"!define SIGN_IN "${DISPLAY} Update""#) && SIGN_IN == "NectarLink Update");
        assert!(setup.contains(&format!(r#"!define RUN_ONCE_KEY "{RUN_ONCE_KEY}""#)));
        let command = sign_in_command(Path::new("$INSTDIR"));
        assert!(setup.contains(&format!("\"${{SIGN_IN}}\" '{command}'")), "{command}");
    }

    #[test]
    fn only_one_updater_at_a_time_does_the_tasks_work() {
        let dir = tempfile::tempdir().unwrap();
        let first = take_service_turn(dir.path()).unwrap();
        assert!(take_service_turn(dir.path()).is_err());
        assert!(take_turn(dir.path()).is_ok(), "it still swaps files itself");
        drop(first);
        assert!(take_service_turn(dir.path()).is_ok());
    }

    /// The updater that hands over does it itself, so it's still running then.
    #[test]
    fn an_updater_that_made_way_while_it_ran_goes_once_it_has_ended() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("updater");
        std::fs::create_dir(&folder).unwrap();
        let used = folder.join(IN_USE);
        let system = crate::win::admin_folder::windows_dir().unwrap().join("System32");
        std::fs::copy(system.join("ping.exe"), &used).unwrap();
        let mut runs = std::process::Command::new(&used)
            .args(["-n", "120", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let new = folder.join("nectarlink-updater-b.exe");
        std::fs::write(&new, "b").unwrap();
        swap::replace(&new, &used).unwrap();
        let count = || std::fs::read_dir(&folder).unwrap().count();
        assert_eq!((std::fs::read(&used).unwrap().as_slice(), count()), (b"b".as_slice(), 2));
        assert_eq!(
            updaters_in(dir.path(), None),
            std::slice::from_ref(&used),
            "it's never taken for a new one"
        );
        sweep(dir.path());
        assert_eq!(count(), 2, "it still runs");
        runs.kill().unwrap();
        runs.wait().unwrap();
        // Nothing else could take the place of the one in use.
        std::fs::rename(&used, &new).unwrap();
        sweep(dir.path());
        assert_eq!(count(), 2);
        std::fs::rename(&new, &used).unwrap();
        // Windows may let go of it a moment later.
        for _ in 0..50 {
            sweep(dir.path());
            if count() == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(updaters_in(dir.path(), None), [used]);
        assert_eq!(count(), 1);
    }

    #[test]
    fn only_updaters_that_made_way_are_swept() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("updater");
        std::fs::create_dir(&folder).unwrap();
        let used = folder.join(IN_USE);
        // Twice, as the first one set aside may still run.
        std::fs::write(folder.join("nectarlink-updater.old"), "still runs").unwrap();
        std::fs::write(&used, "a").unwrap();
        let new = folder.join("nectarlink-updater-b.exe");
        std::fs::write(&new, "b").unwrap();
        std::fs::rename(&used, folder.join("nectarlink-updater.old.1")).unwrap();
        std::fs::rename(&new, &used).unwrap();
        let others = ["nectarlink-updater.old.txt", "nectarlink-updater.older", "nectarlink-updater-c.exe"];
        for name in others {
            std::fs::write(folder.join(name), "").unwrap();
        }
        sweep(dir.path());
        let mut left: Vec<String> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        let mut expected = others.map(String::from).to_vec();
        expected.push(IN_USE.into());
        expected.sort();
        assert_eq!(left, expected);
    }

    #[test]
    fn an_updater_beside_the_one_in_use_comes_after_it_whatever_the_times_say() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("updater");
        std::fs::create_dir(&folder).unwrap();
        let now = std::time::SystemTime::now();
        let add = |name: &str, age: u64| {
            let file = File::create(folder.join(name)).unwrap();
            file.set_modified(now - Duration::from_secs(age)).unwrap();
            folder.join(name)
        };
        let ten = add("nectarlink-updater-e49939109118.exe", 0);
        let (first, second) = (add("nectarlink-updater-b.exe", 9), add("nectarlink-updater-a.exe", 5));
        let used = add(IN_USE, 5);
        add("nectarlink-updater-c.exe.part", 0);
        add("nectarlink-updater.old", 0);
        assert_eq!(updaters_in(dir.path(), Some(&ten)), [used.clone(), first, second]);
        std::fs::remove_file(folder.join("nectarlink-updater-a.exe")).unwrap();
        std::fs::remove_file(folder.join("nectarlink-updater-b.exe")).unwrap();
        // With nothing new it stays.
        assert_eq!(updaters_in(dir.path(), Some(&ten)), [used]);
    }
}
