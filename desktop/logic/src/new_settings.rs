// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! New settings (#656): the options a recent release added, each with a
//! **New** pill on its row and on its section in the Settings sidebar until
//! the user has looked at that section.
//!
//! A key goes in [`NEW`] with the release that adds the setting, and comes
//! out a release or two later. A new install has seen them all; an update
//! shows the ones not looked at yet.

use serde::Serialize;

/// The settings that are new, as (key, section ID in the Settings page).
/// A key with the section's own ID marks a whole new section.
pub const NEW: &[(&str, &str)] = &[
    ("settings-file", "general"),
    ("screen-edge-drop", "files"),
    ("settings-layout", "appearance"),
    ("text-size", "appearance"),
    ("font", "appearance"),
    ("text-drawing", "appearance"),
    ("reduce-motion", "appearance"),
    #[cfg(target_os = "linux")]
    ("system-title-bar", "appearance"),
    ("phone-picture", "appearance"),
    ("island-size", "general"),
    ("toolbar-layout", "screen"),
    ("toolbar-beside", "screen"),
    ("mirror-mouse", "screen"),
    ("phone-desktop", "screen"),
    ("mirror-shortcuts", "shortcuts"),
    ("mark-read-on-phone", "messages"),
    #[cfg(windows)]
    ("clipboard-excluded-apps", "clipboard"),
    #[cfg(windows)]
    ("webcam-auto-start", "camera"),
    #[cfg(any(windows, target_os = "linux"))]
    ("mic-auto-start", "sound"),
    ("media-time", "sound"),
    ("tray-media", "general"),
    ("hide-tray-icon", "general"),
    ("media-tray", "general"),
    ("tray-clicks", "general"),
    ("media-tray-clicks", "general"),
    ("media-tray-hover", "general"),
    ("call-media", "calls"),
    ("island-edge", "general"),
    ("island-show", "general"),
    ("island-small", "general"),
    ("play-one-at-a-time", "sound"),
    ("media-solid-colour", "sound"),
    ("media-player-order", "sound"),
    ("own-name", "devices"),
    ("pin-to-sidebar", "devices"),
    #[cfg(not(target_os = "macos"))]
    ("iphone-bluetooth", "devices"),
    ("iphone-doorbell", "devices"),
    ("share-wifi", "devices"),
    #[cfg(not(target_os = "macos"))]
    ("bluetooth-only", "devices"),
    #[cfg(any(windows, target_os = "macos"))]
    ("beside-this-pc", "control"),
    #[cfg(windows)]
    ("admin-prompts", "control"),
    #[cfg(any(windows, target_os = "linux"))]
    ("unlock-pc", "lock_wake"),
    ("frame-rate", "screen"),
    #[cfg(windows)]
    ("extra-monitor", "screen"),
    ("ring-sound", "sound"),
    ("keep-popups-paused", "notifications"),
    ("badge-counts", "notifications"),
    ("notification-media", "notifications"),
    ("own-popups", "notifications"),
    ("disconnect-alerts", "notifications"),
    ("received-folder", "files"),
    ("daily-count", "storage"),
    ("start-empty", "storage"),
    ("notification-history", "storage"),
    ("bluetooth-link", "connection"),
    ("usb-debugging", "connection"),
    ("adb-commands", "connection"),
    ("agent-send-folders", "agents"),
    ("api-notifications", "connection"),
    ("updates", "updates"),
];

/// Kept in the seen list once the first start has decided what's new, so a
/// later start with nothing seen yet isn't taken for a new install.
pub const DECIDED: &str = "*";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Unseen {
    pub key: &'static str,
    pub section: &'static str,
}

/// The new settings not looked at yet.
pub fn unseen(seen: &[String]) -> Vec<Unseen> {
    NEW.iter()
        .filter(|(key, _)| !seen.iter().any(|s| s == key))
        .map(|&(key, section)| Unseen { key, section })
        .collect()
}

/// [`unseen`] as JSON for the Settings page: `[{ key, section }]`.
pub fn json(seen: &[String]) -> String {
    serde_json::to_string(&unseen(seen)).unwrap_or_else(|_| "[]".into())
}

/// `seen` with every new setting in `section` added (the user looked at it).
/// Keys no longer in [`NEW`] are dropped, so the list doesn't grow forever.
pub fn after_visiting(seen: &[String], section: &str) -> Vec<String> {
    std::iter::once(DECIDED.to_owned())
        .chain(
            NEW.iter()
                .filter(|(key, in_section)| *in_section == section || seen.iter().any(|s| s == key))
                .map(|(key, _)| (*key).to_owned()),
        )
        .collect()
}

/// The seen list at a start where nothing was decided yet: everything on a
/// new install, nothing after an update (its new settings get their pill).
pub fn first_start(seen: &[String], updated: bool) -> Option<Vec<String>> {
    if !seen.is_empty() {
        return None;
    }
    let mut decided = vec![DECIDED.to_owned()];
    if !updated {
        decided.extend(NEW.iter().map(|(key, _)| (*key).to_owned()));
    }
    Some(decided)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_marks_only_available_device_settings() {
        let left = unseen(&[DECIDED.to_owned()]);
        assert_eq!(left.iter().any(|u| u.key == "beside-this-pc"), cfg!(any(windows, target_os = "macos")));
        assert_eq!(left.iter().any(|u| u.key == "unlock-pc"), cfg!(any(windows, target_os = "linux")));
    }

    #[test]
    fn keys_are_unique_and_name_real_sections() {
        // The Settings page's sections (#293, #813), as in SettingsPage.qml.
        const SECTIONS: &[&str] = &[
            "devices",
            "permissions",
            "install_phone",
            "calls",
            "messages",
            "notifications",
            "photos",
            "files",
            "clipboard",
            "screen",
            "camera",
            "sound",
            "control",
            "lock_wake",
            "appearance",
            "general",
            "shortcuts",
            "agents",
            "storage",
            "connection",
            "updates",
            "help",
        ];
        let mut keys: Vec<_> = NEW.iter().map(|(k, _)| *k).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), NEW.len(), "a key is listed twice");
        for (key, section) in NEW {
            assert!(SECTIONS.contains(section), "{key} is in an unknown section {section}");
        }
    }

    #[test]
    fn a_section_looked_at_stops_showing_its_new_settings() {
        assert_eq!(unseen(&[]).len(), NEW.len());
        let seen = after_visiting(&[], "devices");
        let left = unseen(&seen);
        assert!(left.iter().all(|u| u.section != "devices"));
        assert!(left.iter().any(|u| u.section == "general"));
        // Looking at another section keeps the first one seen.
        let seen = after_visiting(&seen, "general");
        assert!(unseen(&seen).iter().all(|u| u.section != "devices" && u.section != "general"));
    }

    #[test]
    fn keys_that_left_the_list_are_forgotten() {
        let seen = after_visiting(&["gone-setting".to_owned(), "frame-rate".to_owned()], "devices");
        assert!(!seen.contains(&"gone-setting".to_owned()));
        assert!(seen.contains(&"frame-rate".to_owned()));
        assert!(seen.contains(&DECIDED.to_owned()), "never empty again");
    }

    #[test]
    fn a_new_install_has_seen_them_all_and_an_update_none() {
        let fresh = first_start(&[], false).unwrap();
        assert!(unseen(&fresh).is_empty());
        assert_eq!(json(&fresh), "[]");
        let updated = first_start(&[], true).unwrap();
        assert_eq!(unseen(&updated).len(), NEW.len());
        // A later start, updated or not, leaves it alone.
        assert_eq!(first_start(&updated, false), None);
        assert_eq!(first_start(&updated, true), None);
    }
}
