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

/// Whether this copy is installed only for this account: it updates with the account's own rights,
/// and some of what needs an administrator isn't there (`nectarlink_update::win::scope`).
pub fn only_me() -> bool {
    #[cfg(windows)]
    {
        crate::platform::scope::only_me()
    }
    #[cfg(not(windows))]
    {
        false
    }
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
