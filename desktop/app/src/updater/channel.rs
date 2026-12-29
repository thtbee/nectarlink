// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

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
pub(super) fn read_service_channel() -> Option<Channel> {
    Channel::parse(&read_small_file(&service_channel_file())?)
}

/// The file where versions before per-account choices kept whether updates
/// install by themselves: `on` or `off`, the last choice anyone made. Its
/// `off` still counts; no app writes it any more, and a choice clears it. Setup
/// may, to keep 0.1.7 from trying again and again (`nectarlink.nsi`, `HoldAutoUpdates`).
#[cfg(windows)]
fn legacy_auto_file() -> PathBuf {
    staging_dir().with_file_name("update-auto")
}

/// Whether updates may install by themselves on this PC, as the update task
/// finds it. The app reads it the same way, and asks for an administrator
/// when the task wouldn't install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct MachineAuto {
    /// The place for each account's "off" is there, and set up so that
    /// only that account or an administrator can lift it.
    pub(super) trusted: bool,
    /// Some account turned automatic installs off.
    pub(super) someone_off: bool,
    /// The shared file from earlier versions: `Some(false)` is an "off" from then.
    pub(super) legacy: Option<bool>,
}

impl MachineAuto {
    /// Why the task installs nothing, for its log; `None` when it may install.
    /// Without a trusted place for them, an account's "off" could have been
    /// lifted by another account, so nothing installs by itself.
    pub(super) fn refusal(self) -> Option<&'static str> {
        if !self.trusted {
            Some("the place for each account's choice isn't set up; updates wait for an administrator")
        } else if self.someone_off || self.legacy == Some(false) {
            Some("automatic updates are off on this PC")
        } else {
            None
        }
    }

    pub(super) fn task_installs(self) -> bool {
        self.refusal().is_none()
    }
}

#[cfg(windows)]
pub(super) fn machine_auto() -> MachineAuto {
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
pub(super) fn machine_auto() -> MachineAuto {
    MachineAuto { trusted: true, someone_off: false, legacy: None }
}

/// Whether the update task would install now.
pub(super) fn task_may_install() -> bool {
    machine_auto().task_installs()
}

/// Whether updates don't install by themselves because another account on
/// this PC turned that off.
pub fn off_for_another_account() -> bool {
    #[cfg(windows)]
    {
        crate::platform::update_off::another_account_off()
    }
    #[cfg(not(windows))]
    {
        false
    }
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
pub(super) fn parse_service_auto(value: &str) -> Option<bool> {
    match value.trim() {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// A short regular file's text: never through a link, and never more than a
/// few bytes, since any user may write in the shared folder.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(super) fn read_small_file(path: &Path) -> Option<String> {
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

pub(super) fn is_regular_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|meta| !meta.file_type().is_symlink() && meta.file_type().is_file())
}

#[cfg(not(windows))]
pub(super) fn read_service_channel() -> Option<Channel> {
    None
}

/// Whether to look for updates by itself. Turned on again, it looks soon.
pub fn set_auto(on: bool) {
    if !AUTO.swap(on, Ordering::Relaxed) && on {
        check_soon();
    }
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
