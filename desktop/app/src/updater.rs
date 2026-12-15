// SPDX-License-Identifier: GPL-3.0-or-later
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
//! resuming after a dropped connection ([`stage`]), into a shared folder.
//! The task takes that file only when it matches the release's sums, which
//! it fetches itself, and copies it somewhere only SYSTEM can write before
//! checking and running it; otherwise it downloads the installer itself.
//!
//! The installer replaces the running app, so once the download is ready the
//! app starts a small hidden relauncher and quits; the relauncher opens the
//! new version once the installer is done, or the old one again if the
//! update didn't go through.

use crate::i18n::tr;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{
        Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use sha2::{Digest, Sha256};

use crate::{
    core_host,
    feed::{self, RELEASE_DOWNLOADS},
    platform::{autostart, http, toast},
    state::Changes,
    version::{self, Channel},
};

const FIRST_CHECK: Duration = Duration::from_secs(30);
/// How often a nightly install checks: hourly. A check is a conditional GET,
/// a few hundred bytes when unchanged.
const NIGHTLY_EVERY: Duration = Duration::from_secs(3600);
const STABLE_EVERY: Duration = Duration::from_secs(12 * 3600);
/// A check asked for early (a phone heard of a new build, the channel
/// changed) waits at least this long after the last one.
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
/// How long nobody may have used the PC before an update installs by itself.
const QUIET_FOR: Duration = Duration::from_secs(10 * 60);
/// While an update waits for a quiet moment, how often to look for one.
const LOOK_FOR_QUIET: Duration = Duration::from_secs(5 * 60);
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const DETACHED_PROCESS: u32 = 0x0000_0008;

static AUTO: AtomicBool = AtomicBool::new(true);
static AUTO_INSTALL: AtomicBool = AtomicBool::new(true);
static CHECKING: AtomicBool = AtomicBool::new(false);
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

/// The channel this install follows: from Settings, where it's kept from the
/// first run, or until then the one its build came from.
pub fn channel() -> Channel {
    CHANNEL
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .unwrap_or_else(|| version::channel_of(env!("CARGO_PKG_VERSION")))
}

/// Follows `channel` from now on, and checks it soon. On Windows the update
/// task reads it too, from a file beside the downloads.
pub fn set_channel(channel: Channel) {
    let mut current = revision();
    let changed = CHANNEL.lock().unwrap_or_else(|e| e.into_inner()).replace(channel) != Some(channel);
    write_service_channel(channel);
    if changed {
        *current += 1;
        if found().take().is_some() {
            toast::remove(TOAST_GROUP, AVAILABLE_TOAST_KEY);
            core_host::host().hub.update(|_| Changes::UPDATE);
        }
        check_soon();
    }
}

/// Whether the installer's update task installs updates on this PC, for
/// every account on it (asked once).
pub fn task_installs() -> bool {
    static REGISTERED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REGISTERED.get_or_init(task_registered)
}

/// The channel the update task was told, if any, without asking whether the task is there.
pub fn machine_channel() -> Option<Channel> {
    read_service_channel()
}

/// Where the app tells the update task which channel to follow.
#[cfg(windows)]
fn service_channel_file() -> PathBuf {
    staging_dir().with_file_name("update-channel")
}

#[cfg(windows)]
fn write_service_channel(channel: Channel) {
    let path = service_channel_file();
    if std::fs::read_to_string(&path).ok().and_then(|c| Channel::parse(&c)) == Some(channel) {
        return;
    }
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, channel.as_str()));
    if let Err(e) = written {
        tracing::warn!(error = %e, "the update task won't know the channel");
    }
}

#[cfg(not(windows))]
fn write_service_channel(_channel: Channel) {}

/// The channel for the update task: any user may set it, and it only picks
/// between this repository's own builds, which the task checks as always.
/// Anything but `stable` or `nightly` is ignored.
#[cfg(windows)]
fn read_service_channel() -> Option<Channel> {
    Channel::parse(&read_small_file(&service_channel_file())?)
}

/// The file where versions before per-account choices kept whether updates
/// install by themselves: `on` or `off`, the last choice anyone made. Its
/// `off` still counts; nothing writes it any more, and a choice clears it.
#[cfg(windows)]
fn legacy_auto_file() -> PathBuf {
    staging_dir().with_file_name("update-auto")
}

/// Whether updates may install by themselves on this PC, as the update task
/// finds it. The app reads it the same way, and asks for an administrator
/// when the task wouldn't install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MachineAuto {
    /// The place for each account's "off" is there, and set up so that
    /// only that account or an administrator can lift it.
    trusted: bool,
    /// Some account turned automatic installs off.
    someone_off: bool,
    /// The shared file from earlier versions: `Some(false)` is an "off" from then.
    legacy: Option<bool>,
}

impl MachineAuto {
    /// Why the task installs nothing, for its log; `None` when it may install.
    /// Without a trusted place for them, an account's "off" could have been
    /// lifted by another account, so nothing installs by itself.
    fn refusal(self) -> Option<&'static str> {
        if !self.trusted {
            Some("the place for each account's choice isn't set up; not installing by itself")
        } else if self.someone_off || self.legacy == Some(false) {
            Some("automatic updates are off on this PC")
        } else {
            None
        }
    }

    fn task_installs(self) -> bool {
        self.refusal().is_none()
    }
}

#[cfg(windows)]
fn machine_auto() -> MachineAuto {
    let marked = crate::platform::update_off::state();
    MachineAuto {
        trusted: marked.trusted,
        someone_off: marked.anyone_off,
        legacy: read_small_file(&legacy_auto_file()).and_then(|v| parse_service_auto(&v)),
    }
}

/// No update task elsewhere: the service only runs when an administrator
/// starts it.
#[cfg(not(windows))]
fn machine_auto() -> MachineAuto {
    MachineAuto { trusted: true, someone_off: false, legacy: None }
}

/// Whether the update task would install now.
fn task_may_install() -> bool {
    machine_auto().task_installs()
}

/// Records this account's choice for the update task: its own "off" marker,
/// added or removed (`win/update_off.rs`). A choice the user just
/// made (`chosen`) also clears the shared file earlier versions kept.
#[cfg(windows)]
fn write_machine_auto(on: bool, chosen: bool) {
    if chosen {
        let legacy = legacy_auto_file();
        if is_regular_file(&legacy)
            && let Err(e) = std::fs::remove_file(&legacy)
        {
            tracing::warn!(error = %e, "couldn't clear the earlier shared update switch");
        }
    }
    if !crate::platform::update_off::is_set_up() {
        // Set up by the installer where the update task is; not there for
        // a copy run from its folder.
        tracing::debug!("no place for this account's update choice");
        return;
    }
    if let Err(e) = crate::platform::update_off::set_mine(!on) {
        tracing::warn!(error = %e, "the update task won't know whether updates install by themselves");
    }
}

#[cfg(not(windows))]
fn write_machine_auto(_on: bool, _chosen: bool) {}

/// `on` or `off`; anything else is no choice at all.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn parse_service_auto(value: &str) -> Option<bool> {
    match value.trim() {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// A short regular file's text: never through a link, and never more than a
/// few bytes, since any user may write in the shared folder.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn read_small_file(path: &Path) -> Option<String> {
    use std::io::Read;
    let file = open_staged(path).ok()?;
    if !is_plain_file(&file).unwrap_or(false) {
        return None;
    }
    const MOST: u64 = 16;
    let mut text = String::new();
    file.take(MOST + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= MOST).then_some(text)
}

fn is_regular_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|meta| !meta.file_type().is_symlink() && meta.file_type().is_file())
}

#[cfg(not(windows))]
fn read_service_channel() -> Option<Channel> {
    None
}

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

fn check_every_for(channel: Channel, on_battery: bool) -> Duration {
    let every = match channel {
        Channel::Nightly => NIGHTLY_EVERY,
        Channel::Stable => STABLE_EVERY,
    };
    if on_battery { every * 2 } else { every }
}

pub fn set_auto(on: bool) {
    AUTO.store(on, Ordering::Relaxed);
}

/// Whether a newer release installs by itself at a quiet moment.
pub fn set_auto_install(on: bool) {
    AUTO_INSTALL.store(on, Ordering::Relaxed);
}

/// Tells the update task whether this account lets updates install by
/// themselves (`on`: automatic checks and installs are both on). Each
/// account's "off" is its own, holds for the whole PC, and only that account
/// or an administrator can lift it, so it's passed on at every start as well
/// as when the user changes it (`chosen`).
pub fn set_machine_auto(on: bool, chosen: bool) {
    write_machine_auto(on, chosen);
}

/// Whether this copy updates itself (an installed one, not a build run
/// from its folder or managed by an external Linux package manager). Not on
/// macOS yet: nothing there picks a Mac build or installs one, so a check
/// would always say it's up to date.
///
/// On Linux the first call finds out how this copy was installed, which asks
/// `pacman` and `rpm` and waits for them: keep it off the GUI thread, which
/// reads [`can_update_known`] instead.
pub fn can_update() -> bool {
    #[cfg(target_os = "linux")]
    if linux_install_kind() == LinuxInstallKind::ExternallyManaged {
        return false;
    }
    installed_copy()
}

/// [`can_update`] without waiting: `None` while this Linux copy's install kind
/// hasn't been found yet (it's found once, by the first [`can_update`] call).
pub fn can_update_known() -> Option<bool> {
    #[cfg(target_os = "linux")]
    LINUX_INSTALL_KIND.known()?;
    Some(can_update())
}

/// An installed copy, not a build run from its folder.
fn installed_copy() -> bool {
    cfg!(any(windows, target_os = "linux"))
        && std::env::current_exe().is_ok_and(|exe| autostart::is_installed(&exe))
}

/// Explanation shown in Settings when this Linux copy is owned by a package
/// manager NectarLink doesn't update itself (such as AUR/pacman, Nix or Flatpak).
/// Like [`can_update`], the first call on Linux waits for the package managers.
pub fn external_update_note() -> Option<String> {
    #[cfg(target_os = "linux")]
    if linux_install_kind() == LinuxInstallKind::ExternallyManaged {
        return Some(tr!("Updater", "Updates for this copy come from your package manager."));
    }
    None
}

/// Whether an update can also install by itself at a quiet moment, with no
/// one to answer a prompt: only on Windows, through the scheduled task the
/// installer sets up. Linux updates ask for the password each time.
pub fn can_install_unattended() -> bool {
    cfg!(windows) && can_update()
}

/// Checks soon after startup, then on the channel's schedule ([`check_every`])
/// or sooner when asked ([`check_soon`]), while automatic checks are on.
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
        loop {
            let checked = Instant::now();
            if AUTO.load(Ordering::Relaxed) {
                check_now(false);
            }
            crate::bridge::report::follow_up();
            // While an update waits to install itself, look for a quiet moment.
            let next_check = checked + check_every();
            while let Some(left) = next_check.checked_duration_since(Instant::now()) {
                if AUTO.load(Ordering::Relaxed)
                    && AUTO_INSTALL.load(Ordering::Relaxed)
                    && available().is_some()
                    && quiet()
                    && task_may_install()
                    && task_registered()
                {
                    tracing::info!("installing the update at a quiet moment");
                    if let Some((started, update)) = prepare_install() {
                        match stage(&update, |_, _| {}) {
                            Err(e) => {
                                tracing::info!(error = %e, "the automatic update couldn't be downloaded yet")
                            }
                            Ok(_)
                                if eligible(started, *revision(), channel(), &update)
                                    && AUTO.load(Ordering::Relaxed)
                                    && AUTO_INSTALL.load(Ordering::Relaxed) =>
                            {
                                if let Err(e) = install_with_task(false) {
                                    tracing::warn!(error = e, "the automatic update didn't start");
                                }
                            }
                            Ok(_) => {}
                        }
                    }
                }
                if wait_for_soon(left.min(LOOK_FOR_QUIET)) {
                    // Asked early: check now, or once the minimum gap is over.
                    if let Some(wait) = (checked + MIN_BETWEEN).checked_duration_since(Instant::now()) {
                        std::thread::sleep(wait);
                    }
                    break;
                }
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "won't check for updates");
    }
}

/// Checks now (blocking). `told`: the user asked, so say "up to date" too.
/// Returns what to tell the user.
pub fn check_now(told: bool) -> Option<String> {
    if CHECKING.swap(true, Ordering::AcqRel) {
        return None;
    }
    let started = *revision();
    let result = latest();
    let current = revision();
    CHECKING.store(false, Ordering::Release);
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
            Some(tr!("Updater", "NectarLink %1 is available.", update.title()))
        }
        Ok(None) => {
            mark_checked();
            // Nothing newer on this channel now (it may have just changed):
            // what was found before isn't for this install anymore.
            if found().take().is_some() {
                toast::remove(TOAST_GROUP, AVAILABLE_TOAST_KEY);
                core_host::host().hub.update(|_| Changes::UPDATE);
            }
            told.then(|| tr!("Updater", "NectarLink is up to date."))
        }
        Err(e) => {
            tracing::info!(error = %e, "couldn't check for updates");
            told.then(|| tr!("Updater", "Couldn't check for updates. Check your internet connection."))
        }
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

fn mark_checked() {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    LAST_CHECKED.store(now, Ordering::Relaxed);
    if let Err(e) = std::fs::write(core_host::host().data_dir.join(LAST_CHECKED_FILE), now.to_string()) {
        tracing::debug!(error = %e, "couldn't keep the update check's time");
    }
    core_host::host().hub.update(|_| Changes::UPDATE);
}

fn announce(update: &Update) {
    toast::show(toast::Toast {
        device: TOAST_GROUP.into(),
        key: AVAILABLE_TOAST_KEY.into(),
        title: tr!("Updater", "NectarLink %1 is available", update.title()),
        body: tr!("Updater", "Update now, or later from Settings."),
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: vec![(ACTION_UPDATE.into(), tr!("Updater", "Update"))],
        reply: None,
        silent: true,
        progress: None,
        call: false,
        persistent: false,
    });
}

/// The newest build for this install's channel, if it's newer than this one.
fn latest() -> Result<Option<Update>, String> {
    latest_for(channel(), env!("CARGO_PKG_VERSION"))
}

/// From the channel feeds: Stable reads the stable feed, Nightly both (a
/// release newer than the last nightly is for nightly installs too). Only
/// signed feeds count (feed.rs), so there's no other way to learn of a build:
/// one would let whoever can change the releases get around the signature.
fn latest_for(channel: Channel, current: &str) -> Result<Option<Update>, String> {
    let feeds: &[Channel] = match channel {
        Channel::Stable => &[Channel::Stable],
        Channel::Nightly => &[Channel::Stable, Channel::Nightly],
    };
    let mut newest: Option<Update> = None;
    let mut failed = None;
    for &feed_channel in feeds {
        match feed::fetch(feed_channel) {
            Ok(Some(found)) => {
                crate::update_relay::seen(feed_channel, &found.version);
                if let Some(update) = feed_update(&found, current)
                    && newest.as_ref().is_none_or(|n| is_newer(&update.version, &n.version))
                {
                    newest = Some(update);
                }
            }
            Ok(None) => {}
            Err(e) => {
                tracing::info!(channel = feed_channel.as_str(), error = %e, "couldn't read the feed");
                failed = Some(e);
            }
        }
    }
    // A feed that failed is said unless the other found an update anyway:
    // "up to date" would hide a feed that's broken or tampered with.
    match failed {
        Some(e) if newest.is_none() => Err(e),
        _ => Ok(newest),
    }
}

/// Where an update's notes are: the project's page on GitHub, and nowhere
/// else, whatever the feed or the API says.
fn notes_url(given: &str) -> String {
    const PROJECT: &str = "https://github.com/thtbee/nectarlink/";
    let safe = given.starts_with(PROJECT)
        && given.len() <= 512
        && given.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '\\'));
    if safe { given.to_owned() } else { format!("{PROJECT}releases") }
}

/// The feed's build as an update for this install, if it's newer and has
/// a file for this kind of install.
fn feed_update(found: &feed::Feed, current: &str) -> Option<Update> {
    feed_update_for(found, current, install_suffixes())
}

/// [`feed_update`], for an install that takes `suffixes`, best first.
fn feed_update_for(found: &feed::Feed, current: &str, suffixes: &[&str]) -> Option<Update> {
    if !is_newer(&found.version, current) {
        return None;
    }
    let file =
        suffixes.iter().find_map(|suffix| found.files.iter().find(|f| is_installer_name(&f.name, suffix)))?;
    Some(Update {
        version: found.version.clone(),
        name: found.name.clone(),
        notes_url: notes_url(&found.notes),
        installer_url: file.url.clone(),
        installer_name: file.name.clone(),
        sha256: file.sha256.clone(),
        size: file.size,
    })
}

/// Whether `path` is a link or a junction (a reparse point Windows follows).
fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// Whether `name` in the staging folder is an installer of ours (or one being
/// downloaded), the only files staging clears.
fn is_old_installer(name: &str) -> bool {
    let name = name.strip_suffix(".part").unwrap_or(name);
    [".exe", ".msi", ".deb", ".rpm", ".AppImage", ".dmg", ".tar.gz", ".zip"]
        .iter()
        .any(|suffix| is_installer_name(name, suffix))
}

/// Whether `name` is one of our files ending in `suffix`. The name becomes
/// a file name under %TEMP%: a plain name only, never a path.
fn is_installer_name(name: &str, suffix: &str) -> bool {
    name.ends_with(suffix)
        && (name.starts_with("Nectarlink-")
            || name.starts_with("nectarlink_")
            || name.starts_with("nectarlink-"))
        && feed::is_plain_name(name)
}

/// The files this install takes, best first.
#[cfg(windows)]
fn install_suffixes() -> &'static [&'static str] {
    std::slice::from_ref(&INSTALLER_SUFFIX)
}

#[cfg(target_os = "linux")]
fn install_suffixes() -> &'static [&'static str] {
    linux_suffixes(linux_install_kind())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn install_suffixes() -> &'static [&'static str] {
    &[]
}

#[cfg(windows)]
const INSTALLER_SUFFIX: &str =
    if cfg!(target_arch = "aarch64") { "-arm64-setup.exe" } else { "-x64-setup.exe" };

// Each kind of install only takes its own kind of file: a .deb installed
// under a running AppImage, say, leaves the AppImage as old as it was (and
// the update is offered again), and a tarball beside a package is a second
// copy in /opt.
#[cfg(target_os = "linux")]
const APPIMAGE_SUFFIXES: &[&str] =
    if cfg!(target_arch = "aarch64") { &["-aarch64.AppImage"] } else { &["-x86_64.AppImage"] };

#[cfg(target_os = "linux")]
const DEB_SUFFIXES: &[&str] = if cfg!(target_arch = "aarch64") { &["_arm64.deb"] } else { &["_amd64.deb"] };

#[cfg(target_os = "linux")]
const TARBALL_SUFFIXES: &[&str] =
    if cfg!(target_arch = "aarch64") { &["-linux-aarch64.tar.gz"] } else { &["-linux-x86_64.tar.gz"] };

#[cfg(target_os = "linux")]
const RPM_SUFFIXES: &[&str] =
    if cfg!(target_arch = "aarch64") { &[".aarch64.rpm"] } else { &[".x86_64.rpm"] };

#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinuxInstallKind {
    AppImage,
    Deb,
    Rpm,
    Tarball,
    /// Owned by a package manager we don't build packages for (AUR/pacman,
    /// Nix, Flatpak, or another distro package under `/usr`). Installing a
    /// tarball beside it would drop a second copy in `/opt/nectarlink` and
    /// relaunch the old binary.
    ExternallyManaged,
}

#[cfg(any(target_os = "linux", test))]
fn classify_linux_install(
    has_appimage: bool,
    resolved_exe: Option<&str>,
    has_dpkg: bool,
    has_rpm: bool,
    pacman_owned: bool,
    is_flatpak: bool,
) -> LinuxInstallKind {
    if has_appimage {
        return LinuxInstallKind::AppImage;
    }
    if is_flatpak || pacman_owned {
        return LinuxInstallKind::ExternallyManaged;
    }
    if let Some(path) = resolved_exe {
        if path.starts_with("/nix/store/") {
            return LinuxInstallKind::ExternallyManaged;
        }
        if path.starts_with("/opt/nectarlink")
            || Path::new(path).parent().and_then(|p| p.file_name()).is_some_and(|n| n == "nectarlink-app")
        {
            return LinuxInstallKind::Tarball;
        }
    }
    if has_dpkg {
        return LinuxInstallKind::Deb;
    }
    if has_rpm {
        return LinuxInstallKind::Rpm;
    }
    if let Some(path) = resolved_exe
        && path.starts_with("/usr/")
        && !path.starts_with("/usr/local/")
    {
        return LinuxInstallKind::ExternallyManaged;
    }
    // No package owns this copy: it came from the tarball, wherever it was unpacked.
    LinuxInstallKind::Tarball
}

/// A value found once, the first time it's asked for, and read without
/// waiting from then on.
#[cfg(any(target_os = "linux", test))]
struct FoundOnce<T> {
    cell: std::sync::OnceLock<T>,
}

#[cfg(any(target_os = "linux", test))]
impl<T: Copy> FoundOnce<T> {
    const fn new() -> Self {
        Self { cell: std::sync::OnceLock::new() }
    }

    /// The value, found with `find` on the first call. Calls made while it's
    /// being found wait for that one search instead of starting their own.
    fn get_or_find(&self, find: impl FnOnce() -> T) -> T {
        *self.cell.get_or_init(find)
    }

    /// The value if it has been found, without waiting.
    fn known(&self) -> Option<T> {
        self.cell.get().copied()
    }
}

/// How this copy was installed, found once: the package manager queries
/// behind it don't change while the app runs.
#[cfg(target_os = "linux")]
static LINUX_INSTALL_KIND: FoundOnce<LinuxInstallKind> = FoundOnce::new();

#[cfg(target_os = "linux")]
fn linux_install_kind() -> LinuxInstallKind {
    LINUX_INSTALL_KIND.get_or_find(detect_linux_install_kind)
}

#[cfg(target_os = "linux")]
fn detect_linux_install_kind() -> LinuxInstallKind {
    let resolved = std::env::current_exe().ok().map(|exe| std::fs::canonicalize(&exe).unwrap_or(exe));
    let resolved_str = resolved.as_ref().map(|p| p.to_string_lossy());
    let pacman_owned = resolved.as_deref().is_some_and(pacman_owns);
    classify_linux_install(
        std::env::var_os("APPIMAGE").is_some(),
        resolved_str.as_deref(),
        Path::new("/var/lib/dpkg/info/nectarlink.list").is_file(),
        rpm_installed(),
        pacman_owned,
        Path::new("/.flatpak-info").is_file(),
    )
}

/// Whether `pacman` owns `path` (e.g. an Arch / CachyOS AUR install like `nectarlink-bin`).
#[cfg(target_os = "linux")]
fn pacman_owns(path: &Path) -> bool {
    Path::new("/var/lib/pacman").is_dir()
        && std::process::Command::new("pacman")
            .args(["-Qoq"])
            .arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

/// Whether the `nectarlink` RPM package is installed.
#[cfg(target_os = "linux")]
fn rpm_installed() -> bool {
    std::process::Command::new("rpm")
        .args(["-q", "--quiet", "nectarlink"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(target_os = "linux")]
fn linux_suffixes(kind: LinuxInstallKind) -> &'static [&'static str] {
    match kind {
        LinuxInstallKind::AppImage => APPIMAGE_SUFFIXES,
        LinuxInstallKind::Deb => DEB_SUFFIXES,
        LinuxInstallKind::Rpm => RPM_SUFFIXES,
        LinuxInstallKind::Tarball => TARBALL_SUFFIXES,
        LinuxInstallKind::ExternallyManaged => &[],
    }
}

pub(crate) use crate::version::is_newer;

/// Nobody has used the PC for a while, and nothing is going on that an update
/// would cut off: mirroring, an app window, a transfer, a call, screen sharing
/// or the webcam.
fn quiet() -> bool {
    if crate::platform::input::is_user_active_within_ms(QUIET_FOR.as_millis() as u32) {
        return false;
    }
    let mirroring = crate::mirror::windows().iter().any(|(_, shown)| {
        matches!(shown.phase, crate::mirror::Phase::Asking | crate::mirror::Phase::Showing)
    });
    let transferring = core_host::host().hub.read(|s| {
        s.transfers.iter().any(|t| {
            matches!(
                t.transfer.state,
                nectarlink_core::TransferState::Running | nectarlink_core::TransferState::Waiting
            )
        })
    });
    let calling = crate::calls::active_or_ringing(None).is_some();
    let webcam = !matches!(crate::webcam::phase(), crate::webcam::Phase::Idle);
    !(mirroring || transferring || calling || webcam || crate::pc_mirror::is_active())
}

/// Whether the installer registered [`TASK`] on this PC.
#[cfg(windows)]
fn task_registered() -> bool {
    let Some(windows) = crate::platform::admin_folder::windows_dir() else { return false };
    std::process::Command::new(windows.join(r"System32\schtasks.exe"))
        .args(["/Query", "/TN", TASK])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(not(windows))]
fn task_registered() -> bool {
    false
}

/// Re-checks the signed update feeds before downloading, so an install always
/// takes the newest build instead of a remembered older one. On a fetch error
/// (offline), falls back to `remembered` silently.
fn refresh_before_install(
    remembered: Update,
    fetch: impl FnOnce() -> Result<Option<Update>, String>,
) -> (Update, bool) {
    match fetch() {
        Ok(Some(fresh)) => (fresh, true),
        Ok(None) => (remembered, false),
        Err(e) => {
            tracing::info!(
                error = %e,
                "couldn't re-check for updates before installing; using the remembered build"
            );
            (remembered, false)
        }
    }
}

fn prepare_install() -> Option<(u64, Update)> {
    let started = *revision();
    let remembered = available()?;
    let (update, refreshed) = refresh_before_install(remembered, latest);
    let current = revision();
    if !eligible(started, *current, channel(), &update) {
        return None;
    }
    if refreshed {
        *found() = Some(update.clone());
        mark_checked();
    }
    toast::remove(TOAST_GROUP, AVAILABLE_TOAST_KEY);
    Some((started, update))
}

/// Installs the update found: re-checks the signed feed so it always downloads
/// the newest build (reporting `progress(done, total)`), then installs with
/// [`TASK`] when it's there (no prompt), otherwise by running the installer,
/// which asks for administrator rights. Blocking. Returns what went wrong, in
/// words for the user. On success the app is about to quit for the installer.
pub fn install(progress: impl FnMut(u64, u64)) -> Result<(), String> {
    let no_update = || tr!("Updater", "There's no update to install.");
    let (started, update) = prepare_install().ok_or_else(no_update)?;
    let staged = stage(&update, progress).map_err(|e| {
        tracing::warn!(error = %e, "update download failed");
        e.for_user()
    })?;
    if !eligible(started, *revision(), channel(), &update) {
        return Err(no_update());
    }
    // With automatic updates off on this PC (any account's choice) the task
    // installs nothing, so the installer asks for an administrator instead.
    if task_registered() && task_may_install() {
        match install_with_task(true) {
            Ok(()) => return Ok(()),
            Err(e) => {
                tracing::warn!(error = e, "the update task didn't start; asking for permission instead")
            }
        }
    }
    if !eligible(started, *revision(), channel(), &update) {
        return Err(no_update());
    }
    install_with_prompt(&update, &staged)
}

/// Why a download didn't produce a checked installer.
#[derive(Debug)]
pub enum StageError {
    Network(String),
    Damaged,
    Disk(String),
}

impl StageError {
    fn for_user(&self) -> String {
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
            StageError::Disk(_) => {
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
        }
    }
}

/// Where the app leaves a downloaded installer for the task:
/// `%ProgramData%\Nectarlink\updates`. Anyone may write here; the task only
/// runs a copy that matches the release's own sums.
#[cfg(windows)]
fn staging_dir() -> PathBuf {
    std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
        .join("Nectarlink")
        .join("updates")
}

#[cfg(not(windows))]
#[allow(unsafe_code)]
fn current_euid() -> u32 {
    // SAFETY: geteuid takes no arguments and cannot fail.
    unsafe { libc::geteuid() }
}

#[cfg(not(windows))]
fn is_private_dir(path: &Path, euid: u32) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).is_ok_and(|meta| {
        !meta.file_type().is_symlink() && meta.is_dir() && meta.uid() == euid && (meta.mode() & 0o077) == 0
    })
}

#[cfg(not(windows))]
fn ensure_private_temp_parent(base: &Path, euid: u32) -> Result<PathBuf, StageError> {
    use std::os::unix::fs::DirBuilderExt;
    let parent = base.join(format!("nectarlink-{euid}"));
    match std::fs::DirBuilder::new().mode(0o700).create(&parent) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(StageError::Disk(e.to_string())),
    }
    if !is_private_dir(&parent, euid) {
        return Err(StageError::Disk("unusable staging directory".into()));
    }
    Ok(parent)
}

#[cfg(not(windows))]
fn prepare_unix_staging_dir() -> Result<PathBuf, StageError> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let euid = current_euid();
    let (dir, from_temp) = if let Some(base) = dirs::cache_dir().filter(|p| p.is_absolute()) {
        let parent = base.join("nectarlink");
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&parent)
            .map_err(|e| StageError::Disk(e.to_string()))?;
        (parent.join("updates"), false)
    } else {
        let parent = ensure_private_temp_parent(&std::env::temp_dir(), euid)?;
        (parent.join("updates"), true)
    };
    match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(StageError::Disk(e.to_string())),
    }
    let meta = std::fs::symlink_metadata(&dir).map_err(|e| StageError::Disk(e.to_string()))?;
    if meta.file_type().is_symlink()
        || !meta.is_dir()
        || meta.uid() != euid
        || (from_temp && (meta.mode() & 0o077) != 0)
    {
        return Err(StageError::Disk("unusable staging directory".into()));
    }
    if from_temp && dir.parent().is_none_or(|p| !is_private_dir(p, euid)) {
        return Err(StageError::Disk("unusable staging directory".into()));
    }
    Ok(dir)
}

#[cfg(windows)]
fn existing_staging_dir() -> Option<PathBuf> {
    Some(staging_dir())
}

#[cfg(not(windows))]
fn existing_staging_dir() -> Option<PathBuf> {
    if let Some(base) = dirs::cache_dir().filter(|p| p.is_absolute()) {
        Some(base.join("nectarlink").join("updates"))
    } else {
        let euid = current_euid();
        let parent = std::env::temp_dir().join(format!("nectarlink-{euid}"));
        is_private_dir(&parent, euid).then(|| parent.join("updates"))
    }
}

#[cfg(not(windows))]
#[cfg_attr(not(test), allow(dead_code))]
fn staging_dir() -> PathBuf {
    if let Some(base) = dirs::cache_dir().filter(|p| p.is_absolute()) {
        base.join("nectarlink").join("updates")
    } else {
        let uid = current_euid();
        std::env::temp_dir().join(format!("nectarlink-{uid}")).join("updates")
    }
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    sha256_read(std::fs::File::open(path)?)
}

fn sha256_read(mut reader: impl std::io::Read) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Downloads the installer into the staging folder (continuing a download
/// cut short before), checks it, and returns its path. Reuses one already
/// downloaded and checked.
pub fn stage(update: &Update, progress: impl FnMut(u64, u64)) -> Result<PathBuf, StageError> {
    let expected = update.sha256.clone();
    #[cfg(not(windows))]
    let dir = prepare_unix_staging_dir()?;
    #[cfg(windows)]
    let dir = {
        let dir = staging_dir();
        std::fs::create_dir_all(&dir).map_err(|e| StageError::Disk(e.to_string()))?;
        dir
    };
    // On Windows the folder is shared by every user of the PC, who may each
    // change it: one replaced by a link to another user's folder isn't used,
    // and only our own installers are ever cleared from it.
    if is_link(&dir) || dir.parent().is_some_and(is_link) {
        return Err(StageError::Disk("unusable staging directory".into()));
    }
    let path = dir.join(&update.installer_name);
    let part = dir.join(format!("{}.part", update.installer_name));
    // Older versions' installers.
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p != path && p != part && is_old_installer(&entry.file_name().to_string_lossy()) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    if sha256_file(&path).is_ok_and(|h| h == expected) {
        return Ok(path);
    }
    let _ = std::fs::remove_file(&path);
    http::download(&update.installer_url, &part, MAX_INSTALLER, progress).map_err(StageError::Network)?;
    match sha256_file(&part) {
        Ok(actual) if actual == expected => {}
        Ok(_) => {
            let _ = std::fs::remove_file(&part);
            return Err(StageError::Damaged);
        }
        Err(e) => return Err(StageError::Disk(e.to_string())),
    }
    std::fs::rename(&part, &path).map_err(|e| StageError::Disk(e.to_string()))?;
    Ok(path)
}

/// Starts [`TASK`], and quits so the installer can replace this copy; a
/// hidden relauncher opens the new version afterwards. `shown`: open its
/// window again (the user asked for the update) rather than start in the tray.
#[cfg(windows)]
fn install_with_task(shown: bool) -> Result<(), String> {
    let windows = crate::platform::admin_folder::windows_dir().ok_or("Windows didn't say where it is")?;
    let update = available().ok_or("no update")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    spawn_relauncher(&exe, env!("CARGO_PKG_VERSION"), shown)?;
    let mut cmd = std::process::Command::new(windows.join(r"System32\schtasks.exe"));
    cmd.args(["/Run", "/TN", TASK]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    cmd.creation_flags(CREATE_NO_WINDOW);
    let started = cmd.status().map_err(|e| e.to_string())?;
    if !started.success() {
        return Err(format!("schtasks /Run: {started}"));
    }
    tracing::info!(version = update.version, "updating; quitting for the installer");
    crate::bridge::app::request_quit();
    Ok(())
}

// Only Windows and Linux relaunch after an update; the Mac app doesn't update itself yet.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn relaunch_version_allowed(version: &str) -> bool {
    version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
}

#[cfg(not(windows))]
fn install_with_task(_shown: bool) -> Result<(), String> {
    Err(format!("{TASK} requires Windows"))
}

/// A hidden PowerShell that waits (up to ten minutes) until something other
/// than `version`, the one running now, is installed and the installer has
/// finished, then opens the app again. Not a particular new version: the task
/// installs the latest, which can be newer than the one this copy knew about.
#[cfg(windows)]
fn spawn_relauncher(exe: &Path, version: &str, shown: bool) -> Result<(), String> {
    // Both come from this program (its own path, and a version the release
    // check already parsed); checked again so they can't break out of the
    // script's quotes.
    let exe =
        exe.to_str().filter(|e| !e.contains('\'') && !e.contains('\n')).ok_or("unusual install path")?;
    if !relaunch_version_allowed(version) {
        return Err("unusual version".into());
    }
    let arguments = if shown { UPDATED_ARG.to_owned() } else { format!("--minimized {UPDATED_ARG}") };
    let script = relauncher_script(exe, version, &arguments);
    hidden_powershell(&script).spawn().map(|_| ()).map_err(|e| format!("relauncher: {e}"))
}

/// PowerShell running `script` with no window, and still running after this app
/// quits. Not `DETACHED_PROCESS`: without a console PowerShell exits at once,
/// reporting success, and never runs the script.
#[cfg(windows)]
fn hidden_powershell(script: &str) -> std::process::Command {
    let encoded: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    // From the Windows folder, never whatever comes first on PATH: the update task runs as SYSTEM.
    let exe = crate::platform::admin_folder::windows_dir()
        .map(|windows| windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .unwrap_or_else(|| "powershell.exe".into());
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-EncodedCommand"])
        .arg(data_encoding::BASE64.encode(&encoded))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn spawn_relauncher(exe: &Path, version: &str, shown: bool) -> Result<(), String> {
    let exe =
        exe.to_str().filter(|e| !e.contains('\'') && !e.contains('\n')).ok_or("unusual install path")?;
    if !relaunch_version_allowed(version) {
        return Err("unusual version".into());
    }
    let mut cmd = std::process::Command::new("sh");
    cmd.arg("-c").arg("sleep 2 && exec \"$@\"").arg("sh").arg(exe);
    if !shown {
        cmd.arg("--minimized");
    }
    cmd.arg(UPDATED_ARG);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("relauncher: {e}"))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn relauncher_script(exe: &str, version: &str, arguments: &str) -> String {
    let start = if arguments.is_empty() {
        format!("Start-Process -FilePath '{exe}'")
    } else {
        format!("Start-Process -FilePath '{exe}' -ArgumentList '{arguments}'")
    };
    format!(
        "$key = 'HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Nectarlink'\n\
         $log = Join-Path (Split-Path -Parent '{exe}') 'update.log'\n\
         $since = Get-Date\n\
         $deadline = $since.AddMinutes(10)\n\
         Start-Sleep -Seconds 3\n\
         while ((Get-Date) -lt $deadline) {{\n\
           $installed = (Get-ItemProperty -Path $key -Name DisplayVersion -ErrorAction SilentlyContinue).DisplayVersion\n\
           $running = Get-Process -ErrorAction SilentlyContinue | Where-Object {{ $_.Name -like 'Nectarlink-*-setup' }}\n\
           if ($installed -and $installed -ne '{version}' -and -not $running) {{ break }}\n\
           $logged = Get-Item -LiteralPath $log -ErrorAction SilentlyContinue\n\
           if ($logged -and $logged.LastWriteTime -gt $since -and -not $running) {{\n\
             $last = Get-Content -LiteralPath $log -Tail 1 -ErrorAction SilentlyContinue\n\
             if ($last -and $last -notmatch 'installing') {{ break }}\n\
           }}\n\
           Start-Sleep -Seconds 2\n\
         }}\n\
         {start}\n"
    )
}

/// The task's job (as SYSTEM, from [`SERVICE_ARG`]): installs the latest
/// release if it's newer than this copy. Writes what it did to `update.log`
/// beside the program, where only administrators can write.
pub fn run_service() -> ExitCode {
    let log_path =
        std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("update.log")));
    let log = |message: &str| {
        // log-ok: the update service's own fixed lines, also written to update.log.
        tracing::info!("{message}");
        if let Some(path) = &log_path {
            let line = format!("{} {message}\n", unix_seconds_now());
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
        }
    };
    if let Some(why) = machine_auto().refusal() {
        log(why);
        return ExitCode::SUCCESS;
    }
    if let Some(channel) = read_service_channel() {
        *CHANNEL.lock().unwrap_or_else(|e| e.into_inner()) = Some(channel);
    }
    install_latest(&log, false)
}

/// After the administrator prompt, when there's no update task (Windows):
/// does what the task does, on the channel the user follows, and opens the
/// new version once it's installed. The app only asks; this copy of
/// NectarLink, installed where only administrators can write, finds the
/// release, and checks and runs a copy that only administrators can change.
pub fn run_elevated(channel: Option<&str>) -> ExitCode {
    if let Some(channel) = channel.and_then(Channel::parse) {
        *CHANNEL.lock().unwrap_or_else(|e| e.into_inner()) = Some(channel);
    }
    let log = |message: &str| tracing::info!(step = %message, "update");
    install_latest(&log, true)
}

/// Where the update service or the elevated update stopped, as its exit
/// code: the app reads it after the administrator prompt, and Task Scheduler
/// shows it as the task's last result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ServiceExit {
    /// The feed couldn't be read.
    Check = 2,
    /// The update found isn't one the service installs ([`service_accepts`]).
    Refused = 3,
    /// No folder only administrators can change for the download.
    NoFolder = 4,
    /// The installer couldn't be copied or downloaded, or didn't match.
    Download = 5,
    /// The installer didn't start.
    Start = 6,
}

impl ServiceExit {
    const ALL: [ServiceExit; 5] = [
        ServiceExit::Check,
        ServiceExit::Refused,
        ServiceExit::NoFolder,
        ServiceExit::Download,
        ServiceExit::Start,
    ];

    fn code(self) -> ExitCode {
        ExitCode::from(self as u8)
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|exit| *exit as u32 == code)
    }

    /// For the app's log.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn reason(self) -> &'static str {
        match self {
            ServiceExit::Check => "couldn't read the update feed",
            ServiceExit::Refused => "the update isn't one to install",
            ServiceExit::NoFolder => "no folder only administrators can change for the download",
            ServiceExit::Download => "the installer couldn't be fetched, or didn't match",
            ServiceExit::Start => "the installer didn't start",
        }
    }
}

/// Installs the latest release if it's newer than this copy, from a copy in
/// [`service_dir`] checked there; with `open_after`, the installer opens the
/// new version (`/RUN`).
fn install_latest(log: &dyn Fn(&str), open_after: bool) -> ExitCode {
    let update = match latest() {
        Ok(Some(update)) => update,
        Ok(None) => {
            log("up to date");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            log(&format!("couldn't check: {e}"));
            return ServiceExit::Check.code();
        }
    };
    if let Err(why) = service_accepts(&update, channel(), env!("CARGO_PKG_VERSION")) {
        log(&format!("{} not installed: {why}", update.version));
        return ServiceExit::Refused.code();
    }
    let dir = match service_dir() {
        Ok(dir) => dir,
        Err(e) => {
            log(&format!("no folder for the download: {e}"));
            return ServiceExit::NoFolder.code();
        }
    };
    let verified = match download_verified(&update, &dir) {
        Ok(verified) => verified,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            log(&format!("{} not installed: {e}", update.version));
            return ServiceExit::Download.code();
        }
    };
    let path = &verified.path;
    // Not waited for: the installer replaces this program, which must not be running.
    #[cfg(windows)]
    let spawned = {
        let mut cmd = std::process::Command::new(path);
        cmd.arg("/S");
        if open_after {
            cmd.arg("/RUN");
        }
        cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
        cmd.spawn()
    };
    #[cfg(not(windows))]
    let spawned = {
        let _ = open_after;
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or_default();
        if name.ends_with(".deb") {
            std::process::Command::new("sh")
                .args(["-c", "apt-get install -y -- \"$1\" || dpkg -i -- \"$1\"", "sh"])
                .arg(path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        } else if name.ends_with(".rpm") {
            std::process::Command::new("sh")
                .args(["-c", RPM_INSTALL_COMMAND, "sh"])
                .arg(path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        } else if name.ends_with(".tar.gz") {
            std::process::Command::new("sh")
                .args([
                    "-e",
                    "-c",
                    "tar -C \"$2\" -xzf \"$1\" && set -- \"$2\"/Nectarlink-*/install.sh && [ -x \"$1\" ] && \"$1\"",
                    "sh",
                ])
                .arg(path)
                .arg(&dir)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        } else {
            // An AppImage replaces itself from the app; the service can't.
            Err(std::io::Error::other(format!("{name} isn't installed by the update service")))
        }
    };
    let exit = match spawned {
        Ok(_) => {
            log(&format!("installing {}", update.version));
            ExitCode::SUCCESS
        }
        Err(e) => {
            log(&format!("couldn't start the installer: {e}"));
            ServiceExit::Start.code()
        }
    };
    // Held until the installer has started (see `Verified`).
    drop(verified);
    exit
}

/// What the update service installs, checked again however the update was
/// found: a build strictly newer than `current`, a release when `channel` is
/// Stable, an installer for this kind of install from this repository's
/// releases, and a SHA-256 to check it by.
fn service_accepts(update: &Update, channel: Channel, current: &str) -> Result<(), &'static str> {
    service_accepts_for(update, channel, current, install_suffixes())
}

fn service_accepts_for(
    update: &Update,
    channel: Channel,
    current: &str,
    suffixes: &[&str],
) -> Result<(), &'static str> {
    let official =
        |url: &str| url.starts_with(RELEASE_DOWNLOADS) && !url[RELEASE_DOWNLOADS.len()..].contains("..");
    if version::compare(&update.version, current).is_none() || !is_newer(&update.version, current) {
        return Err("not newer than the installed version");
    }
    if channel == Channel::Stable && version::channel_of(&update.version) != Channel::Stable {
        return Err("not a release, and this PC follows Stable");
    }
    if !suffixes.iter().any(|suffix| is_installer_name(&update.installer_name, suffix)) {
        return Err("not an installer for this PC");
    }
    if !official(&update.installer_url) {
        return Err("not from this project's releases");
    }
    if update.sha256.len() != 64 || !update.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("no checksum to check it by");
    }
    Ok(())
}

/// Seconds since 1970, for the log (no calendar needed).
fn unix_seconds_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("[{secs}]")
}

/// Removes the folders earlier runs downloaded into: only ours, never through
/// a link. On Windows only folders that only administrators can change, the
/// way [`service_dir`] makes them: users may add folders to Windows' `Temp`,
/// and theirs are left alone.
fn remove_old_service_dirs(parent: &Path) {
    let Ok(entries) = std::fs::read_dir(parent) else { return };
    for entry in entries.flatten() {
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink());
        if is_dir
            && entry.file_name().to_string_lossy().starts_with(SERVICE_DIR_PREFIX)
            && made_by_service(&entry.path())
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Made by [`service_dir`]: only administrators can change it.
#[cfg(windows)]
fn made_by_service(dir: &Path) -> bool {
    crate::platform::admin_folder::is_admin_only(dir)
}

/// Only root can make folders in `/var/cache`.
#[cfg(not(windows))]
fn made_by_service(_dir: &Path) -> bool {
    true
}

/// A name for a new download folder nobody can guess.
fn new_service_dir_name() -> std::io::Result<String> {
    let mut random = [0u8; 8];
    if !crate::platform::secure_random(&mut random) {
        return Err(std::io::Error::other("no secure random source"));
    }
    Ok(format!("{SERVICE_DIR_PREFIX}{}", random.iter().map(|b| format!("{b:02x}")).collect::<String>()))
}

/// Where [`service_dir`] may make its folder, best first: Windows' own
/// `SystemTemp` (Windows 11, and Windows 10 updated since 2023), then
/// Windows' `Temp`, where users may add things but can't change or remove
/// what others made there. Both under the Windows folder as Windows reports
/// it. Never the user's temp folder, which they can change, nor anywhere the
/// environment points.
#[cfg(windows)]
fn service_parents(windows: &Path) -> [PathBuf; 2] {
    [windows.join("SystemTemp"), windows.join("Temp")]
}

/// A new, empty folder for the download that only SYSTEM and administrators
/// can change, in the first of [`service_parents`] that only they can
/// change too. None at all: the update isn't installed. Earlier runs' folders
/// there are removed first.
#[cfg(windows)]
fn service_dir() -> std::io::Result<PathBuf> {
    use crate::platform::admin_folder;
    let windows =
        admin_folder::windows_dir().ok_or_else(|| std::io::Error::other("Windows didn't say where it is"))?;
    let name = new_service_dir_name()?;
    let mut tried = Vec::new();
    for parent in service_parents(&windows) {
        if !admin_folder::is_admin_only(&parent) {
            tried.push(format!("{}: missing, or others can change it", parent.display()));
            continue;
        }
        remove_old_service_dirs(&parent);
        match admin_folder::create(&parent, &name) {
            Ok(dir) => return Ok(dir),
            Err(e) => tried.push(e.to_string()),
        }
    }
    Err(std::io::Error::other(tried.join("; ")))
}

#[cfg(not(windows))]
fn service_dir() -> std::io::Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let parent = PathBuf::from("/var/cache");
    remove_old_service_dirs(&parent);
    let dir = parent.join(new_service_dir_name()?);
    std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
    Ok(dir)
}

/// A checked installer in the service's folder, held open from the check
/// until it has started. On Windows nobody can change, rename or delete it
/// while it's held, so what was checked is what runs.
struct Verified {
    path: PathBuf,
    _held: std::fs::File,
}

/// `path` opened for reading the way [`Verified`] holds it: on Windows
/// others may only read it while it's open (Windows starts a program that
/// way too), and a link is opened as itself, not followed.
#[cfg(windows)]
fn open_held(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
}

#[cfg(not(windows))]
fn open_held(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path)
}

/// The app's download, opened as SYSTEM or an administrator from the shared
/// folder any user may write to: a link is opened as itself (and then
/// refused), and a pipe server put in its place can't act as this process.
#[cfg(windows)]
fn open_staged(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, SECURITY_IDENTIFICATION};
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .security_qos_flags(SECURITY_IDENTIFICATION.0)
        .open(path)
}

#[cfg(not(windows))]
fn open_staged(path: &Path) -> std::io::Result<std::fs::File> {
    open_held(path)
}

/// Whether an open file is a plain file, not a link, a folder or a device.
fn is_plain_file(file: &std::fs::File) -> std::io::Result<bool> {
    let meta = file.metadata()?;
    Ok(meta.is_file() && !meta.file_type().is_symlink())
}

/// How many bytes the installer may have: the size the signed feed gives,
/// when it gives one, and never more than [`MAX_INSTALLER`].
fn installer_limit(feed_size: u64) -> u64 {
    if feed_size > 0 { feed_size.min(MAX_INSTALLER) } else { MAX_INSTALLER }
}

/// Whether a file of `len` bytes may be the installer: exactly the size the
/// signed feed gives, when it gives one, and never more than [`MAX_INSTALLER`].
fn installer_size_fits(len: u64, feed_size: u64) -> bool {
    len <= MAX_INSTALLER && (feed_size == 0 || len == feed_size)
}

/// Copies the app's download at `from` into a new file at `to`, for the
/// update service: only when its size fits the installer's
/// ([`installer_size_fits`]), and never more bytes than that, in case it
/// grows meanwhile. On failure nothing is left at `to`.
fn copy_installer(from: &Path, to: &Path, feed_size: u64) -> std::io::Result<()> {
    use std::io::Read;
    let source = open_staged(from)?;
    if !is_plain_file(&source)? {
        return Err(std::io::Error::other("not a regular file"));
    }
    let len = source.metadata()?.len();
    if !installer_size_fits(len, feed_size) {
        return Err(std::io::Error::other(format!("{len} bytes isn't the installer's size")));
    }
    let limit = installer_limit(feed_size);
    let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(to)?;
    let copied = std::io::copy(&mut source.take(limit + 1), &mut out).and_then(|copied| {
        if copied > limit {
            return Err(std::io::Error::other("it grew while being copied"));
        }
        out.sync_all()
    });
    drop(out);
    if copied.is_err() {
        let _ = std::fs::remove_file(to);
    }
    copied
}

/// `path`, held open ([`open_held`]), if it's a plain file whose SHA-256 is
/// `expected`; the check reads it through the handle that's then held.
fn open_checked(path: &Path, expected: &str) -> Result<std::fs::File, String> {
    let file = open_held(path).map_err(|e| e.to_string())?;
    if !is_plain_file(&file).map_err(|e| e.to_string())? {
        return Err("not a regular file".into());
    }
    if sha256_read(&file).map_err(|e| e.to_string())? != expected {
        return Err("checksum mismatch".into());
    }
    Ok(file)
}

/// The installer in `dir` (only SYSTEM and administrators can write there),
/// checked against the release's sums: copied from the app's download when
/// that matches, downloaded otherwise. Errors are for the log.
fn download_verified(update: &Update, dir: &Path) -> Result<Verified, String> {
    let path = dir.join(&update.installer_name);
    // Copied first and checked after, so what's checked is what runs.
    let staged = existing_staging_dir().map(|d| d.join(&update.installer_name));
    if let Some(staged) = staged
        && is_regular_file(&staged)
    {
        match copy_installer(&staged, &path, update.size) {
            Ok(()) => match open_checked(&path, &update.sha256) {
                Ok(held) => return Ok(Verified { path, _held: held }),
                Err(_) => {
                    let _ = std::fs::remove_file(&path);
                }
            },
            Err(e) => tracing::info!(error = %e, "the app's download wasn't copied; downloading again"),
        }
    }
    if let Err(e) = http::download(&update.installer_url, &path, installer_limit(update.size), |_, _| {}) {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    match open_checked(&path, &update.sha256) {
        Ok(held) => Ok(Verified { path, _held: held }),
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            Err(e)
        }
    }
}

/// The installer with Windows' administrator prompt (no update task). The
/// prompt is for this program ([`run_elevated`]), not the download: a file
/// in a folder this account can change could be swapped between being
/// checked and being run, so it's checked and run only once elevated, from
/// a copy only administrators can change. The download staged here is
/// reused when it matches. Waits to hear how that went, so a failure there
/// is said here.
#[cfg(windows)]
fn install_with_prompt(_update: &Update, _staged: &Path) -> Result<(), String> {
    let failed = |e: String| {
        tracing::warn!(error = e, "update failed");
        tr!("Updater", "The update couldn't be started. Try again.")
    };
    let exe = std::env::current_exe().map_err(|e| failed(e.to_string()))?;
    // The installer closes this copy itself, then opens the new version.
    match crate::platform::elevated::start(&exe, &format!("{ELEVATED_ARG} {}", channel().as_str())) {
        Ok(process) => match process.wait(ELEVATED_WAIT) {
            // Still going after all that time: it may yet install.
            Some(0) | None => Ok(()),
            Some(code) => {
                let reason = ServiceExit::from_code(code).map_or("it stopped", ServiceExit::reason);
                Err(failed(format!("the elevated update didn't install (exit code {code}): {reason}")))
            }
        },
        Err(crate::platform::elevated::Error::Declined) => {
            Err(failed("the administrator prompt was declined".into()))
        }
        Err(crate::platform::elevated::Error::Other(e)) => Err(failed(e)),
    }
}

/// Root-executed shell script that copies a user-staged `.deb` into a
/// root-owned `0700` directory (`/var/cache/nectarlink-update`), verifies its
/// SHA-256 digest as root on the root-owned copy, and only then runs
/// `dpkg -i`. Prevents TOCTOU replacement in the user-writable cache directory.
#[cfg(target_os = "linux")]
const PRIVILEGED_DEB_INSTALL_SCRIPT: &str = "\
dir=\"/var/cache/nectarlink-update\"\n\
rm -rf -- \"$dir\"\n\
install -d -m 0700 -o 0 -g 0 \"$dir\"\n\
trap 'rm -rf -- \"$dir\"' EXIT\n\
dst=\"$dir/nectarlink-update.deb\"\n\
install -m 0600 -o 0 -g 0 \"$1\" \"$dst\"\n\
printf '%s  %s\\n' \"$2\" \"$dst\" | sha256sum -c --status -\n\
apt-get install -y -- \"$dst\" || dpkg -i -- \"$dst\"\n";

/// Installs the RPM in `$1` with whichever package manager the system has.
/// Its SHA-256 is checked before this runs; release RPMs aren't GPG-signed.
#[cfg(not(windows))]
const RPM_INSTALL_COMMAND: &str = "\
if command -v dnf >/dev/null 2>&1; then dnf install -y --nogpgcheck -- \"$1\"; \
elif command -v zypper >/dev/null 2>&1; then zypper --non-interactive install --allow-unsigned-rpm -- \"$1\"; \
else rpm -U --replacepkgs -- \"$1\"; fi";

/// The `.rpm` counterpart of [`PRIVILEGED_DEB_INSTALL_SCRIPT`].
#[cfg(target_os = "linux")]
const PRIVILEGED_RPM_INSTALL_SCRIPT: &str = "\
dir=\"/var/cache/nectarlink-update\"\n\
rm -rf -- \"$dir\"\n\
install -d -m 0700 -o 0 -g 0 \"$dir\"\n\
trap 'rm -rf -- \"$dir\"' EXIT\n\
dst=\"$dir/nectarlink-update.rpm\"\n\
install -m 0600 -o 0 -g 0 \"$1\" \"$dst\"\n\
printf '%s  %s\\n' \"$2\" \"$dst\" | sha256sum -c --status -\n\
set -- \"$dst\"\n\
if command -v dnf >/dev/null 2>&1; then dnf install -y --nogpgcheck -- \"$1\"; \
elif command -v zypper >/dev/null 2>&1; then zypper --non-interactive install --allow-unsigned-rpm -- \"$1\"; \
else rpm -U --replacepkgs -- \"$1\"; fi\n";

#[cfg(target_os = "linux")]
const PRIVILEGED_TAR_INSTALL_SCRIPT: &str = "\
dir=\"/var/cache/nectarlink-update\"\n\
rm -rf -- \"$dir\"\n\
install -d -m 0700 -o 0 -g 0 \"$dir\"\n\
trap 'rm -rf -- \"$dir\"' EXIT\n\
dst=\"$dir/nectarlink-update.tar.gz\"\n\
install -m 0600 -o 0 -g 0 \"$1\" \"$dst\"\n\
printf '%s  %s\\n' \"$2\" \"$dst\" | sha256sum -c --status -\n\
tar -C \"$dir\" -xzf \"$dst\"\n\
set -- \"$dir\"/Nectarlink-*/install.sh\n\
[ -x \"$1\" ] && \"$1\"\n";

/// Starts the new version once this one has quit. If that can't be arranged
/// the app stays open (it would otherwise just disappear) and says the update
/// is in place.
/// The path this app was started from, to start the new version from after a
/// package update. Linux adds " (deleted)" once the file there was replaced (by
/// an earlier update while this kept running); the path itself is still right.
#[cfg(target_os = "linux")]
fn installed_exe() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(strip_deleted(exe))
}

#[cfg(target_os = "linux")]
fn strip_deleted(exe: std::path::PathBuf) -> std::path::PathBuf {
    use std::os::unix::ffi::OsStrExt;
    let bytes = exe.as_os_str().as_bytes();
    match bytes.strip_suffix(b" (deleted)") {
        Some(path) => std::path::PathBuf::from(std::ffi::OsStr::from_bytes(path)),
        None => exe,
    }
}

#[cfg(target_os = "linux")]
fn relaunch_after_install(exe: &Path, version: &str) -> Result<(), String> {
    spawn_relauncher(exe, version, true).map_err(|e| {
        tracing::warn!(error = e, "installed, but can't start the new version");
        tr!("Updater", "The update is installed. Restart NectarLink to use it.")
    })
}

#[cfg(target_os = "linux")]
fn install_with_prompt(update: &Update, staged: &Path) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    let failed = |e: String| {
        tracing::warn!(error = e, "update failed");
        tr!("Updater", "The update couldn't be started. Try again.")
    };
    let expected = update.sha256.clone();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(StageError::Damaged.for_user());
    }
    if sha256_file(staged).map_err(|e| failed(e.to_string()))? != expected {
        let _ = std::fs::remove_file(staged);
        return Err(StageError::Damaged.for_user());
    }

    let staged_name = staged.file_name().and_then(|s| s.to_str()).unwrap_or_default();
    if let Some(appimage_os) = std::env::var_os("APPIMAGE")
        && staged_name.ends_with(".AppImage")
    {
        let appimage_path = PathBuf::from(appimage_os);
        let new_path = appimage_path.with_extension("AppImage.new");
        std::fs::copy(staged, &new_path).map_err(|e| failed(e.to_string()))?;
        std::fs::set_permissions(&new_path, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| failed(e.to_string()))?;
        std::fs::rename(&new_path, &appimage_path).map_err(|e| failed(e.to_string()))?;
        spawn_relauncher(&appimage_path, &update.version, true)?;
        crate::bridge::app::request_quit();
        return Ok(());
    }

    if staged_name.ends_with(".deb") {
        let staged_str = staged.to_string_lossy();
        // Before installing: once the package replaces the binary, Linux names
        // the running one "<path> (deleted)", which can't be started.
        let exe = installed_exe();
        let code = crate::platform::elevated::run_elevated(
            Path::new("sh"),
            &["-e", "-c", PRIVILEGED_DEB_INSTALL_SCRIPT, "sh", &staged_str, &expected],
        )
        .map_err(failed)?;
        if code != 0 {
            return Err(failed(format!("privileged .deb install exited with status {code}")));
        }
        if let Some(exe) = exe {
            relaunch_after_install(&exe, &update.version)?;
        }
        crate::bridge::app::request_quit();
        return Ok(());
    }

    if staged_name.ends_with(".rpm") {
        let staged_str = staged.to_string_lossy();
        // Before installing: once the package replaces the binary, Linux names
        // the running one "<path> (deleted)", which can't be started.
        let exe = installed_exe();
        let code = crate::platform::elevated::run_elevated(
            Path::new("sh"),
            &["-e", "-c", PRIVILEGED_RPM_INSTALL_SCRIPT, "sh", &staged_str, &expected],
        )
        .map_err(failed)?;
        if code != 0 {
            return Err(failed(format!("privileged .rpm install exited with status {code}")));
        }
        if let Some(exe) = exe {
            relaunch_after_install(&exe, &update.version)?;
        }
        crate::bridge::app::request_quit();
        return Ok(());
    }

    if staged_name.ends_with(".tar.gz") {
        let exe = installed_exe();
        let resolved_exe = exe.as_ref().map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()));
        let needs_root =
            resolved_exe.as_ref().is_some_and(|p| p.starts_with("/opt/") || p.starts_with("/usr/"));

        if needs_root {
            let staged_str = staged.to_string_lossy();
            let code = crate::platform::elevated::run_elevated(
                Path::new("sh"),
                &["-e", "-c", PRIVILEGED_TAR_INSTALL_SCRIPT, "sh", &staged_str, &expected],
            )
            .map_err(failed)?;
            if code != 0 {
                return Err(failed(format!("privileged .tar.gz install exited with status {code}")));
            }
        } else {
            let extract_dir = prepare_unix_staging_dir()
                .map_err(|e| failed(e.to_string()))?
                .join(format!("extract-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&extract_dir);
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&extract_dir)
                .map_err(|e| failed(e.to_string()))?;
            let status = std::process::Command::new("sh")
                .args([
                    "-e",
                    "-c",
                    "tar -C \"$2\" -xzf \"$1\" && set -- \"$2\"/Nectarlink-*/install.sh && [ -x \"$1\" ] && \"$1\"",
                    "sh",
                ])
                .arg(staged)
                .arg(&extract_dir)
                .stdin(std::process::Stdio::null())
                .status()
                .map_err(|e| failed(e.to_string()))?;
            let _ = std::fs::remove_dir_all(&extract_dir);
            if !status.success() {
                return Err(failed(format!("user .tar.gz install exited with status {status}")));
            }
        }
        if let Some(exe) = exe {
            relaunch_after_install(&exe, &update.version)?;
        }
        crate::bridge::app::request_quit();
        return Ok(());
    }

    if crate::platform::shell::open_url(&update.notes_url).is_err() {
        return Err(tr!("Updater", "The update couldn't be started. Try again."));
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn install_with_prompt(_update: &Update, _staged: &Path) -> Result<(), String> {
    Err("Updates are not supported on this platform.".into())
}

/// The flag the relauncher passes to the new version.
pub const UPDATED_ARG: &str = "--updated";

/// The file that remembers which version last ran, to notice an update
/// however it was installed (the task, the installer, or setup by hand).
const LAST_VERSION_FILE: &str = "last-version";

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
    previous.filter(|p| is_newer(current, p))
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
    after_start(
        shown,
        tr!("Updater", "NectarLink is updated to %1", current),
        tr!("Updater", "Your phone reconnects on its own."),
    );
}

/// The relauncher opened this version again because the update didn't
/// install (`update.log` says why).
pub fn announce_update_failed(shown: bool) {
    tracing::warn!("the update didn't install");
    after_start(
        shown,
        tr!("Updater", "The update didn't install"),
        tr!("Updater", "NectarLink is still on the version you had. Try again from Settings."),
    );
}

fn after_start(shown: bool, title: String, body: String) {
    std::thread::spawn(move || {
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_release_line_is_major_and_minor() {
        assert_eq!(super::release_line("0.1.6-nightly.14"), Some((0, 1)));
        assert_eq!(super::release_line("0.2.0"), Some((0, 2)));
        assert_eq!(super::release_line("1.0.0-nightly.3+canary.abc"), Some((1, 0)));
        assert_eq!(super::release_line("junk"), None);
        assert!(!super::new_release_line("0.1.6-nightly.13", "0.1.6-nightly.14"));
        assert!(!super::new_release_line("0.1.5", "0.1.6"));
        assert!(super::new_release_line("0.1.9", "0.2.0-nightly.1"));
    }

    #[test]
    fn notes_only_open_on_the_projects_page() {
        let ok = "https://github.com/thtbee/nectarlink/releases/tag/v0.1.6";
        assert_eq!(notes_url(ok), ok);
        for bad in [
            "https://evil.example/thtbee/nectarlink",
            "https://github.com/thtbee/nectarlink.evil.example/x",
            "http://github.com/thtbee/nectarlink/releases",
            "https://github.com/thtbee/nectarlink/releases\" onclick",
            "file:///C:/Windows/System32/calc.exe",
        ] {
            assert_eq!(notes_url(bad), "https://github.com/thtbee/nectarlink/releases", "{bad}");
        }
    }

    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn a_replaced_binary_is_started_again_from_its_own_path() {
        use std::path::PathBuf;
        assert_eq!(
            strip_deleted(PathBuf::from("/usr/bin/nectarlink-desktop (deleted)")),
            PathBuf::from("/usr/bin/nectarlink-desktop")
        );
        assert_eq!(
            strip_deleted(PathBuf::from("/usr/bin/nectarlink-desktop")),
            PathBuf::from("/usr/bin/nectarlink-desktop")
        );
    }

    /// A feed for 9.0.0 with every kind of file, as feed.rs leaves it.
    fn feed9() -> feed::Feed {
        let files = [
            ("Nectarlink-9.0.0-x64-setup.exe", "setup"),
            ("Nectarlink-9.0.0-arm64-setup.exe", "setup-arm64"),
            ("Nectarlink-9.0.0-x86_64.AppImage", "appimage-x64"),
            ("nectarlink_9.0.0_amd64.deb", "deb-amd64"),
            ("nectarlink-9.0.0-1.x86_64.rpm", "rpm-x86_64"),
            ("Nectarlink-9.0.0-aarch64.AppImage", "appimage-arm64"),
            ("nectarlink_9.0.0_arm64.deb", "deb-arm64"),
            ("nectarlink-9.0.0-1.aarch64.rpm", "rpm-aarch64"),
            ("Nectarlink-9.0.0-linux-x86_64.tar.gz", "tarball-x64"),
            ("Nectarlink-9.0.0-linux-aarch64.tar.gz", "tarball-arm64"),
        ];
        feed::Feed {
            schema: 1,
            channel: "stable".into(),
            version: "9.0.0".into(),
            name: None,
            published: None,
            notes: "https://github.com/thtbee/nectarlink/releases/tag/v9".into(),
            files: files
                .iter()
                .map(|(name, path)| feed::FeedFile {
                    name: (*name).into(),
                    url: format!("{RELEASE_DOWNLOADS}v9/{path}"),
                    sha256: "a".repeat(64),
                    size: 1,
                })
                .collect(),
        }
    }

    /// Really starts it, because the way it's started decides if the script runs.
    #[cfg(windows)]
    #[test]
    fn the_relauncher_really_runs_its_script() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("ran");
        let script = format!("Set-Content -LiteralPath '{}' -Value ran", marker.display());
        let mut child = hidden_powershell(&script).spawn().unwrap();
        child.wait().unwrap();
        assert!(marker.exists(), "PowerShell exited without running the script");
    }

    #[test]
    fn the_relauncher_waits_for_another_version_then_opens_the_app() {
        let script = relauncher_script(
            r"C:\Program Files\Nectarlink\nectarlink-desktop.exe",
            "0.2.0",
            "--minimized --updated",
        );
        // Any other version counts: the task installs the latest, not the one asked for.
        assert!(script.contains("$installed -and $installed -ne '0.2.0'"));
        assert!(script.contains("Nectarlink-*-setup"));
        assert!(script.contains(
            r"Start-Process -FilePath 'C:\Program Files\Nectarlink\nectarlink-desktop.exe' -ArgumentList '--minimized --updated'"
        ));
        let shown = relauncher_script(r"C:\Program Files\Nectarlink\nectarlink-desktop.exe", "0.2.0", "");
        assert!(!shown.contains("-ArgumentList"));
    }

    #[test]
    fn notices_a_newer_version_once() {
        let dir = tempfile::tempdir().unwrap();
        let current = env!("CARGO_PKG_VERSION");
        // A first run, then the same version again: no update.
        assert_eq!(note_running_version(dir.path()), None);
        assert_eq!(note_running_version(dir.path()), None);
        // An older version ran before this one: updated, said once.
        std::fs::write(dir.path().join(LAST_VERSION_FILE), "0.0.1\n").unwrap();
        assert_eq!(note_running_version(dir.path()).as_deref(), Some("0.0.1"));
        assert_eq!(note_running_version(dir.path()), None);
        assert_eq!(std::fs::read_to_string(dir.path().join(LAST_VERSION_FILE)).unwrap(), current);
        // Going back to an older build isn't an update.
        std::fs::write(dir.path().join(LAST_VERSION_FILE), "999.0.0").unwrap();
        assert_eq!(note_running_version(dir.path()), None);
    }

    #[test]
    fn the_relauncher_accepts_canary_build_metadata() {
        assert!(relaunch_version_allowed("0.1.7-nightly.1+canary.abc1234"));
    }

    #[test]
    fn the_relauncher_refuses_paths_and_versions_that_could_break_its_quotes() {
        let odd = Path::new(r"C:\Program Files\it's\nectarlink-desktop.exe");
        assert!(spawn_relauncher(odd, "0.2.0", false).is_err());
        let fine = Path::new(r"C:\Program Files\Nectarlink\nectarlink-desktop.exe");
        assert!(spawn_relauncher(fine, "0.2.0'; Remove-Item x; '", false).is_err());
    }

    #[test]
    fn installer_names_that_are_not_plain_file_names_are_refused() {
        for name in [r"..\..\evil-x64-setup.exe", "Nectarlink-9/../x-x64-setup.exe", "evil-x64-setup.exe"] {
            let mut found = feed9();
            found.files[0].name = name.into();
            assert!(feed_update_for(&found, "0.0.1", &["-x64-setup.exe"]).is_none(), "{name}");
        }
    }

    #[test]
    fn a_feed_becomes_an_update_when_newer_with_a_file_for_this_install() {
        let x64 = feed_update_for(&feed9(), "0.0.1", &["-x64-setup.exe"]).unwrap();
        assert_eq!(
            (x64.version.as_str(), x64.installer_url.as_str(), x64.sha256.as_str()),
            (
                "9.0.0",
                "https://github.com/thtbee/nectarlink/releases/download/v9/setup",
                "a".repeat(64).as_str()
            )
        );
        let arm64 = feed_update_for(&feed9(), "0.0.1", &["-arm64-setup.exe"]).unwrap();
        assert_eq!(
            (arm64.installer_name.as_str(), arm64.installer_url.as_str()),
            (
                "Nectarlink-9.0.0-arm64-setup.exe",
                "https://github.com/thtbee/nectarlink/releases/download/v9/setup-arm64"
            )
        );
        assert!(feed_update_for(&feed9(), "9.0.0", &["-x64-setup.exe"]).is_none(), "not newer");
        assert!(feed_update_for(&feed9(), "0.0.1", &[".dmg"]).is_none(), "no file for this install");
    }

    #[test]
    fn matches_linux_appimage_and_deb_files() {
        let appimage = feed_update_for(&feed9(), "0.0.1", &["-x86_64.AppImage"]).unwrap();
        assert_eq!(
            (appimage.installer_name.as_str(), appimage.installer_url.as_str()),
            (
                "Nectarlink-9.0.0-x86_64.AppImage",
                "https://github.com/thtbee/nectarlink/releases/download/v9/appimage-x64"
            )
        );
        let deb = feed_update_for(&feed9(), "0.0.1", &["_amd64.deb"]).unwrap();
        assert_eq!(
            (deb.installer_name.as_str(), deb.installer_url.as_str()),
            (
                "nectarlink_9.0.0_amd64.deb",
                "https://github.com/thtbee/nectarlink/releases/download/v9/deb-amd64"
            )
        );
        #[cfg(target_os = "linux")]
        {
            let (appimage_name, deb_name, rpm_name, tarball_name) = if cfg!(target_arch = "aarch64") {
                (
                    "Nectarlink-9.0.0-aarch64.AppImage",
                    "nectarlink_9.0.0_arm64.deb",
                    "nectarlink-9.0.0-1.aarch64.rpm",
                    "Nectarlink-9.0.0-linux-aarch64.tar.gz",
                )
            } else {
                (
                    "Nectarlink-9.0.0-x86_64.AppImage",
                    "nectarlink_9.0.0_amd64.deb",
                    "nectarlink-9.0.0-1.x86_64.rpm",
                    "Nectarlink-9.0.0-linux-x86_64.tar.gz",
                )
            };
            let pick = |found: &feed::Feed, kind| feed_update_for(found, "0.0.1", linux_suffixes(kind));
            assert_eq!(pick(&feed9(), LinuxInstallKind::AppImage).unwrap().installer_name, appimage_name);
            assert_eq!(pick(&feed9(), LinuxInstallKind::Deb).unwrap().installer_name, deb_name);
            assert!(PRIVILEGED_DEB_INSTALL_SCRIPT.contains("install -d -m 0700 -o 0 -g 0"));
            assert!(PRIVILEGED_DEB_INSTALL_SCRIPT.contains("sha256sum -c --status -"));
            assert!(PRIVILEGED_DEB_INSTALL_SCRIPT.contains("dpkg -i -- \"$dst\""));
            assert_eq!(pick(&feed9(), LinuxInstallKind::Rpm).unwrap().installer_name, rpm_name);
            assert_eq!(pick(&feed9(), LinuxInstallKind::Tarball).unwrap().installer_name, tarball_name);
            assert!(PRIVILEGED_RPM_INSTALL_SCRIPT.contains("sha256sum -c --status -"));
            assert!(PRIVILEGED_RPM_INSTALL_SCRIPT.contains("dnf install -y --nogpgcheck -- \"$1\""));
            // Only our unsigned file skips the signature check, not the repositories' packages.
            for script in [PRIVILEGED_RPM_INSTALL_SCRIPT, RPM_INSTALL_COMMAND] {
                assert!(script.contains("zypper --non-interactive install --allow-unsigned-rpm -- \"$1\""));
                assert!(!script.contains("--no-gpg-checks"));
            }
            // An RPM install never falls back to a tarball, a second copy in /opt.
            let mut no_rpm = feed9();
            no_rpm.files.retain(|f| !f.name.ends_with(".rpm"));
            assert!(pick(&no_rpm, LinuxInstallKind::Rpm).is_none());
            // Nor does an AppImage take a .deb: it would stay as old as it was.
            let mut no_appimage = feed9();
            no_appimage.files.retain(|f| !f.name.ends_with(".AppImage"));
            assert!(pick(&no_appimage, LinuxInstallKind::AppImage).is_none());
            // Externally managed packages (AUR/pacman, Nix, Flatpak) never pull a tarball.
            assert!(pick(&feed9(), LinuxInstallKind::ExternallyManaged).is_none());
        }
    }

    #[test]
    fn linux_install_kind_treats_aur_and_system_packages_as_externally_managed() {
        // AUR nectarlink-bin unpacks the .deb into /usr/lib/nectarlink without dpkg.
        assert_eq!(
            classify_linux_install(
                false,
                Some("/usr/lib/nectarlink/nectarlink-desktop"),
                false,
                false,
                true,
                false
            ),
            LinuxInstallKind::ExternallyManaged
        );
        // Even without pacman, a /usr copy not owned by dpkg or rpm isn't a tarball.
        assert_eq!(
            classify_linux_install(
                false,
                Some("/usr/lib/nectarlink/nectarlink-desktop"),
                false,
                false,
                false,
                false
            ),
            LinuxInstallKind::ExternallyManaged
        );
        // A pacman-owned package placed in /opt/nectarlink still belongs to pacman.
        assert_eq!(
            classify_linux_install(
                false,
                Some("/opt/nectarlink/nectarlink-desktop"),
                false,
                false,
                true,
                false
            ),
            LinuxInstallKind::ExternallyManaged
        );
        assert_eq!(
            classify_linux_install(
                false,
                Some("/nix/store/abc-nectarlink/bin/nectarlink-desktop"),
                false,
                false,
                false,
                false
            ),
            LinuxInstallKind::ExternallyManaged
        );
        assert_eq!(
            classify_linux_install(false, Some("/app/bin/nectarlink-desktop"), false, false, false, true),
            LinuxInstallKind::ExternallyManaged
        );
        // Official installs still pick their matching updater.
        assert_eq!(
            classify_linux_install(
                true,
                Some("/tmp/.mount_Nectar/usr/bin/nectarlink-desktop"),
                false,
                false,
                false,
                false
            ),
            LinuxInstallKind::AppImage
        );
        assert_eq!(
            classify_linux_install(
                false,
                Some("/usr/lib/nectarlink/nectarlink-desktop"),
                true,
                false,
                false,
                false
            ),
            LinuxInstallKind::Deb
        );
        assert_eq!(
            classify_linux_install(
                false,
                Some("/usr/lib/nectarlink/nectarlink-desktop"),
                false,
                true,
                false,
                false
            ),
            LinuxInstallKind::Rpm
        );
        assert_eq!(
            classify_linux_install(
                false,
                Some("/opt/nectarlink/nectarlink-desktop"),
                false,
                false,
                false,
                false
            ),
            LinuxInstallKind::Tarball
        );
        assert_eq!(
            classify_linux_install(
                false,
                Some("/home/user/.local/share/nectarlink-app/nectarlink-desktop"),
                false,
                false,
                false,
                false
            ),
            LinuxInstallKind::Tarball
        );
    }

    #[test]
    fn the_install_kind_is_found_once_and_then_read_without_waiting() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let found = FoundOnce::new();
        let searches = AtomicUsize::new(0);
        let find = || {
            searches.fetch_add(1, Ordering::SeqCst);
            LinuxInstallKind::ExternallyManaged
        };
        assert_eq!(found.known(), None, "nothing known before the first search");
        assert_eq!(found.get_or_find(find), LinuxInstallKind::ExternallyManaged);
        assert_eq!(found.get_or_find(|| LinuxInstallKind::Deb), LinuxInstallKind::ExternallyManaged);
        assert_eq!(found.known(), Some(LinuxInstallKind::ExternallyManaged));
        assert_eq!(searches.load(Ordering::SeqCst), 1, "the package managers are asked once");
    }

    #[test]
    fn callers_at_the_same_moment_share_one_search() {
        use std::sync::{
            Barrier,
            atomic::{AtomicUsize, Ordering},
        };
        let found = FoundOnce::new();
        let searches = AtomicUsize::new(0);
        let start = Barrier::new(4);
        std::thread::scope(|scope| {
            let kinds: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        found.get_or_find(|| {
                            searches.fetch_add(1, Ordering::SeqCst);
                            std::thread::sleep(std::time::Duration::from_millis(50));
                            LinuxInstallKind::Tarball
                        })
                    })
                })
                .collect();
            for kind in kinds {
                assert_eq!(kind.join().unwrap(), LinuxInstallKind::Tarball);
            }
        });
        assert_eq!(searches.load(Ordering::SeqCst), 1);
        assert_eq!(found.known(), Some(LinuxInstallKind::Tarball));
    }

    #[test]
    fn linux_staging_dir_is_absolute_and_under_nectarlink_updates() {
        let dir = staging_dir();
        assert!(dir.is_absolute(), "staging_dir must be absolute: {}", dir.display());
        assert!(dir.ends_with("updates"));
    }

    #[test]
    fn staging_clears_only_our_installers() {
        assert!(is_old_installer("Nectarlink-0.1.5-x64-setup.exe"));
        assert!(is_old_installer("Nectarlink-0.1.6-nightly.13-x64-setup.exe.part"));
        assert!(is_old_installer("nectarlink_0.1.5_amd64.deb"));
        for name in
            ["identity.key", "settings.json", "api-token.json", "notes.txt", "Nectarlink", "update-channel"]
        {
            assert!(!is_old_installer(name), "{name}");
        }
    }

    #[test]
    fn only_regular_files_are_read_from_the_shared_folder() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update-channel");
        assert!(!is_regular_file(&file));
        assert!(!is_regular_file(dir.path()));
        std::fs::write(&file, "nightly").unwrap();
        assert!(is_regular_file(&file));
    }

    fn service_update(version: &str) -> Update {
        Update {
            version: version.into(),
            name: None,
            notes_url: String::new(),
            installer_url: format!("{RELEASE_DOWNLOADS}v{version}/Nectarlink-{version}-x64-setup.exe"),
            installer_name: format!("Nectarlink-{version}-x64-setup.exe"),
            sha256: "a".repeat(64),
            size: 0,
        }
    }

    const SETUP: &[&str] = &["-x64-setup.exe"];

    #[test]
    fn the_service_installs_only_a_newer_official_build_for_its_channel() {
        let ok = |u: &Update, channel| service_accepts_for(u, channel, "0.1.5", SETUP);
        assert_eq!(ok(&service_update("0.1.6"), Channel::Stable), Ok(()));
        assert_eq!(ok(&service_update("0.1.6-nightly.3"), Channel::Nightly), Ok(()));
        // A release is for nightly installs too, a nightly never for stable ones.
        assert_eq!(ok(&service_update("0.1.6"), Channel::Nightly), Ok(()));
        assert!(ok(&service_update("0.1.6-nightly.3"), Channel::Stable).is_err());
        // Never the same version again, an older one, or something that isn't a version.
        for version in ["0.1.5", "0.1.4", "0.1.5-nightly.9", "latest", ""] {
            assert!(ok(&service_update(version), Channel::Nightly).is_err(), "{version}");
        }
    }

    #[test]
    fn the_service_needs_our_download_and_a_checksum() {
        let ok = |u: &Update| service_accepts_for(u, Channel::Stable, "0.1.5", SETUP);
        for url in [
            "https://example.com/Nectarlink-0.1.6-x64-setup.exe".to_owned(),
            "https://github.com/someone/nectarlink/releases/download/v0.1.6/Nectarlink-0.1.6-x64-setup.exe"
                .to_owned(),
            format!(
                "{RELEASE_DOWNLOADS}../../../someone/x/releases/download/v1/Nectarlink-0.1.6-x64-setup.exe"
            ),
        ] {
            let mut moved = service_update("0.1.6");
            moved.installer_url = url.clone();
            assert!(ok(&moved).is_err(), "{url}");
        }
        for name in ["setup.exe", "Nectarlink-0.1.6.msi", r"..\Nectarlink-0.1.6-x64-setup.exe"] {
            let mut renamed = service_update("0.1.6");
            renamed.installer_name = name.into();
            assert!(ok(&renamed).is_err(), "{name}");
        }
        let mut unchecked = service_update("0.1.6");
        unchecked.sha256 = String::new();
        assert!(ok(&unchecked).is_err(), "nothing to check it by");
        let mut short = service_update("0.1.6");
        short.sha256 = "abc".into();
        assert!(ok(&short).is_err());
        let mut odd = service_update("0.1.6");
        odd.sha256 = "g".repeat(64);
        assert!(ok(&odd).is_err());
    }

    #[test]
    fn the_shared_switch_reads_on_off_or_nothing() {
        assert_eq!(parse_service_auto("off"), Some(false));
        assert_eq!(parse_service_auto("on\r\n"), Some(true));
        for other in ["", "no", "0", "false", "offf"] {
            assert_eq!(parse_service_auto(other), None, "{other}");
        }
    }

    #[test]
    fn the_task_installs_only_when_no_account_turned_it_off() {
        let auto = |trusted, someone_off, legacy| MachineAuto { trusted, someone_off, legacy };
        assert!(auto(true, false, None).task_installs());
        assert!(auto(true, false, Some(true)).task_installs());
        // Any account's "off", or one from the shared file of earlier versions.
        assert!(!auto(true, true, None).task_installs());
        assert!(!auto(true, true, Some(true)).task_installs(), "another account's \"on\" doesn't lift it");
        assert!(!auto(true, false, Some(false)).task_installs());
        // A folder anyone could remove a marker from can't say nobody turned it off.
        assert!(!auto(false, false, None).task_installs());
        assert!(!auto(false, false, Some(true)).task_installs());
        assert_eq!(auto(true, true, None).refusal(), Some("automatic updates are off on this PC"));
        assert_ne!(auto(false, false, None).refusal(), auto(true, true, None).refusal());
    }

    #[test]
    fn files_in_the_shared_folder_are_read_only_a_little_way() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update-channel");
        assert_eq!(read_small_file(&file), None);
        std::fs::write(&file, "nightly").unwrap();
        assert_eq!(read_small_file(&file).as_deref(), Some("nightly"));
        assert_eq!(Channel::parse(&read_small_file(&file).unwrap()), Some(Channel::Nightly));
        // A long file isn't read at all.
        std::fs::write(&file, format!("nightly{}", " ".repeat(100_000))).unwrap();
        assert_eq!(read_small_file(&file), None);
        for other in ["beta", "Nightly", "stable\0", "../stable"] {
            std::fs::write(&file, other).unwrap();
            assert_eq!(Channel::parse(&read_small_file(&file).unwrap()), None, "{other}");
        }
        assert_eq!(read_small_file(dir.path()), None, "a folder isn't read");
    }

    /// SHA-256 of `hello`.
    const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    #[cfg(windows)]
    #[test]
    fn the_service_folder_is_under_the_windows_folder_and_never_the_users_temp() {
        let parents = service_parents(Path::new(r"C:\Windows"));
        assert_eq!(parents, [PathBuf::from(r"C:\Windows\SystemTemp"), PathBuf::from(r"C:\Windows\Temp")]);
        let windows = crate::platform::admin_folder::windows_dir().unwrap();
        let user_temp = std::env::temp_dir();
        for parent in service_parents(&windows) {
            assert!(parent.starts_with(&windows), "{}", parent.display());
            assert!(!parent.starts_with(&user_temp), "{}", parent.display());
        }
    }

    #[cfg(windows)]
    #[test]
    fn download_folders_someone_else_made_are_left_alone() {
        let parent = tempfile::tempdir().unwrap();
        let theirs = parent.path().join(format!("{SERVICE_DIR_PREFIX}0011223344556677"));
        std::fs::create_dir(&theirs).unwrap();
        std::fs::write(theirs.join("keep.txt"), "mine").unwrap();
        remove_old_service_dirs(parent.path());
        assert!(theirs.join("keep.txt").is_file());
    }

    #[test]
    fn download_folder_names_are_new_each_time() {
        let a = new_service_dir_name().unwrap();
        let b = new_service_dir_name().unwrap();
        assert!(a.starts_with(SERVICE_DIR_PREFIX) && a.len() == SERVICE_DIR_PREFIX.len() + 16, "{a}");
        assert_ne!(a, b);
    }

    #[test]
    fn only_a_file_with_the_releases_checksum_is_held_for_running() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Nectarlink-0.1.6-x64-setup.exe");
        std::fs::write(&path, "hello").unwrap();
        assert!(open_checked(&path, HELLO_SHA256).is_ok());
        assert_eq!(open_checked(&path, &"0".repeat(64)).unwrap_err(), "checksum mismatch");
        assert!(open_checked(dir.path(), HELLO_SHA256).is_err(), "a folder isn't an installer");
        assert!(open_checked(&dir.path().join("missing.exe"), HELLO_SHA256).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_held_installer_cannot_be_changed_renamed_or_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Nectarlink-0.1.6-x64-setup.exe");
        std::fs::write(&path, "hello").unwrap();
        let held = open_checked(&path, HELLO_SHA256).unwrap();
        assert!(std::fs::OpenOptions::new().write(true).open(&path).is_err());
        assert!(std::fs::rename(&path, dir.path().join("other.exe")).is_err());
        assert!(std::fs::remove_file(&path).is_err());
        // Reading, the way Windows opens a program to start it, still works.
        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
        drop(held);
        std::fs::write(&path, "changed").unwrap();
    }

    #[test]
    fn the_apps_download_is_copied_into_a_new_file_only() {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("staged.exe");
        std::fs::write(&staged, "hello").unwrap();
        let copy = dir.path().join("copy.exe");
        copy_installer(&staged, &copy, 5).unwrap();
        assert_eq!(std::fs::read(&copy).unwrap(), b"hello");
        // Something already there is neither used nor replaced.
        std::fs::write(&copy, "already here").unwrap();
        assert!(copy_installer(&staged, &copy, 5).is_err());
        assert_eq!(std::fs::read(&copy).unwrap(), b"already here");
        // A folder isn't copied.
        let other = dir.path().join("other.exe");
        assert!(copy_installer(dir.path(), &other, 0).is_err());
        assert!(!other.exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_apps_download_is_never_read_through_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.exe");
        std::fs::write(&real, "hello").unwrap();
        let link = dir.path().join("link.exe");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let copy = dir.path().join("copy.exe");
        assert!(copy_installer(&link, &copy, 5).is_err());
        assert!(!copy.exists());
        assert!(open_checked(&link, HELLO_SHA256).is_err());
        assert_eq!(read_small_file(&link), None);
    }

    #[cfg(unix)]
    #[test]
    fn temp_staging_parent_requires_private_owned_directory() {
        use std::os::unix::fs::PermissionsExt;
        let euid = current_euid();

        let fresh = tempfile::tempdir().unwrap();
        let created = ensure_private_temp_parent(fresh.path(), euid).unwrap();
        assert!(is_private_dir(&created, euid));

        // Group/world-accessible parent is rejected.
        let loose = tempfile::tempdir().unwrap();
        let loose_parent = loose.path().join(format!("nectarlink-{euid}"));
        std::fs::create_dir(&loose_parent).unwrap();
        std::fs::set_permissions(&loose_parent, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(ensure_private_temp_parent(loose.path(), euid).is_err());

        // Symlink parent is rejected even when pointing at a 0700 directory.
        let linked = tempfile::tempdir().unwrap();
        let target = linked.path().join("real");
        std::fs::create_dir(&target).unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700)).unwrap();
        let link = linked.path().join(format!("nectarlink-{euid}"));
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(ensure_private_temp_parent(linked.path(), euid).is_err());

        // Regular file in place of the directory is rejected.
        let file_base = tempfile::tempdir().unwrap();
        std::fs::write(file_base.path().join(format!("nectarlink-{euid}")), "x").unwrap();
        assert!(ensure_private_temp_parent(file_base.path(), euid).is_err());
    }

    #[test]
    fn the_installer_may_only_be_the_size_the_feed_gives() {
        const MB: u64 = 1024 * 1024;
        assert!(installer_size_fits(45 * MB, 45 * MB));
        assert!(!installer_size_fits(45 * MB + 1, 45 * MB));
        assert!(!installer_size_fits(45 * MB - 1, 45 * MB));
        // A feed without sizes: anything up to the most an installer may be.
        assert!(installer_size_fits(45 * MB, 0));
        assert!(installer_size_fits(MAX_INSTALLER, 0));
        assert!(!installer_size_fits(MAX_INSTALLER + 1, 0));
        // Never more than that, whatever the feed says.
        assert!(!installer_size_fits(MAX_INSTALLER + 1, MAX_INSTALLER + 1));
        assert_eq!(installer_limit(45 * MB), 45 * MB);
        assert_eq!(installer_limit(0), MAX_INSTALLER);
        assert_eq!(installer_limit(u64::MAX), MAX_INSTALLER);
    }

    #[test]
    fn a_download_of_the_wrong_size_is_not_copied() {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("staged.exe");
        std::fs::write(&staged, "hello, and then some").unwrap();
        let copy = dir.path().join("copy.exe");
        assert!(copy_installer(&staged, &copy, 5).is_err());
        assert!(!copy.exists(), "nothing is left behind");
        // Sparse: large on paper, nothing written.
        let sparse = dir.path().join("sparse.exe");
        std::fs::File::create(&sparse).unwrap().set_len(MAX_INSTALLER + 1).unwrap();
        assert!(copy_installer(&sparse, &copy, 0).is_err());
        assert!(!copy.exists());
    }

    #[test]
    fn the_feeds_size_reaches_the_update() {
        let mut found = feed9();
        found.files[0].size = 47_240_305;
        let update = feed_update_for(&found, "0.0.1", &["-x64-setup.exe"]).unwrap();
        assert_eq!(update.size, 47_240_305);
    }

    #[test]
    fn check_schedule_is_hourly_on_nightly_and_twelve_hours_on_stable() {
        assert_eq!(check_every_for(Channel::Nightly, false), Duration::from_secs(3600));
        assert_eq!(check_every_for(Channel::Stable, false), Duration::from_secs(12 * 3600));
        // Battery doubles the interval on either channel.
        assert_eq!(check_every_for(Channel::Nightly, true), Duration::from_secs(2 * 3600));
        assert_eq!(check_every_for(Channel::Stable, true), Duration::from_secs(24 * 3600));
        // Canary builds carry `+canary.<commit>` metadata on a nightly version and follow Nightly.
        assert_eq!(version::channel_of("0.1.7-nightly.3+canary.abc"), Channel::Nightly);
    }

    #[test]
    fn a_channel_switch_retires_in_flight_checks_and_downloads() {
        let nightly = service_update("0.1.7-nightly.8");
        let stable = service_update("0.1.7");
        assert!(!eligible(1, 2, Channel::Stable, &stable));
        assert!(!eligible(1, 3, Channel::Nightly, &nightly));
        for result in [Ok(None), Err("offline".into())] {
            let (fallback, _) = refresh_before_install(nightly.clone(), || result);
            assert!(!eligible(1, 1, Channel::Stable, &fallback));
            assert!(eligible(1, 1, Channel::Nightly, &fallback));
        }
        assert!(eligible(1, 1, Channel::Nightly, &stable));
    }

    #[test]
    fn install_recheck_takes_newer_build_and_falls_back_on_error() {
        let old = service_update("0.1.7-nightly.8");
        let newer = service_update("0.1.7-nightly.9");
        let (picked, refreshed) = refresh_before_install(old.clone(), || Ok(Some(newer.clone())));
        assert_eq!(picked, newer);
        assert!(refreshed);

        let (kept, refreshed) = refresh_before_install(old.clone(), || Err("offline".into()));
        assert_eq!(kept, old);
        assert!(!refreshed);

        let (kept_none, refreshed) = refresh_before_install(old.clone(), || Ok(None));
        assert_eq!(kept_none, old);
        assert!(!refreshed);
    }
}
