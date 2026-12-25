// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Settings' section chips (#293): whether a switch that's on in a section
//! can't work on a paired device until that device grants a permission or
//! allows it ("need"), or works there with a limit ("limited"). Worked out
//! from the capability matrix for every section in one call, instead of
//! Settings asking for each row of each device separately.
//!
//! It reads the matrix the way Settings' device cards do
//! (`SettingsLogic.blocker`), so a chip never disagrees with its cards.

use std::collections::BTreeMap;

use nectarlink_core::{FeatureState, features::UpgradeAction};
use serde::Deserialize;

/// A paired device, as Settings lists them.
#[derive(Debug, Deserialize)]
pub struct Device {
    pub id: String,
    /// "phone", "tablet" or "pc".
    pub role: String,
}

/// What a section's chip reads of one of its rows.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Row {
    /// The device's switch for this PC the row turns on and off.
    pub toggle: String,
    /// The roles of the devices the row is for.
    pub kinds: Vec<String>,
    /// The features that can stand in its way on a phone or tablet.
    pub feature: Vec<String>,
    /// The same on another PC.
    pub pc_feature: Vec<String>,
    /// The features are alternatives: the row works when any one of them
    /// does (Talk through this PC: call sound, or an app's voice chat).
    /// Otherwise it needs all of them.
    pub any_feature: bool,
}

/// What a section's chip says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Clear,
    Need,
    Limited,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Clear => "",
            Status::Need => "need",
            Status::Limited => "limited",
        }
    }
}

/// The devices Settings passes, as JSON `[{ id, role }]`.
pub fn parse_devices(json: &str) -> Vec<Device> {
    serde_json::from_str(json).unwrap_or_default()
}

/// The sections' rows Settings passes, as JSON `{ section: [row] }`.
pub fn parse_rows(json: &str) -> BTreeMap<String, Vec<Row>> {
    serde_json::from_str(json).unwrap_or_default()
}

/// What stands in a feature's way, as much of it as a chip needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Block {
    /// The device has to grant a permission or allow it.
    Ask,
    /// Something else: the power level, an update, a connection path, or
    /// a pair that can't do it.
    Other,
    /// It works, with a limit. Not in the way.
    Limit,
}

fn block(state: Option<FeatureState>) -> Option<Block> {
    match state? {
        FeatureState::Available => None,
        FeatureState::Partial { .. } => Some(Block::Limit),
        FeatureState::Unsupported { .. } => Some(Block::Other),
        FeatureState::Locked { upgrade } => match upgrade.action {
            UpgradeAction::GrantPermission(_) | UpgradeAction::AllowOnPhone(_) => Some(Block::Ask),
            UpgradeAction::RaisePower(_) | UpgradeAction::UpdateApp(_) | UpgradeAction::EnablePath(_) => {
                Some(Block::Other)
            }
            // This PC's own switches and add-ons are on the same screen.
            UpgradeAction::EnableAddon(_) | UpgradeAction::EnableDeviceToggle(_) => None,
            // A preview nobody has to set up: its row offers it, the section doesn't nag.
            UpgradeAction::SetUpBluetooth => None,
        },
    }
}

/// Of a row's features, the first that's blocked, or else the first limit.
fn first_block(features: &[String], state: impl Fn(&str) -> Option<FeatureState>) -> Option<Block> {
    let mut limit = None;
    for feature in features.iter().filter(|f| !f.is_empty()) {
        match block(state(feature)) {
            Some(Block::Limit) => {
                limit.get_or_insert(Block::Limit);
            }
            Some(blocked) => return Some(blocked),
            None => {}
        }
    }
    limit
}

/// Of a row's alternative features, nothing when one of them works, else a
/// limit when one works with it, else an ask when the device can fix one,
/// else what holds them all back. As `SettingsLogic.blocker` with `any`.
fn any_block(features: &[String], state: impl Fn(&str) -> Option<FeatureState>) -> Option<Block> {
    let mut found = None;
    for feature in features.iter().filter(|f| !f.is_empty()) {
        let block = block(state(feature))?;
        found = Some(match (found, block) {
            (Some(Block::Limit), _) | (_, Block::Limit) => Block::Limit,
            (Some(Block::Ask), _) | (_, Block::Ask) => Block::Ask,
            _ => Block::Other,
        });
    }
    found
}

/// A section's chip: "need" when a switch that's on can't work on one of
/// `devices` until it grants a permission or allows it, "limited" when one
/// works with a limit. Rows that are off, and rows held back only by the
/// power level, an update or the pair, show none. `state` is a device's
/// feature state, and `toggle_on` whether its switch is on (asked only for
/// rows something stands in the way of).
pub fn section_status(
    rows: &[Row],
    devices: &[Device],
    state: impl Fn(&str, &str) -> Option<FeatureState>,
    mut toggle_on: impl FnMut(&str, &str) -> bool,
) -> Status {
    let mut need = false;
    let mut limited = false;
    for device in devices {
        for row in rows {
            if row.toggle.is_empty() || !row.kinds.contains(&device.role) {
                continue;
            }
            let features = if device.role == "pc" { &row.pc_feature } else { &row.feature };
            let feature_state = |f: &str| state(&device.id, f);
            let block = if row.any_feature {
                any_block(features, feature_state)
            } else {
                first_block(features, feature_state)
            };
            let Some(block) = block else { continue };
            if !toggle_on(&device.id, &row.toggle) {
                continue;
            }
            match block {
                Block::Ask => need = true,
                Block::Limit => limited = true,
                Block::Other => {}
            }
        }
    }
    if need {
        Status::Need
    } else if limited {
        Status::Limited
    } else {
        Status::Clear
    }
}

/// How many Android permissions the phones and tablets among `devices`
/// haven't allowed, for the Permissions chip ("2 to allow"). `allowed` is
/// whether each of a device's permissions is allowed.
pub fn missing_permissions(devices: &[Device], allowed: impl Fn(&str) -> Vec<bool>) -> usize {
    devices.iter().filter(|d| d.role != "pc").map(|d| allowed(&d.id).iter().filter(|a| !**a).count()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nectarlink_core::{
        PowerLevel,
        features::{Effort, Permission, Role, UnsupportedReason, Upgrade},
    };
    use std::collections::HashMap;

    fn locked(action: UpgradeAction) -> FeatureState {
        FeatureState::Locked { upgrade: Upgrade { action, effort: Effort::Instant } }
    }

    fn row(toggle: &str, kinds: &[&str], feature: &[&str], pc_feature: &[&str]) -> Row {
        let list = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect();
        Row {
            toggle: toggle.into(),
            kinds: list(kinds),
            feature: list(feature),
            pc_feature: list(pc_feature),
            any_feature: false,
        }
    }

    /// Talk through this PC: call sound or an app's voice chat, either one.
    fn call_audio_rows() -> Vec<Row> {
        vec![Row {
            any_feature: true,
            ..row("call_audio", &["phone", "tablet"], &["calls.audio", "calls.audio_app"], &[])
        }]
    }

    fn device(id: &str, role: &str) -> Device {
        Device { id: id.into(), role: role.into() }
    }

    /// The section's chip with these feature states (by "device:feature")
    /// and switches that are on (by "device:toggle").
    fn status(rows: &[Row], devices: &[Device], states: &[(&str, FeatureState)], on: &[&str]) -> Status {
        let states: HashMap<String, FeatureState> =
            states.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect();
        section_status(
            rows,
            devices,
            |d, f| states.get(&format!("{d}:{f}")).copied(),
            |d, t| on.contains(&format!("{d}:{t}").as_str()),
        )
    }

    fn storage_rows() -> Vec<Row> {
        vec![
            row("storage", &["phone", "tablet"], &["files.storage", "files.browse_phone"], &[]),
            row("files", &["phone", "tablet", "pc"], &["files.send"], &["pc.files"]),
        ]
    }

    #[test]
    fn a_switch_thats_off_shows_nothing() {
        let states = [("p1:files.storage", locked(UpgradeAction::GrantPermission(Permission::Storage)))];
        assert_eq!(status(&storage_rows(), &[device("p1", "phone")], &states, &[]), Status::Clear);
    }

    #[test]
    fn a_permission_or_an_allow_needed_for_a_switch_thats_on() {
        let phone = [device("p1", "phone")];
        let permission = [("p1:files.storage", locked(UpgradeAction::GrantPermission(Permission::Storage)))];
        assert_eq!(status(&storage_rows(), &phone, &permission, &["p1:storage"]), Status::Need);
        let allow = [("p1:files.send", locked(UpgradeAction::AllowOnPhone("files")))];
        assert_eq!(status(&storage_rows(), &phone, &allow, &["p1:files"]), Status::Need);
        assert_eq!(Status::Need.as_str(), "need");
    }

    #[test]
    fn a_limit_shows_limited_and_a_need_wins_over_it() {
        let phone = [device("p1", "phone")];
        let partial = FeatureState::Partial { limit: "clipboard.limit.manual", upgrade: None };
        let states = [("p1:files.send", partial)];
        assert_eq!(status(&storage_rows(), &phone, &states, &["p1:files"]), Status::Limited);
        let both = [
            ("p1:files.send", partial),
            ("p1:files.storage", locked(UpgradeAction::GrantPermission(Permission::Storage))),
        ];
        assert_eq!(status(&storage_rows(), &phone, &both, &["p1:files", "p1:storage"]), Status::Need);
        assert_eq!(Status::Limited.as_str(), "limited");
    }

    #[test]
    fn power_updates_the_pair_and_this_pcs_own_switches_show_nothing() {
        let phone = [device("p1", "phone")];
        for state in [
            locked(UpgradeAction::RaisePower(PowerLevel::Elevated)),
            locked(UpgradeAction::UpdateApp(Role::Phone)),
            locked(UpgradeAction::EnableAddon("vcam")),
            locked(UpgradeAction::EnableDeviceToggle("storage")),
            FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds },
            FeatureState::Available,
        ] {
            let states = [("p1:files.storage", state)];
            assert_eq!(status(&storage_rows(), &phone, &states, &["p1:storage"]), Status::Clear, "{state:?}");
        }
        assert_eq!(Status::Clear.as_str(), "");
    }

    #[test]
    fn the_first_blocked_feature_of_a_row_decides() {
        let phone = [device("p1", "phone")];
        // The power level holds the first back: the permission behind it doesn't count yet.
        let states = [
            ("p1:files.storage", locked(UpgradeAction::RaisePower(PowerLevel::Elevated))),
            ("p1:files.browse_phone", locked(UpgradeAction::GrantPermission(Permission::Storage))),
        ];
        assert_eq!(status(&storage_rows(), &phone, &states, &["p1:storage"]), Status::Clear);
        // A limit on the first, a permission on the second: the permission.
        let partial = FeatureState::Partial { limit: "files.limit", upgrade: None };
        let states = [
            ("p1:files.storage", partial),
            ("p1:files.browse_phone", locked(UpgradeAction::GrantPermission(Permission::Storage))),
        ];
        assert_eq!(status(&storage_rows(), &phone, &states, &["p1:storage"]), Status::Need);
    }

    #[test]
    fn a_row_of_alternatives_is_clear_while_any_of_them_works() {
        let phone = [device("p1", "phone")];
        let on = ["p1:call_audio"];
        let no_phone = locked(UpgradeAction::GrantPermission(Permission::Phone));
        let unsupported = FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds };
        // Voice chats only: call sound waits for a permission, or can't work at all.
        for audio in [no_phone, unsupported] {
            let states = [("p1:calls.audio", audio), ("p1:calls.audio_app", FeatureState::Available)];
            assert_eq!(status(&call_audio_rows(), &phone, &states, &on), Status::Clear, "{audio:?}");
        }
        // The same states read as all needed raise the chip.
        let all_of = [row("call_audio", &["phone"], &["calls.audio", "calls.audio_app"], &[])];
        let states = [("p1:calls.audio", no_phone), ("p1:calls.audio_app", FeatureState::Available)];
        assert_eq!(status(&all_of, &phone, &states, &on), Status::Need);
        // A limit on the one that works shows as a limit.
        let partial = FeatureState::Partial { limit: "calls.limit", upgrade: None };
        let states = [("p1:calls.audio", no_phone), ("p1:calls.audio_app", partial)];
        assert_eq!(status(&call_audio_rows(), &phone, &states, &on), Status::Limited);
    }

    #[test]
    fn a_row_of_alternatives_all_blocked_shows_the_one_the_device_can_fix() {
        let phone = [device("p1", "phone")];
        let on = ["p1:call_audio"];
        let no_phone = locked(UpgradeAction::GrantPermission(Permission::Phone));
        let unsupported = FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds };
        // The ask wins over a pair that can't, in either order.
        let states = [("p1:calls.audio", no_phone), ("p1:calls.audio_app", unsupported)];
        assert_eq!(status(&call_audio_rows(), &phone, &states, &on), Status::Need);
        let states = [("p1:calls.audio", unsupported), ("p1:calls.audio_app", no_phone)];
        assert_eq!(status(&call_audio_rows(), &phone, &states, &on), Status::Need);
        // Neither can work here: nothing the device can do, so no chip.
        let states = [("p1:calls.audio", unsupported), ("p1:calls.audio_app", unsupported)];
        assert_eq!(status(&call_audio_rows(), &phone, &states, &on), Status::Clear);
        // Off: quiet.
        let states = [("p1:calls.audio", no_phone), ("p1:calls.audio_app", no_phone)];
        assert_eq!(status(&call_audio_rows(), &phone, &states, &[]), Status::Clear);
        assert_eq!(status(&call_audio_rows(), &phone, &states, &on), Status::Need);
    }

    #[test]
    fn another_pc_reads_its_own_features_and_only_its_rows() {
        let pc = [device("pc1", "pc")];
        // The phone's feature means nothing on a PC.
        let states = [("pc1:files.send", locked(UpgradeAction::AllowOnPhone("files")))];
        assert_eq!(status(&storage_rows(), &pc, &states, &["pc1:files"]), Status::Clear);
        let states = [("pc1:pc.files", locked(UpgradeAction::AllowOnPhone("files")))];
        assert_eq!(status(&storage_rows(), &pc, &states, &["pc1:files"]), Status::Need);
        // The storage row isn't for PCs.
        let states = [("pc1:files.storage", locked(UpgradeAction::GrantPermission(Permission::Storage)))];
        assert_eq!(status(&storage_rows(), &pc, &states, &["pc1:storage"]), Status::Clear);
    }

    #[test]
    fn any_device_can_raise_the_chip() {
        let both = [device("p1", "phone"), device("t1", "tablet")];
        let states = [("t1:files.storage", locked(UpgradeAction::GrantPermission(Permission::Storage)))];
        assert_eq!(status(&storage_rows(), &both, &states, &["p1:storage", "t1:storage"]), Status::Need);
    }

    #[test]
    fn switches_are_read_only_for_rows_something_stands_in_the_way_of() {
        let phone = [device("p1", "phone")];
        let mut asked = Vec::new();
        let states: HashMap<&str, FeatureState> =
            [("files.storage", locked(UpgradeAction::GrantPermission(Permission::Storage)))].into();
        section_status(
            &storage_rows(),
            &phone,
            |_, f| states.get(f).copied(),
            |_, t| {
                asked.push(t.to_owned());
                false
            },
        );
        assert_eq!(asked, ["storage"]);
    }

    #[test]
    fn rows_and_devices_read_from_settings_json() {
        let rows = parse_rows(
            r#"{ "files": [{ "toggle": "files", "kinds": ["phone", "pc"], "feature": ["files.send"],
                             "pcFeature": ["pc.files"] }],
                 "lock_wake": [{ "toggle": "unlock", "kinds": ["phone"], "feature": ["device.unlock"] }] }"#,
        );
        assert_eq!(rows["files"][0].pc_feature, ["pc.files"]);
        assert!(rows["lock_wake"][0].pc_feature.is_empty());
        assert!(!rows["files"][0].any_feature);
        let rows = parse_rows(
            r#"{ "calls": [{ "toggle": "call_audio", "kinds": ["phone"],
                             "feature": ["calls.audio", "calls.audio_app"], "anyFeature": true }] }"#,
        );
        assert!(rows["calls"][0].any_feature);
        let devices = parse_devices(r#"[{ "id": "p1", "role": "phone" }]"#);
        assert_eq!((devices[0].id.as_str(), devices[0].role.as_str()), ("p1", "phone"));
        assert!(parse_rows("not json").is_empty());
        assert!(parse_devices("").is_empty());
    }

    #[test]
    fn missing_permissions_count_phones_and_tablets_only() {
        let devices = [device("p1", "phone"), device("t1", "tablet"), device("pc1", "pc")];
        let allowed = |id: &str| match id {
            "p1" => vec![true, false, false],
            "t1" => vec![false],
            _ => vec![false, false],
        };
        assert_eq!(missing_permissions(&devices, allowed), 3);
    }
}
