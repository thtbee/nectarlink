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
//! away. With them off, the app says so in a file beside the downloads and
//! the task installs nothing; "Update" then asks for an administrator, as
//! it does without the task (a copy installed before it existed).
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

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::{
    core_host,
    feed::{self, RELEASE_DOWNLOADS},
    state::Changes,
    version::{self, Channel},
    win::{autostart, http, toast},
};

const LATEST: &str = "https://api.github.com/repos/thtbee/nectarlink/releases/latest";
const FIRST_CHECK: Duration = Duration::from_secs(30);
/// How often a nightly install checks: nightlies are built at most every two
/// hours. A check is a conditional GET, a few hundred bytes when unchanged.
const NIGHTLY_EVERY: Duration = Duration::from_secs(2 * 3600);
const STABLE_EVERY: Duration = Duration::from_secs(12 * 3600);
/// A check asked for early (a phone heard of a new build, the channel
/// changed) waits at least this long after the last one.
const MIN_BETWEEN: Duration = Duration::from_secs(5 * 60);
const MAX_INSTALLER: u64 = 400 * 1024 * 1024;
/// The toast "device" for update notices.
pub const TOAST_GROUP: &str = "update";
pub const ACTION_UPDATE: &str = "update";

/// A newer build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    /// A nightly's name ("Amber Clover"), when its feed gave one.
    pub name: Option<String>,
    pub notes_url: String,
    installer_url: String,
    installer_name: String,
    /// Where the build's SHA-256 sums are, for a release found through
    /// GitHub's API; a feed lists the installer's own hash instead.
    sums_url: Option<String>,
    sha256: Option<String>,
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
    let changed = CHANNEL.lock().unwrap_or_else(|e| e.into_inner()).replace(channel) != Some(channel);
    write_service_channel(channel);
    if changed {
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

/// Where the app tells the update task whether updates install by
/// themselves on this PC.
#[cfg(windows)]
fn service_auto_file() -> PathBuf {
    staging_dir().with_file_name("update-auto")
}

/// Tells the update task whether it may install by itself, for every
/// account on this PC: the last choice anyone made.
#[cfg(windows)]
fn write_service_auto(on: bool) {
    let path = service_auto_file();
    if read_small_file(&path).and_then(|v| parse_service_auto(&v)) == Some(on) {
        return;
    }
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, if on { "on" } else { "off" }));
    if let Err(e) = written {
        tracing::warn!(error = %e, "the update task won't know whether updates install by themselves");
    }
}

#[cfg(not(windows))]
fn write_service_auto(_on: bool) {}

/// Whether the update task may install: `Some(false)` once someone turned
/// automatic updates off, `None` when nobody chose (on, as before).
#[cfg(windows)]
fn read_service_auto() -> Option<bool> {
    parse_service_auto(&read_small_file(&service_auto_file())?)
}

#[cfg(not(windows))]
fn read_service_auto() -> Option<bool> {
    None
}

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
    if !is_regular_file(path) {
        return None;
    }
    const MOST: u64 = 16;
    let mut text = String::new();
    std::fs::File::open(path).ok()?.take(MOST + 1).read_to_string(&mut text).ok()?;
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
    let every = match channel() {
        Channel::Nightly => NIGHTLY_EVERY,
        Channel::Stable => STABLE_EVERY,
    };
    if crate::win::on_battery() { every * 2 } else { every }
}

pub fn set_auto(on: bool) {
    AUTO.store(on, Ordering::Relaxed);
}

/// Whether a newer release installs by itself at a quiet moment.
pub fn set_auto_install(on: bool) {
    AUTO_INSTALL.store(on, Ordering::Relaxed);
}

/// Tells the update task whether updates install by themselves on this PC
/// (`on`: automatic checks and installs are both on). `chosen`: the user
/// just changed it. At startup only "off" is passed on, so that one
/// account's default never undoes what another account turned off.
pub fn set_machine_auto(on: bool, chosen: bool) {
    if chosen || !on {
        write_service_auto(on);
    }
}

/// Whether this copy updates itself (an installed one, not a build run
/// from its folder). Not on macOS yet: nothing there picks a Mac build or
/// installs one, so a check would always say it's up to date.
pub fn can_update() -> bool {
    cfg!(any(windows, target_os = "linux"))
        && std::env::current_exe().is_ok_and(|exe| autostart::is_installed(&exe))
}

/// Whether an update can also install by itself at a quiet moment, with no
/// one to answer a prompt: only on Windows, through the scheduled task the
/// installer sets up. Linux updates ask for the password each time.
pub fn can_install_unattended() -> bool {
    cfg!(windows) && can_update()
}

/// Checks soon after startup, then on the channel's schedule ([`check_every`])
/// or sooner when asked ([`check_soon`]), while automatic checks are on.
pub fn start() {
    if !can_update() {
        // No update checks here, but the daily count and a report that
        // couldn't be sent still go.
        let _ = std::thread::Builder::new().name("reports".into()).spawn(|| {
            std::thread::sleep(FIRST_CHECK);
            loop {
                crate::bridge::report::follow_up();
                std::thread::sleep(Duration::from_secs(6 * 3600));
            }
        });
        return;
    }
    let spawned = std::thread::Builder::new().name("updates".into()).spawn(|| {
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
                    && task_registered()
                {
                    tracing::info!("installing the update at a quiet moment");
                    let staged = available().map(|update| stage(&update, |_, _| {}));
                    if let Some(Err(e)) = staged {
                        tracing::info!(error = %e, "the automatic update couldn't be downloaded yet");
                    } else if let Err(e) = install_with_task(false) {
                        tracing::warn!(error = e, "the automatic update didn't start");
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
    let result = latest();
    CHECKING.store(false, Ordering::Release);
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
        key: update.version.clone(),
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
    });
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// The newest build for this install's channel, if it's newer than this one.
fn latest() -> Result<Option<Update>, String> {
    latest_for(channel(), env!("CARGO_PKG_VERSION"))
}

/// From the channel feeds: Stable reads the stable feed, Nightly both (a
/// release newer than the last nightly is for nightly installs too). Until
/// a feed is published, from GitHub's latest release, as before feeds.
fn latest_for(channel: Channel, current: &str) -> Result<Option<Update>, String> {
    let feeds: &[Channel] = match channel {
        Channel::Stable => &[Channel::Stable],
        Channel::Nightly => &[Channel::Stable, Channel::Nightly],
    };
    let mut published = false;
    let mut newest: Option<Update> = None;
    let mut failed = None;
    for &feed_channel in feeds {
        match feed::fetch(feed_channel) {
            Ok(Some(found)) => {
                published = true;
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
    if published {
        return Ok(newest);
    }
    if let Some(e) = failed {
        return Err(e);
    }
    let body = match http::get(LATEST, 1024 * 1024) {
        Ok(body) => body,
        // GitHub answers 404 until the first release is published: nothing newer.
        Err(e) if e == "HTTP 404" => return Ok(None),
        Err(e) => return Err(e),
    };
    let release: Release = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    Ok(newer_release(release, current))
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
    if !is_newer(&found.version, current) {
        return None;
    }
    let file = install_suffixes()
        .iter()
        .find_map(|suffix| found.files.iter().find(|f| is_installer_name(&f.name, suffix)))?;
    Some(Update {
        version: found.version.clone(),
        name: found.name.clone(),
        notes_url: notes_url(&found.notes),
        installer_url: file.url.clone(),
        installer_name: file.name.clone(),
        sums_url: None,
        sha256: Some(file.sha256.clone()),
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
    linux_suffixes(detect_linux_install_kind())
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

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinuxInstallKind {
    AppImage,
    Deb,
    Rpm,
    Tarball,
}

#[cfg(target_os = "linux")]
fn detect_linux_install_kind() -> LinuxInstallKind {
    if std::env::var_os("APPIMAGE").is_some() {
        return LinuxInstallKind::AppImage;
    }
    if let Ok(exe) = std::env::current_exe() {
        let resolved = std::fs::canonicalize(&exe).unwrap_or(exe);
        if resolved.starts_with("/opt/nectarlink")
            || resolved.parent().and_then(|p| p.file_name()).is_some_and(|n| n == "nectarlink-app")
        {
            return LinuxInstallKind::Tarball;
        }
    }
    if Path::new("/var/lib/dpkg/info/nectarlink.list").is_file() {
        return LinuxInstallKind::Deb;
    }
    if rpm_installed() {
        return LinuxInstallKind::Rpm;
    }
    // No package owns this copy: it came from the tarball, wherever it was unpacked.
    LinuxInstallKind::Tarball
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

/// The release as an update, if it's a newer published one with an
/// installer for this architecture and its sums.
#[cfg(windows)]
fn newer_release(release: Release, current: &str) -> Option<Update> {
    newer_release_for(release, current, INSTALLER_SUFFIX)
}

#[cfg(target_os = "linux")]
fn newer_release(release: Release, current: &str) -> Option<Update> {
    newer_release_linux_kind(release, current, detect_linux_install_kind())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn newer_release(_release: Release, _current: &str) -> Option<Update> {
    None
}

#[cfg(target_os = "linux")]
#[cfg_attr(not(test), allow(dead_code))]
fn newer_release_linux(release: Release, current: &str, is_appimage: bool) -> Option<Update> {
    let kind = if is_appimage { LinuxInstallKind::AppImage } else { LinuxInstallKind::Deb };
    newer_release_linux_kind(release, current, kind)
}

#[cfg(target_os = "linux")]
fn linux_suffixes(kind: LinuxInstallKind) -> &'static [&'static str] {
    match kind {
        LinuxInstallKind::AppImage => APPIMAGE_SUFFIXES,
        LinuxInstallKind::Deb => DEB_SUFFIXES,
        LinuxInstallKind::Rpm => RPM_SUFFIXES,
        LinuxInstallKind::Tarball => TARBALL_SUFFIXES,
    }
}

#[cfg(target_os = "linux")]
fn newer_release_linux_kind(release: Release, current: &str, kind: LinuxInstallKind) -> Option<Update> {
    linux_suffixes(kind).iter().find_map(|suffix| newer_release_for(release.clone(), current, suffix))
}

#[cfg_attr(not(any(windows, target_os = "linux", test)), allow(dead_code))]
fn newer_release_for(release: Release, current: &str, suffix: &str) -> Option<Update> {
    if release.draft || release.prerelease {
        return None;
    }
    let version = release.tag_name.trim_start_matches('v').to_owned();
    if !is_newer(&version, current) {
        return None;
    }
    let installer = release.assets.iter().find(|a| {
        is_installer_name(&a.name, suffix) && a.browser_download_url.starts_with(RELEASE_DOWNLOADS)
    })?;
    let sums = release
        .assets
        .iter()
        .find(|a| a.name == "SHA256SUMS.txt" && a.browser_download_url.starts_with(RELEASE_DOWNLOADS))?;
    Some(Update {
        version,
        name: None,
        notes_url: notes_url(&release.html_url),
        installer_url: installer.browser_download_url.clone(),
        installer_name: installer.name.clone(),
        sums_url: Some(sums.browser_download_url.clone()),
        sha256: None,
    })
}

pub(crate) use crate::version::is_newer;

/// The SHA-256 a sums file lists for `name` (`<hex>  <name>` lines).
fn listed_hash(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && hash.len() == 64).then(|| hash.to_ascii_lowercase())
    })
}

/// Nobody has used the PC for a while, and nothing is going on that an update
/// would cut off: mirroring, an app window, a transfer, a call, screen sharing
/// or the webcam.
fn quiet() -> bool {
    if crate::win::input::is_user_active_within_ms(QUIET_FOR.as_millis() as u32) {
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
    std::process::Command::new("schtasks.exe")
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

/// Installs the update found: downloads it (reporting `progress(done,
/// total)`), then installs with [`TASK`] when it's there (no prompt),
/// otherwise by running the installer, which asks for administrator rights.
/// Blocking. Returns what went wrong, in words for the user. On success the
/// app is about to quit for the installer.
pub fn install(progress: impl FnMut(u64, u64)) -> Result<(), String> {
    let update = available().ok_or_else(|| tr!("Updater", "There's no update to install."))?;
    let staged = stage(&update, progress).map_err(|e| {
        tracing::warn!(error = %e, "update download failed");
        e.for_user()
    })?;
    // With automatic updates off on this PC the task installs nothing, so
    // the installer asks for an administrator instead.
    if task_registered() && read_service_auto() != Some(false) {
        match install_with_task(true) {
            Ok(()) => return Ok(()),
            Err(e) => {
                tracing::warn!(error = e, "the update task didn't start; asking for permission instead")
            }
        }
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
fn staging_dir() -> PathBuf {
    if let Some(base) = dirs::cache_dir().filter(|p| p.is_absolute()) {
        base.join("nectarlink").join("updates")
    } else {
        let uid = current_euid();
        std::env::temp_dir().join(format!("nectarlink-{uid}")).join("updates")
    }
}

/// The build's SHA-256 for its installer: from its feed, or its release's sums.
fn expected_hash(update: &Update) -> Result<String, StageError> {
    if let Some(hash) = &update.sha256 {
        return Ok(hash.clone());
    }
    let sums_url = update.sums_url.as_deref().ok_or(StageError::Damaged)?;
    let sums = http::get_retrying(sums_url, 64 * 1024).map_err(StageError::Network)?;
    listed_hash(&String::from_utf8_lossy(&sums), &update.installer_name).ok_or(StageError::Damaged)
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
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
    let expected = expected_hash(update)?;
    let dir = staging_dir();
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .map_err(|e| StageError::Disk(e.to_string()))?;
        let meta = std::fs::symlink_metadata(&dir).map_err(|e| StageError::Disk(e.to_string()))?;
        let euid = current_euid();
        if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != euid {
            return Err(StageError::Disk("untrusted staging directory".into()));
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::fs::create_dir_all(&dir).map_err(|e| StageError::Disk(e.to_string()))?;
    }
    // On Windows the folder is shared by every user of the PC, who may each
    // change it: one replaced by a link to another user's folder isn't used,
    // and only our own installers are ever cleared from it.
    if is_link(&dir) || dir.parent().is_some_and(is_link) {
        return Err(StageError::Disk("untrusted staging directory".into()));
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
fn install_with_task(shown: bool) -> Result<(), String> {
    let update = available().ok_or("no update")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    spawn_relauncher(&exe, env!("CARGO_PKG_VERSION"), shown)?;
    let mut cmd = std::process::Command::new("schtasks.exe");
    cmd.args(["/Run", "/TN", TASK]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let started = cmd.status().map_err(|e| e.to_string())?;
    if !started.success() {
        return Err(format!("schtasks /Run: {started}"));
    }
    tracing::info!(version = update.version, "updating; quitting for the installer");
    crate::bridge::app::request_quit();
    Ok(())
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
    if !version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')) {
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
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-EncodedCommand"])
        .arg(data_encoding::BASE64.encode(&encoded))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[cfg(not(windows))]
fn spawn_relauncher(exe: &Path, version: &str, shown: bool) -> Result<(), String> {
    let exe =
        exe.to_str().filter(|e| !e.contains('\'') && !e.contains('\n')).ok_or("unusual install path")?;
    if !version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')) {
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
    if read_service_auto() == Some(false) {
        log("automatic updates are off on this PC");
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
            return ExitCode::FAILURE;
        }
    };
    if let Err(why) = service_accepts(&update, channel(), env!("CARGO_PKG_VERSION")) {
        log(&format!("{} not installed: {why}", update.version));
        return ExitCode::FAILURE;
    }
    let dir = match service_dir() {
        Ok(dir) => dir,
        Err(e) => {
            log(&format!("no folder for the download: {e}"));
            return ExitCode::FAILURE;
        }
    };
    let path = match download_verified(&update, &dir) {
        Ok(path) => path,
        Err(e) => {
            log(&format!("{} not installed: {e}", update.version));
            return ExitCode::FAILURE;
        }
    };
    // Not waited for: the installer replaces this program, which must not be running.
    #[cfg(windows)]
    let spawned = {
        let mut cmd = std::process::Command::new(&path);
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
                .arg(&path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        } else if name.ends_with(".rpm") {
            std::process::Command::new("sh")
                .args(["-c", RPM_INSTALL_COMMAND, "sh"])
                .arg(&path)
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
                .arg(&path)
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
    match spawned {
        Ok(_) => {
            log(&format!("installing {}", update.version));
            ExitCode::SUCCESS
        }
        Err(e) => {
            log(&format!("couldn't start the installer: {e}"));
            ExitCode::FAILURE
        }
    }
}

/// What the update service installs, checked again however the update was
/// found: a build strictly newer than `current`, a release when `channel` is
/// Stable, an installer for this kind of install from this repository's
/// releases, and a SHA-256 to check it by (or the release's sums file).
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
    let checked = match update.sha256.as_deref() {
        Some(hash) => hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()),
        None => update.sums_url.as_deref().is_some_and(official),
    };
    if !checked {
        return Err("no checksum to check it by");
    }
    Ok(())
}

/// Seconds since 1970, for the log (no calendar needed).
fn unix_seconds_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("[{secs}]")
}

/// A new, empty folder for the download that only SYSTEM and administrators
/// can change: Windows' `SystemTemp` (older Windows: the SYSTEM account's
/// temp folder, whose new subfolders users can't write to). Earlier ones are
/// removed first (in `SystemTemp` only, where nobody else can create them).
/// Removes the folders earlier runs downloaded into. Links are left alone;
/// only SYSTEM (or root) can create entries where these live.
fn remove_old_service_dirs(parent: &Path) {
    let Ok(entries) = std::fs::read_dir(parent) else { return };
    for entry in entries.flatten() {
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink());
        if is_dir && entry.file_name().to_string_lossy().starts_with("nectarlink-update-") {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(windows)]
fn service_dir() -> std::io::Result<PathBuf> {
    let windows =
        std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let system_temp = windows.join("SystemTemp");
    // Older Windows: the SYSTEM account's temp folder, whose subfolders users
    // can't change either.
    let parent = if system_temp.is_dir() { system_temp } else { std::env::temp_dir() };
    remove_old_service_dirs(&parent);
    let mut random = [0u8; 8];
    if !crate::win::secure_random(&mut random) {
        return Err(std::io::Error::other("no secure random source"));
    }
    let name = format!("nectarlink-update-{}", random.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let dir = parent.join(name);
    std::fs::create_dir(&dir)?;
    Ok(dir)
}

#[cfg(not(windows))]
fn service_dir() -> std::io::Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let parent = PathBuf::from("/var/cache");
    remove_old_service_dirs(&parent);
    let mut random = [0u8; 8];
    if !crate::win::secure_random(&mut random) {
        return Err(std::io::Error::other("no secure random source"));
    }
    let name = format!("nectarlink-update-{}", random.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let dir = parent.join(name);
    std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
    Ok(dir)
}

/// The installer in `dir` (only SYSTEM can write there), checked against
/// the release's sums: copied from the app's download when that matches,
/// downloaded otherwise. Errors are for the log.
fn download_verified(update: &Update, dir: &Path) -> Result<PathBuf, String> {
    let expected = expected_hash(update).map_err(|e| e.to_string())?;
    let path = dir.join(&update.installer_name);
    // Copied first and checked after, so what's checked is what runs.
    let staged = staging_dir().join(&update.installer_name);
    if is_regular_file(&staged) && std::fs::copy(&staged, &path).is_ok() {
        if sha256_file(&path).is_ok_and(|h| h == expected) {
            return Ok(path);
        }
        let _ = std::fs::remove_file(&path);
    }
    http::download(&update.installer_url, &path, MAX_INSTALLER, |_, _| {})?;
    if sha256_file(&path).map_err(|e| e.to_string())? != expected {
        let _ = std::fs::remove_file(&path);
        return Err("checksum mismatch".into());
    }
    Ok(path)
}

/// The installer with Windows' administrator prompt (no update task). The
/// prompt is for this program ([`run_elevated`]), not the download: a file
/// in a folder this account can change could be swapped between being
/// checked and being run, so it's checked and run only once elevated, from
/// a copy only administrators can change. The download staged here is
/// reused when it matches.
#[cfg(windows)]
fn install_with_prompt(_update: &Update, _staged: &Path) -> Result<(), String> {
    let failed = |e: String| {
        tracing::warn!(error = e, "update failed");
        tr!("Updater", "The update couldn't be started. Try again.")
    };
    let exe = std::env::current_exe().map_err(|e| failed(e.to_string()))?;
    // The installer closes this copy itself, then opens the new version.
    match crate::win::elevated::start(&exe, &format!("{ELEVATED_ARG} {}", channel().as_str())) {
        Ok(_) => Ok(()),
        Err(crate::win::elevated::Error::Declined) => {
            Err(failed("the administrator prompt was declined".into()))
        }
        Err(crate::win::elevated::Error::Other(e)) => Err(failed(e)),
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
elif command -v zypper >/dev/null 2>&1; then zypper --non-interactive --no-gpg-checks install -- \"$1\"; \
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
elif command -v zypper >/dev/null 2>&1; then zypper --non-interactive --no-gpg-checks install -- \"$1\"; \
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
    let expected = expected_hash(update).map_err(|e| e.for_user())?;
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
        let code = crate::win::elevated::run_elevated(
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
        let code = crate::win::elevated::run_elevated(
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
        let exe = std::env::current_exe().ok();
        let resolved_exe = exe.as_ref().map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()));
        let needs_root =
            resolved_exe.as_ref().is_some_and(|p| p.starts_with("/opt/") || p.starts_with("/usr/"));

        if needs_root {
            let staged_str = staged.to_string_lossy();
            let code = crate::win::elevated::run_elevated(
                Path::new("sh"),
                &["-e", "-c", PRIVILEGED_TAR_INSTALL_SCRIPT, "sh", &staged_str, &expected],
            )
            .map_err(failed)?;
            if code != 0 {
                return Err(failed(format!("privileged .tar.gz install exited with status {code}")));
            }
        } else {
            let extract_dir = staging_dir().join(format!("extract-{}", std::process::id()));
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

    if crate::win::shell::open_url(&update.notes_url).is_err() {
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
        });
    });
}

impl Clone for Asset {
    fn clone(&self) -> Self {
        Self { name: self.name.clone(), browser_download_url: self.browser_download_url.clone() }
    }
}
impl Clone for Release {
    fn clone(&self) -> Self {
        Self {
            tag_name: self.tag_name.clone(),
            html_url: self.html_url.clone(),
            draft: self.draft,
            prerelease: self.prerelease,
            assets: self.assets.clone(),
        }
    }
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

    fn release(tag: &str) -> Release {
        Release {
            tag_name: tag.into(),
            html_url: "https://github.com/thtbee/nectarlink/releases/tag/v9".into(),
            draft: false,
            prerelease: false,
            assets: vec![
                Asset {
                    name: "Nectarlink-9.0.0-x64-setup.exe".into(),
                    browser_download_url: "https://github.com/thtbee/nectarlink/releases/download/v9/setup"
                        .into(),
                },
                Asset {
                    name: "Nectarlink-9.0.0-arm64-setup.exe".into(),
                    browser_download_url:
                        "https://github.com/thtbee/nectarlink/releases/download/v9/setup-arm64".into(),
                },
                Asset {
                    name: "Nectarlink-9.0.0-x86_64.AppImage".into(),
                    browser_download_url:
                        "https://github.com/thtbee/nectarlink/releases/download/v9/appimage-x64".into(),
                },
                Asset {
                    name: "nectarlink_9.0.0_amd64.deb".into(),
                    browser_download_url:
                        "https://github.com/thtbee/nectarlink/releases/download/v9/deb-amd64".into(),
                },
                Asset {
                    name: "nectarlink-9.0.0-1.x86_64.rpm".into(),
                    browser_download_url:
                        "https://github.com/thtbee/nectarlink/releases/download/v9/rpm-x86_64".into(),
                },
                Asset {
                    name: "Nectarlink-9.0.0-aarch64.AppImage".into(),
                    browser_download_url:
                        "https://github.com/thtbee/nectarlink/releases/download/v9/appimage-arm64".into(),
                },
                Asset {
                    name: "nectarlink_9.0.0_arm64.deb".into(),
                    browser_download_url:
                        "https://github.com/thtbee/nectarlink/releases/download/v9/deb-arm64".into(),
                },
                Asset {
                    name: "nectarlink-9.0.0-1.aarch64.rpm".into(),
                    browser_download_url:
                        "https://github.com/thtbee/nectarlink/releases/download/v9/rpm-aarch64".into(),
                },
                Asset {
                    name: "Nectarlink-9.0.0-linux-x86_64.tar.gz".into(),
                    browser_download_url:
                        "https://github.com/thtbee/nectarlink/releases/download/v9/tarball-x64".into(),
                },
                Asset {
                    name: "Nectarlink-9.0.0-linux-aarch64.tar.gz".into(),
                    browser_download_url:
                        "https://github.com/thtbee/nectarlink/releases/download/v9/tarball-arm64".into(),
                },
                Asset {
                    name: "SHA256SUMS.txt".into(),
                    browser_download_url: "https://github.com/thtbee/nectarlink/releases/download/v9/sums"
                        .into(),
                },
            ],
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
    fn the_relauncher_refuses_paths_and_versions_that_could_break_its_quotes() {
        let odd = Path::new(r"C:\Program Files\it's\nectarlink-desktop.exe");
        assert!(spawn_relauncher(odd, "0.2.0", false).is_err());
        let fine = Path::new(r"C:\Program Files\Nectarlink\nectarlink-desktop.exe");
        assert!(spawn_relauncher(fine, "0.2.0'; Remove-Item x; '", false).is_err());
    }

    #[test]
    fn installer_names_that_are_not_plain_file_names_are_refused() {
        for name in [r"..\..\evil-x64-setup.exe", "Nectarlink-9/../x-x64-setup.exe", "evil-x64-setup.exe"] {
            let mut r = release("v9.0.0");
            r.assets[0].name = name.into();
            assert!(newer_release_for(r, "0.0.1", "-x64-setup.exe").is_none(), "{name}");
        }
    }

    #[test]
    fn releases_become_updates_when_newer_and_complete() {
        let x64 = newer_release_for(release("v9.0.0"), "0.0.1", "-x64-setup.exe").unwrap();
        assert_eq!(
            (x64.version.as_str(), x64.installer_url.as_str()),
            ("9.0.0", "https://github.com/thtbee/nectarlink/releases/download/v9/setup")
        );
        let arm64 = newer_release_for(release("v9.0.0"), "0.0.1", "-arm64-setup.exe").unwrap();
        assert_eq!(
            (arm64.installer_name.as_str(), arm64.installer_url.as_str()),
            (
                "Nectarlink-9.0.0-arm64-setup.exe",
                "https://github.com/thtbee/nectarlink/releases/download/v9/setup-arm64"
            )
        );
        assert!(newer_release(release("v0.0.1"), "0.0.1").is_none());
        let mut draft = release("v9.0.0");
        draft.prerelease = true;
        assert!(newer_release(draft, "0.0.1").is_none());
        let mut no_sums = release("v9.0.0");
        no_sums.assets.pop();
        assert!(newer_release(no_sums, "0.0.1").is_none());
        // Files anywhere but our own releases are never downloaded.
        for elsewhere in
            ["https://example.com/setup", "https://github.com/someone/nectarlink/releases/download/v9/setup"]
        {
            let mut moved = release("v9.0.0");
            moved.assets[0].browser_download_url = elsewhere.into();
            assert!(newer_release_for(moved, "0.0.1", "-x64-setup.exe").is_none(), "{elsewhere}");
            let mut moved_sums = release("v9.0.0");
            moved_sums.assets.last_mut().unwrap().browser_download_url = elsewhere.into();
            assert!(newer_release_for(moved_sums, "0.0.1", "-x64-setup.exe").is_none(), "{elsewhere}");
        }
    }

    #[test]
    fn matches_linux_appimage_and_deb_assets() {
        let appimage = newer_release_for(release("v9.0.0"), "0.0.1", "-x86_64.AppImage").unwrap();
        assert_eq!(
            (appimage.installer_name.as_str(), appimage.installer_url.as_str()),
            (
                "Nectarlink-9.0.0-x86_64.AppImage",
                "https://github.com/thtbee/nectarlink/releases/download/v9/appimage-x64"
            )
        );
        let deb = newer_release_for(release("v9.0.0"), "0.0.1", "_amd64.deb").unwrap();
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
            let picked_appimage = newer_release_linux(release("v9.0.0"), "0.0.1", true).unwrap();
            assert_eq!(picked_appimage.installer_name, appimage_name);
            let picked_deb = newer_release_linux(release("v9.0.0"), "0.0.1", false).unwrap();
            assert_eq!(picked_deb.installer_name, deb_name);
            assert!(PRIVILEGED_DEB_INSTALL_SCRIPT.contains("install -d -m 0700 -o 0 -g 0"));
            assert!(PRIVILEGED_DEB_INSTALL_SCRIPT.contains("sha256sum -c --status -"));
            assert!(PRIVILEGED_DEB_INSTALL_SCRIPT.contains("dpkg -i -- \"$dst\""));
            let rpm = newer_release_linux_kind(release("v9.0.0"), "0.0.1", LinuxInstallKind::Rpm).unwrap();
            assert_eq!(rpm.installer_name, rpm_name);
            let tarball =
                newer_release_linux_kind(release("v9.0.0"), "0.0.1", LinuxInstallKind::Tarball).unwrap();
            assert_eq!(tarball.installer_name, tarball_name);
            assert!(PRIVILEGED_RPM_INSTALL_SCRIPT.contains("sha256sum -c --status -"));
            assert!(PRIVILEGED_RPM_INSTALL_SCRIPT.contains("dnf install -y --nogpgcheck -- \"$1\""));
            // An RPM install never falls back to a tarball, a second copy in /opt.
            let mut no_rpm = release("v9.0.0");
            no_rpm.assets.retain(|a| !a.name.ends_with(".rpm"));
            assert!(newer_release_linux_kind(no_rpm, "0.0.1", LinuxInstallKind::Rpm).is_none());
            // Nor does an AppImage take a .deb: it would stay as old as it was.
            let mut no_appimage = release("v9.0.0");
            no_appimage.assets.retain(|a| !a.name.ends_with(".AppImage"));
            assert!(newer_release_linux_kind(no_appimage, "0.0.1", LinuxInstallKind::AppImage).is_none());
        }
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
    fn finds_the_installer_hash() {
        let hash = "a".repeat(64);
        let sums = format!("{hash}  Nectarlink-9.0.0-x64-setup.exe\n{}  other.txt\n", "b".repeat(64));
        assert_eq!(listed_hash(&sums, "Nectarlink-9.0.0-x64-setup.exe"), Some(hash));
        assert_eq!(listed_hash(&sums, "missing.exe"), None);
        assert_eq!(listed_hash(&format!("{}  *x.exe", "C".repeat(64)), "x.exe"), Some("c".repeat(64)));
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
            sums_url: None,
            sha256: Some("a".repeat(64)),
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
        unchecked.sha256 = None;
        assert!(ok(&unchecked).is_err(), "nothing to check it by");
        unchecked.sums_url = Some("https://example.com/SHA256SUMS.txt".into());
        assert!(ok(&unchecked).is_err(), "sums from elsewhere");
        unchecked.sums_url = Some(format!("{RELEASE_DOWNLOADS}v0.1.6/SHA256SUMS.txt"));
        assert_eq!(ok(&unchecked), Ok(()), "the release's own sums");
        let mut short = service_update("0.1.6");
        short.sha256 = Some("abc".into());
        assert!(ok(&short).is_err());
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
}
