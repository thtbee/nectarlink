// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Re-checks the signed update feeds before downloading, so an install always
/// takes the newest build instead of a remembered older one. `None` when the
/// feeds have nothing newer now: the remembered build was withdrawn. On a fetch
/// error (offline), falls back to `remembered` silently.
pub(super) fn refresh_before_install(
    remembered: Update,
    fetch: impl FnOnce() -> Result<Option<Update>, String>,
) -> Option<(Update, bool)> {
    match fetch() {
        Ok(Some(fresh)) => Some((fresh, true)),
        Ok(None) => None,
        Err(e) => {
            tracing::info!(
                error = %e,
                "couldn't re-check for updates before installing; using the remembered build"
            );
            Some((remembered, false))
        }
    }
}

pub(super) fn prepare_install() -> Option<(u64, Update)> {
    let started = *revision();
    let remembered = available()?;
    let refreshed = refresh_before_install(remembered, latest);
    let current = revision();
    let Some((update, refreshed)) = refreshed else {
        // After a channel switch meanwhile, that answer was the old channel's.
        if *current == started {
            tracing::info!("the update found before isn't offered anymore");
            nothing_newer();
        }
        return None;
    };
    if !eligible(started, *current, channel(), &update) {
        return None;
    }
    if refreshed {
        *found() = Some(update.clone());
        mark_checked();
    }
    Some((started, update))
}

/// Installs the update found: re-checks the signed feed so it always downloads
/// the newest build (reporting `progress(done, total)`), then installs with
/// [`TASK`] when it's there (no prompt), otherwise by running the installer,
/// which asks for administrator rights. Blocking. Returns what went wrong, in
/// words for the user. On success the app is about to quit for the installer.
pub fn install(progress: impl FnMut(u64, u64)) -> Result<(), String> {
    let no_update = || tr!("Updater", "There's no update to install.");
    // An automatic one may be with the task right now. Its attempt is noted already, and only
    // counts as failed once it's over.
    drop(hand_over_turn(true));
    if crate::bridge::app::is_quit_requested() {
        return Ok(());
    }
    let (started, update) = prepare_install().ok_or_else(no_update)?;
    toast::remove(TOAST_GROUP, AVAILABLE_TOAST_KEY);
    let staged = match stage(&update, progress) {
        Ok(staged) => staged,
        // The task and the elevated update download it for themselves then.
        Err(StageError::Folder(e)) if cfg!(windows) => {
            tracing::warn!(
                error = e,
                "can't use the shared downloads folder; the update downloads by itself"
            );
            PathBuf::new()
        }
        Err(e) => {
            tracing::warn!(error = %e, "update download failed");
            return Err(e.for_user());
        }
    };
    if !eligible(started, *revision(), channel(), &update) {
        return Err(no_update());
    }
    // With automatic updates off on this PC (any account's choice) the task
    // installs nothing, so the installer asks for an administrator instead.
    // So does this version when the task was asked for it before and didn't install it.
    let failed = attempt::task_failed(&core_host::host().data_dir, &update.version);
    if hand_to_task(failed, || task_registered() && task_may_install()) {
        match install_with_task(true) {
            Ok(()) => return Ok(()),
            Err(e) => {
                tracing::warn!(error = ?e, "the update task didn't start; asking for permission instead")
            }
        }
    }
    if !eligible(started, *revision(), channel(), &update) {
        return Err(no_update());
    }
    install_with_prompt(&update, &staged)
}

/// Whether "Update" goes through the task: not after it `failed` with this
/// version, whatever the reason, or every click would only close and reopen the app.
pub(super) fn hand_to_task(failed: bool, task_ready: impl FnOnce() -> bool) -> bool {
    !failed && task_ready()
}

/// Why a download didn't produce a checked installer.
#[derive(Debug)]
pub enum StageError {
    Network(String),
    Damaged,
    Disk(String),
    /// The folder downloads go in can't be used (on Windows, all accounts share it).
    Folder(String),
}

impl From<second_place::Failed> for StageError {
    fn from(failed: second_place::Failed) -> StageError {
        match failed {
            second_place::Failed::Network(e) => StageError::Network(e),
            second_place::Failed::Damaged => StageError::Damaged,
            second_place::Failed::Disk(e) => StageError::Disk(e),
        }
    }
}

impl StageError {
    pub(super) fn for_user(&self) -> String {
        match self {
            StageError::Network(_) => {
                tr!(
                    "Updater",
                    "The update couldn't be downloaded. Check your internet connection and try again."
                )
            }
            StageError::Damaged => {
                tr!("Updater", "The download was damaged, so it wasn't installed. Try again.")
            }
            StageError::Disk(_) | StageError::Folder(_) => {
                tr!("Updater", "The update couldn't be saved. Check that there's free space and try again.")
            }
        }
    }
}

impl std::fmt::Display for StageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StageError::Network(e) => write!(f, "network: {e}"),
            StageError::Damaged => f.write_str("checksum mismatch"),
            StageError::Disk(e) => write!(f, "disk: {e}"),
            StageError::Folder(e) => write!(f, "folder: {e}"),
        }
    }
}

/// The flag the relauncher passes to the new version.
pub const UPDATED_ARG: &str = "--updated";

/// The file that remembers which version last ran, to notice an update
/// however it was installed (the task, the installer, or setup by hand).
pub(super) const LAST_VERSION_FILE: &str = "last-version";

/// Records this version as the one that ran, and returns the one before it
/// when this one is newer: the app was just updated.
pub fn note_running_version(data_dir: &Path) -> Option<String> {
    let path = data_dir.join(LAST_VERSION_FILE);
    let previous = std::fs::read_to_string(&path).ok().map(|v| v.trim().to_owned());
    let current = env!("CARGO_PKG_VERSION");
    if previous.as_deref() != Some(current)
        && let Err(e) = std::fs::write(&path, current)
    {
        tracing::warn!(error = %e, "can't note the running version");
    }
    attempt::settle(data_dir, current);
    #[cfg(any(windows, test))]
    drop_old_updaters_files(data_dir);
    previous.filter(|p| is_newer(current, p))
}

/// 0.1.8-nightly.10 watched whether a new version ran, and tried one on a copy of the data. What
/// it kept for that in the data folder goes: the copy has the pairings and the history in it.
#[cfg(any(windows, test))]
pub(super) fn drop_old_updaters_files(data_dir: &Path) {
    for name in ["ran-well", "update-watch.json"] {
        let _ = std::fs::remove_file(data_dir.join(name));
    }
    let _ = std::fs::remove_dir_all(data_dir.join("trial"));
}

/// A version's release line, its major and minor numbers: `0.1.6-nightly.14`
/// is `(0, 1)`. Every nightly and patch of a line shares it.
pub fn release_line(version: &str) -> Option<(u64, u64)> {
    let mut parts = version.trim().split(['.', '-', '+']);
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// Whether an update from `previous` to `current` reached a new release line.
pub fn new_release_line(previous: &str, current: &str) -> bool {
    release_line(previous) != release_line(current)
}

/// Just updated: says so, and when the window was asked for, brings it to
/// the front. Started from the background, Windows would otherwise leave
/// the new window behind whatever the user has open.
pub fn announce_update(previous: String, shown: bool) {
    let current = env!("CARGO_PKG_VERSION");
    tracing::info!(from = previous, to = current, "updated");
    toast::remove(TOAST_GROUP, AVAILABLE_TOAST_KEY);
    nectarlink_core::threads::spawn("clear-installer", clear_used_installer);
    after_start(
        shown,
        tr!("Updater", "NectarLink is updated to %1", current),
        tr!("Updater", "Your phone reconnects on its own."),
    );
}

/// Why setup stopped, by what it wrote to `update.log` (`nectarlink.nsi`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stopped {
    NoSpace,
    InUse,
}

/// From the last line of `update.log`.
pub(super) fn why_stopped(log: &str) -> Option<Stopped> {
    let last = log.lines().rfind(|line| !line.trim().is_empty())?;
    match last.trim().strip_prefix("setup stopped: ")? {
        "not enough free space" => Some(Stopped::NoSpace),
        "some files were in use" => Some(Stopped::InUse),
        _ => None,
    }
}

/// The relauncher opened this version again because the update didn't
/// install, or it couldn't be started by itself. Said once for each version.
pub fn announce_update_failed(shown: bool) {
    tracing::warn!("the update didn't install");
    if !attempt::should_tell(&core_host::host().data_dir) {
        return;
    }
    after_start(shown, tr!("Updater", "The update didn't install"), stopped_text(why_stopped(&update_log())));
}

/// What `update.log` says, empty without one.
pub(super) fn update_log() -> String {
    let log = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("update.log")));
    let log = log.and_then(|path| std::fs::read(path).ok()).unwrap_or_default();
    String::from_utf8_lossy(&log).into_owned()
}

/// Why an update didn't install, for the user.
pub(super) fn stopped_text(why: Option<Stopped>) -> String {
    match why {
        Some(Stopped::NoSpace) => tr!(
            "Updater",
            "There isn't enough free space on your drive. Free some up, then try again from Settings."
        ),
        Some(Stopped::InUse) => tr!(
            "Updater",
            "Another program was using NectarLink's files. Restart your PC, then try again from Settings."
        ),
        None => tr!("Updater", "NectarLink is still on the version you had. Try again from Settings."),
    }
}

fn after_start(shown: bool, title: String, body: String) {
    nectarlink_core::threads::spawn("update-said", move || {
        // Once the window exists.
        std::thread::sleep(Duration::from_millis(1500));
        if shown {
            crate::bridge::app::request_activation();
        }
        toast::show(toast::Toast {
            device: TOAST_GROUP.into(),
            key: "updated".into(),
            title,
            body,
            attribution: "NectarLink".into(),
            icon: None,
            image: None,
            actions: Vec::new(),
            reply: None,
            silent: true,
            progress: None,
            call: false,
            persistent: false,
        });
    });
}
