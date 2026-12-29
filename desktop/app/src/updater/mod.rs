// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Updates for an installed copy: the latest GitHub release is checked at
//! startup and once a day (unless turned off). A newer one is downloaded,
//! checked against the release's SHA-256 sums, and installed silently.
//!
//! The app lives in Program Files, so installing needs administrator rights.
//! The installer registers a scheduled task, [`TASK`], that runs this program
//! as SYSTEM with [`SERVICE_ARG`]: it takes nothing from the user, fetches
//! the latest release itself, and only ever installs a newer published one.
//! Any signed-in user may start it, so updates need no prompt. With
//! automatic updates on, the app starts it at a quiet moment (nobody at the
//! PC, nothing being mirrored, sent or called); "Update" starts it right
//! away. An account that turns them off says so with a registry key of its
//! own, which only it or an administrator can remove (`win/update_off.rs`);
//! while any account's is there the task installs nothing, and "Update"
//! asks for an administrator, as it does without the task (a copy installed
//! before it existed).
//!
//! Whatever starts the task, it installs only an official build for the
//! PC's channel that is newer than the installed one and matches its
//! published SHA-256 ([`service_accepts`]).
//!
//! The app downloads the installer first, as the user, showing progress and
//! resuming after a dropped connection ([`stage`]), into a shared folder:
//! from GitHub, or from the second place when GitHub doesn't give it
//! (`second_place.rs`). With automatic updates on it does that as soon as an
//! update is found ([`stage_ahead`]), so a quiet moment, when the PC may be
//! about to sleep and its network with it, only has to install.
//! The task takes that file only when it matches the release's sums, which
//! it fetches itself, and copies it somewhere only SYSTEM can write before
//! checking and running it; otherwise it downloads the installer itself.
//! The app leaves the signed feed there too ([`LEFT_FEED`]), for when the task
//! can reach neither place: then it takes only the installer beside it that
//! the feed names ([`latest_or_left`]).
//!
//! The installer replaces the running app, so once the download is ready the
//! app starts a small hidden relauncher and the task, and quits as soon as the
//! task says that it installs; the relauncher opens the new version once the
//! installer is done, or the old one again if the update didn't go through. Each try is written down first ([`attempt`]), so
//! an update the task can't install is tried less and less often, and
//! "Update" then asks for an administrator.

use crate::i18n::tr;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(any(windows, test))]
use std::time::Instant;
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{
        Condvar, Mutex, MutexGuard, TryLockError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use sha2::{Digest, Sha256};

use crate::{
    core_host,
    feed::{self, RELEASE_DOWNLOADS},
    platform::{autostart, toast},
    second_place,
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
/// The most an installer may be, downloaded or copied. The biggest file a
/// release ships is under 100 MB (Windows' installers are about 45 MB).
const MAX_INSTALLER: u64 = 400 * 1024 * 1024;
/// How the folders the update service downloads into start.
const SERVICE_DIR_PREFIX: &str = "nectarlink-update-";
/// How long the app waits to hear how the elevated update went: the time to
/// read the feed and copy and check the installer, or download it again.
#[cfg(windows)]
const ELEVATED_WAIT: Duration = Duration::from_secs(10 * 60);
/// The toast "device" for update notices.
pub const TOAST_GROUP: &str = "update";
pub const ACTION_UPDATE: &str = "update";
const AVAILABLE_TOAST_KEY: &str = "available";

/// A newer build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    /// A nightly's name ("Amber Clover"), when its feed gave one.
    pub name: Option<String>,
    pub notes_url: String,
    installer_url: String,
    installer_name: String,
    /// The installer's SHA-256, from the signed feed.
    sha256: String,
    /// The installer's size in bytes, from the signed feed; 0 when it doesn't say.
    size: u64,
}

impl Update {
    /// Its installer, to be downloaded.
    fn wanted(&self) -> second_place::Wanted<'_> {
        second_place::Wanted {
            version: &self.version,
            name: &self.installer_name,
            url: &self.installer_url,
            sha256: &self.sha256,
            size: self.size,
        }
    }

    /// How to name it to people: "0.1.5" or "Nightly 7 (Amber Clover)".
    pub fn title(&self) -> String {
        match (crate::version::nightly_build(&self.version), &self.name) {
            (Some(n), Some(name)) => tr!("Updater", "Nightly %1 (%2)", n, name),
            (Some(n), None) => tr!("Updater", "Nightly %1", n),
            (None, _) => self.version.clone(),
        }
    }
}

/// The scheduled task the installer registers (see the module docs).
pub const TASK: &str = "Nectarlink Update";
/// What the task runs: `nectarlink-desktop.exe --update-service`.
pub const SERVICE_ARG: &str = "--update-service";
/// What the administrator prompt runs when there's no task (Windows):
/// `nectarlink-desktop.exe --update-elevated <channel>`.
pub const ELEVATED_ARG: &str = "--update-elevated";
/// With [`ELEVATED_ARG`]: the installer opens the new version, as the app that
/// asked has nothing that could.
pub const OPEN_AFTER_ARG: &str = "--open-after";
/// The app's file name, as Windows lists what runs.
#[cfg(windows)]
const APP_EXE: &str = "nectarlink-desktop.exe";
/// What waits to open the app again once this copy has quit.
#[cfg(windows)]
static RELAUNCHER: Mutex<Option<Relauncher>> = Mutex::new(None);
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
/// How often to see whether a check is due. By the clock, not by one long wait: that stands still
/// while the PC sleeps.
const LOOK_EVERY: Duration = Duration::from_secs(5 * 60);
/// While an update waits for a quiet moment, how often to look for one. A PC that's left alone may
/// go to sleep soon.
const LOOK_FOR_QUIET: Duration = Duration::from_secs(60);
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const DETACHED_PROCESS: u32 = 0x0000_0008;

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

mod attempt;
mod channel;
mod download;
mod install;
mod install_kind;
mod lookup;
mod notice;
mod paths;
mod prompt;
mod schedule;
mod service;

pub use channel::*;
pub use download::*;
pub use install::*;
use install_kind::*;
use lookup::*;
use paths::*;
#[cfg(target_os = "linux")]
pub(crate) use prompt::installed_exe;
use prompt::*;
pub use schedule::*;
pub use service::*;

pub(crate) use crate::version::is_newer;

#[cfg(test)]
mod tests;
