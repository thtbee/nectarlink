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

#[tokio::test]
async fn a_phones_timeline_page_leaves_image_clips_pictures_out() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    // A screenshot-sized picture: every one in history went into each page, whole.
    let picture = vec![0x5a; 2 * 1024 * 1024];
    for n in 0..3u8 {
        let mut picture = picture.clone();
        picture[0] = n;
        let (id, evicted) =
            node.shared.clipboard_history.record_image_with_id("image/png", &picture, "Pixel", true).unwrap();
        node.shared.record_timeline_clip(PHONE, "Pixel", true, "image/png", id, evicted);
    }
    let query = crate::TimelineQuery { kind: Some(crate::TimelineKind::Clip), ..Default::default() };

    // The PC's Timeline still shows them.
    let full = node.timeline_page(&query).unwrap().entries;
    assert_eq!(full.len(), 3);
    assert!(full.iter().all(|e| e.image_data_url.as_ref().is_some_and(|u| u.len() > picture.len())));

    // The phone's page says which rows are pictures, and loads one only to show it.
    let light = node.timeline_page_without_pictures(&query).unwrap().entries;
    assert_eq!(light.len(), 3);
    for entry in &light {
        assert_eq!(entry.image_data_url, None);
        assert!(entry.clip_available);
        assert_eq!(entry.detail, "image/png");
        let id = entry.ref_id.as_deref().unwrap();
        assert_eq!(node.shared.clipboard_history.image_bytes(id).map(|(_, b)| b.len()), Some(picture.len()));
    }
    node.shutdown().await;
}
