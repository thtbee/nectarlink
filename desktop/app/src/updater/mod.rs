// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Updates for an installed copy: the latest GitHub release is checked at
//! startup and once a day (unless turned off). A newer one is downloaded,
//! checked against the release's SHA-256 sums, and installed silently.
//!
//! The app lives in Program Files, so installing needs administrator rights.
//! On Windows a small program of its own does it, `nectarlink-updater.exe`
//! ([`nectarlink_update`]). Setup registers a scheduled task, [`TASK`], that
//! runs it as SYSTEM: it takes nothing from the user, fetches the latest
//! release itself, and only ever installs a newer published one. Any
//! signed-in user may start it, so updates need no prompt. With automatic
//! updates on, the app starts it at a quiet moment (nobody at the PC, nothing
//! being mirrored, sent or called); "Update" starts it right away. An account
//! that turns them off says so with a registry key of its own, which only it
//! or an administrator can remove (`nectarlink_update::win::update_off`);
//! while any account's is there the task installs nothing, and "Update" asks
//! for an administrator, as it does where there's no task.
//!
//! The app downloads the installer first, as the user, showing progress and
//! resuming after a dropped connection ([`stage`]), into a shared folder:
//! from the project's own address, or from GitHub when that doesn't give it
//! (`nectarlink_update::own_place`). With automatic updates on it does that as soon as an
//! update is found ([`stage_ahead`]), so a quiet moment, when the PC may be
//! about to sleep and its network with it, only has to install.
//! The task takes that file only when it matches the release's sums, which
//! it fetches itself, and copies it somewhere only SYSTEM can write before
//! checking and running it; otherwise it downloads the installer itself.
//! The app leaves the signed feed there too ([`LEFT_FEED`]), for when the task
//! can reach neither place: then it takes only the installer beside it that
//! the feed names (`nectarlink_update::offer::left_update`).
//!
//! A copy that's installed only for one account (`nectarlink_update::win::scope`) has no task and
//! needs none: where the task would be started, the app starts the updater itself, which does the
//! same with the account's own rights, in a folder of the account's own.
//!
//! On Windows the new version is tried before anything is replaced ([`trial`]):
//! the updater unpacks it beside the running one, and the app starts it on a
//! copy of the user's data. Only one that runs is installed.
//!
//! Setup replaces the running app, so once the new version is ready the app
//! leaves the updater waiting as the user and quits; it opens the new version
//! once setup is done, or the old one again if the update didn't go through.
//! The updater keeps the version before and watches the new one until it ran
//! properly once; if it never does, it goes back by itself ([`back`]).
//! How an update ended is in a file only administrators can write
//! ([`result`]). Each try is written down first ([`attempt`]), so an update
//! the task can't install is tried less and less often, and "Update" then
//! asks for an administrator.

use crate::i18n::tr;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{
        Condvar, Mutex, MutexGuard, TryLockError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_update::{feed, own_place};

use crate::{
    core_host,
    platform::{autostart, http, toast},
    state::Changes,
    version::{self, Channel},
};

/// Quits so the new version can take over. A copy that doesn't get to quit
/// before the installer ends it is then known to have made way for it.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn quit_for_update() {
    #[cfg(windows)]
    FOR_UPDATE.store(true, Ordering::Release);
    use nectarlink_core::diag::crash::{Ending, note_ending};
    note_ending(Some(Ending::Update));
    crate::bridge::app::request_quit();
}

const FIRST_CHECK: Duration = Duration::from_secs(30);
/// How often a nightly install checks: hourly. A check is a conditional GET,
/// a few hundred bytes when unchanged.
const NIGHTLY_EVERY: Duration = Duration::from_secs(3600);
const STABLE_EVERY: Duration = Duration::from_secs(12 * 3600);
/// A check asked for early (a phone heard of a new build, the channel
/// changed, the window was opened) waits at least this long after the last one.
const MIN_BETWEEN: Duration = Duration::from_secs(5 * 60);
/// The toast "device" for update notices.
pub const TOAST_GROUP: &str = "update";
pub const ACTION_UPDATE: &str = "update";
const AVAILABLE_TOAST_KEY: &str = "available";

/// How to name an update to people: "0.1.5" or "Nightly 7 (Amber Clover)".
pub fn title(update: &Update) -> String {
    match (crate::version::nightly_build(&update.version), &update.name) {
        (Some(n), Some(name)) => tr!("Updater", "Nightly %1 (%2)", n, name),
        (Some(n), None) => tr!("Updater", "Nightly %1", n),
        (None, _) => update.version.clone(),
    }
}

/// The scheduled task setup registers (see the module docs).
pub const TASK: &str = nectarlink_update::tasks::UPDATE;
/// What the task ran up to 0.1.8: `nectarlink-desktop.exe --update-service`.
pub const SERVICE_ARG: &str = "--update-service";
/// The app's file name, as Windows lists what runs.
#[cfg(windows)]
const APP_EXE: &str = nectarlink_update::swap::APP_EXE;
/// What waits to open the app again once this copy has quit.
#[cfg(windows)]
static OPENER: Mutex<Option<Opener>> = Mutex::new(None);
/// This copy quits for an update ([`quit_for_update`]), and comes back.
#[cfg(windows)]
static FOR_UPDATE: AtomicBool = AtomicBool::new(false);
/// This copy quits because the user wants that, and stays closed.
#[cfg(windows)]
static FOR_GOOD: AtomicBool = AtomicBool::new(false);
/// Held while an update is with [`TASK`], until this copy quits or it failed.
static HANDING_OVER: Mutex<()> = Mutex::new(());
/// The user clicked Update while an automatic one has [`HANDING_OVER`].
static USER_JOINED: AtomicBool = AtomicBool::new(false);
/// How that automatic one ended, for the click.
static STOPPED: Mutex<Option<Outcome>> = Mutex::new(None);
/// How often to see whether a check is due. By the clock, not by one long wait: that stands still
/// while the PC sleeps.
const LOOK_EVERY: Duration = Duration::from_secs(5 * 60);
/// While an update waits for a quiet moment, how often to look for one. A PC that's left alone may
/// go to sleep soon.
const LOOK_FOR_QUIET: Duration = Duration::from_secs(60);
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static AUTO: AtomicBool = AtomicBool::new(true);
static AUTO_INSTALL: AtomicBool = AtomicBool::new(true);
static CHECKING: AtomicBool = AtomicBool::new(false);
/// The last check got no answer.
static CHECK_FAILED: AtomicBool = AtomicBool::new(false);
/// When the update feed last answered, in Unix seconds (0: not yet), kept
/// in the data folder across restarts for Settings (#558).
static LAST_CHECKED: AtomicU64 = AtomicU64::new(0);
const LAST_CHECKED_FILE: &str = "last-update-check";
// Order channel switches and offer publication, never holding this over a fetch or download.
static CHANNEL_REVISION: Mutex<u64> = Mutex::new(0);

fn revision() -> MutexGuard<'static, u64> {
    CHANNEL_REVISION.lock().unwrap_or_else(|e| e.into_inner())
}

fn eligible(started: u64, current: u64, channel: Channel, update: &Update) -> bool {
    started == current
        && (channel == Channel::Nightly || version::channel_of(&update.version) == Channel::Stable)
}

static FOUND: Mutex<Option<Update>> = Mutex::new(None);
/// The channel picked in Settings; `None` follows the build's own.
static CHANNEL: Mutex<Option<Channel>> = Mutex::new(None);
/// Set by [`check_soon`]; the checking thread waits on it.
static SOON: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

fn found() -> MutexGuard<'static, Option<Update>> {
    FOUND.lock().unwrap_or_else(|e| e.into_inner())
}

/// The update found, if any.
pub fn available() -> Option<Update> {
    found().clone()
}

/// The feed of `channel`. `again` is one check's (`feed::fetch`).
pub fn read_feed(channel: Channel, again: &mut feed::Again) -> Result<Option<feed::Feed>, String> {
    feed::fetch(channel, http::HTTP, again)
}

/// The newest build for this install's channel, if it's newer than this one. `asked`: by the user,
/// or because something heard of a new one, so both places are.
fn latest(asked: bool) -> Result<Option<Update>, String> {
    let mut again = if asked { feed::Again::both() } else { feed::Again::default() };
    let fetch = |channel| {
        let found = read_feed(channel, &mut again)?;
        if let Some(found) = &found {
            crate::update_relay::seen(channel, &found.version);
        }
        Ok(found)
    };
    let found = nectarlink_update::offer::latest_for(
        channel(),
        env!("CARGO_PKG_VERSION"),
        install_suffixes(),
        fetch,
    )?;
    // Only a newer one than the version this PC went back from.
    Ok(found.filter(|update| went_back_from().as_ref() != Some(&update.version)))
}

mod attempt;
mod back;
mod channel;
mod download;
mod everyone;
mod handover;
mod install;
mod install_kind;
mod notice;
mod paths;
mod prompt;
mod result;
mod schedule;
mod trial;
mod waiting;

pub use nectarlink_update::offer::Update;
#[cfg(windows)]
use nectarlink_update::shared::{is_regular_file, legacy_auto_file, service_channel_file, staging_dir};
use nectarlink_update::{
    download::{LEFT_FEED, MAX_INSTALLER, installer_size_fits, leave_feed, sha256_file},
    offer::is_installer_name,
    shared::{machine_auto, read_service_channel},
};

pub use back::*;
pub use channel::*;
pub use download::*;
pub use everyone::*;
pub use handover::*;
pub use install::*;
use install_kind::*;
use paths::*;
#[cfg(target_os = "linux")]
pub(crate) use prompt::installed_exe;
use prompt::*;
use result::Outcome;
pub use result::{for_report, last, last_update_json};
pub use schedule::*;

pub(crate) use crate::version::is_newer;

#[cfg(test)]
mod tests;
