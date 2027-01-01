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
    // Both places: one that's behind would look as if the build had been withdrawn.
    let refreshed = refresh_before_install(remembered, || latest(true));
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
    if let Some(outcome) = stopped_for_a_click() {
        return Err(stopped_text(result::stopped(outcome)));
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
    // Not in a copy that's only this account's: an administrator could do nothing more there.
    let failed = !only_me() && attempt::task_failed(&core_host::host().data_dir, &update.version);
    if hand_to_task(failed, || task_registered() && task_may_install()) {
        match install_with_task(true) {
            Ok(()) => return Ok(()),
            Err(NotInstalled::Task(e)) => {
                tracing::warn!(error = e, "the update task didn't start; asking for permission instead")
            }
            Err(NotInstalled::Update(outcome)) => return Err(stopped_text(result::stopped(outcome))),
            Err(NotInstalled::NotNow) => return Err(stopped_text(None)),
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

impl From<own_place::Failed> for StageError {
    fn from(failed: own_place::Failed) -> StageError {
        match failed {
            own_place::Failed::Network(e) => StageError::Network(e),
            own_place::Failed::Damaged => StageError::Damaged,
            own_place::Failed::Disk(e) => StageError::Disk(e),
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

/// The flag the new version is opened with (`nectarlink_update::open`).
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
    let previous = previous.filter(|p| is_newer(current, p));
    if previous.is_some() {
        note_updated();
    } else if let Some(failed) = attempt::newly_failed(data_dir, result::last().as_ref()) {
        result::count(failed);
    }
    previous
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

/// Why an update stopped, where there's something to say about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stopped {
    NoSpace,
    InUse,
    /// The new version didn't run when it was tried.
    Trial,
}

/// The updater opened this version again because the update didn't
/// install, or it couldn't be started by itself. Said once for each version.
pub fn announce_update_failed(shown: bool) {
    tracing::warn!("the update didn't install");
    if tell_if_back(&core_host::host().data_dir, shown) {
        return;
    }
    if !attempt::should_tell(&core_host::host().data_dir) {
        return;
    }
    after_start(
        shown,
        tr!("Updater", "The update didn't install"),
        stopped_text(result::last().and_then(|last| result::stopped(last.outcome))),
    );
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
        Some(Stopped::Trial) => {
            tr!("Updater", "The new version doesn't run on this PC, so this one stays.")
        }
        None => tr!("Updater", "NectarLink is still on the version you had. Try again from Settings."),
    }
}

pub(super) fn after_start(shown: bool, title: String, body: String) {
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
