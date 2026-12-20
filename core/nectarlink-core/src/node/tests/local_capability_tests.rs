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
        power: PowerLevel::NotApplicable,
        extra_capabilities: extra.iter().map(|c| (*c).to_owned()).collect(),
        battery: None,
        adb: false,
    }
}

#[test]
fn a_server_offers_only_what_it_does() {
    let server = local(DeviceKind::Server, &["clip.write"]);
    let caps = server.capabilities();
    for cap in ["core.ping", "device.ring", "files.transfer", "clip.write"] {
        assert!(caps.iter().any(|c| c == cap), "{cap}");
        assert!(server.offers(cap), "{cap}");
    }
    for cap in [
        "device.battery",
        "link.open",
        "clip.image",
        "media.remote",
        "task.notify",
        crate::notifications::HIDE,
        nectarlink_protocol::messages::chat::CAP,
        nectarlink_protocol::messages::continuity_camera::RECEIVE,
        crate::proximity::CAP,
    ] {
        assert!(!caps.iter().any(|c| c == cap), "{cap}");
        assert!(!server.offers(cap), "{cap}");
    }
    // Every capability listed is one `offers` agrees with, for each kind.
    for kind in [DeviceKind::Phone, DeviceKind::Desktop, DeviceKind::Unknown, DeviceKind::Server] {
        let state = local(kind, &[]);
        for cap in state.capabilities() {
            assert!(state.offers(&cap), "{kind:?} {cap}");
        }
    }
    // A PC keeps everything it had.
    let pc = local(DeviceKind::Desktop, &[]);
    assert!(pc.offers("link.open"));
    assert!(pc.offers(nectarlink_protocol::messages::continuity_camera::RECEIVE));
}
