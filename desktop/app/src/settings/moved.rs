// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the settings keep by device ID: moved when a device gets a new one, and
//! forgotten when it's unpaired.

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
        for group in self.app_groups.iter_mut().filter(|g| g.device == old) {
            new.clone_into(&mut group.device);
            moved = true;
        }
        if let Some(layout) = self.home_layouts.layouts.remove(old) {
            self.home_layouts.layouts.entry(new.to_owned()).or_insert(layout);
            moved = true;
        }
        if self.shelf_device.as_deref() == Some(old) {
            self.shelf_device = Some(new.to_owned());
            moved = true;
        }
        for phone in [&mut self.webcam_phone, &mut self.phone_mic_phone] {
            if phone.as_deref() == Some(old) {
                *phone = Some(new.to_owned());
                moved = true;
            }
        }
        if self.beside_places.iter().any(|p| p.device == old) {
            // The place chosen for the new one stays.
            let chosen = self.beside_places.iter().any(|p| p.device == new);
            self.beside_places.retain(|p| !chosen || p.device != old);
            for place in self.beside_places.iter_mut().filter(|p| p.device == old) {
                new.clone_into(&mut place.device);
            }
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
        // Paired again, it asks before it plays this PC's sound, as it did at first.
        moved |= self.forget_speaker(old);
        for rule in &mut self.automation_rules {
            if rule.device.as_deref() == Some(old) {
                rule.device = Some(new.to_owned());
                moved = true;
            }
        }
        moved | crate::folder_sync::move_rules(&mut self.folder_sync_rules, old, new)
    }
}

impl Settings {
    /// Phone as speaker was on for `device` and goes off: left on for nobody, it
    /// would play on another phone at the next start.
    fn forget_speaker(&mut self, device: &str) -> bool {
        let was = self.pc_audio_phone.take_if(|d| *d == device).is_some();
        if was {
            self.stream_pc_audio_to_phone = false;
        }
        was
    }

    /// Drops what's kept for the unpaired `device`. Whether there was anything.
    ///
    /// Rules stay: a synced folder's and an automation's are the user's own work, and do
    /// nothing without the device.
    fn forget_device(&mut self, device: &str) -> bool {
        fn list(list: &mut Vec<String>, device: &str) -> bool {
            let before = list.len();
            list.retain(|d| d != device);
            list.len() != before
        }
        fn one(kept: &mut Option<String>, device: &str) -> bool {
            kept.take_if(|d| *d == device).is_some()
        }
        let mut gone = list(&mut self.keep_screen_off, device);
        gone |= list(&mut self.apps_hide_off, device);
        gone |= list(&mut self.rail_devices, device);
        gone |= list(&mut self.pc_audio_phones, device);
        gone |= self.device_nicknames.remove(device).is_some();
        gone |= self.pinned_apps.remove(device).is_some();
        gone |= self.hidden_apps.remove(device).is_some();
        gone |= self.beside_options.remove(device).is_some();
        let groups = self.app_groups.len();
        self.app_groups.retain(|g| g.device != device);
        gone |= self.app_groups.len() != groups;
        let places = self.beside_places.len();
        self.beside_places.retain(|p| p.device != device);
        gone |= self.beside_places.len() != places;
        gone |= self.home_layouts.forget(device);
        gone |= self.forget_speaker(device);
        gone |= one(&mut self.shelf_device, device);
        gone |= one(&mut self.webcam_phone, device);
        gone |= one(&mut self.phone_mic_phone, device);
        for beside in [&mut self.phone_beside, &mut self.phone_beside_last] {
            if *beside == device {
                beside.clear();
                gone = true;
            }
        }
        // The next one is the older versions' now.
        self.keep_places_in_step();
        gone
    }
}

/// Drops what the settings keep for the unpaired `device`, for this run and on disk.
/// Whether there was anything.
pub fn forget_device(dir: &Path, device: &str) -> bool {
    let here = change_runtime(|s| s.forget_device(device));
    let mut saved = false;
    save_in_background(dir, |s| saved = s.forget_device(device));
    here | saved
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

    /// Settings with something for the device `old` wherever they keep things by device.
    fn with_old_everywhere() -> Settings {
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
            phone_mic_phone: Some("old".into()),
            stream_pc_audio_to_phone: true,
            pc_audio_phone: Some("old".into()),
            phone_beside: "old".into(),
            phone_beside_last: "old".into(),
            beside_places: vec![
                BesidePlace { device: "old".into(), side: "left".into(), ..Default::default() },
                BesidePlace { device: "other".into(), side: "right".into(), ..Default::default() },
            ],
            folder_sync_rules: vec![rule("a", "old"), rule("b", "other")],
            ..Settings::default()
        };
        s.app_groups = vec![AppGroup {
            id: "updates".into(),
            device: "old".into(),
            name: "Updates".into(),
            apps: vec!["com.example.store".into()],
        }];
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
        s
    }

    #[test]
    fn nothing_is_left_of_an_unpaired_device_but_its_rules() {
        let mut s = Settings { pc_audio_phones: vec!["old".into()], ..with_old_everywhere() };
        assert!(s.forget_device("old"));
        assert!(!s.forget_device("old"), "once");
        assert!(!s.stream_pc_audio_to_phone, "this PC's sound doesn't go to another phone instead");
        assert_eq!((s.folder_sync_rules.len(), s.automation_rules.len()), (2, 2));
        assert_eq!(s.device_nicknames["other"], "Work", "another device's stay");
        assert_eq!(s.keep_screen_off, ["other"]);
        s.folder_sync_rules.clear();
        s.automation_rules.clear();
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("\"old\""), "{json}");
    }

    /// Every setting that a settings file leaves out for naming devices is in the list above,
    /// so the test below sees whether it moves.
    #[test]
    fn a_setting_that_names_devices_is_looked_at_when_one_moves() {
        const NOT_BY_DEVICE: &[(&str, &str)] = &[
            ("firstPhoneOff", "what happened to the first phone, not which it is"),
            ("pcAudioPhones", "asks again before it plays this PC's sound"),
            ("phoneBesideSide", "a side, for `phoneBeside`"),
        ];
        let saved = serde_json::to_value(with_old_everywhere()).unwrap();
        let named =
            crate::settings::transfer::EXCLUDED_KEYS.iter().filter(|(_, why)| why.contains("devices"));
        let missing: Vec<&str> = named
            .map(|(key, _)| *key)
            .filter(|key| !NOT_BY_DEVICE.iter().any(|(other, _)| other == key))
            .filter(|key| !saved.get(*key).is_some_and(|value| value.to_string().contains("\"old\"")))
            .collect();
        assert!(missing.is_empty(), "with_old_everywhere() has nothing for {missing:?}");
    }

    #[test]
    fn everything_kept_for_a_device_moves_and_nothing_else_does() {
        let mut s = with_old_everywhere();
        assert!(s.move_device("old", "new"));
        assert_eq!(s.keep_screen_off, ["new", "other"]);
        assert_eq!(s.apps_hide_off, ["new"]);
        assert_eq!(s.rail_devices, ["other", "new"], "in its place");
        assert_eq!((s.shelf_device.as_deref(), s.phone_beside.as_str()), (Some("new"), "new"));
        assert_eq!(s.phone_beside_last, "new");
        let around: Vec<&str> = s.beside_places.iter().map(|p| p.device.as_str()).collect();
        assert_eq!(around, ["new", "other"]);
        assert_eq!((s.webcam_phone.as_deref(), s.phone_mic_phone.as_deref()), (Some("new"), Some("new")));
        assert_eq!((s.stream_pc_audio_to_phone, s.pc_audio_phone.as_deref()), (false, None), "it asks again");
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
