// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Handing the installation over: this copy quits, and something it leaves behind opens the
//! new version, or this one again if the update didn't go through.

use super::*;

/// The updater that belongs to this installation, in a place only administrators can change.
#[cfg(windows)]
pub(super) fn updater_exe() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    exe.parent()
        .and_then(nectarlink_update::installed::updater)
        .ok_or_else(|| "no updater is installed".into())
}

/// [`updater_exe`], if Windows starts it: a virus scanner may block it.
#[cfg(windows)]
pub(super) fn working_updater() -> Result<PathBuf, String> {
    let exe = updater_exe()?;
    if nectarlink_update::installed::works(&exe) { Ok(exe) } else { Err("the updater doesn't start".into()) }
}

/// Starts [`TASK`], tries the new version once it's unpacked, and quits so the
/// installer can replace this copy; the updater opens the new version
/// afterwards. `shown`: open its window again (the user asked for the update)
/// rather than start in the tray. Blocks for as long as that takes; this app
/// goes on meanwhile, and altogether when it returns an error.
#[cfg(windows)]
pub(super) fn install_with_task(shown: bool) -> Result<(), NotInstalled> {
    let task = NotInstalled::Task;
    let update = available().ok_or_else(|| task("no update".into()))?;
    let data_dir = &core_host::host().data_dir;
    let earlier = attempt::read(data_dir);
    // Without a note of it, a task that can't install would be asked again
    // after every restart: only a click goes on then.
    if let Err(e) = attempt::note_asked(data_dir, &update.version)
        && !shown
    {
        return Err(task(format!("couldn't note the attempt: {e}")));
    }
    let before = result::last_so_far();
    if !nectarlink_update::tasks::start(TASK) {
        return Err(task("the task didn't start".into()));
    }
    let tried = trial::wait_and_try(before.as_ref(), || false).inspect_err(|outcome| {
        tracing::warn!(?outcome, "the update stopped before it replaced anything");
        result::count(*outcome);
        attempt::note_counted(data_dir);
    });
    let ready = tried.map_err(NotInstalled::Update)?;
    // Unpacking and the trial took a while. The user may have asked for it meanwhile, or just be back:
    // then it's tried again at the next quiet moment.
    let shown = shown || crate::bridge::updater::asked_for();
    if let Some(version) = &ready
        && !shown
        && !quiet()
    {
        attempt::put_back(data_dir, earlier);
        trial::put_off(version);
        return Err(NotInstalled::NotNow);
    }
    let _opener = hand_over(ready.as_deref(), shown).inspect_err(|e| {
        if let NotInstalled::Update(outcome) = e {
            result::count(*outcome);
            attempt::note_counted(data_dir);
        }
    })?;
    tracing::info!(version = update.version, "updating; quitting for the installer");
    quit_for_update();
    Ok(())
}

/// Leaves the updater waiting to open the app again, and then lets the version that passed its
/// trial (`ready`) be installed. Without something to open it, or when the updater doesn't wait for
/// the answer any more: better no update.
#[cfg(windows)]
pub(super) fn hand_over(ready: Option<&str>, shown: bool) -> Result<Opener, NotInstalled> {
    let opener = open_again(shown);
    if let Some(version) = ready {
        trial::answer(version, if opener.is_ok() { trial::Answer::Runs } else { trial::Answer::DoesntRun });
    }
    let opener = opener.map_err(NotInstalled::Task)?;
    match ready.map_or(Ok(()), trial::is_taken) {
        Ok(()) => Ok(opener),
        Err(outcome) => {
            opener.cancel();
            Err(NotInstalled::Update(outcome))
        }
    }
}

/// What waits to open the app again. It goes on without this.
#[cfg(windows)]
#[derive(Debug)]
pub(super) struct Opener(std::process::Child);

#[cfg(windows)]
impl Opener {
    /// The app doesn't quit after all.
    pub(super) fn cancel(mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        OPENER.store(false, Ordering::Release);
    }
}

/// Starts the updater as this user, to open the app again once the update is over and this copy
/// has quit.
#[cfg(windows)]
pub(super) fn open_again(shown: bool) -> Result<Opener, String> {
    use nectarlink_update::open::{OPEN_ARG, SHOWN_ARG};
    let mut cmd = std::process::Command::new(updater_exe()?);
    cmd.args([OPEN_ARG, &std::process::id().to_string()]).args(shown.then_some(SHOWN_ARG));
    cmd.creation_flags(CREATE_NO_WINDOW)
        // Not in this app's folder: setup can't put a new one in place of a folder something runs in.
        .current_dir(std::env::temp_dir())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let child =
        nectarlink_update::win::process::start_quietly(&mut cmd).map_err(|e| format!("the updater: {e}"))?;
    OPENER.store(true, Ordering::Release);
    Ok(Opener(child))
}

/// Setup asks this copy, like every other on the PC, to make way for an update
/// (`win::setup_asks`): it saves and quits, and with `reopen` comes back once setup
/// is done, unless something already waits to open it. In the tray, or with its
/// window when the user asked for this update: a version without the updater
/// installs as soon as it's unpacked, before [`hand_over`].
#[cfg(windows)]
pub fn make_way(reopen: bool) {
    if reopen
        && !OPENER.load(Ordering::Acquire)
        && let Err(e) = open_again(crate::bridge::updater::asked_for())
    {
        tracing::warn!(error = e, "nothing opens this copy again after the update");
    }
    quit_for_update();
}

#[cfg(not(windows))]
pub(super) fn install_with_task(_shown: bool) -> Result<(), NotInstalled> {
    Err(NotInstalled::Task(format!("{TASK} requires Windows")))
}

/// `--update-service`: what the update task ran up to 0.1.7. One that's still around, as setup
/// couldn't register the new one, starts the updater. Remove this two releases after 0.1.8.
pub fn run_service() -> ExitCode {
    #[cfg(windows)]
    {
        let started = updater_exe().and_then(|exe| {
            let mut cmd = std::process::Command::new(exe);
            cmd.arg(nectarlink_update::service::SERVICE_ARG).creation_flags(CREATE_NO_WINDOW);
            // Not waited for: the installer replaces this program, which must not be running.
            cmd.spawn().map_err(|e| e.to_string())
        });
        if started.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
    }
    #[cfg(not(windows))]
    ExitCode::FAILURE
}

// Only Linux relaunches with a shell; the Mac app doesn't update itself yet.
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(super) fn relaunch_version_allowed(version: &str) -> bool {
    version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
}

/// Waits for the process `$1` to end, 15 seconds at most (quitting takes up to
/// 10), then runs the rest: started any sooner, the new version would find the
/// old one still there and leave it to that.
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(super) const UNIX_RELAUNCHER: &str = "\
old=$1; shift; waited=0
while [ \"$waited\" -lt 15 ] && kill -0 \"$old\" 2>/dev/null; do sleep 1; waited=$((waited + 1)); done
exec \"$@\"";

#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(super) fn spawn_relauncher(exe: &Path, version: &str, shown: bool) -> Result<(), String> {
    let exe =
        exe.to_str().filter(|e| !e.contains('\'') && !e.contains('\n')).ok_or("unusual install path")?;
    if !relaunch_version_allowed(version) {
        return Err("unusual version".into());
    }
    let mut cmd = std::process::Command::new("sh");
    cmd.arg("-c").arg(UNIX_RELAUNCHER).arg("sh").arg(std::process::id().to_string()).arg(exe);
    if !shown {
        cmd.arg("--minimized");
    }
    cmd.arg(UPDATED_ARG);
    // The program itself, not the launcher that sets this; an AppImage sets its own.
    #[cfg(target_os = "linux")]
    if std::env::var_os("APPIMAGE").is_none() {
        crate::platform::launch_env::for_own_program(&mut cmd);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("relauncher: {e}"))
}
