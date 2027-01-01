// SPDX-License-Identifier: MPL-2.0

use super::*;

fn local(kind: DeviceKind, extra: &[&str]) -> LocalState {
    LocalState {
        app_version: "0.0.0-test".into(),
        device: DeviceInfo {
            name: "Test".into(),
            kind,
            os: "linux".into(),
            os_ver: "6.12".into(),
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
        adb: false,
        bluetooth_link: false,
    }
}

/// An iPhone says that it sleeps and doesn't claim to judge nearness, which it could only
/// do while it's open. Everything knows devices that sleep.
#[test]
fn only_an_iphone_sleeps_and_every_device_knows_such_ones() {
    let mut iphone = local(DeviceKind::Phone, &[]);
    iphone.device.os = "ios".into();
    let caps = iphone.capabilities();
    let has = |cap: &str| caps.iter().any(|c| c == cap);
    assert!(has(capabilities::PRESENCE_SLEEPS) && has(capabilities::BEACON_ROTATING));
    for cap in PHONE_PROXIMITY {
        assert!(!has(cap) && !iphone.offers(cap), "{cap}");
    }
    for cap in &caps {
        assert!(iphone.offers(cap), "{cap}");
    }
    for (kind, os) in [
        (DeviceKind::Phone, "android"),
        (DeviceKind::Tablet, "android"),
        (DeviceKind::Desktop, "windows"),
        (DeviceKind::Laptop, "macos"),
        (DeviceKind::Server, "linux"),
        // Not an iPhone, whatever it calls its system.
        (DeviceKind::Desktop, "ios"),
    ] {
        let mut other = local(kind, &[]);
        other.device.os = os.into();
        let caps = other.capabilities();
        assert!(!caps.iter().any(|c| c == capabilities::PRESENCE_SLEEPS), "{kind:?} {os}");
        assert!(!other.offers(capabilities::PRESENCE_SLEEPS), "{kind:?} {os}");
        assert!(caps.iter().any(|c| c == capabilities::PRESENCE_KNOWS_SLEEP), "{kind:?} {os}");
    }
}

/// `offers` answers without building the list, so the two can drift apart.
/// What each kind of device lists is pinned in `features/tests.rs`.
#[test]
fn a_device_offers_what_it_lists_and_a_server_nothing_more() {
    for kind in [DeviceKind::Phone, DeviceKind::Desktop, DeviceKind::Unknown, DeviceKind::Server] {
        let state = local(kind, &[]);
        for cap in state.capabilities() {
            assert!(state.offers(&cap), "{kind:?} {cap}");
        }
    }
    let server = local(DeviceKind::Server, &["clip.write"]);
    assert!(server.offers("clip.write"), "what the app adds");
    for cap in local(DeviceKind::Desktop, &[]).capabilities() {
        assert_eq!(server.offers(&cap), server.capabilities().contains(&cap), "{cap}");
    }
}
