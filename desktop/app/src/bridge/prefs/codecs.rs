// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The settings as QML reads them: the sidebar's devices and pages, the
//! excluded clipboard apps, and IDs for new rules.

use super::*;

/// The pinned sidebar devices as QML reads them: a JSON list of IDs.
pub(super) fn rail_devices_json(devices: &[String]) -> QString {
    QString::from(&serde_json::to_string(devices).unwrap_or_else(|_| "[]".into()))
}

/// The sidebar's movable pages as QML reads them: always all movable page keys
/// in the effective order.
pub(super) fn rail_pages_json(pages: &[String]) -> QString {
    let full = crate::settings::effective_rail_pages(pages);
    QString::from(&serde_json::to_string(&full).unwrap_or_else(|_| "[]".into()))
}

/// The pages hidden from the sidebar as QML reads them: a JSON list of keys.
pub(super) fn hidden_rail_pages_json(pages: &[String]) -> QString {
    QString::from(&serde_json::to_string(pages).unwrap_or_else(|_| "[]".into()))
}

/// The excluded clipboard apps as QML reads them:
/// `[{ exe, name, icon, mode }]`, sorted by display name so switching an app's
/// mode never jumps its row.
pub(super) fn clipboard_excluded_apps_json(
    excluded: &[String],
    history_only: &[String],
    lookup_icons: bool,
) -> QString {
    QString::from(&clipboard_entries_json(excluded, history_only, lookup_icons))
}

pub(super) fn clipboard_entries_json(
    excluded: &[String],
    history_only: &[String],
    lookup_icons: bool,
) -> String {
    let tagged: Vec<(String, &str)> = excluded
        .iter()
        .map(|exe| (exe.clone(), crate::settings::ClipboardAppExclusion::Excluded.as_str()))
        .chain(
            history_only
                .iter()
                .map(|exe| (exe.clone(), crate::settings::ClipboardAppExclusion::HistoryOnly.as_str())),
        )
        .collect();
    #[cfg(windows)]
    let mut entries = crate::platform::clipboard::describe_excluded_apps(&tagged, lookup_icons);
    #[cfg(not(windows))]
    let mut entries: Vec<crate::clipboard::ExcludedAppEntry> = {
        let _ = lookup_icons;
        tagged
            .into_iter()
            .map(|(exe, mode)| crate::clipboard::ExcludedAppEntry {
                name: crate::clipboard::display_name_from_exe(&exe),
                exe,
                icon: String::new(),
                mode: mode.to_owned(),
            })
            .collect()
    };
    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.exe.to_ascii_lowercase().cmp(&b.exe.to_ascii_lowercase()))
    });
    serde_json::to_string(&entries).unwrap_or_else(|_| "[]".into())
}

/// The pinned sidebar devices that are still paired, so a place counted in
/// the sidebar (which shows only those) is a place in the list.
pub(super) fn paired_rail_devices() -> Vec<String> {
    let paired: Vec<String> =
        core_host::host().hub.read(|s| s.devices.iter().map(|d| d.id.to_string()).collect());
    crate::settings::rail_devices_among(crate::settings::rail_devices(), &paired)
}

/// Every paired device's ID: the ones in the sidebar first, in its order.
pub(super) fn paired_in_order() -> Vec<String> {
    let mut devices = paired_rail_devices();
    let paired: Vec<String> =
        core_host::host().hub.read(|s| s.devices.iter().map(|d| d.id.to_string()).collect());
    for id in paired {
        if !devices.contains(&id) {
            devices.push(id);
        }
    }
    devices
}

/// An ID for a new folder sync or automation rule that no existing rule
/// has. Counting rules gave a new rule a deleted one's number while another
/// rule still had it, so removing either removed both.
pub(super) fn new_rule_id<'a>(prefix: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: std::collections::HashSet<&str> = taken.collect();
    let mut n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    loop {
        let id = format!("{prefix}-{n}");
        if !taken.contains(id.as_str()) {
            return id;
        }
        n = n.wrapping_add(1);
    }
}
