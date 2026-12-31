// SPDX-License-Identifier: MPL-2.0

//! What's sent straight from a file another app opened, and has to wait after all.

use super::*;
use crate::config::NoopPlatform;
use crate::transfer::{Direction, Transfer, TransferState, copy_unless_sent, fail_lost_sends};
use nectarlink_protocol::messages::{DeviceInfo, DeviceKind};

const PEER: DeviceId = DeviceId([7; 32]);

async fn node(dir: &tempfile::TempDir) -> Node {
    let info = DeviceInfo {
        name: "Test".into(),
        kind: DeviceKind::Phone,
        os: "android".into(),
        os_ver: "16".into(),
        model: None,
        accent: None,
        screen: None,
        install_id: None,
        app: None,
    };
    let mut config = NodeConfig::new(dir.path().to_path_buf(), info, "0.0.0-test");
    config.lan_discovery = false;
    config.localsend_port = 0;
    Node::start(config, Arc::new(NoopPlatform)).await.unwrap()
}

/// Puts a file of `contents` that's only open, not copied, into the queue.
fn queue(node: &Node, id: &str, contents: &[u8]) -> Vec<crate::QueuedFileSpec> {
    let specs = vec![crate::QueuedFileSpec {
        path: node.shared.queue_staging_dir().join(id).join("clip.bin"),
        uri: None,
        name: "clip.bin".into(),
        folder: None,
        size: contents.len() as u64,
        mtime_ms: 1_000,
        staged: true,
        resolved: false,
        blake3: None,
    }];
    let payload = crate::QueuePayload::Files { share_on_arrival: false, files: specs.clone() };
    node.shared.store.enqueue_send_item(id, &PEER, &payload, None, crate::now_unix_ms()).unwrap();
    specs
}

fn waiting(id: &str, size: u64) -> Transfer {
    Transfer {
        id: id.into(),
        device: PEER,
        direction: Direction::Outgoing,
        names: vec!["clip.bin".into()],
        files: 1,
        total: size,
        done: 0,
        reading: None,
        state: TransferState::Waiting,
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: false,
    }
}

#[tokio::test]
async fn the_watch_over_an_open_file_ends_once_it_is_copied() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let node = node(&dir).await;
    let contents = vec![3u8; 256 * 1024];
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(&contents).unwrap();
    let specs = queue(&node, "waits", &contents);
    node.shared.open_sources.keep("waits", vec![Some(Arc::new(file))]);
    let sending = node.shared.open_sources.watch("waits").unwrap();

    // The PC is away, so the item goes on waiting long after its copy is there.
    let (transfer, cancel) = (waiting("waits", contents.len() as u64), CancellationToken::new());
    let watched = copy_unless_sent(&node.shared, &transfer, &specs, &cancel, sending);
    tokio::time::timeout(Duration::from_secs(5), watched).await.expect("it goes on watching a finished copy");
    assert_eq!(std::fs::read(&specs[0].path).unwrap(), contents);
    assert!(!node.shared.open_sources.has("waits"));
    let (item, ..) = node.shared.store.get_queue_item("waits").unwrap().unwrap();
    assert_eq!(item.status, crate::QueueStatus::Waiting);
    node.shutdown().await;
}

#[tokio::test]
async fn a_copy_the_last_run_left_half_made_goes() {
    let dir = tempfile::tempdir().unwrap();
    let node = node(&dir).await;
    let specs = queue(&node, "lost", b"0123456789");
    let left = node.shared.queue_staging_dir().join("lost");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::write(specs[0].path.with_added_extension("part"), b"01234").unwrap();

    fail_lost_sends(&node.shared).unwrap();
    assert!(!left.exists());
    let (item, ..) = node.shared.store.get_queue_item("lost").unwrap().unwrap();
    assert!(matches!(item.status, crate::QueueStatus::Failed { .. }), "{:?}", item.status);
    node.shutdown().await;
}

/// A send that began anew has another name on the other device, which only its row knows after a
/// restart: cancelled then, with the device away, that name is what's told later.
#[tokio::test]
async fn a_send_that_began_anew_is_cancelled_by_its_name_over_there() {
    let dir = tempfile::tempdir().unwrap();
    let node = node(&dir).await;
    let store = &node.shared.store;
    for id in ["anew", "as-it-was"] {
        let files = queue(&node, id, b"0123456789");
        let payload = crate::QueuePayload::Files { share_on_arrival: false, files };
        assert!(store.note_changed_files(id, &payload, id == "anew").unwrap());
        assert!(node.cancel_queue_item(id).unwrap());
    }
    let mut owed = store.pending_cancel_notifications(&PEER).unwrap();
    owed.sort();
    assert_eq!(owed, ["anew-r1", "as-it-was"]);
    assert!(node.shared.is_transfer_cancelled(PEER, "anew"), "and it doesn't come back here");
    node.shutdown().await;
}

/// One that ran out while it was paused says so when it's resumed, instead of waiting for nothing.
#[tokio::test]
async fn a_paused_send_that_ran_out_says_so_once_resumed() {
    let dir = tempfile::tempdir().unwrap();
    let node = node(&dir).await;
    queue(&node, "old", b"0123456789");
    let mut events = node.events();
    let mut next = || {
        std::iter::from_fn(|| events.try_recv().ok()).find_map(|event| match event {
            NodeEvent::Transfer(t) if t.id == "old" => Some(t.state),
            _ => None,
        })
    };
    node.pause_transfer("old");
    assert_eq!(next(), Some(TransferState::Paused));
    node.shared.expire_queue(crate::now_unix_ms() + 30 * 24 * 60 * 60 * 1000).unwrap();
    node.resume_transfer("old");
    assert!(matches!(next(), Some(TransferState::Failed(_))));

    // Tried again, it isn't paused any more.
    assert!(node.retry_queue_item("old").unwrap());
    assert!(!node.shared.store.is_send_paused("old").unwrap());
    node.shutdown().await;
}
