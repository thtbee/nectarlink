// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the settings keep by device ID, moved when a device gets a new one.

use std::collections::HashMap;

use super::*;

impl Settings {
    /// Moves what's kept for the device `old` to `new`, the same device paired
    /// again. What was already chosen for `new` stays. Whether anything moved.
    pub(super) fn move_device(&mut self, old: &str, new: &str) -> bool {
        fn map<T>(map: &mut HashMap<String, T>, old: &str, new: &str) -> bool {
            let Some(value) = map.remove(old) else { return false };
            map.entry(new.to_owned()).or_insert(value);
            true
        }
        fn list(list: &mut Vec<String>, old: &str, new: &str) -> bool {
            let Some(at) = list.iter().position(|d| d == old) else { return false };
            if list.iter().any(|d| d == new) {
                list.remove(at);
            } else {
                new.clone_into(&mut list[at]);
            }
            true
        }
        let mut moved = list(&mut self.keep_screen_off, old, new);
        moved |= list(&mut self.apps_hide_off, old, new);
        moved |= list(&mut self.rail_devices, old, new);
        moved |= map(&mut self.device_nicknames, old, new);
        moved |= map(&mut self.pinned_apps, old, new);
        moved |= map(&mut self.hidden_apps, old, new);
        moved |= map(&mut self.beside_options, old, new);
        if let Some(layout) = self.home_layouts.layouts.remove(old) {
            self.home_layouts.layouts.entry(new.to_owned()).or_insert(layout);
            moved = true;
        }
        if self.shelf_device.as_deref() == Some(old) {
            self.shelf_device = Some(new.to_owned());
            moved = true;
        }
        if self.webcam_phone.as_deref() == Some(old) {
            self.webcam_phone = Some(new.to_owned());
            moved = true;
        }
        if self.phone_beside == old {
            new.clone_into(&mut self.phone_beside);
            moved = true;
        }
        if self.phone_beside_last == old {
            new.clone_into(&mut self.phone_beside_last);
            moved = true;
        }
        for rule in &mut self.automation_rules {
            if rule.device.as_deref() == Some(old) {
                rule.device = Some(new.to_owned());
                moved = true;
            }
        }
        moved | crate::folder_sync::move_rules(&mut self.folder_sync_rules, old, new)
    }
}

/// Moves what the settings keep for `old` to `new`, for this run and on disk.
/// Whether anything moved.
pub fn move_device(dir: &Path, old: &str, new: &str) -> bool {
    let here = change_runtime(|s| s.move_device(old, new));
    let mut saved = false;
    save_in_background(dir, |s| saved = s.move_device(old, new));
    here | saved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_kept_for_a_device_moves_and_nothing_else_does() {
        let rule = |id: &str, phone: &str| {
            let mut rule = crate::folder_sync::FolderSyncRule::between(
                phone,
                "DCIM".into(),
                format!("D:/{id}"),
                "two_way",
            );
            rule.id = id.into();
            rule
        };
        let mut s = Settings {
            keep_screen_off: vec!["old".into(), "other".into()],
            apps_hide_off: vec!["old".into(), "new".into()],
            rail_devices: vec!["other".into(), "old".into()],
            shelf_device: Some("old".into()),
            webcam_phone: Some("old".into()),
            phone_beside: "old".into(),
            phone_beside_last: "old".into(),
            folder_sync_rules: vec![rule("a", "old"), rule("b", "other")],
            ..Settings::default()
        };
        s.automation_rules = ["old", "other"]
            .into_iter()
            .filter_map(|phone| {
                let rule = serde_json::json!({
                    "trigger": "phone_connected", "actionKind": "lock_pc", "device": phone,
                });
                crate::automations::rule_from_editor(&rule.to_string(), phone.to_uppercase())
            })
            .collect();
        s.device_nicknames = [("old".into(), "Mine".into()), ("other".into(), "Work".into())].into();
        s.pinned_apps = [("old".into(), vec!["a".into()]), ("new".into(), vec!["b".into()])].into();
        s.hidden_apps = [("old".into(), vec!["c".into()])].into();
        s.beside_options =
            [("old".into(), BesideDeviceOptions { dwell_ms: 500, ..Default::default() })].into();
        s.home_layouts.set("old", crate::home_layout::phone_catalog().default.clone());

        assert!(s.move_device("old", "new"));
        assert_eq!(s.keep_screen_off, ["new", "other"]);
        assert_eq!(s.apps_hide_off, ["new"]);
        assert_eq!(s.rail_devices, ["other", "new"], "in its place");
        assert_eq!((s.shelf_device.as_deref(), s.phone_beside.as_str()), (Some("new"), "new"));
        assert_eq!(s.phone_beside_last, "new");
        assert_eq!(s.webcam_phone.as_deref(), Some("new"));
        assert_eq!(s.device_nicknames["new"], "Mine");
        assert_eq!(s.pinned_apps["new"], ["b"], "chosen since: it stays");
        assert_eq!(s.hidden_apps["new"], ["c"]);
        assert_eq!(s.beside_options["new"].dwell_ms, 500);
        assert!(s.home_layouts.layouts.contains_key("new"));
        let phones: Vec<&str> = s.folder_sync_rules.iter().map(|r| r.phone_id.as_str()).collect();
        assert_eq!(phones, ["new", "other"]);
        let phones: Vec<_> = s.automation_rules.iter().map(|r| r.device.as_deref()).collect();
        assert_eq!(phones, [Some("new"), Some("other")]);
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("\"old\""), "nothing is left under the old one: {json}");
        assert!(!s.move_device("old", "new"), "once");
    }
}
