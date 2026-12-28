// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What setup has the updater do in the install folder, with administrator rights: swap the
//! files, finish a swap that was cut off, and register the tasks.
//!
//! Should setup be ended while files are swapped (a shutdown, a power cut), the app may not
//! start any more. So before the first file moves, `HKLM\Software\Nectarlink` says that it's
//! under way, and a task ([`tasks::FINISH`]) runs this program as SYSTEM at the next start or
//! sign-in. Only where nobody but administrators can change the folder; elsewhere running setup
//! again finishes it. Both stay until setup registered the updater that belongs to the new files,
//! or that task did.

use std::{
    fs::File,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::ExitCode,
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
    win::{
        registry::{self, KEY, UNINSTALL_KEY},
        update_off,
    },
};

/// `--swap --dir <folder> --to <version> --oldest-ok <version> --admin-only <0|1>`: setup's step
/// once `new` is whole.
pub const SWAP_ARG: &str = "--swap";
/// `--finish [--dir <folder>]`: goes on with a swap that was cut off.
pub const FINISH_ARG: &str = "--finish";
/// `--register --dir <folder> --admin-only <0|1>`: setup's step at its end.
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
/// The updater in use: the app and the task start this one.
pub const UPDATER: &str = "Updater";

/// What an updater needs to know to watch and go back. One in use without it is replaced at once.
const UPDATER_LEVEL: &str = "UpdaterLevel";
const LEVEL: u32 = 2;

/// What's under way while files are swapped, as [`UPDATING`] has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Under {
    Update = 1,
    /// The new version never ran properly.
    WentBack = 2,
    /// The user asked for the version before.
    TakenBack = 3,
    /// The new files are in place, and their updater isn't registered yet.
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

/// The install folder this program is in: `<folder>\updater\nectarlink-updater-<n>.exe`.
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
    std::fs::OpenOptions::new()
        .access_mode(GENERIC_WRITE.0)
        .write(true)
        .create(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
        .open(dir.join("update.busy"))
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
        std::thread::sleep(std::time::Duration::from_millis(200));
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
        Ok(Swapped::Undone) => ExitCode::from(UNDONE),
        Ok(Swapped::Stuck) => ExitCode::from(STUCK),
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
    previous::oldest_ok(previous::believable(Some(oldest_ok.to_owned()), version));
    previous::forget();
    swap::clear(dir, PREVIOUS, delete_at_restart).map_err(|e| format!("the version before last: {e}"))?;
    swap::prepare(dir).map_err(|e| format!("what's new: {e}"))?;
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
    if admin_only && let Some(updater) = newest_that_works(dir) {
        tasks::register(tasks::FINISH, &updater, FINISH_ARG);
    }
    registry::flush();
    flush_drive(dir);
    Ok(())
}

/// Swaps the files, also when that was cut off before (`resumed`), and then notes what's there now.
fn go_on(dir: &Path, under: Under, resumed: bool) -> Result<Swapped, String> {
    let swapped = match under {
        Under::Update => swap::forward(dir),
        Under::WentBack | Under::TakenBack => swap::back(dir),
        Under::Registering => return Ok(Swapped::Done),
    };
    let swapped = swapped.map_err(|e| e.to_string())?.since(resumed);
    if swapped == Swapped::Stuck {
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
    if under == Under::Update {
        // The version that's there stays, and this was about the new one.
        let _ = std::fs::remove_file(dir.join(swap::ADDED));
    }
    all_done();
    Ok(swapped)
}

/// Nothing is left to finish.
fn all_done() {
    registry::remove(KEY, UPDATING);
    registry::remove(KEY, UPDATING_TO);
    registry::remove(KEY, UPDATING_ADMIN_ONLY);
    tasks::remove(tasks::FINISH);
}

/// A new version is in place, and Windows' list names it: from here on it's watched, and setup may
/// not get to its end. What it replaced stays, to go back to, when it can be gone back to.
fn updated(dir: &Path) {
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
        && previous::worth_keeping(&before, put.as_deref())
        && previous::keep(&before).is_ok();
    if !kept {
        forget_previous(dir);
    }
    let _ = registry::set_text(UNINSTALL_KEY, "DisplayVersion", &to);
    let _ = previous::set_put_in_place(&to);
}

/// The version that was kept goes.
///
/// The task that watches stays until the next time the update task runs ([`crate::service`]): it
/// may be what asked to go back, and has yet to open the app again. With nothing kept it finds
/// nothing to do.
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
    registry::remove(KEY, UPDATER);
    registry::remove(KEY, UPDATER_LEVEL);
    for updater in updaters(dir) {
        if std::fs::remove_file(&updater).is_err() {
            delete_at_restart(&updater);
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

/// Goes back to the version that's kept, `version`: whoever calls this checked that it may
/// ([`previous::may_go_back`]). The app is asked to quit first, in every account.
pub fn go_back(dir: &Path, version: &str, why: previous::Why) -> Result<Swapped, String> {
    // Setup may still get to it.
    let mut left = SETUP_REGISTERS_WITHIN;
    while Under::way() == Some(Under::Registering) && left > 0 {
        std::thread::sleep(std::time::Duration::from_secs(1));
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
    crate::win::process::make_way(APP_EXE);
    let under = if why == previous::Why::Asked { Under::TakenBack } else { Under::WentBack };
    begin(dir, under, version, tasks::exists(tasks::UPDATE))?;
    go_on(dir, under, false)
}

/// [`finish`] for the task, in the folder this program is in.
pub fn finish_here() -> ExitCode {
    let Some(dir) = own_folder() else { return ExitCode::from(FAILED) };
    let update = matches!(Under::way(), Some(Under::Update | Under::Registering));
    let to = registry::text(KEY, UPDATING_TO).unwrap_or_default();
    let done = finish(&dir);
    // Setup didn't get to say it.
    if update && Under::way().is_none() && registry::installed_version().as_ref() == Some(&to) {
        let from = result::last(&dir).map(|last| last.from).unwrap_or_default();
        let _ = result::note(&dir, &from, &to, Outcome::Worked);
    }
    done
}

/// Goes on with a swap that was cut off in `dir`, if one was.
pub fn finish(dir: &Path) -> ExitCode {
    // Setup is still at it.
    let Ok(_turn) = take_turn(dir) else { return ExitCode::from(FAILED) };
    let Some(under) = Under::way() else {
        tasks::remove(tasks::FINISH);
        return ExitCode::SUCCESS;
    };
    let result = go_on(dir, under, true);
    if result == Ok(Swapped::Done) && matches!(under, Under::Update | Under::Registering) {
        finish_registering(dir);
    }
    code(result)
}

/// Setup's last step, when setup didn't get to it. The files are whole either way, and without a
/// registered updater the app takes the newest one ([`updater`]): that's no reason to hold up every
/// later setup.
fn finish_registering(dir: &Path) {
    let admin_only = registry::number(KEY, UPDATING_ADMIN_ONLY)
        .map_or_else(|| tasks::exists(tasks::UPDATE), |admin_only| admin_only == 1);
    let _ = register_updater(dir, admin_only);
    all_done();
}

/// The updaters in `dir`, the one that came last at the end.
fn updaters(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir.join("updater"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|file| {
            let name = file.file_name();
            let name = name.to_string_lossy();
            name.starts_with("nectarlink-updater") && name.ends_with(".exe")
        })
        .filter_map(|file| Some((file.metadata().ok()?.created().ok()?, file.path())))
        .collect();
    found.sort();
    found.into_iter().map(|(_, path)| path).collect()
}

/// The updater that belongs to the installation in `dir`: the one setup registered, or the newest
/// that's there when an update was cut off before that.
pub fn updater(dir: &Path) -> Option<PathBuf> {
    registered_updater().or_else(|| newest_that_works(dir))
}

/// The updater the tasks run, if it's there.
pub fn registered_updater() -> Option<PathBuf> {
    registry::text(KEY, UPDATER).map(PathBuf::from).filter(|updater| updater.is_file())
}

fn newest_that_works(dir: &Path) -> Option<PathBuf> {
    updaters(dir).into_iter().rev().find(|updater| works(updater))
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
    crate::win::process::start_quietly(&mut cmd).is_ok_and(|asked| {
        let answer = crate::win::process::Process::of(asked).exit_code(std::time::Duration::from_secs(30));
        answer == Some(DOESNT_KNOW.into())
    })
}

/// Setup's last step. In a folder only administrators can change there's a task for updates, and a
/// place where each account can turn them off (`update_off`); elsewhere they ask for an
/// administrator.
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
    let watching = previous::read().is_some();
    let in_use = registered_updater().filter(|updater| works(updater));
    let keeps = admin_only
        && watching
        && registry::number(KEY, UPDATER_LEVEL).is_some_and(|level| level >= LEVEL)
        && tasks::exists(tasks::UPDATE);
    let done = match in_use {
        Some(_) if keeps => update_off::set_up().is_ok(),
        _ => take_over(dir, admin_only),
    };
    if admin_only
        && watching
        && let Some(updater) = registry::text(KEY, UPDATER)
    {
        tasks::register(tasks::WATCH, Path::new(&updater), crate::watch::WATCH_ARG);
    }
    done
}

/// The newest updater in `dir` that Windows starts is the one in use from now on.
pub fn take_over(dir: &Path, admin_only: bool) -> bool {
    let Some(newest) = newest_that_works(dir) else { return false };
    if registry::set_text(KEY, UPDATER, &newest.to_string_lossy()).is_err() {
        return false;
    }
    let _ = registry::set_number(KEY, UPDATER_LEVEL, LEVEL);
    if admin_only {
        // Without the place for their choices the task installs nothing.
        let _ = update_off::set_up();
        if !tasks::register(tasks::UPDATE, &newest, crate::service::SERVICE_ARG) {
            return false;
        }
    } else {
        tasks::remove(tasks::UPDATE);
        tasks::remove(tasks::WATCH);
    }
    for old in updaters(dir).iter().filter(|updater| **updater != newest) {
        // One that runs now goes with the next update.
        let _ = std::fs::remove_file(old);
    }
    true
}
