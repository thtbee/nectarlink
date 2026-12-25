// SPDX-License-Identifier: MPL-2.0
//! Whose key a share sheet's key is (`crate::send_helper`).

use super::*;

fn info(kind: DeviceKind, os: &str) -> DeviceInfo {
    DeviceInfo {
        name: "Test".into(),
        kind,
        os: os.into(),
        os_ver: "1".into(),
        model: None,
        accent: None,
        screen: None,
        install_id: None,
        app: None,
    }
}

/// An iPhone whose app was installed again has a new ID and may still have its old key.
#[tokio::test]
async fn a_device_that_is_gone_keeps_no_key_from_another() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = NodeConfig::new(dir.path(), info(DeviceKind::Desktop, "windows"), "0.0.0-test");
    config.lan_discovery = false;
    config.localsend_port = 0;
    let node = Node::start(config, Arc::new(crate::config::NoopPlatform)).await.unwrap();
    let shared = &node.shared;
    let (before, after) = (DeviceId([1; 32]), DeviceId([2; 32]));
    let key = crate::send_helper::HelperKey::generate().public();
    for id in [before, after] {
        shared.store.upsert_peer(&id, &info(DeviceKind::Phone, "ios"), 1).unwrap();
    }
    assert!(shared.set_send_helper(before, key).is_ok());
    assert!(shared.set_send_helper(after, key).is_err(), "it's somebody's");
    // As when it's merged with its new self: the database forgets it, and nobody says so.
    shared.store.remove_peer(&before).unwrap();
    assert!(shared.set_send_helper(after, key).is_ok());
    node.shutdown().await;
}
