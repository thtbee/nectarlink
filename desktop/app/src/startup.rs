// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! "Start with Windows": an installed copy starts with Windows unless the
//! user turns it off; a build run from its folder only when turned on. Only
//! the instance with the usual data folder manages this (a test instance
//! with its own leaves it alone).

use std::sync::atomic::{AtomicBool, Ordering};

use crate::platform::autostart;

static MANAGED: AtomicBool = AtomicBool::new(false);

/// On Linux, whether the app starts at login while the user hasn't used the
/// switch, as `start` found it. It depends on the session, and finding out
/// may ask systemd, which `start` does before the window opens.
#[cfg(target_os = "linux")]
static LINUX_DEFAULT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// On Linux, whether the desktop's own startup settings turned it off since
/// the switch was used, as `start` found it: the later choice counts.
#[cfg(target_os = "linux")]
static TURNED_OFF_THERE: AtomicBool = AtomicBool::new(false);

/// Whether the app starts with Windows, given what the user chose (if
/// anything) and what they turned off in Windows itself.
pub fn effective(choice: Option<bool>) -> bool {
    wanted(choice) && !blocked()
}

/// Whether Windows skips the app at sign-in because it was turned off there.
pub fn blocked() -> bool {
    #[cfg(windows)]
    {
        MANAGED.load(Ordering::Relaxed) && autostart::turned_off_in_windows()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn wanted(choice: Option<bool>) -> bool {
    #[cfg(target_os = "linux")]
    if TURNED_OFF_THERE.load(Ordering::Relaxed) {
        return false;
    }
    #[cfg(target_os = "linux")]
    if choice.is_none()
        && let Some(&on) = LINUX_DEFAULT.get()
    {
        return on;
    }
    choice.unwrap_or_else(|| std::env::current_exe().is_ok_and(|exe| autostart::is_installed(&exe)))
}

/// Brings the `Run` entry in line with the setting, from now on.
pub fn start(choice: Option<bool>) {
    MANAGED.store(true, Ordering::Relaxed);
    // With no choice made, Linux starts the app at login only in a way that
    // changes nothing of the user's (see `autostart::set_default`).
    #[cfg(target_os = "linux")]
    if choice.is_none() {
        let on = std::env::current_exe().and_then(|exe| autostart::set_default(&exe));
        let _ = LINUX_DEFAULT.set(on.as_ref().is_ok_and(|on| *on));
        if let Err(e) = on {
            tracing::warn!(error = %e, "can't change starting at login");
        }
        return;
    }
    #[cfg(target_os = "linux")]
    if choice == Some(true) && autostart::turned_off_by_desktop() {
        tracing::info!("starting at login was turned off in the desktop's settings; leaving it off");
        TURNED_OFF_THERE.store(true, Ordering::Relaxed);
        return;
    }
    if let Err(e) = write(wanted(choice)) {
        tracing::warn!(error = %e, "can't change starting with Windows");
    }
}

/// The user turned starting with Windows on or off. A registry or file
/// write: keep it off the GUI thread. An error says why it couldn't.
pub fn apply(on: bool) -> Result<(), String> {
    write(on)?;
    #[cfg(windows)]
    if on && blocked() {
        autostart::allow_in_windows().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Starts this copy with Windows, or stops doing so.
fn write(on: bool) -> Result<(), String> {
    if !MANAGED.load(Ordering::Relaxed) {
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    TURNED_OFF_THERE.store(false, Ordering::Relaxed);
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    autostart::set(on, &exe).map_err(|e| e.to_string())
}

/// What Settings says when [`apply`] failed with `error`.
pub fn why_not(error: &str) -> String {
    #[cfg(target_os = "macos")]
    if error == autostart::NOT_INSTALLED {
        return crate::i18n::tr!("Prefs", "Move NectarLink to the Applications folder first.");
    }
    let _ = error;
    crate::i18n::tr!("Prefs", "Couldn't change this. Your system didn't allow it.")
}

/// Removes the entry (when uninstalling).
pub fn remove() {
    if let Ok(exe) = std::env::current_exe()
        && let Err(e) = autostart::set(false, &exe)
    {
        tracing::warn!(error = %e, "can't stop starting with Windows");
    }
}
