// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Checks soon (at most every [`MIN_BETWEEN`]), not waiting for the next turn.
pub fn check_soon() {
    let (soon, wake) = &SOON;
    *soon.lock().unwrap_or_else(|e| e.into_inner()) = true;
    wake.notify_all();
}

/// Waits up to `limit`; true when [`check_soon`] asked meanwhile.
fn wait_for_soon(limit: Duration) -> bool {
    let (soon, wake) = &SOON;
    let guard = soon.lock().unwrap_or_else(|e| e.into_inner());
    let (mut guard, _) =
        wake.wait_timeout_while(guard, limit, |asked| !*asked).unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *guard)
}

/// How long until the next check: by channel, and twice as long on battery.
fn check_every() -> Duration {
    check_every_for(channel(), crate::platform::on_battery())
}

pub(super) fn check_every_for(channel: Channel, on_battery: bool) -> Duration {
    let every = match channel {
        Channel::Nightly => NIGHTLY_EVERY,
        Channel::Stable => STABLE_EVERY,
    };
    if on_battery { every * 2 } else { every }
}

/// The main window came on screen: what it shows should be news, also on a PC that looks twice a
/// day. Never blocks it.
pub fn window_opened() {
    let old = unix_now().abs_diff(last_checked()) >= WINDOW_CHECKS_AFTER.as_secs();
    if AUTO.load(Ordering::Relaxed) && old {
        check_soon();
    }
}

/// The last check has to be this old for the window to start one.
const WINDOW_CHECKS_AFTER: Duration = Duration::from_secs(30 * 60);

pub(super) fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// How long to wait after so many failures in a row: often it's a network that isn't there yet,
/// right after a sign-in or a sleep.
pub(super) fn retry_after(failures: u32) -> Duration {
    const WAITS: [u64; 4] = [5, 15, 30, 60];
    Duration::from_secs(60 * WAITS[(failures.max(1) as usize - 1).min(WAITS.len() - 1)])
}

/// When the last check was, in Unix seconds, and how it went. By the clock: a PC that sleeps most
/// of the day would otherwise take days to get through 12 hours. A clock that was changed counts as
/// time gone by.
#[derive(Debug, Default)]
pub(super) struct Checks {
    tried: Option<u64>,
    failures: u32,
    /// By [`check_soon`].
    pub(super) asked: bool,
    /// When the daily count and waiting reports last had their turn: on the channel's schedule,
    /// however often something asks for a check.
    followed_up: Option<u64>,
}

impl Checks {
    pub(super) fn due(&self, now: u64, every: Duration) -> bool {
        let Some(tried) = self.tried else { return true };
        let wait = match self.failures {
            _ if self.asked => MIN_BETWEEN,
            0 => every,
            failures => retry_after(failures).min(every),
        };
        now.abs_diff(tried) >= wait.as_secs()
    }

    pub(super) fn done(&mut self, now: u64, answered: bool) {
        self.failures = if answered { 0 } else { self.failures.saturating_add(1) };
        (self.tried, self.asked) = (Some(now), false);
    }

    /// Whether it's their turn, which it then was.
    pub(super) fn follow_up(&mut self, now: u64, every: Duration) -> bool {
        let due = self.followed_up.is_none_or(|last| now.abs_diff(last) >= every.as_secs());
        if due {
            self.followed_up = Some(now);
        }
        due
    }
}

/// How downloading an update ahead went, so one that fails isn't asked for all the time.
#[derive(Debug, Default)]
pub(super) struct Ahead {
    /// Which file: a newer one starts over.
    sha256: String,
    failures: u32,
    tried: u64,
    wait: Duration,
    /// The folder can't be used, so the update task loads it.
    by_task: bool,
}

impl Ahead {
    /// Whether `update` can be installed at a quiet moment: it's downloaded, or the task loads it
    /// and it `may` be. Else each quiet look would read the feeds again and then not go on.
    pub(super) fn ready(&self, update: &Update, may: impl FnOnce() -> bool) -> bool {
        is_staged(update) || self.by_task && self.sha256 == update.sha256 && may()
    }

    pub(super) fn due(&self, sha256: &str, now: u64) -> bool {
        self.sha256 != sha256 || now.abs_diff(self.tried) >= self.wait.as_secs()
    }

    /// What's there of it stays, for the next try. Not a network's fault: a full disk, or files
    /// that don't match the feed. That takes longer to change, and may load all of it again.
    pub(super) fn failed(&mut self, sha256: &str, now: u64, error: &StageError, on_battery: bool) {
        let failures = if self.sha256 == sha256 { self.failures.saturating_add(1) } else { 1 };
        let wait = match error {
            StageError::Network(_) => retry_after(failures),
            StageError::Damaged | StageError::Disk(_) | StageError::Folder(_) => {
                Duration::from_secs(6 * 3600)
            }
        };
        let wait = if on_battery { wait * 2 } else { wait };
        let by_task = matches!(error, StageError::Folder(_));
        *self = Ahead { sha256: sha256.to_owned(), failures, tried: now, wait, by_task };
    }
}

/// Whether [`TASK`] is there. Asking starts a program, so while it isn't, as in a folder others can
/// change, that happens once an hour and not at every look. Never "no" for good: one time Windows
/// didn't answer would end automatic updates until a restart.
#[derive(Debug, Default)]
pub(super) struct TaskThere {
    missing: Option<u64>,
}

impl TaskThere {
    pub(super) fn ask(&mut self, now: u64, registered: impl FnOnce() -> bool) -> bool {
        const AGAIN_AFTER: u64 = 3600;
        if self.missing.is_some_and(|at| now.abs_diff(at) < AGAIN_AFTER) {
            return false;
        }
        let there = registered();
        self.missing = (!there).then_some(now);
        there
    }
}

/// Checks soon after startup, then on the channel's schedule ([`check_every`])
/// or sooner when asked ([`check_soon`]), while automatic checks are on. An
/// update found is downloaded and then installed at a quiet moment.
/// Whether this copy updates itself is found on that thread, never the caller's.
pub fn start() {
    let spawned = std::thread::Builder::new().name("updates".into()).spawn(|| {
        if !can_update() {
            // No update checks here, but the daily count and a report that
            // couldn't be sent still go.
            std::thread::sleep(FIRST_CHECK);
            loop {
                crate::bridge::report::follow_up();
                std::thread::sleep(Duration::from_secs(6 * 3600));
            }
        }
        std::thread::sleep(FIRST_CHECK);
        let (mut checks, mut ahead, mut task) = (Checks::default(), Ahead::default(), TaskThere::default());
        // Asked for by the window as it opened: the first check is that one.
        wait_for_soon(Duration::ZERO);
        loop {
            // Without this thread nothing would ever update again.
            let turn = std::panic::AssertUnwindSafe(|| look(&mut checks, &mut ahead, &mut task));
            if std::panic::catch_unwind(turn).is_err() {
                tracing::error!("looking for updates failed; it goes on with the next look");
            }
            let waits = installs_itself() && available().is_some();
            checks.asked |= wait_for_soon(if waits { LOOK_FOR_QUIET } else { LOOK_EVERY });
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "won't check for updates");
    }
}

/// Automatic checks and installs are on, here where updates can install by themselves.
fn installs_itself() -> bool {
    AUTO.load(Ordering::Relaxed) && AUTO_INSTALL.load(Ordering::Relaxed) && can_install_unattended()
}

/// One look at whether there's something to do: a check, a download, an install.
fn look(checks: &mut Checks, ahead: &mut Ahead, task: &mut TaskThere) {
    if checks.due(unix_now(), check_every()) {
        let mut answered = true;
        if AUTO.load(Ordering::Relaxed) {
            CHECK_FAILED.store(false, Ordering::Relaxed);
            check(false, checks.asked);
            answered = !CHECK_FAILED.load(Ordering::Relaxed);
        }
        // Before what follows: that has the network to itself for a while.
        checks.done(unix_now(), answered);
        if answered && checks.follow_up(unix_now(), check_every()) {
            crate::bridge::report::follow_up();
        }
        if answered && available().is_none() {
            clear_leftovers();
            waiting::forget(&core_host::host().data_dir);
        }
        tidy();
    }
    remind();
    if !installs_itself() {
        waiting::forget(&core_host::host().data_dir);
        return;
    }
    if let Some(update) = available() {
        download_ahead(ahead, &update);
        if let Some(ready) = staged_for(&update) {
            waiting::note(&core_host::host().data_dir, env!("CARGO_PKG_VERSION"), ready, unix_now());
        }
    }
    if available().is_some_and(|update| {
        ahead.ready(&update, may_download_ahead) && attempt::may_try_now(&update.version)
    }) {
        let download = || task_may_install() && task.ask(unix_now(), task_registered) && download_by_itself();
        at_a_quiet_moment(quiet, download, || match install_with_task(false) {
            Ok(()) => {}
            Err(NotInstalled::NotNow) => tracing::info!("the automatic update waits for another time"),
            Err(e) => {
                tracing::warn!(error = ?e, "the automatic update didn't start");
                // This copy never closed, so no start says it. The user's own click does.
                if attempt::failed_again(&core_host::host().data_dir)
                    && !crate::bridge::updater::installing_now()
                {
                    announce_update_failed(false);
                }
            }
        });
    }
}

/// Whether an update may be downloaded that nobody asked for: with automatic installs on for every
/// account, and over a network that costs nothing by the megabyte.
fn may_download_ahead() -> bool {
    let machine = machine_auto();
    installs_itself() && !machine.someone_off && machine.legacy != Some(false) && !metered()
}

fn metered() -> bool {
    #[cfg(windows)]
    {
        crate::platform::doctor::network_is_metered()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Downloads `update` before the quiet moment to install it, and before a click on Update. On
/// battery once, with longer waits after that, and not while Windows saves that too.
fn download_ahead(ahead: &mut Ahead, update: &Update) {
    if is_staged(update) || !ahead.due(&update.sha256, unix_now()) {
        return;
    }
    let saves_battery = crate::platform::on_battery() && crate::platform::power_saver();
    if saves_battery || !may_download_ahead() {
        return;
    }
    let started = *revision();
    let go_on = || *revision() == started && may_download_ahead();
    match stage_ahead(update, &go_on) {
        None => {}
        Some(Ok(_)) => tracing::info!(version = update.version, "the update is downloaded and waits"),
        Some(Err(e)) => {
            tracing::info!(error = %e, "the update couldn't be downloaded ahead yet");
            ahead.failed(&update.sha256, unix_now(), &e, crate::platform::on_battery());
        }
    }
}

/// Installs an update by itself when it's `quiet`, and still is once it's downloaded: that can take
/// a while, and somebody may be back by then. What's downloaded stays for the next quiet moment.
pub(super) fn at_a_quiet_moment(
    quiet: impl Fn() -> bool,
    download: impl FnOnce() -> bool,
    install: impl FnOnce(),
) {
    if !quiet() || !download() {
        return;
    }
    if quiet() {
        install();
    } else {
        tracing::info!("somebody uses the PC again; the update waits");
    }
}

/// Downloads the update found, for the task to install. Whether it may.
fn download_by_itself() -> bool {
    tracing::info!("installing the update at a quiet moment");
    let Some((started, update)) = prepare_install() else { return false };
    // Mostly it's there. A newer one than that may have come meanwhile.
    if !is_staged(&update) && !may_download_ahead() {
        return false;
    }
    let go_on = || *revision() == started && may_download_ahead();
    // The user clicked Update meanwhile.
    let Some(staged) = stage_ahead(&update, &go_on) else { return false };
    match staged {
        // Without the shared folder the task downloads it for itself.
        Ok(_) | Err(StageError::Folder(_)) => {
            eligible(started, *revision(), channel(), &update)
                && AUTO.load(Ordering::Relaxed)
                && AUTO_INSTALL.load(Ordering::Relaxed)
        }
        Err(e) => {
            tracing::info!(error = %e, "the automatic update couldn't be downloaded yet");
            false
        }
    }
}

/// One check at a time. Let go also when it panics: `updates` goes on after that, and would never
/// check again.
pub(super) struct Checking<'a>(&'a AtomicBool);

impl<'a> Checking<'a> {
    /// `None` while another one runs.
    pub(super) fn start(running: &'a AtomicBool) -> Option<Checking<'a>> {
        (!running.swap(true, Ordering::AcqRel)).then(|| Checking(running))
    }
}

impl Drop for Checking<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Checks now (blocking). `told`: the user asked, so say "up to date" too.
/// Returns what to tell the user.
pub fn check_now(told: bool) -> Option<String> {
    check(told, told)
}

/// `asked`: see [`latest`].
fn check(told: bool, asked: bool) -> Option<String> {
    let checking = Checking::start(&CHECKING)?;
    let started = *revision();
    let result = latest(asked);
    let current = revision();
    drop(checking);
    if *current != started || matches!(&result, Ok(Some(u)) if !eligible(started, *current, channel(), u)) {
        return None;
    }
    match result {
        Ok(Some(update)) => {
            mark_checked();
            let new = found().as_ref() != Some(&update);
            *found() = Some(update.clone());
            core_host::host().hub.update(|_| Changes::UPDATE);
            if new {
                announce(&update);
            }
            Some(tr!("Updater", "NectarLink %1 is available.", title(&update)))
        }
        Ok(None) => {
            nothing_newer();
            told.then(|| nothing_newer_text(went_back_from().as_deref(), env!("CARGO_PKG_VERSION")))
        }
        Err(e) => {
            CHECK_FAILED.store(true, Ordering::Relaxed);
            tracing::info!(error = %e, "couldn't check for updates");
            told.then(|| tr!("Updater", "Couldn't check for updates. Check your internet connection."))
        }
    }
}

/// Nothing newer on this channel now (it may have just changed, or a release
/// was withdrawn): what was found before isn't for this install anymore.
pub(super) fn nothing_newer() {
    mark_checked();
    if found().take().is_some() {
        toast::remove(TOAST_GROUP, AVAILABLE_TOAST_KEY);
        core_host::host().hub.update(|_| Changes::UPDATE);
    }
}

/// When the update feed last answered, in Unix seconds; 0 if it never has.
pub fn last_checked() -> u64 {
    let known = LAST_CHECKED.load(Ordering::Relaxed);
    if known != 0 {
        return known;
    }
    let saved = std::fs::read_to_string(core_host::host().data_dir.join(LAST_CHECKED_FILE))
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0);
    LAST_CHECKED.store(saved, Ordering::Relaxed);
    saved
}

pub(super) fn mark_checked() {
    let now = unix_now();
    LAST_CHECKED.store(now, Ordering::Relaxed);
    if let Err(e) = std::fs::write(core_host::host().data_dir.join(LAST_CHECKED_FILE), now.to_string()) {
        tracing::debug!(error = %e, "couldn't keep the update check's time");
    }
    core_host::host().hub.update(|_| Changes::UPDATE);
}

/// Tells about an update that has waited long enough, or since updates stopped
/// installing by themselves ([`notice`]), once there's somebody to see it.
fn remind() {
    if let Some(update) = available()
        && !quiet()
        && notice::pops_up_now(&update.version)
    {
        tell(&update, true);
    }
}

fn announce(update: &Update) {
    tell(update, notice::pops_up_now(&update.version));
}

/// The notification about `update`: popping up, or quietly in the notification center.
fn tell(update: &Update, pops_up: bool) {
    toast::show(toast::Toast {
        device: TOAST_GROUP.into(),
        key: AVAILABLE_TOAST_KEY.into(),
        title: tr!("Updater", "NectarLink %1 is available", title(update)),
        body: tr!("Updater", "Update now, or later from Settings."),
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: vec![(ACTION_UPDATE.into(), tr!("Updater", "Update"))],
        reply: None,
        silent: !pops_up,
        progress: None,
        call: false,
        persistent: false,
    });
}

/// How long nobody may have used the PC before an update installs by itself. `waits`: how long
/// updates have waited ([`waiting`]); `window`: whether NectarLink's window is open.
///
/// Many PCs go to sleep after a few minutes, and some are never left alone for longer. So a locked
/// PC counts soon, and after a day a short pause does, with the window closed: NectarLink is only
/// gone from the tray for a moment then.
pub(super) fn quiet_for(locked: bool, waits: Option<Duration>, window: bool) -> Duration {
    const A_DAY: Duration = Duration::from_secs(24 * 3600);
    if locked {
        Duration::from_secs(60)
    } else if !window && waits.is_some_and(|waits| waits >= A_DAY) {
        Duration::from_secs(2 * 60)
    } else {
        Duration::from_secs(5 * 60)
    }
}

/// Whether `copying` in the phone's folder or a folder sync, or another PC's mouse resting on this
/// one, holds an update back when updates have waited for as long as `waits`. Not for ever: a
/// program can read or write there every minute, and a mouse can be left here for days.
pub(super) fn holds_back(copying: bool, waits: Option<Duration>) -> bool {
    const AT_MOST: Duration = Duration::from_secs(3 * 24 * 3600);
    copying && waits.is_none_or(|waits| waits < AT_MOST)
}

/// Nobody has used the PC for a while, and nothing is going on that an update
/// would cut off: what quitting would ask about ([`crate::quit::gather`]), a phone that's the
/// gamepad for a game included, another PC's mouse on this one, a
/// screen or webcam still starting, a call, or files on their way in the phone's folder or a
/// folder sync.
pub(super) fn quiet() -> bool {
    // The update closes every copy on the PC, and the rest speaks for this
    // account only: another one may be in the middle of something. One that's
    // signed in but not in use doesn't count, or the two would wait for each
    // other for good. Its copy is asked to make way too, and comes back.
    #[cfg(windows)]
    if !only_me() && crate::platform::programs::used_in_another_session(APP_EXE) {
        return false;
    }
    quiet_here()
}

/// [`quiet`], for this account only.
pub(super) fn quiet_here() -> bool {
    // Where the desktop can't say, a locked PC is one nobody uses.
    let locked = crate::platform::session_locked();
    let waits = available()
        .and_then(|_| waiting::so_far(&core_host::host().data_dir, env!("CARGO_PKG_VERSION"), unix_now()));
    let quiet_for = quiet_for(locked, waits, crate::core_stop::window_shown());
    let active =
        || crate::platform::input::user_active_within_ms(quiet_for.as_millis() as u32).unwrap_or(!locked);
    if in_use(active) {
        return false;
    }
    let mirroring = crate::mirror::windows().iter().any(|(_, shown)| {
        matches!(shown.phase, crate::mirror::Phase::Asking | crate::mirror::Phase::Showing)
    });
    let calling = crate::calls::active_or_ringing(None).is_some();
    let webcam = !matches!(crate::webcam::phase(), crate::webcam::Phase::Idle);
    let copying = holds_back(crate::storage::moving::copying(), waits);
    let others_mouse = holds_back(crate::pointer_in::is_here(), waits);
    !(mirroring || calling || webcam || copying || others_mouse || crate::pc_mirror::is_active())
        && crate::quit::gather(false).is_empty()
}

/// Whether somebody uses this PC: with its own input (`active`), or with its mouse on a device
/// beside it, which the system needn't count as input. Not by `input_share`: a phone that used
/// Control PC once stays the one there until it disconnects.
pub(crate) fn in_use(active: impl FnOnce() -> bool) -> bool {
    #[cfg(any(windows, target_os = "macos"))]
    if crate::platform::pointer_hooks::has_the_mouse() {
        return true;
    }
    active()
}

/// Whether setup registered [`TASK`] on this PC, with an updater that starts. Windows says it
/// started the task even when it can't start the program.
#[cfg(windows)]
pub(super) fn task_registered() -> bool {
    use nectarlink_update::installed::{in_use, works};
    nectarlink_update::tasks::exists(TASK)
        && install_dir().and_then(|dir| in_use(&dir)).is_some_and(|updater| works(&updater))
}

#[cfg(not(windows))]
pub(super) fn task_registered() -> bool {
    false
}
