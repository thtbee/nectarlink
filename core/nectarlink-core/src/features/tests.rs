// SPDX-License-Identifier: MPL-2.0

use super::*;

fn facts(kind: DeviceKind, os: &str, os_ver: &str, power: PowerLevel, caps: &[&str]) -> DeviceFacts {
    DeviceFacts {
        kind,
        os: os.into(),
        os_ver: os_ver.into(),
        caps: caps.iter().map(|c| (*c).to_owned()).collect(),
        power,
        bridge: Default::default(),
    }
}

/// What a phone at Basic offers with every Basic permission granted.
const BASIC_PHONE: &[&str] = &[
    "device.ring",
    "device.battery",
    "notify.mirror",
    "notify.reply",
    "sms.read",
    "sms.send",
    "call.state",
    "call.log",
    "call.dial",
    "contacts.read",
    "clip.write",
    "clip.share",
    "files.transfer",
    "photos.read",
    "mirror.capture",
    "mirror.audio.playback",
    "media.control",
    "media.remote",
    "camera.stream",
    "camera.controls",
    "camera.capture",
    "toggles.read",
    "toggles.ringer",
    "toggles.volume",
    "toggles.flashlight",
    "toggles.dnd",
    "toggles.brightness",
];
const PC: &[&str] = &[
    "pc.power",
    "pc.audio",
    "files.transfer",
    "files.browse",
    "recorder",
    "toggles.show",
    "media.control",
    "media.remote",
    "input.inject",
    "deck.actions",
    "mirror.view",
    "mirror.listen",
    "camera.virtual",
    "camera.continuity",
];

fn pc() -> DeviceFacts {
    facts(DeviceKind::Laptop, "windows", "10.0.26200", PowerLevel::NotApplicable, PC)
}

fn matrix_with(phone: &DeviceFacts, pc: &DeviceFacts, toggles: &HashMap<String, bool>) -> CapabilityMatrix {
    let paths = [ConnectionPath::Lan];
    compute(
        DeviceId([7; 32]),
        MatrixInputs { local: pc, peer: phone, paths: &paths, toggles, peer_allows: None },
    )
}

fn matrix(phone: &DeviceFacts) -> CapabilityMatrix {
    matrix_with(phone, &pc(), &HashMap::new())
}

fn locked(action: UpgradeAction, effort: Effort) -> FeatureState {
    FeatureState::Locked { upgrade: Upgrade { action, effort } }
}

#[test]
fn basic_phone_matches_the_documented_examples() {
    let m = matrix(&facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE));
    assert_eq!(m.state("clipboard.pc_to_phone"), Some(FeatureState::Available));
    assert_eq!(m.state("camera.continuity"), Some(FeatureState::Available));
    assert_eq!(
        m.state("clipboard.auto_phone_to_pc"),
        Some(FeatureState::Partial {
            limit: "clipboard.limit.manual",
            upgrade: Some(Upgrade {
                action: UpgradeAction::RaisePower(PowerLevel::Elevated),
                effort: Effort::Minutes(2)
            }),
        })
    );
    assert_eq!(
        m.state("notifications.sensitive"),
        Some(locked(UpgradeAction::RaisePower(PowerLevel::Elevated), Effort::Minutes(2)))
    );
    assert_eq!(
        m.state("mirroring.control"),
        Some(locked(UpgradeAction::RaisePower(PowerLevel::Assist), Effort::Minutes(1)))
    );
    assert_eq!(
        m.state("camera.webcam"),
        Some(locked(UpgradeAction::EnableAddon("vcam"), Effort::Minutes(1)))
    );
    // Away mode is off and remote files are opt-in: both are instant fixes,
    // the first one listed is offered.
    assert_eq!(
        m.state("remote.pc_files"),
        Some(locked(UpgradeAction::EnablePath(ConnectionPath::Relay), Effort::Instant))
    );
}

#[test]
fn elevated_phone_unlocks_everything_it_offers() {
    let mut caps = BASIC_PHONE.to_vec();
    caps.extend([
        "notify.sensitive",
        "clip.read.auto",
        "mirror.input",
        "mirror.virtual_display",
        "mirror.audio",
        "toggles.wifi",
        "toggles.bluetooth",
        "toggles.location",
    ]);
    let m = matrix(&facts(DeviceKind::Phone, "android", "16", PowerLevel::Elevated, &caps));
    for id in [
        "notifications.sensitive",
        "clipboard.auto_phone_to_pc",
        "mirroring.control",
        "mirroring.app_windows",
        "mirroring.audio",
        "toggles.wifi",
        "toggles.bluetooth",
        "toggles.location",
    ] {
        assert_eq!(m.state(id), Some(FeatureState::Available), "{id}");
    }
}

#[test]
fn phone_toggles_reflect_permissions_hardware_and_power() {
    // Basic phone without DND access, WriteSettings, or flash hardware (e.g. emulator).
    let minimal = facts(
        DeviceKind::Phone,
        "android",
        "16",
        PowerLevel::Basic,
        &["toggles.read", "toggles.ringer", "toggles.volume"],
    );
    let m = matrix(&minimal);
    assert_eq!(m.state("toggles.volume"), Some(FeatureState::Available));
    assert_eq!(
        m.state("toggles.ringer"),
        Some(FeatureState::Partial {
            limit: "toggles.limit.silent",
            upgrade: Some(Upgrade {
                action: UpgradeAction::GrantPermission(Permission::DoNotDisturb),
                effort: Effort::Instant,
            }),
        })
    );
    assert_eq!(
        m.state("toggles.dnd"),
        Some(locked(UpgradeAction::GrantPermission(Permission::DoNotDisturb), Effort::Instant))
    );
    assert_eq!(
        m.state("toggles.brightness"),
        Some(locked(UpgradeAction::GrantPermission(Permission::WriteSettings), Effort::Instant))
    );
    assert_eq!(
        m.state("toggles.flashlight"),
        Some(FeatureState::Unsupported { reason: UnsupportedReason::NotOnThisDevice })
    );
    for id in ["toggles.wifi", "toggles.bluetooth", "toggles.location"] {
        assert_eq!(
            m.state(id),
            Some(locked(UpgradeAction::RaisePower(PowerLevel::Elevated), Effort::Minutes(2))),
            "{id}"
        );
    }

    // Turning off the `toggles` device toggle locks them behind the toggle.
    let toggles = HashMap::from([("toggles".to_owned(), false)]);
    let m_off = matrix_with(
        &facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE),
        &pc(),
        &toggles,
    );
    assert_eq!(
        m_off.state("toggles.volume"),
        Some(locked(UpgradeAction::EnableDeviceToggle("toggles"), Effort::Instant))
    );
}

#[test]
fn newer_volume_and_brightness_toggles_say_what_they_need() {
    let update = Some(locked(UpgradeAction::UpdateApp(Role::Phone), Effort::Minutes(2)));
    let allow = Some(locked(UpgradeAction::GrantPermission(Permission::WriteSettings), Effort::Instant));
    let phone = |caps: &[&str]| matrix(&facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, caps));

    // A phone from before #1447: update it, whatever it was allowed.
    let older = phone(BASIC_PHONE);
    assert_eq!(older.state("toggles.volumes"), update);
    assert_eq!(older.state("toggles.auto_brightness"), update);

    // A newer one that may not change system settings: allow it there.
    let not_allowed = phone(&["toggles.read", "toggles.volume", "toggles.volumes"]);
    assert_eq!(not_allowed.state("toggles.volumes"), Some(FeatureState::Available));
    assert_eq!(not_allowed.state("toggles.auto_brightness"), allow);

    let mut caps = BASIC_PHONE.to_vec();
    caps.extend(["toggles.volumes", "toggles.auto_brightness"]);
    let newer = phone(&caps);
    assert_eq!(newer.state("toggles.volumes"), Some(FeatureState::Available));
    assert_eq!(newer.state("toggles.auto_brightness"), Some(FeatureState::Available));
}

#[test]
fn missing_capability_at_the_right_power_is_unsupported() {
    // Elevated, but this phone can't do auto clipboard: manual still works.
    let m = matrix(&facts(DeviceKind::Phone, "android", "16", PowerLevel::Elevated, BASIC_PHONE));
    assert_eq!(
        m.state("clipboard.auto_phone_to_pc"),
        Some(FeatureState::Partial { limit: "clipboard.limit.manual", upgrade: None })
    );
    assert_eq!(
        m.state("notifications.sensitive"),
        Some(FeatureState::Unsupported { reason: UnsupportedReason::NotOnThisDevice })
    );
}

#[test]
fn missing_permission_offers_the_permission() {
    let caps: Vec<&str> = BASIC_PHONE.iter().copied().filter(|c| *c != "notify.mirror").collect();
    let m = matrix(&facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &caps));
    assert_eq!(
        m.state("notifications.mirror"),
        Some(locked(UpgradeAction::GrantPermission(Permission::NotificationAccess), Effort::Instant))
    );
}

#[test]
fn the_easiest_upgrade_is_offered_first() {
    // Webcam needs the camera permission (instant) and the add-on (~1 min).
    let caps: Vec<&str> = BASIC_PHONE.iter().copied().filter(|c| *c != "camera.stream").collect();
    let m = matrix(&facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &caps));
    assert_eq!(
        m.state("camera.webcam"),
        Some(locked(UpgradeAction::GrantPermission(Permission::Camera), Effort::Instant))
    );
}

#[test]
fn toggles_lock_features_and_default_sensibly() {
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);
    let toggles = HashMap::from([("notifications".to_owned(), false)]);
    let m = matrix_with(&phone, &pc(), &toggles);
    assert_eq!(
        m.state("notifications.mirror"),
        Some(locked(UpgradeAction::EnableDeviceToggle("notifications"), Effort::Instant))
    );
    assert_eq!(m.state("messages.sms"), Some(FeatureState::Available));
}

#[test]
fn texts_backup_is_off_until_turned_on_and_needs_both_apps_to_offer_it() {
    let mut phone_caps = BASIC_PHONE.to_vec();
    phone_caps.push("backup.read");
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &phone_caps);
    let mut pc_caps = PC.to_vec();
    pc_caps.push("backup.show");
    let desk = facts(DeviceKind::Laptop, "windows", "10.0.26200", PowerLevel::NotApplicable, &pc_caps);
    assert_eq!(toggle_default("backup"), Some(false));
    assert_eq!(
        matrix_with(&phone, &desk, &HashMap::new()).state("messages.backup"),
        Some(locked(UpgradeAction::EnableDeviceToggle("backup"), Effort::Instant))
    );
    let on = HashMap::from([("backup".to_owned(), true)]);
    assert_eq!(matrix_with(&phone, &desk, &on).state("messages.backup"), Some(FeatureState::Available));
    // A phone or a PC from before it gets nothing new.
    let older_phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);
    assert_ne!(matrix_with(&older_phone, &desk, &on).state("messages.backup"), Some(FeatureState::Available));
    assert_ne!(matrix_with(&phone, &pc(), &on).state("messages.backup"), Some(FeatureState::Available));
}

#[test]
fn contacts_backup_is_off_until_turned_on_and_needs_the_contacts_too() {
    let mut phone_caps = BASIC_PHONE.to_vec();
    phone_caps.push("backup.contacts");
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &phone_caps);
    let mut pc_caps = PC.to_vec();
    pc_caps.push("backup.contacts.show");
    let desk = facts(DeviceKind::Laptop, "windows", "10.0.26200", PowerLevel::NotApplicable, &pc_caps);
    let state = |phone: &DeviceFacts, desk: &DeviceFacts, toggles: &[(&str, bool)]| {
        let toggles = toggles.iter().map(|(name, on)| ((*name).to_owned(), *on)).collect();
        matrix_with(phone, desk, &toggles).state("contacts.backup")
    };
    assert_eq!(toggle_default("contacts_backup"), Some(false));
    assert_eq!(
        state(&phone, &desk, &[]),
        Some(locked(UpgradeAction::EnableDeviceToggle("contacts_backup"), Effort::Instant))
    );
    let on = [("contacts_backup", true)];
    assert_eq!(state(&phone, &desk, &on), Some(FeatureState::Available));
    // The texts' switch isn't this one, and Contacts has to be on as well.
    assert_ne!(state(&phone, &desk, &[("backup", true)]), Some(FeatureState::Available));
    assert_eq!(
        state(&phone, &desk, &[("contacts_backup", true), ("contacts", false)]),
        Some(locked(UpgradeAction::EnableDeviceToggle("contacts"), Effort::Instant))
    );
    // A phone or a PC from before it gets nothing new.
    let older_phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);
    assert_ne!(state(&older_phone, &desk, &on), Some(FeatureState::Available));
    assert_ne!(state(&phone, &pc(), &on), Some(FeatureState::Available));

    // That phone says what it allows, and can't name this switch: update it, not "allow it there".
    let allows = |phone: &DeviceFacts, toggles: &HashMap<String, bool>| {
        let allows: BTreeSet<String> = ["contacts".to_owned()].into();
        let inputs = MatrixInputs {
            local: &desk,
            peer: phone,
            paths: &[ConnectionPath::Lan],
            toggles,
            peer_allows: Some(&allows),
        };
        compute(DeviceId([7; 32]), inputs).state("contacts.backup")
    };
    for toggles in [HashMap::new(), HashMap::from([("contacts_backup".to_owned(), true)])] {
        assert_eq!(
            allows(&older_phone, &toggles),
            Some(locked(UpgradeAction::UpdateApp(Role::Phone), Effort::Minutes(2)))
        );
        assert_eq!(
            allows(&phone, &toggles),
            Some(locked(UpgradeAction::AllowOnPhone("contacts_backup"), Effort::Instant))
        );
    }
}

/// A phone of today without a fingerprint set up doesn't offer unlocking, and has its switch:
/// "update it" would send its user looking for an update there isn't.
#[test]
fn a_phone_that_leaves_something_out_is_not_called_too_old() {
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);
    let mut pc_caps = PC.to_vec();
    pc_caps.extend(["unlock.pc", "backup.show"]);
    let desk = facts(DeviceKind::Laptop, "windows", "10.0.26200", PowerLevel::NotApplicable, &pc_caps);
    let inputs = MatrixInputs {
        local: &desk,
        peer: &phone,
        paths: &[ConnectionPath::Lan],
        toggles: &HashMap::new(),
        peer_allows: Some(&BTreeSet::new()),
    };
    let matrix = compute(DeviceId([7; 32]), inputs);
    for (feature, switch) in [("device.unlock", "unlock"), ("messages.backup", "backup")] {
        assert_eq!(
            matrix.state(feature),
            Some(locked(UpgradeAction::AllowOnPhone(switch), Effort::Instant)),
            "{feature}"
        );
    }
}

#[test]
fn app_management_needs_the_phones_offer_and_mirroring() {
    let mut caps = BASIC_PHONE.to_vec();
    caps.push("mirror.apps.manage");
    // Android 9, and no app windows (an Android Go phone): still there.
    let phone = facts(DeviceKind::Phone, "android", "9", PowerLevel::Elevated, &caps);
    let m = matrix(&phone);
    assert_eq!(m.state("mirroring.app_manage"), Some(FeatureState::Available));
    assert_ne!(m.state("mirroring.app_windows"), Some(FeatureState::Available));

    let off = HashMap::from([("mirroring".to_owned(), false)]);
    assert_eq!(
        matrix_with(&phone, &pc(), &off).state("mirroring.app_manage"),
        Some(locked(UpgradeAction::EnableDeviceToggle("mirroring"), Effort::Instant))
    );

    // A phone that doesn't offer it (before 0.1.7, or Elevated through the
    // system service) gets nothing new.
    let older = facts(DeviceKind::Phone, "android", "16", PowerLevel::Elevated, BASIC_PHONE);
    assert_ne!(matrix(&older).state("mirroring.app_manage"), Some(FeatureState::Available));
}

#[test]
fn the_full_app_list_needs_the_phones_offer_and_mirroring() {
    let mut caps = BASIC_PHONE.to_vec();
    caps.push("mirror.apps.manage");
    // A phone from before #762's second part: management, no full list.
    let first = facts(DeviceKind::Phone, "android", "14", PowerLevel::Elevated, &caps);
    assert_eq!(matrix(&first).state("mirroring.app_manage"), Some(FeatureState::Available));
    assert_ne!(matrix(&first).state("mirroring.app_list_all"), Some(FeatureState::Available));

    caps.push("mirror.apps.all");
    let phone = facts(DeviceKind::Phone, "android", "9", PowerLevel::Elevated, &caps);
    assert_eq!(matrix(&phone).state("mirroring.app_list_all"), Some(FeatureState::Available));
    let off = HashMap::from([("mirroring".to_owned(), false)]);
    assert_eq!(
        matrix_with(&phone, &pc(), &off).state("mirroring.app_list_all"),
        Some(locked(UpgradeAction::EnableDeviceToggle("mirroring"), Effort::Instant))
    );
}

#[test]
fn key_mapping_needs_several_fingers_from_the_phone() {
    let mut caps = BASIC_PHONE.to_vec();
    caps.push("mirror.touch.multi");
    let phone = facts(DeviceKind::Phone, "android", "14", PowerLevel::Elevated, &caps);
    assert_eq!(matrix(&phone).state("mirroring.key_mapping"), Some(FeatureState::Available));

    let off = HashMap::from([("mirroring".to_owned(), false)]);
    assert_eq!(
        matrix_with(&phone, &pc(), &off).state("mirroring.key_mapping"),
        Some(locked(UpgradeAction::EnableDeviceToggle("mirroring"), Effort::Instant))
    );

    // Elevated through the system service, Assist, or a phone before 0.1.7:
    // no extra fingers, so no key mapping.
    let older = facts(DeviceKind::Phone, "android", "14", PowerLevel::Elevated, BASIC_PHONE);
    assert_ne!(matrix(&older).state("mirroring.key_mapping"), Some(FeatureState::Available));
}

#[test]
fn old_systems_are_unsupported() {
    let phone = facts(DeviceKind::Phone, "android", "10", PowerLevel::Elevated, &["mirror.virtual_display"]);
    let old_windows = facts(
        DeviceKind::Desktop,
        "windows",
        "10.0.18363",
        PowerLevel::NotApplicable,
        &["camera.virtual", "addon.vcam"],
    );
    let m = matrix_with(&phone, &old_windows, &HashMap::new());
    assert_eq!(
        m.state("mirroring.app_windows"),
        Some(FeatureState::Unsupported { reason: UnsupportedReason::AndroidTooOld { needs: 11 } })
    );
    let mut caps = BASIC_PHONE.to_vec();
    caps.push("camera.stream");
    let m = matrix_with(
        &facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &caps),
        &old_windows,
        &HashMap::new(),
    );
    assert_eq!(
        m.state("camera.webcam"),
        Some(FeatureState::Unsupported { reason: UnsupportedReason::WindowsTooOld { needs_build: 19041 } })
    );
}

#[test]
fn call_sound_says_what_android_it_needs() {
    let pc = pc();
    for (release, power) in [("12", PowerLevel::Elevated), ("12", PowerLevel::Basic)] {
        let phone = facts(DeviceKind::Phone, "android", release, power, BASIC_PHONE);
        assert_eq!(
            matrix_with(&phone, &pc, &HashMap::new()).state("calls.audio"),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::AndroidTooOld { needs: 13 } }),
            "Android {release} at {power:?}"
        );
    }
    // Android 13 with Elevated, where the phone's audio still refuses.
    let phone = facts(DeviceKind::Phone, "android", "13", PowerLevel::Elevated, BASIC_PHONE);
    assert_eq!(
        matrix_with(&phone, &pc, &HashMap::new()).state("calls.audio"),
        Some(FeatureState::Unsupported { reason: UnsupportedReason::NotOnThisDevice })
    );
}

#[test]
fn windows_10_webcam_uses_the_addon_capability() {
    let mut caps = BASIC_PHONE.to_vec();
    caps.push("camera.stream");
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &caps);
    for addon in [false, true] {
        let caps: &[&str] = if addon { &["camera.virtual", "addon.vcam"] } else { &["camera.virtual"] };
        let desktop = facts(DeviceKind::Desktop, "windows", "10.0.19045", PowerLevel::NotApplicable, caps);
        let matrix = matrix_with(&phone, &desktop, &HashMap::new());
        let expected = if addon {
            FeatureState::Available
        } else {
            locked(UpgradeAction::EnableAddon("vcam"), Effort::Minutes(1))
        };
        assert_eq!(matrix.state("camera.webcam"), Some(expected));
    }
}

#[test]
fn same_on_both_devices() {
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);
    let pc = pc();
    let paths = [ConnectionPath::Lan];
    let toggles = HashMap::new();
    let on_pc = compute(
        DeviceId([1; 32]),
        MatrixInputs { local: &pc, peer: &phone, paths: &paths, toggles: &toggles, peer_allows: None },
    );
    let on_phone = compute(
        DeviceId([1; 32]),
        MatrixInputs { local: &phone, peer: &pc, paths: &paths, toggles: &toggles, peer_allows: None },
    );
    assert_eq!(on_pc, on_phone);
}

#[test]
fn two_pcs_get_only_the_pc_pair_features() {
    let m = matrix_with(&pc(), &pc(), &HashMap::new());
    assert!(
        m.features
            .iter()
            .filter(|(id, _)| !id.starts_with("pc."))
            .all(|(_, s)| *s == FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds })
    );
}

#[test]
fn unknown_kinds_fall_back_to_the_os() {
    let phone = facts(DeviceKind::Unknown, "android", "16", PowerLevel::Basic, BASIC_PHONE);
    assert_eq!(matrix(&phone).state("device.find_phone"), Some(FeatureState::Available));

    let linux_unknown = facts(DeviceKind::Unknown, "linux", "6.12", PowerLevel::NotApplicable, PC);
    assert_eq!(linux_unknown.role(), Some(Role::Desktop));
    assert_eq!(
        matrix_with(&phone, &linux_unknown, &HashMap::new()).state("device.find_phone"),
        Some(FeatureState::Available)
    );
}

/// What `nectarlink daemon` offers with the clipboard kept (#731).
const SERVER: &[&str] = &["core.ping", "device.ring", "files.transfer", "clip.write"];

fn server(caps: &[&str]) -> DeviceFacts {
    facts(DeviceKind::Server, "linux", "6.12", PowerLevel::NotApplicable, caps)
}

#[test]
fn a_phone_and_a_server_get_only_what_a_server_does() {
    assert_eq!(server(SERVER).role(), Some(Role::Desktop));
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Elevated, BASIC_PHONE);
    // From either side the answer is the same.
    let on_server = matrix_with(&phone, &server(SERVER), &HashMap::new());
    let on_phone = compute(
        DeviceId([7; 32]),
        MatrixInputs {
            local: &phone,
            peer: &server(SERVER),
            paths: &[ConnectionPath::Lan],
            toggles: &HashMap::new(),
            peer_allows: None,
        },
    );
    for m in [&on_server, &on_phone] {
        for id in ["device.find_phone", "device.battery", "clipboard.pc_to_phone", "files.send"] {
            assert_eq!(m.state(id), Some(FeatureState::Available), "{id}");
        }
        // Needs the phone's own Elevated clipboard reading, not the server.
        assert!(!matches!(
            m.state("clipboard.auto_phone_to_pc"),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::Headless })
        ));
        // Screens, sound, notifications, add-ons and updates: never on a
        // server, so the apps hide them instead of offering an install.
        for id in [
            "notifications.mirror",
            "messages.sms",
            "mirroring.view",
            "camera.webcam",
            "device.unlock",
            "device.pc_actions",
            "device.links_to_pc",
            "media.pc_control",
            "input.remote",
            "calls.audio",
        ] {
            assert_eq!(
                m.state(id),
                Some(FeatureState::Unsupported { reason: UnsupportedReason::Headless }),
                "{id}"
            );
        }
    }
    // A server that keeps no clipboard doesn't take the phone's copies.
    let no_clip = server(&["core.ping", "device.ring", "files.transfer"]);
    assert_eq!(
        matrix_with(&phone, &no_clip, &HashMap::new()).state("clipboard.auto_phone_to_pc"),
        Some(FeatureState::Unsupported { reason: UnsupportedReason::Headless })
    );
    // Its files switch still locks files as for any PC.
    let off = HashMap::from([("files".to_owned(), false)]);
    assert!(matches!(
        matrix_with(&phone, &server(SERVER), &off).state("files.send"),
        Some(FeatureState::Locked { .. })
    ));
}

#[test]
fn a_pc_and_a_server_share_files_and_the_clipboard() {
    let caps: Vec<&str> =
        PC.iter().copied().chain(["device.battery", "device.ring", "clip.write", "link.open"]).collect();
    let windows = facts(DeviceKind::Desktop, "windows", "10.0.26200", PowerLevel::NotApplicable, &caps);
    let paths = [ConnectionPath::Lan];
    let toggles = HashMap::new();
    let on_pc = compute(
        DeviceId([3; 32]),
        MatrixInputs {
            local: &windows,
            peer: &server(SERVER),
            paths: &paths,
            toggles: &toggles,
            peer_allows: None,
        },
    );
    for id in ["pc.ring", "pc.clipboard", "pc.files"] {
        assert_eq!(on_pc.state(id), Some(FeatureState::Available), "{id}");
    }
    // A server has no battery and no browser: hidden, not "update the app".
    for id in ["pc.battery", "pc.links"] {
        assert_eq!(
            on_pc.state(id),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::Headless }),
            "{id}"
        );
    }
    // The server itself can still open a link on the PC and read its battery.
    let on_server = compute(
        DeviceId([4; 32]),
        MatrixInputs {
            local: &server(SERVER),
            peer: &windows,
            paths: &paths,
            toggles: &toggles,
            peer_allows: None,
        },
    );
    for id in ["pc.battery", "pc.ring", "pc.clipboard", "pc.files", "pc.links"] {
        assert_eq!(on_server.state(id), Some(FeatureState::Available), "{id}");
    }
    assert_eq!(UnsupportedReason::Headless.describe(), "headless");
}

#[test]
fn linux_desktop_maps_to_desktop_role_and_matches_windows_feature_matrix() {
    let mut linux_pc = DeviceFacts::for_os("linux");
    assert_eq!(linux_pc.kind, DeviceKind::Desktop);
    assert_eq!(linux_pc.role(), Some(Role::Desktop));
    linux_pc.os_ver = "6.12".into();
    linux_pc.caps = PC.iter().map(|c| (*c).to_owned()).collect();

    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);
    let toggles = HashMap::new();
    let m_linux = matrix_with(&phone, &linux_pc, &toggles);
    let m_win = matrix_with(&phone, &pc(), &toggles);
    assert_eq!(m_linux, m_win);
}

#[test]
fn os_versions_parse() {
    let f = facts(DeviceKind::Desktop, "windows", "10.0.26200.6584", PowerLevel::NotApplicable, &[]);
    assert_eq!(f.windows_build(), Some(26200));
    let f = facts(DeviceKind::Phone, "android", "12L", PowerLevel::Basic, &[]);
    assert_eq!(f.android_release(), Some(12));
    let f = facts(DeviceKind::Phone, "android", "beta", PowerLevel::Basic, &[]);
    assert_eq!(f.android_release(), None);
}

#[test]
fn linux_unlock_requires_linux_capabilities_and_local_consent() {
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &[crate::linux_unlock::KEY]);
    let linux =
        facts(DeviceKind::Desktop, "linux", "test", PowerLevel::NotApplicable, &[crate::linux_unlock::PC]);
    let legacy = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &[crate::unlock::KEY]);
    let status = |peer, toggles| {
        compute(
            DeviceId([0; 32]),
            MatrixInputs { local: &linux, peer, paths: &[ConnectionPath::Lan], toggles, peer_allows: None },
        )
        .features["device.unlock"]
    };
    let disabled = HashMap::new();
    let enabled = HashMap::from([(crate::unlock::TOGGLE.to_owned(), true)]);

    assert!(matches!(status(&phone, &enabled), FeatureState::Available));
    assert!(matches!(status(&phone, &disabled), FeatureState::Locked { .. }));
    assert!(matches!(status(&legacy, &enabled), FeatureState::Locked { .. }));
}

#[test]
fn sanitizes_announced_capabilities() {
    let caps = sanitize_capabilities(
        ["clip.write", "", "Bad.Upper", "has space", "a,b", "mirror.audio-v2_x", &"x".repeat(65)]
            .map(str::to_owned),
    );
    assert_eq!(caps.into_iter().collect::<Vec<_>>(), ["clip.write", "mirror.audio-v2_x"]);
    assert_eq!(sanitize_capabilities((0..1000).map(|i| format!("c{i}"))).len(), MAX_CAPABILITIES);
}

#[test]
fn registry_is_consistent() {
    let mut ids = BTreeSet::new();
    for def in FEATURES {
        assert!(ids.insert(def.id), "duplicate feature {}", def.id);
        let partial = def.partial.map(|p| p.requires).unwrap_or(&[]);
        for req in def.requires.iter().chain(partial) {
            if let Requirement::DeviceToggle(t) = req {
                assert!(toggle_default(t).is_some(), "{}: unknown toggle {t}", def.id);
            }
            if let Requirement::Cap { role: Role::Desktop, unlock: Unlock::Power(_), .. } = req {
                panic!("{}: power levels only apply to phones", def.id);
            }
        }
    }
}

#[test]
fn a_phone_and_a_tablet_get_the_android_pair_features() {
    let phone = facts(
        DeviceKind::Phone,
        "android",
        "16",
        PowerLevel::Basic,
        &[
            "device.ring",
            "device.battery",
            "notify.mirror",
            "notify.show",
            "clip.write",
            "files.transfer",
            "link.open",
        ],
    );
    let tablet = facts(
        DeviceKind::Tablet,
        "android",
        "15",
        PowerLevel::Basic,
        &["device.ring", "device.battery", "notify.show", "clip.write", "files.transfer", "link.open"],
    );
    let toggles = HashMap::new();
    let paths = [ConnectionPath::Lan];
    // On the tablet: the phone's notifications show here.
    let on_tablet = compute(
        DeviceId([1; 32]),
        MatrixInputs { local: &tablet, peer: &phone, paths: &paths, toggles: &toggles, peer_allows: None },
    );
    for id in
        ["pair.battery", "pair.ring", "pair.notifications", "pair.clipboard", "pair.files", "pair.links"]
    {
        assert_eq!(on_tablet.state(id), Some(FeatureState::Available), "{id}");
    }
    // PC features don't apply to two Android devices.
    assert_eq!(
        on_tablet.state("device.find_phone"),
        Some(FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds })
    );
    // On the phone: the tablet doesn't share its notifications (no notification
    // access there), so they can't show here until it's granted on the tablet.
    let on_phone = compute(
        DeviceId([2; 32]),
        MatrixInputs { local: &phone, peer: &tablet, paths: &paths, toggles: &toggles, peer_allows: None },
    );
    assert!(matches!(
        on_phone.state("pair.notifications"),
        Some(FeatureState::Locked { upgrade }) if upgrade.action == UpgradeAction::GrantPermission(Permission::NotificationAccess)
    ));
    // Off for the device: locked behind its toggle.
    let off = HashMap::from([("clipboard".to_owned(), false)]);
    let no_clip = compute(
        DeviceId([1; 32]),
        MatrixInputs { local: &tablet, peer: &phone, paths: &paths, toggles: &off, peer_allows: None },
    );
    assert!(matches!(no_clip.state("pair.clipboard"), Some(FeatureState::Locked { .. })));

    // Control (#651): only a tablet that takes input (Elevated there).
    assert!(matches!(on_phone.state("pair.control"), Some(FeatureState::Locked { .. })));
    let elevated_tablet = facts(
        DeviceKind::Tablet,
        "android",
        "15",
        PowerLevel::Elevated,
        &[
            "device.ring",
            "device.battery",
            "notify.show",
            "clip.write",
            "files.transfer",
            "link.open",
            "input.inject",
        ],
    );
    let controls = compute(
        DeviceId([2; 32]),
        MatrixInputs {
            local: &phone,
            peer: &elevated_tablet,
            paths: &paths,
            toggles: &toggles,
            peer_allows: None,
        },
    );
    assert_eq!(controls.state("pair.control"), Some(FeatureState::Available));
}

#[test]
fn a_pc_that_cant_show_its_screen_isnt_called_outdated() {
    let state = |peer_caps: &[&str]| {
        let here =
            facts(DeviceKind::Desktop, "windows", "10.0.26200", PowerLevel::NotApplicable, &["mirror.view"]);
        let peer = facts(DeviceKind::Laptop, "linux", "6.12", PowerLevel::NotApplicable, peer_caps);
        let matrix = compute(
            DeviceId([3; 32]),
            MatrixInputs {
                local: &here,
                peer: &peer,
                paths: &[ConnectionPath::Lan],
                toggles: &HashMap::new(),
                peer_allows: None,
            },
        );
        matrix.state("pc.screen").unwrap()
    };
    assert_eq!(state(&["mirror.capture.pc", "backup.contacts.show"]), FeatureState::Available);
    // 0.1.8 without GStreamer's PipeWire plugin, and 0.1.7.
    assert_eq!(
        state(&["backup.contacts.show"]),
        locked(UpgradeAction::EnableAddon("pc_screen"), Effort::Minutes(1))
    );
    assert_eq!(state(&["device.ring"]), locked(UpgradeAction::UpdateApp(Role::Desktop), Effort::Minutes(2)));
}

#[test]
fn two_pcs_get_the_pc_pair_features() {
    // What every PC offers (BASE_CAPABILITIES and the desktop app's own).
    let caps: Vec<&str> =
        PC.iter().copied().chain(["device.battery", "device.ring", "clip.write", "link.open"]).collect();
    let windows = facts(DeviceKind::Desktop, "windows", "10.0.26200", PowerLevel::NotApplicable, &caps);
    let mac = facts(DeviceKind::Laptop, "macos", "15.0", PowerLevel::NotApplicable, &caps);
    let paths = [ConnectionPath::Lan];
    let on_windows = compute(
        DeviceId([3; 32]),
        MatrixInputs {
            local: &windows,
            peer: &mac,
            paths: &paths,
            toggles: &HashMap::new(),
            peer_allows: None,
        },
    );
    for id in ["pc.battery", "pc.ring", "pc.clipboard", "pc.files", "pc.links"] {
        assert_eq!(on_windows.state(id), Some(FeatureState::Available), "{id}");
    }
    // Phone features and phone-pair features don't apply between PCs.
    for id in ["device.find_phone", "clipboard.pc_to_phone", "pair.clipboard"] {
        assert_eq!(
            on_windows.state(id),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds }),
            "{id}"
        );
    }
    // Off for the other PC: locked behind its toggle.
    let off = HashMap::from([("clipboard".to_owned(), false)]);
    let no_clip = compute(
        DeviceId([3; 32]),
        MatrixInputs { local: &windows, peer: &mac, paths: &paths, toggles: &off, peer_allows: None },
    );
    assert!(matches!(no_clip.state("pc.clipboard"), Some(FeatureState::Locked { .. })));
    // An older PC that doesn't take clipboards yet: an update unlocks it.
    let old: Vec<&str> = caps.iter().copied().filter(|c| *c != "clip.write").collect();
    let old_mac = facts(DeviceKind::Laptop, "macos", "15.0", PowerLevel::NotApplicable, &old);
    let with_old = compute(
        DeviceId([3; 32]),
        MatrixInputs {
            local: &windows,
            peer: &old_mac,
            paths: &paths,
            toggles: &HashMap::new(),
            peer_allows: None,
        },
    );
    assert!(matches!(
        with_old.state("pc.clipboard"),
        Some(FeatureState::Locked { upgrade }) if upgrade.action == UpgradeAction::UpdateApp(Role::Desktop)
    ));
    // Links (#731): what the other PC offers decides, not a switch here.
    // Its own `links` switch for this PC is checked when a link arrives.
    let off = HashMap::from([("links".to_owned(), false)]);
    let links_off_here = compute(
        DeviceId([3; 32]),
        MatrixInputs { local: &windows, peer: &mac, paths: &paths, toggles: &off, peer_allows: None },
    );
    assert_eq!(links_off_here.state("pc.links"), Some(FeatureState::Available));
    let no_links: Vec<&str> = caps.iter().copied().filter(|c| *c != "link.open").collect();
    let no_links_mac = facts(DeviceKind::Laptop, "macos", "15.0", PowerLevel::NotApplicable, &no_links);
    let without_links = compute(
        DeviceId([3; 32]),
        MatrixInputs {
            local: &windows,
            peer: &no_links_mac,
            paths: &paths,
            toggles: &HashMap::new(),
            peer_allows: None,
        },
    );
    assert!(matches!(
        without_links.state("pc.links"),
        Some(FeatureState::Locked { upgrade }) if upgrade.action == UpgradeAction::UpdateApp(Role::Desktop)
    ));
    // A phone paired with a PC has no PC-pair links: it uses its own.
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);
    let with_phone = compute(
        DeviceId([3; 32]),
        MatrixInputs {
            local: &windows,
            peer: &phone,
            paths: &paths,
            toggles: &HashMap::new(),
            peer_allows: None,
        },
    );
    assert_eq!(
        with_phone.state("pc.links"),
        Some(FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds })
    );
}

#[test]
fn a_phone_and_a_pc_have_no_features_of_two_pcs_or_two_phones() {
    let matrix = matrix(&facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE));
    for id in ["pc.files", "pair.ring"] {
        let unsupported = FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds };
        assert_eq!(matrix.state(id), Some(unsupported), "{id}");
    }
    assert_eq!(matrix.state("device.find_phone"), Some(FeatureState::Available));
}

#[test]
fn macos_desktop_matrix_reflects_supported_and_unsupported_features() {
    const MAC_DESKTOP: &[&str] = &[
        "core.ping",
        "device.battery",
        "device.ring",
        "files.transfer",
        "clip.image",
        "media.remote",
        "link.open",
        "task.notify",
        "camera.continuity",
        "pc.power",
        "photos.show",
        "calls.show",
        "contacts.show",
        "sms.show",
        "toggles.show",
    ];
    let mac = facts(DeviceKind::Desktop, "macos", "15.0", PowerLevel::NotApplicable, MAC_DESKTOP);
    let mut phone_caps = BASIC_PHONE.to_vec();
    phone_caps.extend(["link.open", "storage.read", "storage.write"]);
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Elevated, &phone_caps);
    let m = matrix_with(&phone, &mac, &HashMap::new());

    // Supported macOS features are Available:
    assert_eq!(m.state("device.find_phone"), Some(FeatureState::Available));
    assert_eq!(m.state("device.battery"), Some(FeatureState::Available));
    assert_eq!(m.state("device.pc_actions"), Some(FeatureState::Available));
    assert_eq!(m.state("device.links_to_pc"), Some(FeatureState::Available));
    assert_eq!(m.state("device.links_to_phone"), Some(FeatureState::Available));
    assert_eq!(m.state("camera.continuity"), Some(FeatureState::Available));
    assert_eq!(m.state("files.send"), Some(FeatureState::Available));
    assert_eq!(m.state("files.recent_photos"), Some(FeatureState::Available));
    assert_eq!(m.state("calls.alerts"), Some(FeatureState::Available));
    assert_eq!(m.state("contacts.read"), Some(FeatureState::Available));
    assert_eq!(m.state("toggles.volume"), Some(FeatureState::Available));
    assert_eq!(m.state("clipboard.pc_to_phone"), Some(FeatureState::Available));

    // Unsupported macOS features are NOT Available:
    assert_eq!(
        m.state("mirroring.view"),
        Some(locked(UpgradeAction::UpdateApp(Role::Desktop), Effort::Minutes(2)))
    );
    assert_ne!(m.state("mirroring.control"), Some(FeatureState::Available));
    assert_ne!(m.state("mirroring.app_windows"), Some(FeatureState::Available));
    assert_ne!(m.state("mirroring.audio"), Some(FeatureState::Available));
    assert_eq!(
        m.state("media.pc_control"),
        Some(locked(UpgradeAction::UpdateApp(Role::Desktop), Effort::Minutes(2)))
    );
    // With default toggles, storage is opt-in (toggle off):
    assert_eq!(
        m.state("files.storage"),
        Some(locked(UpgradeAction::EnableDeviceToggle("storage"), Effort::Instant))
    );
    // With storage toggle enabled, missing desktop("storage.mount") locks behind UpdateApp:
    let toggles_with_storage = HashMap::from([("storage".to_owned(), true)]);
    let m_storage = matrix_with(&phone, &mac, &toggles_with_storage);
    assert_eq!(
        m_storage.state("files.storage"),
        Some(locked(UpgradeAction::UpdateApp(Role::Desktop), Effort::Minutes(2)))
    );
    // Browsing the phone's folders in the app needs only the phone's side.
    assert_eq!(m.state("files.browse_phone"), Some(FeatureState::Available));
    assert_eq!(m_storage.state("files.browse_phone"), Some(FeatureState::Available));
    assert_eq!(
        m.state("camera.webcam"),
        Some(locked(UpgradeAction::EnableAddon("vcam"), Effort::Minutes(1)))
    );
}

#[test]
fn a_phone_switch_locks_the_pc_side_only_once_the_phone_says_so() {
    let mut phone_caps = BASIC_PHONE.to_vec();
    phone_caps.extend(["storage.read", "storage.write", "mic.stream", "link.open"]);
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &phone_caps);
    let mut pc_caps = PC.to_vec();
    pc_caps.extend(["storage.mount", "mic.listen"]);
    let pc = facts(DeviceKind::Laptop, "windows", "10.0.26200", PowerLevel::NotApplicable, &pc_caps);
    let toggles: HashMap<String, bool> = [("storage".to_owned(), true)].into();
    let paths = [ConnectionPath::Lan];
    let on_pc = |allows: Option<&BTreeSet<String>>| {
        compute(
            DeviceId([7; 32]),
            MatrixInputs { local: &pc, peer: &phone, paths: &paths, toggles: &toggles, peer_allows: allows },
        )
    };
    // A 0.1.6 phone never says: nothing is claimed.
    assert_eq!(on_pc(None).state("files.storage"), Some(FeatureState::Available));
    // A 0.1.7 phone that hasn't allowed this PC to browse its storage.
    let allows: BTreeSet<String> = ["mic".to_owned(), "links".to_owned()].into();
    let m = on_pc(Some(&allows));
    assert_eq!(
        m.state("files.storage"),
        Some(locked(UpgradeAction::AllowOnPhone("storage"), Effort::Instant))
    );
    assert_eq!(
        m.state("files.browse_phone"),
        Some(locked(UpgradeAction::AllowOnPhone("storage"), Effort::Instant))
    );
    assert_eq!(m.state("media.phone_mic"), Some(FeatureState::Available));
    assert_eq!(m.state("device.links_to_phone"), Some(FeatureState::Available));
    assert_eq!(UpgradeAction::AllowOnPhone("storage").describe(), ("allowOnPhone", "storage".to_owned()));
    // Waiting on the phone comes first, whether this PC's switch is on or off.
    let off: HashMap<String, bool> = HashMap::new();
    let m = compute(
        DeviceId([7; 32]),
        MatrixInputs { local: &pc, peer: &phone, paths: &paths, toggles: &off, peer_allows: Some(&allows) },
    );
    assert_eq!(
        m.state("files.storage"),
        Some(locked(UpgradeAction::AllowOnPhone("storage"), Effort::Instant))
    );
    // On the phone, the phone's own switch decides, whatever the PC says.
    let phone_side = compute(
        DeviceId([7; 32]),
        MatrixInputs {
            local: &phone,
            peer: &pc,
            paths: &paths,
            toggles: &toggles,
            peer_allows: Some(&BTreeSet::new()),
        },
    );
    assert_eq!(phone_side.state("media.phone_mic"), Some(FeatureState::Available));
}

#[test]
fn announced_allows_keep_known_switches_only() {
    let kept = sanitize_allows(["storage".to_owned(), "nope".to_owned(), String::new(), "mic".to_owned()]);
    assert_eq!(kept.into_iter().collect::<Vec<_>>(), ["mic", "storage"]);
}

#[test]
fn a_phone_permission_counts_as_allowed_from_its_capabilities() {
    assert!(phone_permissions("android", &BTreeSet::new()).is_empty(), "never connected: nothing claimed");
    let caps: BTreeSet<String> =
        ["notify.mirror", "call.state", "photos.read"].iter().map(|c| (*c).to_owned()).collect();
    let perms: HashMap<Permission, bool> = phone_permissions("android", &caps).into_iter().collect();
    assert_eq!(perms.get(&Permission::NotificationAccess), Some(&true));
    assert_eq!(perms.get(&Permission::Phone), Some(&true));
    assert_eq!(perms.get(&Permission::Contacts), Some(&false));
    assert_eq!(perms.get(&Permission::Sms), Some(&false));
    assert_eq!(perms.len(), PERMISSION_CAPS.len());
}

/// What the phone turned off for a PC shows there as something to allow on the
/// phone, not as working or as the PC's own switch.
#[test]
fn what_the_phone_turned_off_is_allowed_on_the_phone() {
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Elevated, BASIC_PHONE);
    let toggles = HashMap::new();
    for (off, feature) in [
        ("messages", "messages.sms"),
        ("contacts", "contacts.read"),
        ("photos", "files.recent_photos"),
        ("mirroring", "mirroring.view"),
        ("notifications", "notifications.mirror"),
    ] {
        let allows: BTreeSet<String> = DEVICE_TOGGLES
            .iter()
            .filter(|(name, _)| *name != off)
            .map(|(name, _)| (*name).to_owned())
            .collect();
        let m = compute(
            DeviceId([7; 32]),
            MatrixInputs {
                local: &pc(),
                peer: &phone,
                paths: &[ConnectionPath::Lan],
                toggles: &toggles,
                peer_allows: Some(&allows),
            },
        );
        assert_eq!(
            m.state(feature),
            Some(locked(UpgradeAction::AllowOnPhone(off), Effort::Instant)),
            "{feature}"
        );
    }
}

/// Every capability named in PERMISSION_CAPS unlocks with that
/// permission somewhere in the registry, so the two can't drift apart.
#[test]
fn permission_caps_match_the_registry() {
    for (perm, ids) in PERMISSION_CAPS {
        for id in *ids {
            let unlocked_by = FEATURES.iter().flat_map(|f| f.requires.iter()).find_map(|r| match r {
                Requirement::Cap { role: Role::Phone, id: cap, unlock: Unlock::Permission(p) }
                    if cap == id =>
                {
                    Some(*p)
                }
                _ => None,
            });
            assert_eq!(unlocked_by, Some(*perm), "{id}");
        }
    }
}

/// A HarmonyOS 5+ phone whose system won't run Assist (#541): control
/// from the PC is explained, not offered as an upgrade.
#[test]
fn assist_blocked_phone_says_why_it_cant_be_controlled() {
    let mut caps = BASIC_PHONE.to_vec();
    caps.extend(["os.harmony", "input.assist_blocked"]);
    let m = matrix(&facts(DeviceKind::Phone, "android", "12", PowerLevel::Basic, &caps));
    assert_eq!(
        m.state("mirroring.control"),
        Some(FeatureState::Unsupported { reason: UnsupportedReason::HarmonyOs })
    );
    assert_eq!(UnsupportedReason::HarmonyOs.describe(), "harmonyos");
    // Viewing still works, and features that don't need Assist are untouched.
    assert_eq!(m.state("mirroring.view"), Some(FeatureState::Available));
    assert_eq!(
        m.state("mirroring.app_windows"),
        Some(locked(UpgradeAction::RaisePower(PowerLevel::Elevated), Effort::Minutes(2)))
    );
    // The phone's own matrix agrees.
    let phone = facts(DeviceKind::Phone, "android", "12", PowerLevel::Basic, &caps);
    let paths = [ConnectionPath::Lan];
    let toggles = HashMap::new();
    let own = compute(
        DeviceId([8; 32]),
        MatrixInputs { local: &phone, peer: &pc(), paths: &paths, toggles: &toggles, peer_allows: None },
    );
    assert_eq!(own.state("mirroring.control"), m.state("mirroring.control"));
}

/// The HarmonyOS cap alone changes nothing (HarmonyOS 4 runs Assist as
/// Android does), and input that works anyway (Elevated) wins.
#[test]
fn harmony_phone_keeps_control_where_it_works() {
    let mut caps = BASIC_PHONE.to_vec();
    caps.push("os.harmony");
    let m = matrix(&facts(DeviceKind::Phone, "android", "12", PowerLevel::Basic, &caps));
    assert_eq!(
        m.state("mirroring.control"),
        Some(locked(UpgradeAction::RaisePower(PowerLevel::Assist), Effort::Minutes(1)))
    );

    caps.extend(["input.assist_blocked", "mirror.input"]);
    let m = matrix(&facts(DeviceKind::Phone, "android", "12", PowerLevel::Elevated, &caps));
    assert_eq!(m.state("mirroring.control"), Some(FeatureState::Available));
}

/// Mirroring switched off for the phone: still Unsupported, since turning
/// the switch on wouldn't make control work.
#[test]
fn assist_blocked_wins_over_a_switch_that_is_off() {
    let mut caps = BASIC_PHONE.to_vec();
    caps.push("input.assist_blocked");
    let toggles = HashMap::from([("mirroring".to_owned(), false)]);
    let m =
        matrix_with(&facts(DeviceKind::Phone, "android", "12", PowerLevel::Basic, &caps), &pc(), &toggles);
    assert_eq!(
        m.state("mirroring.control"),
        Some(FeatureState::Unsupported { reason: UnsupportedReason::HarmonyOs })
    );
}

#[test]
fn restart_screen_off_and_brightness_work_only_with_a_pc_that_offers_them() {
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);
    let older = facts(DeviceKind::Desktop, "linux", "6.12", PowerLevel::NotApplicable, &["pc.power"]);
    let m = matrix_with(&phone, &older, &HashMap::new());
    assert_eq!(m.state("device.pc_actions"), Some(FeatureState::Available));
    for id in ["device.pc_restart", "device.pc_screen_off", "device.pc_brightness"] {
        assert_eq!(
            m.state(id),
            Some(locked(UpgradeAction::UpdateApp(Role::Desktop), Effort::Minutes(2))),
            "{id}"
        );
    }

    let offers = facts(
        DeviceKind::Desktop,
        "linux",
        "6.12",
        PowerLevel::NotApplicable,
        &["pc.power", crate::PC_RESTART, crate::PC_SCREEN_OFF, crate::PC_BRIGHTNESS],
    );
    let m = matrix_with(&phone, &offers, &HashMap::new());
    assert_eq!(m.state("device.pc_restart"), Some(FeatureState::Available));
    assert_eq!(m.state("device.pc_screen_off"), Some(FeatureState::Available));
    assert_eq!(m.state("device.pc_brightness"), Some(FeatureState::Available));

    // PC actions turned off for this phone turn both off too.
    let off = HashMap::from([("pc_actions".to_owned(), false)]);
    let m = matrix_with(&phone, &offers, &off);
    for id in ["device.pc_restart", "device.pc_screen_off", "device.pc_brightness"] {
        assert_eq!(
            m.state(id),
            Some(locked(UpgradeAction::EnableDeviceToggle("pc_actions"), Effort::Instant)),
            "{id}"
        );
    }
}

#[test]
fn phone_screen_as_webcam_needs_a_pc_with_camera_screen_and_both_toggles() {
    let mut new_pc_caps = PC.to_vec();
    new_pc_caps.push(crate::WEBCAM_SCREEN);
    let new_pc = facts(DeviceKind::Laptop, "windows", "10.0.26200", PowerLevel::NotApplicable, &new_pc_caps);
    // A 0.1.6 phone: it shares its screen (`mirror.capture`) and knows
    // nothing of `camera.screen`, which it doesn't need.
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);

    // A PC without `camera.screen` (0.1.6) doesn't offer it.
    let m = matrix_with(&phone, &pc(), &HashMap::new());
    assert_eq!(
        m.state("camera.webcam_screen"),
        Some(locked(UpgradeAction::UpdateApp(Role::Desktop), Effort::Minutes(2)))
    );

    let m = matrix_with(&phone, &new_pc, &HashMap::new());
    assert_eq!(m.state("camera.webcam_screen"), Some(FeatureState::Available));

    // A phone that can't share its screen.
    let caps: Vec<&str> = BASIC_PHONE.iter().copied().filter(|c| *c != "mirror.capture").collect();
    let no_capture = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &caps);
    let m = matrix_with(&no_capture, &new_pc, &HashMap::new());
    assert_eq!(
        m.state("camera.webcam_screen"),
        Some(locked(UpgradeAction::UpdateApp(Role::Phone), Effort::Minutes(2)))
    );

    let webcam_off = HashMap::from([("webcam".to_owned(), false)]);
    let m = matrix_with(&phone, &new_pc, &webcam_off);
    assert_eq!(
        m.state("camera.webcam_screen"),
        Some(locked(UpgradeAction::EnableDeviceToggle("webcam"), Effort::Instant))
    );

    let mirroring_off = HashMap::from([("mirroring".to_owned(), false)]);
    let m = matrix_with(&phone, &new_pc, &mirroring_off);
    assert_eq!(
        m.state("camera.webcam_screen"),
        Some(locked(UpgradeAction::EnableDeviceToggle("mirroring"), Effort::Instant))
    );
}

// ---- Pins (W0-CAP-PIN): the exact capability IDs as of this version ----
//
// Golden lists, written out by hand, of what the core announces for each
// kind of device and what the registry asks of each side. Renaming,
// adding, dropping or moving one ID fails them. None of these lists
// depends on the OS the core is built for (no `cfg(target_os)` touches
// them), so the same lists hold on Windows, macOS, Linux and Android; what
// differs by OS is the peer's OS at run time, pinned below per PC OS.

/// Fails with the actual lines, ready to paste, when they differ.
fn assert_lines(what: &str, actual: &[String], expected: &[&str]) {
    if actual != expected {
        let pasted: String = actual.iter().map(|l| format!("            {l:?},\n")).collect();
        panic!("{what} changed; it is now:\n{pasted}");
    }
}

fn local_state(kind: DeviceKind, os: &str, adb: bool, extra: &[&str]) -> crate::node::LocalState {
    crate::node::LocalState {
        app_version: "0.0.0-test".into(),
        device: DeviceInfo {
            name: "Test".into(),
            kind,
            os: os.into(),
            os_ver: String::new(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
            app: None,
        },
        install_key: None,
        account: None,
        computer: None,
        power: PowerLevel::NotApplicable,
        extra_capabilities: extra.iter().map(|c| (*c).to_owned()).collect(),
        battery: None,
        adb,
        bluetooth_link: false,
    }
}

#[test]
fn pinned_capabilities_each_kind_of_device_announces() {
    const PHONE: &[&str] = &[
        "core.ping",
        "device.battery",
        "device.ring",
        "files.transfer",
        "clip.image",
        "clip.no_history",
        "media.remote",
        "link.open",
        "task.notify",
        "update.hint",
        "mirror.pace",
        "diag.report",
        "diag.link",
        "notify.hide",
        "notify.posted.same_pictures",
        "notify.chat_id",
        "chat.messages",
        "presence.knows-sleep",
        "link.rest",
        "beacon.rotating",
        "proximity",
        "beacon.proximity",
        "beacon.uuid",
        "proximity.ask",
    ];
    const PC: &[&str] = &[
        "core.ping",
        "device.battery",
        "device.ring",
        "files.transfer",
        "clip.image",
        "clip.no_history",
        "media.remote",
        "link.open",
        "task.notify",
        "update.hint",
        "mirror.pace",
        "diag.report",
        "diag.link",
        "notify.hide",
        "notify.posted.same_pictures",
        "notify.chat_id",
        "chat.messages",
        "presence.knows-sleep",
        "link.rest",
        "camera.continuity",
        "proximity",
    ];
    const SERVER: &[&str] = &[
        "core.ping",
        "device.ring",
        "files.transfer",
        "update.hint",
        "diag.link",
        // A sleeping phone pairs with it like with any PC.
        "presence.knows-sleep",
        "link.rest",
    ];
    let with = |base: &[&str], more: &[&str]| -> Vec<String> {
        base.iter().chain(more).map(|c| (*c).to_owned()).collect()
    };
    // (case, kind, os, adb, extras, expected)
    type Case<'a> = (&'a str, DeviceKind, &'a str, bool, &'a [&'a str], Vec<String>);
    let cases: &[Case<'_>] = &[
        ("phone", DeviceKind::Phone, "android", false, &[], with(PHONE, &[])),
        ("tablet", DeviceKind::Tablet, "android", false, &[], with(PHONE, &[])),
        ("unknown kind on android", DeviceKind::Unknown, "android", false, &[], with(PC, &[])),
        ("windows desktop", DeviceKind::Desktop, "windows", false, &[], with(PC, &[])),
        ("macos laptop", DeviceKind::Laptop, "macos", false, &[], with(PC, &[])),
        ("linux desktop", DeviceKind::Desktop, "linux", false, &[], with(PC, &[])),
        ("unknown kind on linux", DeviceKind::Unknown, "linux", false, &[], with(PC, &[])),
        ("linux server", DeviceKind::Server, "linux", false, &[], with(SERVER, &[])),
        // Watching adb for USB phones adds what it does over adb.
        (
            "pc watching adb",
            DeviceKind::Desktop,
            "windows",
            true,
            &[],
            with(PC, &["elevated.usb", "adb.proof"]),
        ),
        // The app's own extras follow, once each.
        (
            "pc with extras",
            DeviceKind::Desktop,
            "windows",
            false,
            &["camera.continuity", "media.control", "media.control"],
            with(PC, &["media.control"]),
        ),
    ];
    for (what, kind, os, adb, extra, expected) in cases {
        let state = local_state(*kind, os, *adb, extra);
        let caps = state.capabilities();
        let expected: Vec<&str> = expected.iter().map(String::as_str).collect();
        assert_lines(what, &caps, &expected);
        for cap in &caps {
            assert!(state.offers(cap), "{what}: offers {cap}");
        }
    }
    // An app that keeps a Bluetooth link up with paired devices.
    for (kind, os, expected) in [
        (DeviceKind::Phone, "android", with(PHONE, &["link.bluetooth"])),
        (DeviceKind::Desktop, "windows", with(PC, &["link.bluetooth"])),
    ] {
        let mut state = local_state(kind, os, false, &[]);
        state.bluetooth_link = true;
        let expected: Vec<&str> = expected.iter().map(String::as_str).collect();
        assert_lines("with a Bluetooth link", &state.capabilities(), &expected);
        assert!(
            state.offers("link.bluetooth") && !local_state(kind, os, false, &[]).offers("link.bluetooth")
        );
    }
    // What a node starts with unless the app says otherwise (`NodeConfig::new`).
    let config =
        crate::NodeConfig::new("data", local_state(DeviceKind::Desktop, "windows", false, &[]).device, "0");
    assert_lines("NodeConfig default extras", &config.capabilities, &["camera.continuity"]);
}

/// One line per feature: the capability IDs it asks of each side, and of
/// its weaker partial set after `|`.
fn registry_lines(list: &[FeatureDef]) -> Vec<String> {
    list.iter()
        .map(|def| {
            let mut line = format!("{}:{}", def.id, requirement_caps(def.requires));
            if let Some(partial) = def.partial {
                line.push_str(&format!(" | {}:{}", partial.limit, requirement_caps(partial.requires)));
            }
            line
        })
        .collect()
}

fn requirement_caps(requires: &[Requirement]) -> String {
    requires
        .iter()
        .filter_map(|req| match *req {
            Requirement::Cap { role: Role::Phone, id, .. } => Some(format!(" phone={id}")),
            Requirement::Cap { role: Role::Desktop, id, .. } => Some(format!(" desktop={id}")),
            Requirement::Peer { id, .. } => Some(format!(" peer={id}")),
            Requirement::Here { id, .. } => Some(format!(" here={id}")),
            _ => None,
        })
        .collect()
}

#[test]
fn pinned_capabilities_the_registry_asks_of_each_side() {
    assert_lines(
        "FEATURES",
        &registry_lines(FEATURES),
        &[
            "device.find_phone: phone=device.ring",
            "device.battery: phone=device.battery",
            "device.unlock: phone=unlock.key desktop=unlock.pc",
            "device.unlock_from_phone: phone=unlock.key desktop=unlock.pc.from-phone",
            "device.pc_actions: desktop=pc.power",
            "device.pc_hibernate: desktop=pc.power.hibernate",
            "device.pc_shutdown: desktop=pc.power.shutdown",
            "device.pc_restart: desktop=pc.power.restart",
            "device.pc_screen_off: desktop=pc.power.screen-off",
            "device.pc_brightness: desktop=pc.brightness",
            "device.links_to_pc: desktop=link.open",
            "device.links_to_phone: phone=link.open",
            "device.wifi_share: phone=wifi.join desktop=wifi.join",
            "toggles.dnd: phone=toggles.dnd desktop=toggles.show",
            "toggles.ringer: phone=toggles.ringer phone=toggles.dnd desktop=toggles.show | toggles.limit.silent: phone=toggles.ringer desktop=toggles.show",
            "toggles.flashlight: phone=toggles.flashlight desktop=toggles.show",
            "toggles.volume: phone=toggles.volume desktop=toggles.show",
            "toggles.volumes: phone=toggles.volumes desktop=toggles.show",
            "toggles.brightness: phone=toggles.brightness desktop=toggles.show",
            "toggles.auto_brightness: phone=toggles.brightness phone=toggles.auto_brightness desktop=toggles.show",
            "toggles.wifi: phone=toggles.wifi desktop=toggles.show",
            "toggles.bluetooth: phone=toggles.bluetooth desktop=toggles.show",
            "toggles.location: phone=toggles.location desktop=toggles.show",
            "notifications.mirror: phone=notify.mirror",
            "notifications.reply: phone=notify.reply",
            "notifications.sensitive: phone=notify.sensitive",
            "messages.sms: phone=sms.read phone=sms.send",
            "messages.backup: phone=backup.read desktop=backup.show",
            "contacts.backup: phone=backup.contacts desktop=backup.contacts.show phone=contacts.read",
            "calls.alerts: phone=call.state",
            "calls.control: phone=call.state phone=call.control",
            "calls.log: phone=call.log",
            "calls.dial: phone=call.dial",
            "calls.audio: phone=call.control phone=call.audio",
            "calls.audio_app: phone=call.audio.app desktop=call.audio.app",
            "calls.audio_test: phone=call.audio.test",
            "contacts.read: phone=contacts.read",
            "clipboard.pc_to_phone: phone=clip.write",
            "clipboard.auto_phone_to_pc: phone=clip.read.auto | clipboard.limit.manual: phone=clip.share",
            "files.send: phone=files.transfer desktop=files.transfer",
            "files.recent_photos: phone=photos.read",
            "files.recordings: phone=files.transfer desktop=recorder",
            "files.storage: phone=storage.read phone=storage.write desktop=storage.mount",
            "files.browse_phone: phone=storage.read",
            "mirroring.view: phone=mirror.capture desktop=mirror.view",
            "mirror.windows: desktop=mirror.windows phone=mirror.view",
            "mirror.camera: desktop=mirror.camera phone=mirror.view",
            "mirroring.control: phone=mirror.capture phone=mirror.input desktop=mirror.view",
            "mirroring.app_windows: phone=mirror.virtual_display desktop=mirror.view",
            "mirroring.audio: phone=mirror.audio desktop=mirror.listen | mirroring.limit.audio_some_apps: phone=mirror.audio.playback desktop=mirror.listen",
            "mirroring.app_uninstall: phone=mirror.apps.uninstall",
            "mirroring.app_manage: phone=mirror.apps.manage",
            "mirroring.app_list_all: phone=mirror.apps.all",
            "mirroring.key_mapping: phone=mirror.capture phone=mirror.touch.multi desktop=mirror.view",
            "mirroring.view_from_phone: phone=mirror.capture desktop=mirror.view.ask",
            "mirroring.sound_from_phone: phone=mirror.sound desktop=mirror.listen.ask",
            "mirroring.sound: phone=mirror.sound desktop=mirror.listen",
            "media.phone_control: phone=media.control desktop=media.remote",
            "media.pc_control: desktop=media.control phone=media.remote",
            "media.play_on_phone: desktop=media.stream phone=media.watch",
            "media.pc_audio: desktop=pc.audio",
            "camera.webcam: phone=camera.stream desktop=camera.virtual desktop=addon.vcam",
            "camera.webcam_screen: phone=mirror.capture desktop=camera.screen desktop=camera.virtual desktop=mirror.view",
            "media.phone_mic: phone=mic.stream desktop=mic.listen",
            "camera.continuity: phone=camera.capture desktop=camera.continuity",
            "input.remote: desktop=input.inject",
            "input.gamepad: desktop=input.gamepad",
            "input.gestures: desktop=input.gestures",
            "input.hold: desktop=input.hold",
            "input.magnifier: desktop=input.magnifier",
            "input.deck: desktop=deck.actions",
            "input.pen: desktop=mirror.pen",
            "remote.pc_files: desktop=files.browse",
        ],
    );
    // `device.unlock` with a Linux PC asks these instead (`evaluate`).
    let linux_unlock =
        vec![format!("device.unlock on linux:{}", requirement_caps(LINUX_UNLOCK_REQUIREMENTS))];
    assert_lines(
        "LINUX_UNLOCK_REQUIREMENTS",
        &linux_unlock,
        &["device.unlock on linux: phone=unlock.linux.key desktop=unlock.linux.pc"],
    );
    // And `device.unlock_from_phone` with a Linux PC and an iPhone these.
    let linux_from_phone = vec![format!(
        "device.unlock_from_phone on linux:{}",
        requirement_caps(LINUX_UNLOCK_FROM_PHONE_REQUIREMENTS)
    )];
    assert_lines(
        "LINUX_UNLOCK_FROM_PHONE_REQUIREMENTS",
        &linux_from_phone,
        &["device.unlock_from_phone on linux: phone=unlock.linux.key desktop=unlock.linux.from-phone"],
    );
    assert_lines(
        "ANDROID_PAIR_FEATURES",
        &registry_lines(ANDROID_PAIR_FEATURES),
        &[
            "pair.battery: peer=device.battery",
            "pair.ring: peer=device.ring",
            "pair.notifications: peer=notify.mirror here=notify.show",
            "pair.clipboard: peer=clip.write",
            "pair.files: peer=files.transfer",
            "pair.links: peer=link.open",
            "pair.control: peer=input.inject",
            "pair.screen: peer=mirror.capture.phone here=mirror.view.phone",
        ],
    );
    assert_lines(
        "DESKTOP_PAIR_FEATURES",
        &registry_lines(DESKTOP_PAIR_FEATURES),
        &[
            "pc.battery: peer=device.battery",
            "pc.ring: peer=device.ring",
            "pc.clipboard: peer=clip.write",
            "pc.files: peer=files.transfer",
            "pc.links: peer=link.open",
            "pc.screen: peer=mirror.capture.pc here=mirror.view",
        ],
    );
    let headless: Vec<String> =
        HEADLESS_FEATURES.iter().map(|(id, cap)| format!("{id}: server={}", cap.unwrap_or("-"))).collect();
    assert_lines(
        "HEADLESS_FEATURES",
        &headless,
        &[
            "device.find_phone: server=-",
            "device.battery: server=-",
            "device.links_to_phone: server=-",
            "clipboard.pc_to_phone: server=-",
            "clipboard.auto_phone_to_pc: server=clip.write",
            "files.send: server=-",
        ],
    );
    let permissions: Vec<String> =
        PERMISSION_CAPS.iter().map(|(p, ids)| format!("{}: {}", p.as_str(), ids.join(","))).collect();
    assert_lines(
        "PERMISSION_CAPS",
        &permissions,
        &[
            "notification_access: notify.mirror,notify.reply,media.control",
            "phone: call.state,call.control,call.log,call.dial",
            "contacts: contacts.read",
            "sms: sms.read,sms.send",
            "photos: photos.read",
            "storage: storage.read,storage.write",
            "camera: camera.stream",
            "dnd_access: toggles.dnd",
            "write_settings: toggles.brightness",
        ],
    );
}

/// `docs/protocol/capabilities.json`, the list the capability constants are
/// made from (`cargo xtask capabilities`), against the core itself: every ID
/// the core announces for each kind of device and OS is listed as sent by
/// it, the features that ask an ID of a side are exactly its `needed_by`,
/// and the permission it comes with is its `permission`. (The IDs the apps
/// add are held against their own pins by `cargo xtask capabilities`.)
#[test]
fn the_capability_list_matches_the_core() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/protocol/capabilities.json");
    let source = std::fs::read_to_string(&path).expect("docs/protocol/capabilities.json");
    let json: serde_json::Value = serde_json::from_str(&source).expect("capabilities.json is JSON");
    let strings = |value: &serde_json::Value| -> BTreeSet<String> {
        value.as_array().into_iter().flatten().map(|v| v.as_str().expect("a string").to_owned()).collect()
    };
    let mut ids = Vec::new();
    let mut sent_by = BTreeMap::new();
    let mut needed_by = BTreeMap::new();
    let mut permissions = BTreeMap::new();
    for cap in json["capabilities"].as_array().expect("a list of capabilities") {
        let id = cap["id"].as_str().expect("an ID").to_owned();
        ids.push(id.clone());
        sent_by.insert(id.clone(), strings(&cap["sent_by"]));
        let needs = strings(&cap["needed_by"]);
        if !needs.is_empty() {
            needed_by.insert(id.clone(), needs);
        }
        if let Some(permission) = cap["permission"].as_str() {
            permissions.insert(id, permission.to_owned());
        }
    }
    // The generated constants are the list's IDs, in its order.
    assert_eq!(nectarlink_protocol::capabilities::ALL, ids, "run `cargo xtask capabilities`");

    for (kind, os, sender) in [
        (DeviceKind::Phone, "android", "phone/android"),
        (DeviceKind::Tablet, "android", "phone/android"),
        (DeviceKind::Phone, "ios", "phone/ios"),
        (DeviceKind::Desktop, "windows", "pc/windows"),
        (DeviceKind::Laptop, "windows", "pc/windows"),
        (DeviceKind::Desktop, "linux", "pc/linux"),
        (DeviceKind::Laptop, "macos", "pc/macos"),
        (DeviceKind::Desktop, "macos", "pc/macos"),
        (DeviceKind::Server, "linux", "server"),
        (DeviceKind::Server, "windows", "server"),
    ] {
        // Only a PC watches adb for USB phones.
        let pc = matches!(kind, DeviceKind::Desktop | DeviceKind::Laptop);
        for adb in if pc { &[false, true][..] } else { &[false] } {
            for cap in local_state(kind, os, *adb, &[]).capabilities() {
                let listed = sent_by.get(&cap).is_some_and(|senders| senders.contains(sender));
                assert!(
                    listed,
                    "the core announces {cap} for {kind:?} on {os}: list {sender} in its sent_by"
                );
            }
        }
    }

    // What each feature asks of each side, as "<feature>: <side>".
    let mut expected: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut need = |feature: &str, requires: &[Requirement]| {
        for req in requires {
            let (side, id) = match *req {
                Requirement::Cap { role: Role::Phone, id, .. } => ("phone", id),
                Requirement::Cap { role: Role::Desktop, id, .. } => ("desktop", id),
                Requirement::Peer { id, .. } => ("peer", id),
                Requirement::Here { id, .. } => ("here", id),
                _ => continue,
            };
            expected.entry(id.to_owned()).or_default().insert(format!("{feature}: {side}"));
        }
    };
    for def in FEATURES.iter().chain(ANDROID_PAIR_FEATURES).chain(DESKTOP_PAIR_FEATURES) {
        need(def.id, def.requires);
        if let Some(partial) = def.partial {
            need(partial.limit, partial.requires);
        }
    }
    need("device.unlock on linux", LINUX_UNLOCK_REQUIREMENTS);
    need("device.unlock_from_phone on linux", LINUX_UNLOCK_FROM_PHONE_REQUIREMENTS);
    for (feature, cap) in HEADLESS_FEATURES {
        if let Some(cap) = cap {
            expected.entry((*cap).to_owned()).or_default().insert(format!("{feature}: server"));
        }
    }
    assert_eq!(needed_by, expected, "needed_by in capabilities.json");

    let expected: BTreeMap<String, String> = PERMISSION_CAPS
        .iter()
        .flat_map(|(p, caps)| caps.iter().map(|cap| ((*cap).to_owned(), p.as_str().to_owned())))
        .collect();
    assert_eq!(permissions, expected, "permission in capabilities.json");
}

/// The states of `list`'s features, one line per state with its features.
fn state_lines(m: &CapabilityMatrix, list: &[FeatureDef]) -> Vec<String> {
    let mut by_state: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for def in list {
        let state = match m.state(def.id).expect("every feature has a state") {
            FeatureState::Available => "available".to_owned(),
            FeatureState::Partial { limit, upgrade } => {
                format!("partial {limit} {:?}", upgrade.map(|u| u.action))
            }
            FeatureState::Locked { upgrade } => format!("locked {:?}", upgrade.action),
            FeatureState::Unsupported { reason } => format!("unsupported {reason:?}"),
        };
        by_state.entry(state).or_default().push(def.id);
    }
    by_state.into_iter().map(|(state, ids)| format!("{state}: {}", ids.join(" "))).collect()
}

/// A peer that announced no capabilities at all (an old app, or one not
/// heard from yet): nothing is claimed for it, and each PC OS shows the
/// same phone the states below.
#[test]
fn pinned_states_for_a_peer_that_announced_nothing() {
    assert!(sanitize_capabilities(Vec::<String>::new()).is_empty());
    assert!(phone_permissions("android", &BTreeSet::new()).is_empty());

    // The same on every PC OS.
    const SILENT_PHONE_ON_A_PC: &[&str] = &[
        "available: device.links_to_pc",
        "locked EnableDeviceToggle(\"backup\"): messages.backup",
        "locked EnableDeviceToggle(\"contacts_backup\"): contacts.backup",
        "locked EnableDeviceToggle(\"unlock\"): device.unlock device.unlock_from_phone",
        "locked EnablePath(Relay): remote.pc_files",
        "locked GrantPermission(Camera): camera.webcam camera.continuity",
        "locked GrantPermission(Contacts): contacts.read",
        "locked GrantPermission(DoNotDisturb): toggles.dnd toggles.ringer",
        "locked GrantPermission(NotificationAccess): notifications.mirror notifications.reply media.phone_control",
        "locked GrantPermission(Phone): calls.alerts calls.control calls.log calls.dial calls.audio",
        "locked GrantPermission(Photos): files.recent_photos",
        "locked GrantPermission(Sms): messages.sms",
        "locked GrantPermission(Storage): files.storage files.browse_phone",
        "locked GrantPermission(WriteSettings): toggles.brightness toggles.auto_brightness",
        "locked RaisePower(Assist): mirroring.control",
        "locked RaisePower(Elevated): toggles.wifi toggles.bluetooth toggles.location notifications.sensitive calls.audio_app clipboard.auto_phone_to_pc mirroring.app_windows mirroring.audio mirroring.app_uninstall mirroring.app_manage mirroring.app_list_all",
        "locked UpdateApp(Desktop): device.pc_actions device.pc_hibernate device.pc_shutdown device.pc_restart device.pc_screen_off device.pc_brightness mirror.windows mirror.camera media.pc_control media.play_on_phone media.pc_audio input.remote input.gamepad input.gestures input.hold input.magnifier input.deck input.pen",
        "locked UpdateApp(Phone): device.find_phone device.battery device.links_to_phone device.wifi_share toggles.volume toggles.volumes calls.audio_test clipboard.pc_to_phone files.send files.recordings mirroring.view mirroring.key_mapping mirroring.view_from_phone mirroring.sound_from_phone mirroring.sound camera.webcam_screen media.phone_mic",
        "unsupported NotOnThisDevice: toggles.flashlight",
    ];
    let silent_phone = facts(DeviceKind::Phone, "android", "", PowerLevel::Basic, &[]);
    for (os, os_ver) in [("windows", "10.0.26200"), ("macos", "15.0"), ("linux", "6.12")] {
        let kind = if os == "macos" { DeviceKind::Laptop } else { DeviceKind::Desktop };
        let announced = local_state(kind, os, false, &[]).capabilities();
        let caps: Vec<&str> = announced.iter().map(String::as_str).collect();
        let pc = facts(kind, os, os_ver, PowerLevel::NotApplicable, &caps);
        let m = matrix_with(&silent_phone, &pc, &HashMap::new());
        assert_lines(
            &format!("a silent phone seen from {os}"),
            &state_lines(&m, FEATURES),
            SILENT_PHONE_ON_A_PC,
        );
    }

    let announced = local_state(DeviceKind::Phone, "android", false, &[]).capabilities();
    let caps: Vec<&str> = announced.iter().map(String::as_str).collect();
    let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &caps);
    // The same whatever OS the silent PC says it runs.
    const SILENT_PC_ON_A_PHONE: &[&str] = &[
        "available: device.find_phone device.battery device.links_to_phone",
        "locked EnableDeviceToggle(\"backup\"): messages.backup",
        "locked EnableDeviceToggle(\"contacts_backup\"): contacts.backup",
        "locked EnableDeviceToggle(\"unlock\"): device.unlock device.unlock_from_phone",
        "locked EnablePath(Relay): remote.pc_files",
        "locked GrantPermission(Camera): camera.webcam camera.continuity",
        "locked GrantPermission(Contacts): contacts.read",
        "locked GrantPermission(DoNotDisturb): toggles.dnd toggles.ringer",
        "locked GrantPermission(NotificationAccess): notifications.mirror notifications.reply media.phone_control",
        "locked GrantPermission(Phone): calls.alerts calls.control calls.log calls.dial calls.audio",
        "locked GrantPermission(Photos): files.recent_photos",
        "locked GrantPermission(Sms): messages.sms",
        "locked GrantPermission(Storage): files.storage files.browse_phone",
        "locked GrantPermission(WriteSettings): toggles.brightness toggles.auto_brightness",
        "locked RaisePower(Assist): mirroring.control",
        "locked RaisePower(Elevated): toggles.wifi toggles.bluetooth toggles.location notifications.sensitive calls.audio_app clipboard.auto_phone_to_pc mirroring.app_windows mirroring.audio mirroring.app_uninstall mirroring.app_manage mirroring.app_list_all",
        "locked UpdateApp(Desktop): device.pc_actions device.pc_hibernate device.pc_shutdown device.pc_restart device.pc_screen_off device.pc_brightness device.links_to_pc files.send files.recordings mirror.windows mirror.camera media.pc_control media.play_on_phone media.pc_audio input.remote input.gamepad input.gestures input.hold input.magnifier input.deck input.pen",
        "locked UpdateApp(Phone): device.wifi_share toggles.volume toggles.volumes calls.audio_test clipboard.pc_to_phone mirroring.view mirroring.key_mapping mirroring.view_from_phone mirroring.sound_from_phone mirroring.sound camera.webcam_screen media.phone_mic",
        "unsupported NotOnThisDevice: toggles.flashlight",
    ];
    for os in ["windows", "macos", "linux"] {
        let silent_pc = facts(DeviceKind::Desktop, os, "", PowerLevel::NotApplicable, &[]);
        let paths = [ConnectionPath::Lan];
        let m = compute(
            DeviceId([8; 32]),
            MatrixInputs {
                local: &phone,
                peer: &silent_pc,
                paths: &paths,
                toggles: &HashMap::new(),
                peer_allows: None,
            },
        );
        assert_lines(
            &format!("a silent {os} PC seen from a phone"),
            &state_lines(&m, FEATURES),
            SILENT_PC_ON_A_PHONE,
        );
    }
}
