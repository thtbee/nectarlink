// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::config::NoopPlatform;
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
        },
        "0.0.0-test",
    );
    config.lan_discovery = false;
    config.localsend_port = 0;
    Node::start(config, Arc::new(NoopPlatform)).await.unwrap()
}

const PHONE: DeviceId = DeviceId([9; 32]);

fn clip_rows(node: &Node, search: Option<&str>) -> Vec<crate::TimelineEntry> {
    let query = crate::TimelineQuery {
        kind: Some(crate::TimelineKind::Clip),
        search: search.map(str::to_owned),
        ..Default::default()
    };
    node.timeline_page(&query).unwrap().entries
}

#[tokio::test]
async fn an_edited_clip_shows_and_matches_only_its_new_text_in_the_timeline() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let (id, evicted) = node
        .shared
        .clipboard_history
        .record_text_with_id("dinner at eight, bring the spare key", "Pixel", true)
        .unwrap();
    node.shared.record_timeline_clip(PHONE, "Pixel", true, "text", id.clone(), evicted);
    assert_eq!(clip_rows(&node, Some("spare")).len(), 1);

    let mut events = node.events();
    node.edit_clipboard_history_text(&id, "dinner at eight").unwrap();

    let rows = clip_rows(&node, None);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].ref_id.as_deref(), Some(id.as_str()));
    assert_eq!(rows[0].title, "dinner at eight");
    assert!(clip_rows(&node, Some("spare")).is_empty());
    assert_eq!(clip_rows(&node, Some("dinner")).len(), 1);

    // Every Timeline view reloads, even one that only listens for Timeline changes.
    let mut timeline_changed = false;
    while let Ok(event) = events.try_recv() {
        timeline_changed |= matches!(event, NodeEvent::TimelineChanged);
    }
    assert!(timeline_changed);

    // A refused edit changes nothing.
    assert!(node.edit_clipboard_history_text(&id, "   ").is_err());
    assert_eq!(clip_rows(&node, None)[0].title, "dinner at eight");
    node.shutdown().await;
}
