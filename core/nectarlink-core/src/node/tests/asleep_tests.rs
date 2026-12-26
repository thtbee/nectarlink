// SPDX-License-Identifier: MPL-2.0
//! A PC's view of a paired iPhone that isn't connected, over days.

use super::*;

const IPHONE: DeviceId = DeviceId([0x1f; 32]);
const HOUR: i64 = 3600;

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

async fn start_pc(dir: &tempfile::TempDir) -> Node {
    let info = info("Desktop", DeviceKind::Desktop, "windows");
    let mut config = NodeConfig::new(dir.path().to_path_buf(), info, "0.0.0-test");
    config.lan_discovery = false;
    config.localsend_port = 0;
    Node::start(config, Arc::new(crate::config::NoopPlatform)).await.unwrap()
}

/// Pairs a device that isn't there, last seen `hours` ago.
fn pair_absent(node: &Node, id: DeviceId, os: &str, hours: i64) {
    let store = &node.shared.store;
    store.upsert_peer(&id, &info("Phone", DeviceKind::Phone, os), 1).unwrap();
    store.record_left(&id, crate::now_unix() - hours * HOUR).unwrap();
}

fn asleep_events(events: &mut broadcast::Receiver<NodeEvent>) -> Vec<(DeviceId, bool)> {
    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let NodeEvent::AsleepChanged { device, asleep } = event {
            seen.push((device, asleep));
        }
    }
    seen
}

#[tokio::test]
async fn an_iphone_is_asleep_for_twelve_hours_and_then_plainly_offline() {
    let dir = tempfile::tempdir().unwrap();
    let node = start_pc(&dir).await;
    const ANDROID: DeviceId = DeviceId([0x2f; 32]);
    pair_absent(&node, IPHONE, "ios", 11);
    pair_absent(&node, ANDROID, "android", 0);
    assert!(node.is_asleep(&IPHONE));
    assert!(!node.is_asleep(&ANDROID), "an Android phone never is");
    assert!(!node.is_asleep(&DeviceId([9; 32])), "nor one that isn't paired");
    let listed = node.paired_devices().unwrap();
    let iphone = listed.iter().find(|d| d.id == IPHONE).unwrap();
    assert!(iphone.sleeps && iphone.asleep && !iphone.too_old);
    let android = listed.iter().find(|d| d.id == ANDROID).unwrap();
    assert!(!android.sleeps && !android.asleep);

    node.shared.store.record_left(&IPHONE, crate::now_unix() - 12 * HOUR).unwrap();
    assert!(!node.is_asleep(&IPHONE));
    let iphone = node.paired_devices().unwrap().into_iter().find(|d| d.id == IPHONE).unwrap();
    assert!(iphone.sleeps && !iphone.asleep, "still a device that sleeps");
    node.shutdown().await;
}

/// The PC app was restarted while the iPhone slept, and the twelve hours end while it
/// runs: the app hears of it without anything else happening.
#[tokio::test]
async fn the_end_of_a_long_sleep_is_told_also_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let node = start_pc(&dir).await;
    pair_absent(&node, IPHONE, "ios", 0);
    node.shutdown().await;
    // Eight seconds short of twelve hours.
    node.shared.store.record_left(&IPHONE, crate::now_unix() - 12 * HOUR + 8).unwrap();
    drop(node);

    let node = start_pc(&dir).await;
    let mut events = node.events();
    assert!(node.is_asleep(&IPHONE), "kept across the restart");
    let told = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Ok(NodeEvent::AsleepChanged { device, asleep }) = events.recv().await {
                return (device, asleep);
            }
        }
    })
    .await
    .expect("told when the twelve hours are over");
    assert_eq!(told, (IPHONE, false));
    assert!(!node.is_asleep(&IPHONE));
    node.shutdown().await;
}

#[tokio::test]
async fn one_kept_disconnected_is_not_asleep() {
    let dir = tempfile::tempdir().unwrap();
    let node = start_pc(&dir).await;
    pair_absent(&node, IPHONE, "ios", 1);
    node.shared.refresh_asleep(&IPHONE);
    let mut events = node.events();
    node.set_reconnect(IPHONE, false).unwrap();
    assert!(!node.is_asleep(&IPHONE));
    assert_eq!(asleep_events(&mut events), [(IPHONE, false)]);
    node.set_reconnect(IPHONE, true).unwrap();
    assert_eq!(asleep_events(&mut events), [(IPHONE, true)]);
    node.shutdown().await;
}

/// What it says it can do decides once it has said something, not its system's name.
#[tokio::test]
async fn a_device_sleeps_when_it_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let node = start_pc(&dir).await;
    let says = |caps: &[&str]| -> std::collections::BTreeSet<String> {
        caps.iter().map(|c| (*c).to_owned()).collect()
    };
    pair_absent(&node, IPHONE, "ios", 1);
    node.shared.store.update_capabilities(&IPHONE, Some(&says(&["core.ping"])), None).unwrap();
    assert!(!node.is_asleep(&IPHONE), "a later version that stays connected");
    node.shared
        .store
        .update_capabilities(&IPHONE, Some(&says(&["core.ping", capabilities::PRESENCE_SLEEPS])), None)
        .unwrap();
    assert!(node.is_asleep(&IPHONE));
    node.shutdown().await;
}

fn file(dir: &tempfile::TempDir) -> crate::QueuePayload {
    let path = dir.path().join("Holiday.mp4");
    std::fs::write(&path, b"film").unwrap();
    let meta = std::fs::metadata(&path).unwrap();
    crate::QueuePayload::Files {
        files: vec![crate::QueuedFileSpec {
            path,
            uri: None,
            name: "Holiday.mp4".into(),
            folder: None,
            size: meta.len(),
            mtime_ms: crate::store::file_mtime_ms(&meta),
            staged: false,
            blake3: None,
        }],
        share_on_arrival: false,
    }
}

/// Files and links wait two weeks for a device that sleeps, copied text a day as ever;
/// what is dropped then is said, also when it ran out while the PC was off.
#[tokio::test]
async fn what_waited_two_weeks_for_an_iphone_is_dropped_and_said() {
    const DAY: i64 = 24 * 60 * 60 * 1000;
    let dir = tempfile::tempdir().unwrap();
    let node = start_pc(&dir).await;
    pair_absent(&node, IPHONE, "ios", 1);
    let store = &node.shared.store;
    let link = || crate::QueuePayload::Link {
        url: "https://nectarlink.org".into(),
        title: Some("NectarLink".into()),
    };
    let text = crate::QueuePayload::Clipboard {
        text: "hello".into(),
        html: None,
        rtf: None,
        skip_history: false,
        no_history: false,
    };
    let now = crate::now_unix_ms();
    let film = store.enqueue_send_item("film", &IPHONE, &file(&dir), None, now - 13 * DAY).unwrap();
    assert_eq!(film.expires_at, now + DAY);
    store.enqueue_send_item("fresh link", &IPHONE, &link(), None, now - 13 * DAY).unwrap();
    let copied = store.enqueue_send_item("text", &IPHONE, &text, None, now).unwrap();
    assert_eq!(copied.expires_at, now + DAY, "old text shouldn't replace what's on its clipboard");
    let mut events = node.events();
    assert_eq!(node.expire_stale_queue_items().unwrap(), 0);

    // Two weeks and a little after they were queued.
    store.enqueue_send_item("old film", &IPHONE, &file(&dir), None, now - 15 * DAY).unwrap();
    store.enqueue_send_item("old link", &IPHONE, &link(), None, now - 15 * DAY).unwrap();
    // The coordinator may be first.
    let _ = node.expire_stale_queue_items().unwrap();
    let mut dropped = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let NodeEvent::QueueDropped { item, link } = event {
            dropped.push((item.id, item.title, item.status, link));
        }
    }
    let expired = || crate::QueueStatus::Expired { error: "Expired (waited more than 14 days)".into() };
    let expected: Vec<(String, String, crate::QueueStatus, Option<String>)> = vec![
        ("old film".into(), "Holiday.mp4".into(), expired(), None),
        ("old link".into(), "NectarLink".into(), expired(), Some("https://nectarlink.org".into())),
    ];
    assert_eq!(dropped, expected);
    assert!(store.get_queue_item("old link").unwrap().is_none(), "a link isn't kept");
    assert!(node.retry_queue_item("old film").unwrap(), "Send again");
    let again = store.get_queue_item("old film").unwrap().unwrap().0;
    assert!(again.expires_at >= now + 14 * DAY, "for two more weeks");

    // It runs out while the PC is off.
    node.shutdown().await;
    store.enqueue_send_item("while off", &IPHONE, &file(&dir), None, now - 20 * DAY).unwrap();
    drop(node);
    let node = start_pc(&dir).await;
    let mut events = node.events();
    let mut late = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let NodeEvent::QueueDropped { item, .. } = event {
            late.push(item.id);
        }
    }
    assert_eq!(late, ["while off"], "said to the first who listens");
    node.shutdown().await;
}

/// A device that doesn't sleep keeps its week and its message, and nothing is said.
#[tokio::test]
async fn nothing_changes_for_what_waits_for_an_android_phone() {
    const DAY: i64 = 24 * 60 * 60 * 1000;
    const ANDROID: DeviceId = DeviceId([0x2f; 32]);
    let dir = tempfile::tempdir().unwrap();
    let node = start_pc(&dir).await;
    pair_absent(&node, ANDROID, "android", 1);
    let mut events = node.events();
    let now = crate::now_unix_ms();
    let item =
        node.shared.store.enqueue_send_item("film", &ANDROID, &file(&dir), None, now - 8 * DAY).unwrap();
    assert_eq!(item.expires_at, now - DAY);
    let _ = node.expire_stale_queue_items().unwrap();
    let item = node.shared.store.get_queue_item("film").unwrap().unwrap().0;
    assert_eq!(
        item.status,
        crate::QueueStatus::Expired { error: "Expired (waited more than 7 days)".into() }
    );
    while let Ok(event) = events.try_recv() {
        assert!(!matches!(event, NodeEvent::QueueDropped { .. }), "{event:?}");
    }
    node.shutdown().await;
}
