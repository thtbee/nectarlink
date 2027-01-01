// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The installer's and the uninstaller's windows, and the work behind them.
//!
//! `Nectarlink-<version>-x64-setup.exe` (NSIS, `desktop/installer`) unpacks
//! the app to a temporary folder and runs it there, renamed to
//! `Nectarlink Setup.exe`, with `--setup --installer <setup.exe>`. That
//! window asks nothing; Install runs the same setup.exe again with
//! administrator rights and `/S /PROGRESS=<file>`, which installs into
//! Program Files and writes each step to the file, so the window can follow.
//!
//! **Only for me** (#901) needs no administrator: the window runs setup.exe with its own rights
//! and `/ONLYME`, which installs into `%LOCALAPPDATA%\Programs\Nectarlink`
//! (`nectarlink_update::win::scope`). From one kind to the other, the new copy is installed first
//! and the old one then removed, without this user's data. Both use the same data folder. With both
//! there already, only the chosen one changes.
//!
//! Removing (Windows Settings > Apps) runs the installed app with `--remove`.
//! A program can't delete its own folder, so it first copies itself to a
//! temporary folder (as `Nectarlink Uninstall.exe`) and carries on from
//! there, then runs `uninstall.exe /S /PROGRESS=<file>` with administrator
//! rights, and finally removes this user's NectarLink data. Files received
//! from phones (`Downloads\Nectarlink`), voice recordings and synced folders
//! belong to the user and are kept.
//!
//! On Linux there's neither window: the package manager, or `install.sh`,
//! installs and removes the app.
//!
//! The renamed copies matter: the installer closes running copies of
//! `nectarlink-desktop.exe` by name, which would otherwise include these.

use crate::i18n::tr;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const SETUP_ARG: &str = "--setup";
pub const REMOVE_ARG: &str = "--remove";
pub const INSTALLER_ARG: &str = "--installer";
pub const INSTALLED_ARG: &str = "--installed";
pub const EVERYONE_ARG: &str = "--everyone";

/// Where the Android app is downloaded (the done screen's QR code and link).
pub const ANDROID_URL: &str = "https://github.com/offhive/nectarlink/releases/latest";

const APP_EXE: &str = if cfg!(windows) { "nectarlink-desktop.exe" } else { "nectarlink-desktop" };
#[cfg(windows)]
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Nectarlink";
#[cfg(windows)]
const SETUP_COPY_NAME: &str = "Nectarlink Uninstall.exe";

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const DETACHED_PROCESS: u32 = 0x0000_0008;

/// What the window is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Installing from `installer` (the setup .exe the user ran). `everyone`: opened by a copy
    /// that's only this account's, for what needs one for everyone.
    Install { installer: PathBuf, everyone: bool },
    /// Removing the copy in `installed`.
    Remove { installed: PathBuf },
}

/// The copy already on this PC, from its Apps entry.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub dir: PathBuf,
    pub version: String,
}

#[cfg(windows)]
pub fn installed() -> Option<Installed> {
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    let dir = crate::platform::reg_string(HKEY_LOCAL_MACHINE, UNINSTALL_KEY, "InstallLocation")?;
    let version =
        crate::platform::reg_string(HKEY_LOCAL_MACHINE, UNINSTALL_KEY, "DisplayVersion").unwrap_or_default();
    let dir = PathBuf::from(dir);
    dir.join(APP_EXE).is_file().then_some(Installed { dir, version })
}

#[cfg(not(windows))]
pub fn installed() -> Option<Installed> {
    None
}

/// The copy that's only this account's.
#[cfg(windows)]
pub fn installed_for_me() -> Option<Installed> {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    let dir = crate::platform::scope::mine()?;
    let version =
        crate::platform::reg_string(HKEY_CURRENT_USER, UNINSTALL_KEY, "DisplayVersion").unwrap_or_default();
    dir.join(APP_EXE).is_file().then_some(Installed { dir, version })
}

#[cfg(not(windows))]
pub fn installed_for_me() -> Option<Installed> {
    None
}

/// Whom setup installs for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Everyone,
    /// This account, without an administrator.
    OnlyMe,
}

/// What the window starts with: what's there is updated as it is.
pub fn first_choice(for_everyone: bool, for_me: bool, asked_for_everyone: bool) -> Who {
    if for_me && !for_everyone && !asked_for_everyone { Who::OnlyMe } else { Who::Everyone }
}

/// Whether the window offers [`Who::OnlyMe`]. Not in a window with an administrator's rights, which may
/// be another account's.
pub fn can_choose_who() -> bool {
    #[cfg(windows)]
    {
        !crate::platform::elevated::has_more_rights_than_the_user()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// How this install relates to the copy already on the PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Fresh,
    Update,
    Reinstall,
    /// The PC has a newer version than this installer.
    Older,
    /// It takes the place of a copy of the other kind ([`Who`]).
    Move,
}

/// Whether the copy for everyone takes the place of this account's own: when it's a new one, or was
/// `asked` for from the own one, and the window says so. Any other time each is updated by itself.
fn replaces_own(for_everyone: bool, asked: bool) -> bool {
    !for_everyone || asked
}

/// How installing for `who` relates to the copies that are there, and the version of the one it's
/// about. `asked_for_everyone`: see [`Mode::Install`].
pub fn kind_for<'a>(
    who: Who,
    for_everyone: Option<&'a str>,
    for_me: Option<&'a str>,
    asked_for_everyone: bool,
    this: &str,
) -> (Kind, Option<&'a str>) {
    // Both are there, and the own one goes.
    if who == Who::Everyone
        && for_everyone.is_some()
        && for_me.is_some()
        && replaces_own(true, asked_for_everyone)
    {
        let newer = [for_everyone, for_me].into_iter().find(|copy| kind(*copy, this) == Kind::Older);
        return newer.map_or((Kind::Move, for_me), |newer| (Kind::Older, newer));
    }
    let (chosen, other) = match who {
        Who::Everyone => (for_everyone, for_me),
        Who::OnlyMe => (for_me, for_everyone),
    };
    match (chosen, kind(other, this)) {
        (Some(_), _) => (kind(chosen, this), chosen),
        // The data is newer than this version too.
        (None, Kind::Older) => (Kind::Older, other),
        (None, Kind::Fresh) => (Kind::Fresh, None),
        (None, _) => (Kind::Move, other),
    }
}

pub fn kind(installed: Option<&str>, this: &str) -> Kind {
    match installed {
        None => Kind::Fresh,
        Some(v) if crate::updater::is_newer(this, v) => Kind::Update,
        Some(v) if crate::updater::is_newer(v, this) => Kind::Older,
        Some(_) => Kind::Reinstall,
    }
}

/// One line of the installer's progress file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Step(Step),
    Done,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Closing,
    Files,
    Firewall,
    Updates,
    Shortcuts,
    Cleanup,
}

impl Step {
    /// What the window says while this step runs. Call on the Qt thread.
    pub fn label(self) -> String {
        match self {
            Step::Closing => tr!("Setup", "Closing NectarLink"),
            Step::Files => tr!("Setup", "Copying files"),
            Step::Firewall => tr!("Setup", "Allowing through Windows Firewall"),
            Step::Updates => tr!("Setup", "Setting up updates"),
            Step::Shortcuts => tr!("Setup", "Adding shortcuts"),
            Step::Cleanup => tr!("Setup", "Removing files"),
        }
    }

    /// How far along the bar is when this step starts (copying files takes
    /// most of the time).
    pub fn progress(self) -> f64 {
        match self {
            Step::Closing => 0.04,
            Step::Files | Step::Cleanup => 0.10,
            Step::Firewall => 0.78,
            Step::Updates => 0.86,
            Step::Shortcuts => 0.94,
        }
    }
}

pub fn parse_event(line: &str) -> Option<Event> {
    let line = line.trim();
    if line == "done" {
        return Some(Event::Done);
    }
    if let Some(reason) = line.strip_prefix("error ") {
        let reason = reason.trim();
        return Some(Event::Failed(space_reason(reason).unwrap_or_else(|| reason.to_owned())));
    }
    let step = match line.strip_prefix("step ")?.trim() {
        "closing" => Step::Closing,
        "files" => Step::Files,
        "firewall" => Step::Firewall,
        "updates" => Step::Updates,
        "shortcuts" => Step::Shortcuts,
        "cleanup" => Step::Cleanup,
        _ => return None,
    };
    Some(Event::Step(step))
}

/// `SPACE_ERROR` of `nectarlink.nsi`, which is always English, in the app's language.
fn space_reason(reason: &str) -> Option<String> {
    let (needs, rest) =
        reason.strip_prefix("NectarLink needs ")?.split_once(" MB of free space on drive ")?;
    let (drive, rest) = rest.split_once(", which has ")?;
    let (has, _) = rest.split_once(" MB. ")?;
    Some(tr!(
        "Setup",
        "NectarLink needs %1 MB of free space on drive %2, which has %3 MB. Free up some space and try again.",
        needs,
        drive,
        has
    ))
}

/// The language and direction chosen in the app on this PC, "" for the system's: the
/// uninstaller and an update speak it too.
pub fn chosen_language() -> (String, String) {
    user_data_dir()
        .map(|data| crate::settings::Settings::load(&data))
        .map(|settings| (settings.language, settings.layout_direction))
        .unwrap_or_default()
}

/// Where setup puts the app, when the user picks a folder (Windows, #102).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub dir: PathBuf,
    /// Only administrators can change any folder on the way to `dir`, so
    /// updates can run without asking.
    pub admin_only: bool,
}

/// How a run ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The user said no to the administrator prompt.
    Declined,
    Failed(String),
}

/// Whether the desktop has NectarLink's shortcut, which setup only adds when
/// asked to (#102).
#[cfg(windows)]
pub fn has_desktop_shortcut() -> bool {
    use crate::platform::shortcut::{desktop_dir, public_desktop_dir};
    // A copy that's only this account's has it on the account's own desktop.
    let own = installed_for_me().and_then(|_| desktop_dir());
    [public_desktop_dir(), own].into_iter().flatten().any(|dir| dir.join("NectarLink.lnk").is_file())
}

#[cfg(not(windows))]
pub fn has_desktop_shortcut() -> bool {
    false
}

/// Installs from `installer` for `who`, and then removes the copy of the other kind if this one
/// takes its place. This account's data stays: both kinds use the same.
#[cfg(windows)]
pub fn install_for(
    who: Who,
    asked_for_everyone: bool,
    installer: &Path,
    desktop_shortcut: bool,
    placement: Option<&Placement>,
    mut on_event: impl FnMut(Event),
) -> Outcome {
    if who == Who::Everyone {
        let replaces = replaces_own(installed().is_some(), asked_for_everyone);
        let outcome = install(installer, desktop_shortcut, placement, on_event);
        if outcome == Outcome::Done
            && replaces
            && let Some(mine) = installed_for_me()
        {
            remove_own_copy(&mine.dir);
        }
        return outcome;
    }
    // Both there already: this one is updated, and the other isn't touched.
    let leaving = if installed_for_me().is_none() { installed() } else { None };
    let starts_with_windows = crate::platform::autostart::is_on();
    let progress = progress_file("install");
    let params = own_install_params(desktop_shortcut, &progress);
    let limit = Duration::from_secs(600);
    let outcome = run_tracked(installer, &params, &progress, limit, true, Rights::Own, &mut on_event);
    let Some(everyones) = leaving.filter(|_| outcome == Outcome::Done) else { return outcome };
    let removed = run_uninstaller(&everyones.dir, false, &mut on_event);
    if removed != Outcome::Done && installed().is_some() {
        // It's still there, so nothing changes.
        if let Some(mine) = installed_for_me() {
            remove_own_copy(&mine.dir);
        }
        return removed;
    }
    // Uninstalling a version before 0.1.9 takes that away for the new copy too.
    if starts_with_windows
        && let Some(mine) = installed_for_me()
        && let Err(e) = crate::platform::autostart::set(true, &mine.dir.join(APP_EXE))
    {
        tracing::warn!(error = %e, "the new copy won't start with Windows until it's opened");
    }
    Outcome::Done
}

#[cfg(not(windows))]
pub fn install_for(
    _who: Who,
    _asked_for_everyone: bool,
    installer: &Path,
    desktop_shortcut: bool,
    placement: Option<&Placement>,
    on_event: impl FnMut(Event),
) -> Outcome {
    install(installer, desktop_shortcut, placement, on_event)
}

/// Removes the copy in `dir` that's only this account's, because another one takes its place.
#[cfg(windows)]
fn remove_own_copy(dir: &Path) {
    let progress = progress_file("move");
    let params = format!("/S /MOVED /PROGRESS={}", progress.display());
    let limit = Duration::from_secs(120);
    let outcome =
        run_tracked(&dir.join("uninstall.exe"), &params, &progress, limit, false, Rights::Own, |_| {});
    if outcome != Outcome::Done {
        tracing::warn!(?outcome, "this account's own copy couldn't be removed");
    }
}

/// The installer's switches for one account. `/PROGRESS=` last, as in [`install_params`].
#[cfg(any(windows, test))]
fn own_install_params(desktop_shortcut: bool, progress: &Path) -> String {
    format!("/S /ONLYME /DESKTOP={} /PROGRESS={}", u8::from(desktop_shortcut), progress.display())
}

/// Installs from `installer` with administrator rights, reporting each step:
/// into Program Files, or where `placement` says.
#[cfg(windows)]
fn install(
    installer: &Path,
    desktop_shortcut: bool,
    placement: Option<&Placement>,
    on_event: impl FnMut(Event),
) -> Outcome {
    let rechecked = match placement {
        Some(p) => match crate::platform::install_dir::check(&p.dir) {
            Ok(fresh) => Some(fresh),
            Err(reason) => return Outcome::Failed(reason),
        },
        None => None,
    };
    let progress = progress_file("install");
    let params = install_params(desktop_shortcut, rechecked.as_ref(), &progress);
    let limit = Duration::from_secs(600);
    run_tracked(installer, &params, &progress, limit, true, Rights::Administrator, on_event)
}

/// The installer's switches. NSIS takes `/D=` last and unquoted, spaces and all.
/// `/PROGRESS=` goes right before it: NSIS reads an apostrophe in the user's name
/// as a quote, and finds no switch after it.
#[cfg(any(windows, test))]
fn install_params(desktop_shortcut: bool, placement: Option<&Placement>, progress: &Path) -> String {
    let mut params = format!("/S /DESKTOP={}", u8::from(desktop_shortcut));
    if let Some(placement) = placement {
        params.push_str(&format!(" /ADMINONLY={}", u8::from(placement.admin_only)));
    }
    params.push_str(&format!(" /PROGRESS={}", progress.display()));
    if let Some(placement) = placement {
        params.push_str(&format!(" /D={}", placement.dir.display()));
    }
    params
}

/// The app installs from a disk image on macOS and as a package on Linux, not
/// through this setup.
#[cfg(not(windows))]
fn install(
    installer: &Path,
    _desktop_shortcut: bool,
    _placement: Option<&Placement>,
    _on_event: impl FnMut(Event),
) -> Outcome {
    Outcome::Failed(tr!("Setup", "Couldn't start setup: %1", installer.display()))
}

/// Removes the copy in `installed`, with administrator rights unless it's only this account's,
/// then this user's data. That stays while another copy uses it.
#[cfg(windows)]
pub fn remove(installed: &Path, mut on_event: impl FnMut(Event)) -> Outcome {
    let keeps_data = other_copy_stays(installed);
    let outcome = run_uninstaller(installed, is_mine(installed), &mut on_event);
    if outcome == Outcome::Done && !keeps_data {
        crate::remove_user_entries();
        remove_user_data();
    }
    outcome
}

/// Whether the copy in `dir` is only this account's.
#[cfg(windows)]
pub fn is_mine(dir: &Path) -> bool {
    let lower = |path: &Path| path.to_string_lossy().trim_end_matches('\\').to_lowercase();
    installed_for_me().is_some_and(|mine| lower(&mine.dir) == lower(dir))
}

/// Whether this account still has a copy of the other kind once the one in `dir` is gone.
#[cfg(windows)]
pub fn other_copy_stays(dir: &Path) -> bool {
    if is_mine(dir) { installed().is_some() } else { installed_for_me().is_some() }
}

#[cfg(not(windows))]
pub fn is_mine(_dir: &Path) -> bool {
    false
}

#[cfg(not(windows))]
pub fn other_copy_stays(_dir: &Path) -> bool {
    false
}

#[cfg(windows)]
fn run_uninstaller(installed: &Path, mine: bool, mut on_event: impl FnMut(Event)) -> Outcome {
    let uninstaller = installed.join("uninstall.exe");
    if !uninstaller.is_file() {
        return Outcome::Failed(tr!(
            "Setup",
            "The uninstaller is missing. Reinstall NectarLink, then uninstall it."
        ));
    }
    let progress = progress_file("remove");
    let params = format!("/S /PROGRESS={}", progress.display());
    // The uninstaller hands over to a copy of itself and exits at once, so
    // only the progress file says when it's finished.
    let rights = if mine { Rights::Own } else { Rights::Administrator };
    run_tracked(&uninstaller, &params, &progress, Duration::from_secs(300), false, rights, &mut on_event)
}

/// Removes this user's settings, pairings, history and caches. Received
/// files, recordings and synced folders live elsewhere and stay.
/// On macOS the app is removed by moving it to the Trash; this removes this
/// user's data.
#[cfg(not(windows))]
pub fn remove(_installed: &Path, mut on_event: impl FnMut(Event)) -> Outcome {
    remove_user_data();
    on_event(Event::Done);
    Outcome::Done
}

/// Where this PC's received files are, as the user knows it: the folder
/// chosen in Settings, else `Downloads\Nectarlink`. Read before the
/// settings go, for the uninstaller's words.
pub fn received_folder_label() -> String {
    let chosen = user_data_dir().and_then(|data| crate::settings::Settings::load(&data).received_folder);
    match chosen.filter(|dir| !dir.as_os_str().is_empty()) {
        Some(dir) => crate::core_host::folder_label(&dir),
        None if cfg!(windows) => "Downloads\\Nectarlink".into(),
        None => "Downloads/Nectarlink".into(),
    }
}

/// Whether this PC has a backup of a phone's texts and calls, which goes with
/// the user's data: maybe the only copy, when the phone is gone.
pub fn has_texts_backup() -> bool {
    user_data_dir().is_some_and(|data| holds_texts_backup(&data))
}

fn holds_texts_backup(data_dir: &Path) -> bool {
    std::fs::read_dir(crate::texts_backup::dir_in(data_dir)).is_ok_and(|files| {
        files.flatten().any(|file| file.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("db")))
    })
}

pub fn remove_user_data() {
    let Some(data) = user_data_dir() else { return };
    if let Err(e) = std::fs::remove_dir_all(&data)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(error = %e, "can't remove all of NectarLink's data");
    }
}

/// `%LOCALAPPDATA%\Nectarlink`, the app's default data folder.
#[cfg(windows)]
fn user_data_dir() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    local.is_absolute().then(|| local.join("Nectarlink"))
}

#[cfg(not(windows))]
fn user_data_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("Nectarlink"))
}

/// The progress file's first line. Setup only adds to a file that starts with
/// it, and never makes one (`nectarlink.nsi`, `OpenProgress`).
const PROGRESS_MARK: &str = "nectarlink progress";

/// A new progress file, for setup to add to.
fn start_progress(path: &Path) -> std::io::Result<()> {
    use std::io::Write;
    let _ = std::fs::remove_file(path);
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    writeln!(file, "{PROGRESS_MARK}")
}

/// Asks this account's running copy to quit when it's from before 0.1.8, which
/// setup can't (`win::setup_asks`). This program has the user's own rights then: as the setup
/// window, or started by setup for this ([`ask_older_for_setup`]). Whether it was asked.
#[cfg(windows)]
fn ask_older_copy_to_quit() -> bool {
    use crate::platform::single_instance;
    let data_dir = crate::bootstrap::default_data_dir();
    if single_instance::ask_to_quit(&data_dir) || single_instance::is_held(&data_dir) != Some(true) {
        return false;
    }
    match crate::launch::queue(&data_dir, &crate::launch::Request::Quit) {
        Ok(_) => {
            single_instance::wake(&data_dir);
            true
        }
        Err(e) => {
            tracing::warn!(error = %e, "can't ask the running copy to quit");
            false
        }
    }
}

/// [`ask_older_copy_to_quit`] for setup for everyone. A copy that's only this account's isn't in
/// its way, and would quit for good.
#[cfg(windows)]
pub fn ask_older_for_setup() -> bool {
    use nectarlink_update::win::process::Process;
    let own = installed_for_me().map(|mine| mine.dir.join(APP_EXE));
    own.is_none_or(|own| Process::running_here(&own).is_none()) && ask_older_copy_to_quit()
}

/// Which rights [`run_tracked`] gives a program.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rights {
    /// After Windows' administrator prompt.
    Administrator,
    /// This window's own.
    Own,
}

/// Runs `program` with `rights` and `params` and follows `progress` until it
/// reports done or an error. With `wait_for_exit`, the process ending also
/// ends the run (its exit code decides when the file says nothing).
#[cfg_attr(not(windows), allow(dead_code))]
fn run_tracked(
    program: &Path,
    params: &str,
    progress: &Path,
    limit: Duration,
    wait_for_exit: bool,
    rights: Rights,
    mut on_event: impl FnMut(Event),
) -> Outcome {
    if let Err(e) = start_progress(progress) {
        return Outcome::Failed(tr!("Setup", "Couldn't start setup: %1", e));
    }
    // The installer starts in this program's folder, which a folder dialog may
    // have changed to the one picked: setup can't make a new one while
    // something runs in it.
    #[cfg(windows)]
    let _ = std::env::set_current_dir(std::env::temp_dir());
    let process = match start_with(rights, program, params) {
        Ok(process) => process,
        Err(crate::platform::elevated::Error::Declined) => return Outcome::Declined,
        Err(crate::platform::elevated::Error::Other(e)) => {
            return Outcome::Failed(tr!("Setup", "Couldn't start setup: %1", e));
        }
    };
    let started = Instant::now();
    let mut read = 0usize;
    loop {
        for event in new_events(progress, &mut read) {
            match event {
                Event::Done => {
                    let _ = std::fs::remove_file(progress);
                    return Outcome::Done;
                }
                Event::Failed(reason) => {
                    let _ = std::fs::remove_file(progress);
                    return Outcome::Failed(reason);
                }
                step @ Event::Step(_) => {
                    #[cfg(windows)]
                    // One without those rights only closes this account's own copy, by itself.
                    if step == Event::Step(Step::Closing) && rights == Rights::Administrator {
                        ask_older_for_setup();
                    }
                    on_event(step);
                }
            }
        }
        if wait_for_exit && let Some(code) = process.exit_code() {
            // Read what it wrote just before exiting.
            for event in new_events(progress, &mut read) {
                match event {
                    Event::Done => return Outcome::Done,
                    Event::Failed(reason) => return Outcome::Failed(reason),
                    step @ Event::Step(_) => on_event(step),
                }
            }
            let _ = std::fs::remove_file(progress);
            return if code == 0 {
                Outcome::Done
            } else {
                Outcome::Failed(tr!("Setup", "Setup stopped with code %1.", code))
            };
        }
        if started.elapsed() > limit {
            return Outcome::Failed(tr!(
                "Setup",
                "Setup is taking too long. Try again after restarting the PC."
            ));
        }
        std::thread::sleep(Duration::from_millis(120));
    }
}

#[cfg(windows)]
fn start_with(
    rights: Rights,
    program: &Path,
    params: &str,
) -> Result<crate::platform::elevated::Process, crate::platform::elevated::Error> {
    use crate::platform::elevated;
    match rights {
        Rights::Administrator => elevated::start(program, params),
        Rights::Own => elevated::start_directly(program, params),
    }
}

/// Elsewhere nothing is installed this way.
#[cfg(not(windows))]
fn start_with(
    _rights: Rights,
    program: &Path,
    params: &str,
) -> Result<crate::platform::elevated::Process, crate::platform::elevated::Error> {
    crate::platform::elevated::start(program, params)
}

/// Lines added to the progress file since the last call.
fn new_events(path: &Path, read: &mut usize) -> Vec<Event> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    // A line still being written has no newline yet: only whole lines count.
    let whole = text.rfind('\n').map_or("", |end| &text[..=end]);
    let lines: Vec<&str> = whole.lines().collect();
    let fresh: Vec<Event> = lines.iter().skip(*read).filter_map(|l| parse_event(l)).collect();
    *read = lines.len();
    fresh
}

#[cfg_attr(not(windows), allow(dead_code))]
fn progress_file(what: &str) -> PathBuf {
    std::env::temp_dir().join(format!("nectarlink-{what}-{}.progress", std::process::id()))
}

/// Starts the installed app as this user, not elevated. Through Explorer, so
/// it starts as a fresh process of the shell and inherits nothing from
/// whatever launched setup.
#[cfg(windows)]
pub fn open_app(dir: &Path) -> Result<(), String> {
    let app = dir.join(APP_EXE);
    if !app.is_file() {
        return Err(format!("{} is missing", app.display()));
    }
    let windows = crate::platform::admin_folder::windows_dir().ok_or("Windows didn't say where it is")?;
    std::process::Command::new(windows.join("explorer.exe"))
        .arg(&app)
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(not(windows))]
pub fn open_app(dir: &Path) -> Result<(), String> {
    let app = dir.join(APP_EXE);
    if !app.is_file() {
        return Err(format!("{} is missing", app.display()));
    }
    std::process::Command::new("open").arg(&app).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// For `--remove` started from the installed folder: carries on from a copy
/// in a temporary folder, so the installed one can be deleted. `Ok(true)`
/// when the copy took over and this process should exit.
#[cfg(windows)]
pub fn hand_over_removal(installed: &Path) -> std::io::Result<bool> {
    let exe = std::env::current_exe()?;
    let temp = std::env::temp_dir();
    if exe.starts_with(&temp)
        || (cfg!(debug_assertions) && std::env::var_os("NECTARLINK_SETUP_PREVIEW").is_some())
    {
        return Ok(false);
    }
    let copy = temp.join(format!("Nectarlink-uninstall-{}", std::process::id()));
    let renamed = copy.join(SETUP_COPY_NAME);
    let started = copy_app(installed, &copy)
        .and_then(|()| std::fs::rename(copy.join(APP_EXE), &renamed))
        .and_then(|()| {
            std::process::Command::new(&renamed)
                .arg(REMOVE_ARG)
                .arg(INSTALLED_ARG)
                .arg(installed)
                .current_dir(&copy)
                .spawn()
        });
    if started.is_err() {
        // Its room is needed for the next try.
        let _ = std::fs::remove_dir_all(&copy);
    }
    started.map(|_| true)
}

/// Why [`hand_over_removal`] didn't work, for the user.
pub fn why_not_handed_over(error: &std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::StorageFull {
        tr!("Setup", "Not enough space on the disk.")
    } else {
        tr!("Setup", "Couldn't start setup: %1", error)
    }
}

#[cfg(not(windows))]
pub fn hand_over_removal(_installed: &Path) -> std::io::Result<bool> {
    // On Unix, open executables can be unlinked while running, and `installed`
    // may be `/usr/bin` which must never be copied into `/tmp`.
    Ok(false)
}

/// Deletes this program's temporary copy once it has exited.
#[cfg(windows)]
pub fn delete_own_copy_later() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(dir) = exe.parent() else { return };
    let temp = std::env::temp_dir();
    // Only ever a folder this module made under %TEMP%.
    let ours = dir.starts_with(&temp)
        && dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("Nectarlink-uninstall-"));
    if !ours {
        return;
    }
    let Some(windows) = crate::platform::admin_folder::windows_dir() else { return };
    let _ = cleanup_command(&windows, dir).spawn();
}

#[cfg(windows)]
fn cleanup_command(windows: &Path, dir: &Path) -> std::process::Command {
    let system = windows.join("System32");
    let mut command = std::process::Command::new(system.join("cmd.exe"));
    command
        .env("NL_PING", system.join("ping.exe"))
        .env("NL_TEMP_COPY", dir)
        .raw_arg(r#"/d /v:off /s /c ""%NL_PING%" -n 4 127.0.0.1 >nul & rmdir /s /q "%NL_TEMP_COPY%"""#)
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
    command
}

#[cfg(not(windows))]
pub fn delete_own_copy_later() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(dir) = exe.parent() else { return };
    let temp = std::env::temp_dir();
    let ours = dir.starts_with(&temp)
        && dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("Nectarlink-uninstall-"));
    if !ours {
        return;
    }
    let _ = std::process::Command::new("sh")
        .arg("-c")
        .arg("sleep 3 && rm -rf \"$1\"")
        .arg("sh")
        .arg(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// The app in `from` as its uninstall window needs it: without the version before and what else an
/// update keeps there.
#[cfg(any(windows, test))]
fn copy_app(from: &Path, to: &Path) -> std::io::Result<()> {
    use nectarlink_update::swap::{NEW, PREVIOUS, UNDONE};
    copy_all_but(&[NEW, PREVIOUS, UNDONE, "updater"], from, to)
}

#[cfg(any(windows, test))]
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    copy_all_but(&[], from, to)
}

/// `left_out`: names in `from` itself.
#[cfg(any(windows, test))]
fn copy_all_but(left_out: &[&str], from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        if left_out.iter().any(|name| entry.file_name().eq_ignore_ascii_case(name)) {
            continue;
        }
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// How many pixels a side [`android_qr`] is: what the window asks for.
const QR_SIDE: usize = 248;

/// The window's QR code for the Android app, as a PNG data URL. `dark` and
/// `light` are its colors (red, green, blue).
pub fn android_qr(dark: [u8; 3], light: [u8; 3]) -> String {
    let Ok(pixels) = crate::qr::pixels(ANDROID_URL, QR_SIDE, 2) else { return String::new() };
    let bgra = pixels
        .into_iter()
        .flat_map(|is_dark| {
            let [r, g, b] = if is_dark { dark } else { light };
            [b, g, r, 0xFF]
        })
        .collect();
    png_url(&crate::platform::image::Bitmap { width: QR_SIDE as u32, height: QR_SIDE as u32, bgra })
}

/// The app icon as a PNG data URL, at `size` pixels.
pub fn icon_url(size: usize) -> String {
    let mut bgra = crate::mark::render(size);
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    png_url(&crate::platform::image::Bitmap { width: size as u32, height: size as u32, bgra })
}

/// `bitmap` as a PNG data URL, or "" if it can't be made.
fn png_url(bitmap: &crate::platform::image::Bitmap) -> String {
    crate::platform::image::encode_png(bitmap)
        .map(|png| format!("data:image/png;base64,{}", data_encoding::BASE64.encode(&png)))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn temporary_copy_path_is_passed_verbatim() {
        let dir = Path::new(r"C:\A & B\%TEMP%!\Nectarlink-uninstall-1");
        let cmd = cleanup_command(Path::new(r"C:\Windows"), dir);
        assert_eq!(Path::new(cmd.get_program()), Path::new(r"C:\Windows\System32\cmd.exe"));
        assert!(cmd.get_envs().any(|(key, value)| key == "NL_TEMP_COPY" && value == Some(dir.as_os_str())));
        assert!(cmd.get_args().all(|arg| !arg.to_string_lossy().contains("A & B")));
    }

    #[test]
    fn a_chosen_folder_goes_last_for_nsis() {
        let progress = Path::new(r"C:\Users\O'Brien\p.txt");
        assert_eq!(install_params(true, None, progress), r"/S /DESKTOP=1 /PROGRESS=C:\Users\O'Brien\p.txt");
        let placement = Placement { dir: PathBuf::from(r"D:\My Apps\Nectarlink"), admin_only: false };
        assert_eq!(
            install_params(false, Some(&placement), progress),
            r"/S /DESKTOP=0 /ADMINONLY=0 /PROGRESS=C:\Users\O'Brien\p.txt /D=D:\My Apps\Nectarlink",
            "nothing is looked for after the apostrophe"
        );
    }

    #[test]
    fn one_account_installs_without_a_folder_or_an_administrators_switches() {
        let progress = Path::new(r"C:\Users\O'Brien\p.txt");
        assert_eq!(
            own_install_params(true, progress),
            r"/S /ONLYME /DESKTOP=1 /PROGRESS=C:\Users\O'Brien\p.txt"
        );
        let setup = include_str!("../../installer/nectarlink.nsi");
        assert!(setup.contains(r#"${GetOptions} $R0 "/ONLYME" "#), "setup knows the switch");
        assert!(setup.contains(r#"${un.GetOptions} $R0 "/MOVED" "#));
    }

    #[test]
    fn whats_installed_is_updated_as_it_is() {
        assert_eq!(first_choice(false, false, false), Who::Everyone);
        assert_eq!(first_choice(true, false, false), Who::Everyone);
        assert_eq!(first_choice(false, true, false), Who::OnlyMe);
        assert_eq!(first_choice(true, true, false), Who::Everyone);
        assert_eq!(first_choice(false, true, true), Who::Everyone, "asked for in the app");
    }

    #[test]
    fn choosing_the_other_kind_is_a_move() {
        let everyones = |who| kind_for(who, Some("0.1.9"), None, false, "0.1.10");
        assert_eq!(everyones(Who::Everyone), (Kind::Update, Some("0.1.9")));
        assert_eq!(everyones(Who::OnlyMe), (Kind::Move, Some("0.1.9")));
        let mine = |who, this| kind_for(who, None, Some("0.1.9"), false, this);
        assert_eq!(mine(Who::OnlyMe, "0.1.9"), (Kind::Reinstall, Some("0.1.9")));
        assert_eq!(mine(Who::Everyone, "0.1.9"), (Kind::Move, Some("0.1.9")));
        assert_eq!(mine(Who::Everyone, "0.1.8"), (Kind::Older, Some("0.1.9")), "the data is newer");
        assert_eq!(kind_for(Who::OnlyMe, None, None, false, "0.1.9"), (Kind::Fresh, None));
        let both = kind_for(Who::OnlyMe, Some("0.1.10"), Some("0.1.9"), false, "0.1.10");
        assert_eq!(both, (Kind::Update, Some("0.1.9")));
    }

    #[test]
    fn with_both_there_the_own_copy_only_goes_when_the_window_says_so() {
        let everyone = |mine, asked| kind_for(Who::Everyone, Some("0.1.9"), Some(mine), asked, "0.1.10");
        assert_eq!(everyone("0.1.9", false), (Kind::Update, Some("0.1.9")));
        assert_eq!(everyone("0.1.11", false), (Kind::Update, Some("0.1.9")), "a newer own one stays");
        assert!(!replaces_own(true, false));
        // **Install for everyone** in the own copy.
        assert!(replaces_own(true, true));
        assert_eq!(everyone("0.1.9", true), (Kind::Move, Some("0.1.9")));
        assert_eq!(everyone("0.1.11", true), (Kind::Older, Some("0.1.11")));
        let newer = kind_for(Who::Everyone, Some("0.1.11"), Some("0.1.9"), true, "0.1.10");
        assert_eq!(newer, (Kind::Older, Some("0.1.11")));
        // None for everyone yet: the window says that this one takes its place.
        assert!(replaces_own(false, false));
        assert_eq!(kind_for(Who::Everyone, None, Some("0.1.9"), false, "0.1.10").0, Kind::Move);
    }

    #[test]
    fn a_texts_backup_is_found_before_its_folder_goes() {
        let data = tempfile::tempdir().unwrap();
        assert!(!holds_texts_backup(data.path()), "never backed up");
        let dir = data.path().join("texts-backup");
        std::fs::create_dir(&dir).unwrap();
        // What a deleted backup can leave.
        std::fs::write(dir.join("phone.export"), "x").unwrap();
        assert!(!holds_texts_backup(data.path()));
        std::fs::write(dir.join("phone.db"), "x").unwrap();
        assert!(holds_texts_backup(data.path()));
    }

    #[test]
    fn progress_lines_parse() {
        assert_eq!(parse_event("step files"), Some(Event::Step(Step::Files)));
        assert_eq!(parse_event("step firewall\r"), Some(Event::Step(Step::Firewall)));
        assert_eq!(parse_event("done"), Some(Event::Done));
        assert_eq!(parse_event("error Not enough space"), Some(Event::Failed("Not enough space".into())));
        // As SPACE_ERROR in nectarlink.nsi has it, taken apart and put together again.
        let short = "NectarLink needs 378 MB of free space on drive C:, which has 194 MB. \
                     Free up some space and try again.";
        assert!(space_reason(short).is_some());
        assert_eq!(parse_event(&format!("error {short}")), Some(Event::Failed(short.into())));
        let installer = include_str!("../../installer/nectarlink.nsi");
        let line = installer.lines().find_map(|l| l.strip_prefix("!define SPACE_ERROR ")).unwrap();
        assert!(space_reason(line.trim_matches('"')).is_some(), "{line}");
        assert_eq!(space_reason("Setup is already running. Wait until it's done."), None);
        assert_eq!(parse_event("step something-new"), None);
        assert_eq!(parse_event(""), None);
    }

    #[test]
    fn steps_only_move_the_bar_forward() {
        let order = [Step::Closing, Step::Files, Step::Firewall, Step::Updates, Step::Shortcuts];
        assert!(order.windows(2).all(|w| w[0].progress() < w[1].progress()));
    }

    #[test]
    fn install_kind_compares_versions() {
        assert_eq!(kind(None, "0.1.0"), Kind::Fresh);
        assert_eq!(kind(Some("0.1.0"), "0.1.1"), Kind::Update);
        assert_eq!(kind(Some("0.1.0"), "0.1.0"), Kind::Reinstall);
        assert_eq!(kind(Some("0.2.0"), "0.1.0"), Kind::Older);
    }

    #[test]
    fn a_new_progress_file_has_no_events_yet() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("p.progress");
        std::fs::write(&file, "done\n").unwrap();
        start_progress(&file).unwrap();
        let mut read = 0;
        assert_eq!(new_events(&file, &mut read), vec![]);
        let mut text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, format!("{PROGRESS_MARK}\n"));
        text.push_str("step closing\r\n");
        std::fs::write(&file, text).unwrap();
        assert_eq!(new_events(&file, &mut read), vec![Event::Step(Step::Closing)]);
    }

    #[test]
    fn new_events_reads_only_what_was_added() {
        let dir = std::env::temp_dir().join(format!("nectarlink-setup-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.progress");
        std::fs::write(&file, "step closing\nstep files\n").unwrap();
        let mut read = 0;
        assert_eq!(new_events(&file, &mut read), vec![Event::Step(Step::Closing), Event::Step(Step::Files)]);
        assert_eq!(new_events(&file, &mut read), vec![]);
        std::fs::write(&file, "step closing\nstep files\nstep firewall\ndone\n").unwrap();
        assert_eq!(new_events(&file, &mut read), vec![Event::Step(Step::Firewall), Event::Done]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn copy_tree_copies_nested_files() {
        let base = std::env::temp_dir().join(format!("nectarlink-copytree-{}", std::process::id()));
        let from = base.join("from");
        std::fs::create_dir_all(from.join("qml/QtQuick")).unwrap();
        std::fs::write(from.join("a.dll"), b"a").unwrap();
        std::fs::write(from.join("qml/QtQuick/qmldir"), b"q").unwrap();
        copy_tree(&from, &base.join("to")).unwrap();
        assert_eq!(std::fs::read(base.join("to/qml/QtQuick/qmldir")).unwrap(), b"q");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_uninstall_window_takes_only_the_app_with_it() {
        let base = tempfile::tempdir().unwrap();
        let from = base.path().join("Nectarlink");
        for file in ["a.dll", "previous/a.dll", "new/a.dll", "undone/a.dll", "updater/u.exe", "qml/new/b.qml"]
        {
            let file = from.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "x").unwrap();
        }
        let to = base.path().join("to");
        copy_app(&from, &to).unwrap();
        assert!(to.join("a.dll").is_file() && to.join("qml/new/b.qml").is_file());
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 2);
    }

    #[test]
    fn a_full_drive_is_said_when_uninstalling() {
        let full = std::io::Error::from(std::io::ErrorKind::StorageFull);
        assert_eq!(why_not_handed_over(&full), "Not enough space on the disk.");
        let other = why_not_handed_over(&std::io::Error::other("no access"));
        assert!(other.contains("no access"), "{other}");
    }

    #[test]
    fn the_qr_code_is_a_png_in_the_colors_asked_for() {
        let url = android_qr([0x2C, 0x16, 0x00], [0xFF, 0xFF, 0xFF]);
        let png = url.strip_prefix("data:image/png;base64,").expect("a PNG data URL");
        let png = data_encoding::BASE64.decode(png.as_bytes()).unwrap();
        let shown = crate::platform::image::decode(&png).unwrap();
        assert_eq!((shown.width, shown.height), (QR_SIDE as u32, QR_SIDE as u32));
        let expected = crate::qr::pixels(ANDROID_URL, QR_SIDE, 2).unwrap();
        for (px, is_dark) in shown.bgra.as_chunks::<4>().0.iter().zip(expected) {
            assert_eq!(*px, if is_dark { [0x00, 0x16, 0x2C, 0xFF] } else { [0xFF; 4] });
        }
    }
}
