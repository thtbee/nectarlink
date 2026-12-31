// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Whether something of the app's own may pop up on the screen now: not while
//! the desktop's Do Not Disturb is on, nor over a full-screen window.
//!
//! There's no one way to ask for Do Not Disturb. KDE and GNOME have theirs
//! (`toast::banners_off`); the notification servers of smaller desktops each
//! say it on the bus in their own way. One that isn't known here, or has none,
//! counts as off.

use super::{dbus::Connection, toast};

const SERVER: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

pub fn do_not_disturb() -> bool {
    if cfg!(test) {
        return false;
    }
    toast::banners_off() || toast::with_session_connection(server_is_quiet).unwrap_or(false)
}

/// A notification server that says in its own way whether it's quiet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Server {
    Dunst,
    Mako,
    SwayNc,
    Xfce,
}

/// Which one it is, by the name it gives (`GetServerInformation`).
fn known(name: &str) -> Option<Server> {
    let name = name.to_ascii_lowercase();
    match name.as_str() {
        "dunst" => Some(Server::Dunst),
        "mako" => Some(Server::Mako),
        _ if name.contains("swaync") || name.contains("swaynotificationcenter") => Some(Server::SwayNc),
        _ if name.contains("xfce") => Some(Server::Xfce),
        _ => None,
    }
}

/// Whether one of mako's modes is the quiet one its manual names.
fn quiet_mode(modes: &[String]) -> bool {
    modes.iter().any(|m| matches!(m.as_str(), "do-not-disturb" | "dnd"))
}

fn server_is_quiet(conn: &Connection) -> zbus::Result<bool> {
    let told = conn.call_method(Some(SERVER), PATH, Some(SERVER), "GetServerInformation", &())?;
    let (name, _, _, _) = told.body().deserialize::<(String, String, String, String)>()?;
    let truth = |value: zbus::OwnedVariant| bool::try_from(value).unwrap_or(false);
    match known(&name) {
        Some(Server::Dunst) => {
            let properties = Some("org.freedesktop.DBus.Properties");
            let answer = conn.call_method(
                Some(SERVER),
                PATH,
                properties,
                "Get",
                &("org.dunstproject.cmd0", "paused"),
            )?;
            answer.body().deserialize::<zbus::OwnedVariant>().map(truth)
        }
        Some(Server::Mako) => {
            let mako = Some("fr.emersion.Mako");
            let answer = conn.call_method(Some(SERVER), "/fr/emersion/Mako", mako, "ListModes", &())?;
            answer.body().deserialize::<Vec<String>>().map(|modes| quiet_mode(&modes))
        }
        Some(Server::SwayNc) => {
            let swaync = Some("org.erikreider.swaync.cc");
            let answer = conn.call_method(swaync, "/org/erikreider/swaync/cc", swaync, "GetDnd", &())?;
            answer.body().deserialize::<bool>()
        }
        Some(Server::Xfce) => {
            let xfconf = Some("org.xfce.Xfconf");
            let setting = ("xfce4-notifyd", "/do-not-disturb");
            let answer = conn.call_method(xfconf, "/org/xfce/Xfconf", xfconf, "GetProperty", &setting)?;
            answer.body().deserialize::<zbus::OwnedVariant>().map(truth)
        }
        None => Ok(false),
    }
}

/// Whether the window in front is full screen, where that's told. Any Wayland
/// compositor keeps a full-screen window over the pop-ups' layer by itself.
pub fn full_screen() -> bool {
    if cfg!(test) {
        return false;
    }
    if super::tray::is_wayland_session() {
        super::hyprland::session() && super::hyprland::front_is_full_screen()
    } else {
        super::tray::front_window_is_full_screen()
    }
}

/// Whether [`full_screen`] can tell: on X11, and of Wayland's desktops on Hyprland.
pub fn tells_full_screen() -> bool {
    !super::tray::is_wayland_session() || super::hyprland::session()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notification_server_is_told_by_its_name() {
        assert_eq!(known("dunst"), Some(Server::Dunst));
        assert_eq!(known("mako"), Some(Server::Mako));
        assert_eq!(known("SwayNotificationCenter"), Some(Server::SwayNc));
        assert_eq!(known("Xfce Notify Daemon"), Some(Server::Xfce));
        assert_eq!(known("Plasma"), None, "asked in its own way");
        assert_eq!(known("gnome-shell"), None);
    }

    #[test]
    fn only_makos_quiet_mode_counts() {
        assert!(quiet_mode(&["default".into(), "do-not-disturb".into()]));
        assert!(!quiet_mode(&["default".into(), "work".into()]));
        assert!(!quiet_mode(&[]));
    }
}
