// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Handing the installation over: this copy quits, and something it leaves behind opens the
//! new version, or this one again if the update didn't go through.

use super::*;

/// Why the update handed to the task isn't being installed, while this app goes on.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum NotInstalled {
    /// The task doesn't work here. In English, for the log.
    Task(String),
    /// The task works, but the update didn't get as far as replacing this app.
    #[cfg_attr(not(windows), allow(dead_code))]
    Update(Outcome),
    /// Nothing is wrong with it: somebody is at the PC, or at this very update.
    #[cfg_attr(not(windows), allow(dead_code))]
    NotNow,
}

/// The install folder this copy runs from.
#[cfg(windows)]
pub(super) fn install_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

/// The updater that belongs to this installation, in a place only administrators can change.
#[cfg(windows)]
fn updater_exe() -> Result<PathBuf, String> {
    install_dir()
        .and_then(|dir| nectarlink_update::installed::updater(&dir))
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
/// Nobody asked for one that isn't `shown`: it waits when somebody is back.
#[cfg(windows)]
pub(super) fn install_with_task(shown: bool) -> Result<(), NotInstalled> {
    let task = NotInstalled::Task;
    let _turn = hand_over_turn(shown).ok_or(NotInstalled::NotNow)?;
    if crate::bridge::app::is_quit_requested() {
        return Ok(());
    }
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
    if shown {
        crate::bridge::updater::handed_over();
    }
    // The user waits for it now, also when it started by itself.
    let wanted = || shown || USER_JOINED.load(Ordering::Acquire);
    let before = result::last_so_far();
    if !nectarlink_update::tasks::start(TASK) {
        return Err(task("the task didn't start".into()));
    }
    let mut hold = None;
    let tried = trial::wait_and_try(
        before.as_ref(),
        Some(TASK_STARTS_WITHIN),
        || false,
        || {
            // Only for an update that's installed without a trial. The others wait for this copy anyway.
            if wanted() {
                hold = None;
            } else if hold.is_none() && !quiet_here() {
                hold = crate::platform::setup_asks::hold_update();
            }
        },
    );
    let ready = match tried {
        Ok(ready) => ready,
        Err(Outcome::PutOff) => {
            attempt::put_back(data_dir, earlier);
            return Err(NotInstalled::NotNow);
        }
        Err(outcome) => {
            tracing::warn!(?outcome, "the update stopped before it replaced anything");
            return Err(stopped(outcome, !shown && wanted()));
        }
    };
    // Unpacking and the trial took a while. The user may just be back: then it's tried again at the
    // next quiet moment.
    let shown = wanted();
    if let Some(version) = &ready
        && !shown
        && !quiet()
    {
        attempt::put_back(data_dir, earlier);
        trial::put_off(version);
        return Err(NotInstalled::NotNow);
    }
    hand_over(ready.as_deref(), shown).map_err(|e| match e {
        NotInstalled::Update(outcome) => stopped(outcome, false),
        e => e,
    })?;
    toast::remove(TOAST_GROUP, AVAILABLE_TOAST_KEY);
    tracing::info!(version = update.version, "updating; quitting for the installer");
    quit_for_update();
    Ok(())
}

/// How long the task may take to start and say so. Windows says it started also when something keeps
/// its program from running.
#[cfg(windows)]
const TASK_STARTS_WITHIN: Duration = Duration::from_secs(60);

/// The update handed to the task stopped with `outcome`. `joined`: the user clicked Update meanwhile,
/// and that click hears of it ([`stopped_for_a_click`]).
#[cfg(windows)]
fn stopped(outcome: Outcome, joined: bool) -> NotInstalled {
    result::count(outcome);
    attempt::note_counted(&core_host::host().data_dir);
    if joined {
        *STOPPED.lock().unwrap_or_else(|e| e.into_inner()) = Some(outcome);
    }
    NotInstalled::Update(outcome)
}

/// How the automatic update ended that a click on Update joined. Not when the task itself didn't
/// work, or it only waited: the click goes on then.
pub(super) fn stopped_for_a_click() -> Option<Outcome> {
    STOPPED.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Whose turn it is to hand an update to the task. A click on Update joins an
/// automatic one that's under way, and waits for how that ends; an automatic one
/// leaves it to a click: `None`.
pub(super) fn hand_over_turn(shown: bool) -> Option<MutexGuard<'static, ()>> {
    turn_of(&HANDING_OVER, &USER_JOINED, shown, crate::bridge::updater::handed_over)
}

pub(super) fn turn_of<'a>(
    turn: &'a Mutex<()>,
    joined: &AtomicBool,
    shown: bool,
    under_way: impl FnOnce(),
) -> Option<MutexGuard<'a, ()>> {
    match turn.try_lock() {
        Ok(turn) => Some(turn),
        Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(TryLockError::WouldBlock) if shown => {
            under_way();
            joined.store(true, Ordering::Release);
            let turn = turn.lock().unwrap_or_else(|e| e.into_inner());
            joined.store(false, Ordering::Release);
            Some(turn)
        }
        Err(TryLockError::WouldBlock) => None,
    }
}

/// Leaves the updater waiting to open the app again, and then lets the version that passed its
/// trial (`ready`) be installed. Without something to open it, or when the updater doesn't wait for
/// the answer any more: better no update.
#[cfg(windows)]
pub(super) fn hand_over(ready: Option<&str>, shown: bool) -> Result<(), NotInstalled> {
    let opener = open_again(shown);
    if let Some(version) = ready {
        trial::answer(version, if opener.is_ok() { trial::Answer::Runs } else { trial::Answer::DoesntRun });
    }
    keep_waiting(opener.map_err(NotInstalled::Task)?);
    ready.map_or(Ok(()), trial::is_taken).map_err(|outcome| {
        cancel_opener();
        NotInstalled::Update(outcome)
    })
}

/// What waits to open the app again. It goes on without this.
#[cfg(windows)]
#[derive(Debug)]
pub(super) struct Opener(pub(super) std::process::Child);

#[cfg(windows)]
impl Opener {
    fn end(mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(windows)]
fn waiting() -> MutexGuard<'static, Option<Opener>> {
    OPENER.lock().unwrap_or_else(|e| e.into_inner())
}

/// `opener` opens the app once it has quit, instead of one that waited before.
#[cfg(windows)]
pub(super) fn keep_waiting(opener: Opener) {
    if let Some(before) = waiting().replace(opener) {
        before.end();
    }
}

/// The app doesn't quit after all, or for good.
#[cfg(windows)]
pub(super) fn cancel_opener() {
    if let Some(opener) = waiting().take() {
        opener.end();
    }
}

/// This copy ends. Unless that's for an update, the user wants it closed, also
/// when one is about to install: nothing opens it again.
#[cfg(windows)]
pub fn quitting() {
    if !FOR_UPDATE.load(Ordering::Acquire) {
        FOR_GOOD.store(true, Ordering::Release);
        cancel_opener();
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
    nectarlink_update::win::process::start_quietly(&mut cmd)
        .map(Opener)
        .map_err(|e| format!("the updater: {e}"))
}

/// Setup asks this copy, like every other on the PC, to make way for an update
/// (`win::setup_asks`): it saves and quits, and with `reopen` comes back once setup
/// is done, unless something already waits to open it or the user just quit it. In the
/// tray, or with its window when the user asked for this update: a version without the
/// updater installs as soon as it's unpacked, before [`hand_over`].
#[cfg(windows)]
pub fn make_way(reopen: bool) {
    if reopen && !FOR_GOOD.load(Ordering::Acquire) && waiting().is_none() {
        match open_again(crate::bridge::updater::installing_now()) {
            Ok(opener) => keep_waiting(opener),
            Err(e) => tracing::warn!(error = e, "nothing opens this copy again after the update"),
        }
    }
    quit_for_update();
}

#[cfg(not(windows))]
pub(super) fn install_with_task(_shown: bool) -> Result<(), NotInstalled> {
    Err(NotInstalled::Task(format!("{TASK} requires Windows")))
}

/// `--update-service`: what the update task ran up to 0.1.8. One that's still around, as an
/// update was cut off before setup registered the new one, starts the updater.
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

/// How long quitting can take: a recording is saved first, and the rest has its own
/// limit. The seconds on top are for what comes before both.
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(super) const OLD_COPY_QUITS: Duration = crate::mirror::SAVE_WAIT
    .saturating_add(crate::quit_watchdog::DEADLINE)
    .saturating_add(Duration::from_secs(5));

/// Waits for the process `$1` to end, `$2` seconds at most, then runs the rest:
/// started any sooner, the new version would find the old one still there and
/// leave it to that.
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(super) const UNIX_RELAUNCHER: &str = "\
old=$1; most=$2; shift 2; waited=0
while [ \"$waited\" -lt \"$most\" ] && kill -0 \"$old\" 2>/dev/null; do sleep 1; waited=$((waited + 1)); done
exec \"$@\"";

/// [`UNIX_RELAUNCHER`] for the program `exe`, once the process `old` has ended. The path
/// is an argument, never part of the script, so any will do.
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(super) fn unix_relauncher(exe: &Path, old: u32, shown: bool) -> std::process::Command {
    let mut cmd = std::process::Command::new("sh");
    cmd.arg("-c").arg(UNIX_RELAUNCHER).arg("sh").arg(old.to_string());
    cmd.arg(OLD_COPY_QUITS.as_secs().to_string()).arg(exe);
    if !shown {
        cmd.arg("--minimized");
    }
    cmd.arg(UPDATED_ARG);
    // The program itself, not the launcher that sets this; an AppImage sets its own.
    #[cfg(target_os = "linux")]
    if std::env::var_os("APPIMAGE").is_none() {
        crate::platform::launch_env::for_own_program(&mut cmd);
    }
    cmd
}

// Only Windows and Linux relaunch after an update; the Mac app doesn't update itself yet.
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(super) fn spawn_relauncher(exe: &Path, shown: bool) -> Result<(), String> {
    unix_relauncher(exe, std::process::id(), shown)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("relauncher: {e}"))
}
