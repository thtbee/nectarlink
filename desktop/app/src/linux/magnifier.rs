// SPDX-License-Identifier: GPL-3.0-or-later
//! The screen magnifier on Linux (`crate::magnifier`), where the desktop has
//! one NectarLink can drive:
//!
//! - **GNOME:** its magnifier (Accessibility › Zoom), by setting
//!   `org.gnome.desktop.a11y.magnifier mag-factor` and turning
//!   `screen-magnifier-enabled` on or off. It follows the pointer as the
//!   user set it (proportionally, by default).
//! - **KDE Plasma:** KWin's Zoom effect, through its own Zoom in, Zoom out
//!   and Actual size shortcuts (`org.kde.kglobalaccel`). Only while the
//!   effect is on (it is by default); otherwise the phone hears it's not
//!   available.
//!
//! Other desktops don't offer it.

use std::{
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

use nectarlink_core::{MAGNIFIER_UNAVAILABLE, MagnifyAction};

use crate::magnifier::next_level;

/// A desktop whose magnifier NectarLink drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Desktop {
    Gnome,
    Kde,
}

/// The desktop from `XDG_CURRENT_DESKTOP` (`ubuntu:GNOME`, `KDE`...).
fn desktop_from(current: &str) -> Option<Desktop> {
    let current = current.to_ascii_lowercase();
    let parts: Vec<&str> = current.split(':').map(str::trim).collect();
    if parts.contains(&"kde") {
        Some(Desktop::Kde)
    } else if parts.contains(&"gnome") || parts.contains(&"gnome-classic") {
        Some(Desktop::Gnome)
    } else {
        None
    }
}

fn desktop() -> Option<Desktop> {
    desktop_from(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
}

pub fn is_available() -> bool {
    desktop().is_some()
}

/// Whether a step from here left the screen zoomed, to put back on quitting.
static ZOOMED: AtomicBool = AtomicBool::new(false);

pub fn apply(action: MagnifyAction) -> Result<(), String> {
    let done = match desktop() {
        Some(Desktop::Gnome) => gnome(action),
        Some(Desktop::Kde) => kde(action),
        None => false,
    };
    if !done {
        return Err(MAGNIFIER_UNAVAILABLE.into());
    }
    // KWin's zoom out can stop short of normal size: only Off is sure to be.
    match action {
        MagnifyAction::In => ZOOMED.store(true, Ordering::Relaxed),
        MagnifyAction::Off => ZOOMED.store(false, Ordering::Relaxed),
        MagnifyAction::Out => {}
    }
    Ok(())
}

/// Turns the magnifier off as NectarLink quits, if a phone zoomed in from here.
pub fn reset() {
    if ZOOMED.swap(false, Ordering::Relaxed) {
        let _ = apply(MagnifyAction::Off);
    }
}

const MAGNIFIER: &str = "org.gnome.desktop.a11y.magnifier";
const APPLICATIONS: &str = "org.gnome.desktop.a11y.applications";

fn gsettings(args: &[&str]) -> Option<String> {
    let out = Command::new("gsettings").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// The GNOME settings for one step from `factor` (`None` when unreadable)
/// with the magnifier `enabled` or not: the new factor to write, if any, and
/// whether the magnifier is on after.
fn gnome_step(enabled: bool, factor: Option<f32>, action: MagnifyAction) -> (Option<f32>, bool) {
    let current = if enabled { factor.unwrap_or(1.0) } else { 1.0 };
    let next = next_level(current, action);
    if next <= 1.0 {
        // Off: the factor is left for the next time it's turned on by hand.
        (None, false)
    } else {
        (Some(next), true)
    }
}

fn gnome(action: MagnifyAction) -> bool {
    let enabled = gsettings(&["get", APPLICATIONS, "screen-magnifier-enabled"]).map(|v| v == "true");
    let Some(enabled) = enabled else { return false };
    let factor = gsettings(&["get", MAGNIFIER, "mag-factor"]).and_then(|v| v.parse::<f32>().ok());
    let (factor, on) = gnome_step(enabled, factor, action);
    if let Some(factor) = factor
        && gsettings(&["set", MAGNIFIER, "mag-factor", &format!("{factor:.2}")]).is_none()
    {
        return false;
    }
    on == enabled
        || gsettings(&["set", APPLICATIONS, "screen-magnifier-enabled", if on { "true" } else { "false" }])
            .is_some()
}

/// KWin's shortcut for a step.
fn kde_shortcut(action: MagnifyAction) -> &'static str {
    match action {
        MagnifyAction::In => "view_zoom_in",
        MagnifyAction::Out => "view_zoom_out",
        MagnifyAction::Off => "view_actual_size",
    }
}

fn kde(action: MagnifyAction) -> bool {
    kde_call(|| {
        let conn = zbus::blocking::Connection::session()?;
        let loaded: bool = conn
            .call_method(
                Some("org.kde.KWin"),
                "/Effects",
                Some("org.kde.kwin.Effects"),
                "isEffectLoaded",
                &("zoom",),
            )?
            .body()
            .deserialize()?;
        if !loaded {
            return Ok(false);
        }
        conn.call_method(
            Some("org.kde.kglobalaccel"),
            "/component/kwin",
            Some("org.kde.kglobalaccel.Component"),
            "invokeShortcut",
            &(kde_shortcut(action),),
        )?;
        Ok(true)
    })
}

// Automations can run a Deck shortcut directly on a Tokio worker.
fn kde_call(run: impl FnOnce() -> zbus::Result<bool> + Send) -> bool {
    match super::non_tokio(run) {
        Ok(done) => done,
        Err(e) => {
            tracing::info!(error = %e, "KWin's zoom didn't answer");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn kde_calls_leave_tokio_for_automations_and_remote_input() {
        let probe = || kde_call(|| Ok(tokio::runtime::Handle::try_current().is_err()));
        assert!(probe());
        assert!(tokio::task::spawn_blocking(probe).await.unwrap());
        assert!(!kde_call(|| Err(zbus::Error::Failure("no session bus".into()))));
    }

    #[test]
    fn gnome_and_kde_are_known_by_any_of_their_names() {
        assert_eq!(desktop_from("GNOME"), Some(Desktop::Gnome));
        assert_eq!(desktop_from("ubuntu:GNOME"), Some(Desktop::Gnome));
        assert_eq!(desktop_from("GNOME-Classic:GNOME"), Some(Desktop::Gnome));
        assert_eq!(desktop_from("KDE"), Some(Desktop::Kde));
        assert_eq!(desktop_from("XFCE"), None);
        assert_eq!(desktop_from(""), None);
        assert_eq!(desktop_from("NotKDE"), None);
    }

    #[test]
    fn a_gnome_step_turns_the_magnifier_on_and_off_and_keeps_the_factor_for_later() {
        // Off, zoom in: on at the first step, whatever factor was left from before.
        assert_eq!(gnome_step(false, Some(3.0), MagnifyAction::In), (Some(1.5), true));
        assert_eq!(gnome_step(true, Some(1.5), MagnifyAction::In), (Some(2.0), true));
        assert_eq!(gnome_step(true, Some(2.0), MagnifyAction::Out), (Some(1.5), true));
        // The last step out, or off: off, and the factor stays as it was.
        assert_eq!(gnome_step(true, Some(1.5), MagnifyAction::Out), (None, false));
        assert_eq!(gnome_step(true, Some(6.0), MagnifyAction::Off), (None, false));
        assert_eq!(gnome_step(false, None, MagnifyAction::Out), (None, false));
        assert_eq!(gnome_step(true, None, MagnifyAction::In), (Some(1.5), true));
    }

    #[test]
    fn each_step_has_its_kwin_shortcut() {
        assert_eq!(kde_shortcut(MagnifyAction::In), "view_zoom_in");
        assert_eq!(kde_shortcut(MagnifyAction::Out), "view_zoom_out");
        assert_eq!(kde_shortcut(MagnifyAction::Off), "view_actual_size");
    }
}
