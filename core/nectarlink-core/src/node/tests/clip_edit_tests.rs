// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::config::NoopPlatform;
use nectarlink_protocol::messages::{DeviceInfo, DeviceKind};

async fn node(dir: &tempfile::TempDir) -> Node {
    node_with(dir, None).await
}

async fn node_with(
    dir: &tempfile::TempDir,
    key_protector: Option<Arc<dyn crate::identity::KeyProtector>>,
) -> Node {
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
    config.key_protector = key_protector;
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

/// Counts what it opens: the PC's own takes about 70 ms for each MB.
#[derive(Default)]
struct CountingProtector(std::sync::atomic::AtomicUsize);

impl crate::identity::KeyProtector for CountingProtector {
    fn id(&self) -> u8 {
        0
    }
    fn protect(&self, plaintext: &[u8]) -> std::io::Result<Vec<u8>> {
        Ok(plaintext.to_vec())
    }
    fn unprotect(&self, ciphertext: &[u8]) -> std::io::Result<Vec<u8>> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(ciphertext.to_vec())
    }
}

#[tokio::test]
async fn a_timeline_page_opens_no_picture() {
    let dir = tempfile::TempDir::new().unwrap();
    let protector = Arc::new(CountingProtector::default());
    let node = node_with(&dir, Some(protector.clone())).await;
    // A screenshot-sized picture: every one in history went into each page, whole.
    let picture = vec![0x5a; 2 * 1024 * 1024];
    for n in 0..3u8 {
        let mut picture = picture.clone();
        picture[0] = n;
        let (id, evicted) =
            node.shared.clipboard_history.record_image_with_id("image/png", &picture, "Pixel", true).unwrap();
        node.shared.record_timeline_clip(PHONE, "Pixel", true, "image/png", id, evicted);
    }
    let opened = || protector.0.load(std::sync::atomic::Ordering::SeqCst);
    let before = opened();
    let rows = clip_rows(&node, None);
    assert_eq!(opened(), before, "nothing was decrypted for the page");
    assert_eq!(rows.len(), 3);
    // The page says which rows are pictures; one is loaded only to show it.
    for entry in &rows {
        assert!(entry.clip_available);
        assert_eq!(entry.detail, "image/png");
        let id = entry.ref_id.as_deref().unwrap();
        assert_eq!(node.shared.clipboard_history.image_bytes(id).map(|(_, b)| b.len()), Some(picture.len()));
    }
    node.shutdown().await;
}
