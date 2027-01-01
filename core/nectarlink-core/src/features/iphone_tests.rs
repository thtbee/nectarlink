// SPDX-License-Identifier: MPL-2.0
//! The matrix with an iPhone: nothing it can't do is offered, and every
//! feature is sorted for it.

use super::{iphone::*, *};

/// What the first iPhone app announces.
const IPHONE: &[&str] = &[
    "core.ping",
    "device.battery",
    "device.ring",
    "files.transfer",
    "clip.write",
    "clip.share",
    "clip.image",
    "link.open",
    "media.remote",
    "task.notify",
    "chat.messages",
    "beacon.rotating",
    "presence.sleeps",
    "photos.backup",
    "photos.read",
    "photos.stream",
    "photos.delete.ask",
    "photos.place",
    "photos.trash-check",
    "contacts.read",
    "backup.contacts",
    "unlock.key",
    "unlock.linux.key",
    "perm.ask",
];

/// Every capability a feature asks of a PC, so only the phone can be in the way.
fn whole_pc(os: &str, os_ver: &str) -> DeviceFacts {
    // Only Linux can be an iPhone's hands-free set.
    let offers = |c: &&&str| **c != "bridge.ios.calls" || os == "linux";
    let caps =
        nectarlink_protocol::capabilities::ALL.iter().filter(offers).map(|c| (*c).to_owned()).collect();
    DeviceFacts {
        kind: DeviceKind::Desktop,
        os: os.into(),
        os_ver: os_ver.into(),
        caps,
        power: PowerLevel::NotApplicable,
        bridge: BridgeState::default(),
    }
}

fn windows() -> DeviceFacts {
    whole_pc("windows", "10.0.26200")
}

fn iphone(kind: DeviceKind, more: &[&str]) -> DeviceFacts {
    DeviceFacts {
        kind,
        os: OS.into(),
        os_ver: "26.2".into(),
        caps: IPHONE.iter().chain(more).map(|c| (*c).to_owned()).collect(),
        power: PowerLevel::NotApplicable,
        bridge: BridgeState::default(),
    }
}

fn android() -> DeviceFacts {
    let caps =
        ["device.battery", "device.ring", "notify.mirror", "notify.show", "clip.write", "files.transfer"];
    DeviceFacts {
        kind: DeviceKind::Phone,
        os: "android".into(),
        os_ver: "16".into(),
        caps: caps.iter().chain(&["link.open", "input.inject"]).map(|c| (*c).to_owned()).collect(),
        power: PowerLevel::Elevated,
        bridge: BridgeState::default(),
    }
}

/// Every switch on, so none of them is in the way.
fn all_on() -> HashMap<String, bool> {
    DEVICE_TOGGLES.iter().map(|(name, _)| ((*name).to_owned(), true)).collect()
}

fn pair(local: &DeviceFacts, peer: &DeviceFacts) -> CapabilityMatrix {
    let paths = [ConnectionPath::Lan, ConnectionPath::Relay];
    compute(
        DeviceId([9; 32]),
        MatrixInputs { local, peer, paths: &paths, toggles: &all_on(), peer_allows: None },
    )
}

const NEVER: Option<FeatureState> =
    Some(FeatureState::Unsupported { reason: UnsupportedReason::NotOnIphone });
const LATER: Option<FeatureState> =
    Some(FeatureState::Unsupported { reason: UnsupportedReason::NotYetOnIphone });

/// What works with the first iPhone app. A feature that's added belongs here,
/// in `IPHONE_NEVER` or in `IPHONE_LATER`.
const WORKS: &[&str] = &[
    "device.find_phone",
    "device.battery",
    "device.pc_actions",
    "device.pc_hibernate",
    "device.pc_shutdown",
    "device.pc_restart",
    "device.pc_screen_off",
    "device.links_to_pc",
    "device.links_to_phone",
    "clipboard.pc_to_phone",
    "clipboard.auto_phone_to_pc",
    "files.send",
    "media.pc_control",
    "media.pc_audio",
    "input.remote",
    "input.gestures",
    "input.deck",
    "files.recent_photos",
    "contacts.read",
    "contacts.backup",
    "device.unlock",
    "device.unlock_from_phone",
];

#[test]
fn every_feature_is_sorted_for_an_iphone_once() {
    let sorted: Vec<&str> =
        WORKS.iter().chain(IPHONE_NEVER).copied().chain(IPHONE_LATER.iter().map(|(id, _)| *id)).collect();
    let once: BTreeSet<&str> = sorted.iter().copied().collect();
    assert_eq!(sorted.len(), once.len(), "a feature is in two lists");
    let all: BTreeSet<&str> = FEATURES.iter().map(|def| def.id).collect();
    assert_eq!(once, all, "sort the feature for the iPhone too: it works, never does, or comes later");
}

#[test]
fn an_iphone_gets_what_works_and_the_reason_for_the_rest() {
    for kind in [DeviceKind::Phone, DeviceKind::Tablet, DeviceKind::Unknown] {
        let m = pair(&windows(), &iphone(kind, &[]));
        for id in WORKS {
            let expected = if *id == "clipboard.auto_phone_to_pc" {
                // Its one-tap form, and nothing that would make it automatic.
                FeatureState::Partial { limit: "clipboard.limit.manual", upgrade: None }
            } else {
                FeatureState::Available
            };
            assert_eq!(m.state(id), Some(expected), "{id} on {kind:?}");
        }
        for id in IPHONE_NEVER {
            assert_eq!(m.state(id), NEVER, "{id}");
        }
        for (id, _) in IPHONE_LATER.iter().filter(|(id, _)| !OVER_BLUETOOTH.contains(id)) {
            assert_eq!(m.state(id), LATER, "{id}");
        }
    }
}

/// What an iPhone gives over Bluetooth.
const OVER_BLUETOOTH: &[&str] = &[
    "notifications.mirror",
    "calls.alerts",
    "calls.control",
    "media.phone_control",
    "messages.sms",
    "calls.log",
];

fn bridged(ancs: BridgePart, ams: BridgePart) -> DeviceFacts {
    let bridge =
        BridgeState { ancs, ams, battery: BridgePart::On, map: ancs, pbap: ancs, hfp: BridgePart::Off };
    DeviceFacts { bridge, ..iphone(DeviceKind::Phone, &[]) }
}

#[test]
fn what_comes_over_bluetooth_is_set_up_once_for_each_iphone() {
    let action = |m: &CapabilityMatrix, id: &str| match m.state(id) {
        Some(FeatureState::Locked { upgrade }) => Some(upgrade.action),
        _ => None,
    };
    let pc = windows();
    for part in [BridgePart::Off, BridgePart::Setup, BridgePart::Blocked] {
        let m = pair(&pc, &bridged(part, part));
        for id in OVER_BLUETOOTH {
            assert_eq!(action(&m, id), Some(UpgradeAction::SetUpBluetooth), "{id} {part:?}");
        }
    }
    // Music can be missing while notifications work.
    let m = pair(&pc, &bridged(BridgePart::On, BridgePart::Setup));
    assert_eq!(
        m.state("notifications.mirror"),
        Some(FeatureState::Partial { limit: "notifications.limit.bluetooth", upgrade: None })
    );
    assert_eq!(action(&m, "media.phone_control"), Some(UpgradeAction::SetUpBluetooth));
    for (id, limit) in
        [("messages.sms", "messages.limit.bluetooth"), ("calls.log", "calls.limit.recent_bluetooth")]
    {
        assert_eq!(m.state(id), Some(FeatureState::Partial { limit, upgrade: None }), "{id}");
    }
    // The other iPhone of the same PC isn't set up by this one.
    assert_eq!(
        action(&pair(&pc, &iphone(DeviceKind::Phone, &[])), "notifications.mirror"),
        Some(UpgradeAction::SetUpBluetooth)
    );
    // A Mac, an older PC and an Android phone have no such thing.
    let mut mac = whole_pc("macos", "26.1");
    mac.caps.remove("bridge.ios");
    let m = pair(&mac, &bridged(BridgePart::On, BridgePart::On));
    for id in OVER_BLUETOOTH {
        assert_eq!(m.state(id), LATER, "{id}");
    }
    let m = pair(&pc, &DeviceFacts { bridge: bridged(BridgePart::On, BridgePart::On).bridge, ..android() });
    assert_eq!(m.state("notifications.mirror"), Some(FeatureState::Available));
}

/// Only a PC that can be a hands-free set dials, and says that calls come
/// through it.
#[test]
fn calls_go_through_a_pc_that_can() {
    let linux = whole_pc("linux", "6.18");
    let on = BridgePart::On;
    let through = |hfp| {
        let phone = bridged(on, on);
        DeviceFacts { bridge: BridgeState { hfp, ..phone.bridge }, ..phone }
    };
    let limit = |limit| Some(FeatureState::Partial { limit, upgrade: None });
    let m = pair(&linux, &through(on));
    for id in ["calls.dial", "calls.alerts", "calls.control"] {
        assert_eq!(m.state(id), limit("calls.limit.hands_free"), "{id}");
    }
    let m = pair(&linux, &through(BridgePart::Off));
    let Some(FeatureState::Locked { upgrade }) = m.state("calls.dial") else { panic!() };
    assert_eq!(upgrade.action, UpgradeAction::SetUpBluetooth);
    assert_eq!(m.state("calls.alerts"), limit("calls.limit.bluetooth"));
    assert_eq!(pair(&windows(), &through(on)).state("calls.dial"), LATER);
}

#[test]
fn the_pcs_own_switch_still_turns_it_off() {
    let off = HashMap::from([("notifications".to_owned(), false)]);
    let (pc, phone) = (windows(), bridged(BridgePart::On, BridgePart::On));
    let paths = [ConnectionPath::Lan];
    let m = compute(
        DeviceId([9; 32]),
        MatrixInputs { local: &pc, peer: &phone, paths: &paths, toggles: &off, peer_allows: None },
    );
    let Some(FeatureState::Locked { upgrade }) = m.state("notifications.mirror") else {
        panic!("{:?}", m.state("notifications.mirror"))
    };
    assert_eq!(upgrade.action, UpgradeAction::EnableDeviceToggle("notifications"));
}

/// An iPhone that announces everything but `caps`.
fn without(caps: &[&str]) -> DeviceFacts {
    let mut facts = iphone(DeviceKind::Phone, &[]);
    facts.caps.retain(|cap| !caps.contains(&cap.as_str()));
    facts
}

/// What its user hasn't allowed is allowed on the iPhone, as on any phone.
#[test]
fn an_iphone_is_asked_for_its_photos_and_contacts() {
    let m = pair(&windows(), &without(&["photos.read", "contacts.read"]));
    let action = |id: &str| match m.state(id) {
        Some(FeatureState::Locked { upgrade }) => Some(upgrade.action),
        _ => None,
    };
    assert_eq!(action("files.recent_photos"), Some(UpgradeAction::GrantPermission(Permission::Photos)));
    for id in ["contacts.read", "contacts.backup"] {
        assert_eq!(action(id), Some(UpgradeAction::GrantPermission(Permission::Contacts)), "{id}");
    }
}

/// The key is there with Face ID or Touch ID: without either, no update helps.
#[test]
fn an_iphone_without_biometrics_cant_unlock() {
    let phone = without(&["unlock.key", "unlock.linux.key"]);
    for pc in [windows(), whole_pc("linux", "6.12")] {
        assert_eq!(
            pair(&pc, &phone).state("device.unlock"),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::NotOnThisDevice })
        );
    }
    assert_eq!(
        pair(&whole_pc("linux", "6.12"), &iphone(DeviceKind::Phone, &[])).state("device.unlock"),
        Some(FeatureState::Available)
    );
}

/// A Linux PC is unlocked from the iPhone only while its lock screen waits for it.
/// An Android phone sees what it always did.
#[test]
fn an_iphone_starts_an_unlock_only_while_a_linux_lock_screen_waits() {
    const START: &str = "device.unlock_from_phone";
    let waiting = whole_pc("linux", "6.12");
    let mut unlocked = waiting.clone();
    unlocked.caps.remove("unlock.linux.from-phone");
    let phone = iphone(DeviceKind::Phone, &[]);
    assert_eq!(pair(&waiting, &phone).state(START), Some(FeatureState::Available));
    assert_eq!(pair(&phone, &waiting).state(START), Some(FeatureState::Available));
    assert_eq!(
        pair(&phone, &unlocked).state(START),
        Some(FeatureState::Unsupported { reason: UnsupportedReason::NotOnThisDevice })
    );
    // Windows' own capability isn't what counts there, nor Linux's on Windows.
    let mut windows_only = windows();
    windows_only.caps.remove("unlock.linux.from-phone");
    assert_eq!(pair(&phone, &windows_only).state(START), Some(FeatureState::Available));

    let mut android = android();
    android.caps.extend(["unlock.key", "unlock.linux.key"].map(str::to_owned));
    let mut linux = waiting.clone();
    linux.caps.remove("unlock.pc.from-phone");
    let mut before = linux.clone();
    before.caps.remove("unlock.linux.from-phone");
    assert_eq!(pair(&linux, &android), pair(&before, &android));
}

/// The same answer on the iPhone as on the PC.
#[test]
fn an_iphone_and_its_pc_agree() {
    let (pc, phone) = (windows(), iphone(DeviceKind::Phone, &[]));
    assert_eq!(pair(&pc, &phone), pair(&phone, &pc));
}

/// Whatever an iPhone and its PC announce, nothing asks for a power level, a
/// permission iOS doesn't have, a newer Android, or an update that brings
/// what isn't built.
#[test]
fn an_iphone_is_never_asked_for_what_it_cant_give() {
    let every_cap: Vec<&str> = IPHONE_LATER.iter().flat_map(|(_, caps)| caps.iter().copied()).collect();
    let mut phones = vec![iphone(DeviceKind::Phone, &[]), iphone(DeviceKind::Phone, &every_cap)];
    phones.extend(every_cap.iter().map(|cap| iphone(DeviceKind::Phone, &[cap])));
    phones.extend(IPHONE.iter().map(|cap| without(&[cap])));
    // One that announced nothing yet, and one claiming to be Elevated.
    phones.push(DeviceFacts { caps: BTreeSet::new(), ..iphone(DeviceKind::Phone, &[]) });
    phones.push(DeviceFacts { power: PowerLevel::Elevated, ..iphone(DeviceKind::Phone, &[]) });
    let silent = DeviceFacts { caps: BTreeSet::new(), ..windows() };
    let server = DeviceFacts { kind: DeviceKind::Server, ..whole_pc("linux", "6.12") };
    for pc in [windows(), whole_pc("linux", "6.12"), whole_pc("macos", "26.1"), silent, server] {
        for phone in &phones {
            let m = pair(&pc, phone);
            for (id, state) in &m.features {
                let upgrade = match state {
                    FeatureState::Locked { upgrade } => Some(upgrade.action),
                    FeatureState::Partial { upgrade, .. } => upgrade.map(|u| u.action),
                    FeatureState::Unsupported { reason: UnsupportedReason::AndroidTooOld { .. } } => {
                        panic!("{id}: an Android version for an iPhone")
                    }
                    _ => None,
                };
                match upgrade {
                    Some(UpgradeAction::RaisePower(level)) => panic!("{id}: {level:?} for an iPhone"),
                    Some(UpgradeAction::GrantPermission(p)) => {
                        assert!(has_permission(p), "{id}: {p:?} for an iPhone")
                    }
                    Some(UpgradeAction::UpdateApp(Role::Phone)) => {
                        assert!(WORKS.contains(id), "{id}: an update that doesn't exist")
                    }
                    _ => {}
                }
            }
        }
    }
}

/// An iPhone app newer than this one announces what it does by now, and then
/// the feature is worked out like any other.
#[test]
fn a_newer_iphone_app_isnt_held_back() {
    let m = pair(&windows(), &iphone(DeviceKind::Phone, &["camera.stream", "mic.stream"]));
    for id in ["camera.webcam", "media.phone_mic"] {
        assert_eq!(m.state(id), Some(FeatureState::Available), "{id}");
    }
    assert_eq!(m.state("camera.continuity"), LATER);
    // Half of what a feature needs isn't something to allow or update either.
    let m = pair(&windows(), &iphone(DeviceKind::Phone, &["storage.read"]));
    assert_eq!(m.state("files.storage"), LATER);
    // What iOS never allows stays that way, whatever is announced.
    let m = pair(&windows(), &iphone(DeviceKind::Phone, &["toggles.dnd", "mirror.input", "notify.reply"]));
    for id in ["toggles.dnd", "mirroring.control", "notifications.reply"] {
        assert_eq!(m.state(id), NEVER, "{id}");
    }
}

#[test]
fn an_iphones_own_switches_still_count() {
    let (pc, phone) = (windows(), iphone(DeviceKind::Phone, &[]));
    let paths = [ConnectionPath::Lan];
    let off = HashMap::from([("files".to_owned(), false)]);
    let allows = BTreeSet::from(["clipboard_receive".to_owned()]);
    let m = compute(
        DeviceId([9; 32]),
        MatrixInputs { local: &pc, peer: &phone, paths: &paths, toggles: &off, peer_allows: Some(&allows) },
    );
    let action = |id: &str| match m.state(id) {
        Some(FeatureState::Locked { upgrade }) => Some(upgrade.action),
        _ => None,
    };
    assert_eq!(action("files.send"), Some(UpgradeAction::EnableDeviceToggle("files")));
    assert_eq!(action("clipboard.pc_to_phone"), Some(UpgradeAction::AllowOnPhone("clipboard")));
}

#[test]
fn an_iphone_and_an_android_phone_share_what_both_can() {
    let (iphone, android) = (iphone(DeviceKind::Phone, &[]), android());
    let shared = ["pair.battery", "pair.ring", "pair.clipboard", "pair.files", "pair.links"];
    // On the Android phone: the iPhone gives it no notifications and no control.
    let there = pair(&android, &iphone);
    // On the iPhone: it shows no other phone's notifications, but can control one.
    let here = pair(&iphone, &android);
    for id in shared {
        assert_eq!(there.state(id), Some(FeatureState::Available), "{id}");
        assert_eq!(here.state(id), Some(FeatureState::Available), "{id}");
    }
    // Neither shows the other its screen, whatever the Android phone could do.
    assert_eq!(there.state("pair.screen"), LATER);
    assert_eq!(here.state("pair.screen"), LATER);
    assert_eq!(there.state("pair.notifications"), NEVER);
    assert_eq!(there.state("pair.control"), NEVER);
    assert_eq!(here.state("pair.notifications"), LATER);
    assert_eq!(here.state("pair.control"), Some(FeatureState::Available));
    // Two iPhones neither.
    let two = pair(&iphone, &iphone);
    assert_eq!(two.state("pair.files"), Some(FeatureState::Available));
    assert_eq!(two.state("pair.control"), NEVER);
    // And none of a PC's features.
    assert_eq!(
        here.state("files.send"),
        Some(FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds })
    );
}

#[test]
fn a_server_and_an_iphone_share_what_a_server_does() {
    let server = DeviceFacts { kind: DeviceKind::Server, ..whole_pc("linux", "6.12") };
    let m = pair(&server, &iphone(DeviceKind::Phone, &[]));
    assert_eq!(m.state("files.send"), Some(FeatureState::Available));
    assert_eq!(
        m.state("input.remote"),
        Some(FeatureState::Unsupported { reason: UnsupportedReason::Headless })
    );
}

/// What the app asks for, and what else iOS has once the iPhone has it.
#[test]
fn an_iphones_permissions_are_its_own() {
    let of = |facts: DeviceFacts| phone_permissions(OS, &facts.caps);
    assert!(phone_permissions(OS, &BTreeSet::new()).is_empty());
    assert_eq!(
        of(without(&["photos.read", "contacts.read"])),
        [(Permission::Contacts, false), (Permission::Photos, false)]
    );
    // Android's own aren't listed, whatever is announced; the camera is once it's used.
    assert_eq!(
        of(iphone(DeviceKind::Phone, &["storage.read", "media.control", "camera.stream"])),
        [(Permission::Contacts, true), (Permission::Photos, true), (Permission::Camera, true)]
    );
}

#[test]
fn an_iphone_is_a_phone_without_power_levels() {
    let facts = DeviceFacts::for_os("ios");
    assert_eq!((facts.kind, facts.power), (DeviceKind::Phone, PowerLevel::NotApplicable));
    assert_eq!(iphone(DeviceKind::Unknown, &[]).role(), Some(Role::Phone));
}

#[test]
fn the_reasons_keep_their_keys() {
    assert_eq!(UnsupportedReason::NotOnIphone.describe(), "iphone");
    assert_eq!(UnsupportedReason::NotYetOnIphone.describe(), "iphoneLater");
}
