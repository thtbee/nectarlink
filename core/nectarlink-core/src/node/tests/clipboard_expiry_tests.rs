// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::config::NoopPlatform;
use nectarlink_protocol::messages::{DeviceInfo, DeviceKind};

#[tokio::test]
async fn an_unpinned_clip_expires_on_time() {
    let dir = tempfile::tempdir().unwrap();
    let info = DeviceInfo {
        name: "Test".into(),
        kind: DeviceKind::Desktop,
        os: "windows".into(),
        os_ver: "11".into(),
        model: None,
        accent: None,
        screen: None,
        install_id: None,
        app: None,
    };
    let mut config = NodeConfig::new(dir.path().to_path_buf(), info, "0.0.0-test");
    config.lan_discovery = false;
    config.localsend_port = 0;
    let node = Node::start(config, Arc::new(NoopPlatform)).await.unwrap();

    // With only a pin left, the expiry task sleeps for its idle hour.
    node.set_clipboard_history_policy(false, 50, 2).unwrap();
    assert!(node.shared.clipboard_history.record_text("hello", "This PC", false));
    let id = node.clipboard_history(None)[0].id.clone();
    assert!(node.pin_clipboard_history(&id, true));
    tokio::time::sleep(Duration::from_millis(200)).await;

    // Unpinned before its two seconds are up, it goes when they are.
    assert!(node.pin_clipboard_history(&id, false));
    assert_eq!(node.clipboard_history(None).len(), 1, "not expired yet");
    let gone = tokio::time::timeout(Duration::from_secs(10), async {
        while !node.clipboard_history(None).is_empty() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await;
    assert!(gone.is_ok(), "the unpinned clip outlived its two seconds");
    node.shutdown().await;
}
