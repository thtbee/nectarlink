// SPDX-License-Identifier: MPL-2.0
//! A switch or an away limit that can't be read counts as the user having set it.

use super::*;
use crate::config::NoopPlatform;
use nectarlink_protocol::messages::{DeviceInfo, DeviceKind};

fn info(name: &str, kind: DeviceKind, os: &str) -> DeviceInfo {
    DeviceInfo {
        name: name.into(),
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

#[tokio::test]
async fn what_cant_be_read_is_not_allowed() {
    const PC: DeviceId = DeviceId([9; 32]);
    let dir = tempfile::tempdir().unwrap();
    let mut config =
        NodeConfig::new(dir.path().to_path_buf(), info("Pixel", DeviceKind::Phone, "android"), "0.0.0-test");
    config.lan_discovery = false;
    config.localsend_port = 0;
    let node = Node::start(config, Arc::new(NoopPlatform)).await.unwrap();
    let shared = &node.shared;
    shared.store.upsert_peer(&PC, &info("Desk", DeviceKind::Desktop, "windows"), 1).unwrap();
    assert!(
        shared.toggle_on(&PC, "messages") && shared.proximity_allows_now(&PC),
        "on by default, no limits"
    );

    // Forgets what was read before, then fails every read.
    shared.store.set_toggle(&PC, "calls", true).unwrap();
    shared.store.break_table("peer_toggles");
    shared.store.break_table("meta");
    assert!(!shared.toggle_on(&PC, "messages"));
    assert!(!shared.proximity_allows_now(&PC));
    assert!(shared.holds_while_away(&PC));
    node.shutdown().await;
}
