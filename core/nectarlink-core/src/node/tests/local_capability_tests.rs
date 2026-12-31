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
        },
        install_key: None,
        account: None,
        computer: None,
        power: PowerLevel::NotApplicable,
        extra_capabilities: extra.iter().map(|c| (*c).to_owned()).collect(),
        battery: None,
        adb: false,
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
