// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::config::NoopPlatform;
use crate::transfer::{catch_late_photo_mark, mark_photo_transfer, take_photo_transfer};
use nectarlink_protocol::messages::{DeviceInfo, DeviceKind};

async fn node(dir: &tempfile::TempDir) -> Node {
    let mut config = NodeConfig::new(
        dir.path().to_path_buf(),
        DeviceInfo {
            name: "Test".into(),
            kind: DeviceKind::Desktop,
            os: "windows".into(),
            os_ver: "11".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
            app: None,
        },
        "0.0.0-test",
    );
    config.lan_discovery = false;
    config.localsend_port = 0;
    Node::start(config, Arc::new(NoopPlatform)).await.unwrap()
}

/// What the receiver writes for a finished transfer it took for a file.
fn record_file(node: &Node, transfer_id: &str) -> i64 {
    node.shared
        .record_timeline(crate::timeline::NewTimelineEntry {
            kind: crate::TimelineKind::File,
            device_id: DeviceId([7; 32]),
            device_name: "Phone".into(),
            incoming: true,
            timestamp: crate::now_unix(),
            title: "IMG_0001.jpg".into(),
            detail: String::new(),
            target: String::new(),
            size_bytes: 10,
            duration_secs: 0,
            ref_id: Some(transfer_id.into()),
        })
        .unwrap()
}

fn kind(node: &Node, row: i64) -> crate::TimelineKind {
    node.shared.store.get_timeline(row).unwrap().unwrap().kind
}

#[tokio::test]
async fn a_photo_marked_before_it_finishes_is_taken_as_a_photo() {
    const PHONE: DeviceId = DeviceId([7; 32]);
    let dir = tempfile::tempdir().unwrap();
    let node = node(&dir).await;
    mark_photo_transfer(&node.shared, PHONE, "photo-before");
    assert!(take_photo_transfer(PHONE, "photo-before"));
    node.shutdown().await;
}

#[tokio::test]
async fn a_photo_marked_after_it_was_recorded_becomes_a_photo() {
    const PHONE: DeviceId = DeviceId([7; 32]);
    let dir = tempfile::tempdir().unwrap();
    let node = node(&dir).await;
    assert!(!take_photo_transfer(PHONE, "photo-after"));
    let row = record_file(&node, "photo-after");
    catch_late_photo_mark(&node.shared, PHONE, "photo-after");
    mark_photo_transfer(&node.shared, PHONE, "photo-after");
    assert_eq!(kind(&node, row), crate::TimelineKind::Photo);
    assert!(!take_photo_transfer(PHONE, "photo-after"), "the mark outlived the entry it changed");
    node.shutdown().await;
}

#[tokio::test]
async fn a_photo_marked_between_choosing_the_kind_and_recording_becomes_a_photo() {
    const PHONE: DeviceId = DeviceId([7; 32]);
    let dir = tempfile::tempdir().unwrap();
    let node = node(&dir).await;
    // The receiver chooses the kind before the mark is there...
    assert!(!take_photo_transfer(PHONE, "photo-between"));
    // ...the mark comes in before the entry does...
    mark_photo_transfer(&node.shared, PHONE, "photo-between");
    // ...and the receiver records a file, then looks again.
    let row = record_file(&node, "photo-between");
    assert_eq!(kind(&node, row), crate::TimelineKind::File);
    catch_late_photo_mark(&node.shared, PHONE, "photo-between");
    assert_eq!(kind(&node, row), crate::TimelineKind::Photo);
    assert!(!take_photo_transfer(PHONE, "photo-between"), "the mark outlived the entry it changed");
    node.shutdown().await;
}
