// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::config::NoopPlatform;
use nectarlink_protocol::messages::{DeviceInfo, DeviceKind};

async fn sighting_node(dir: &tempfile::TempDir) -> Node {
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
    Node::start(config, Arc::new(NoopPlatform)).await.unwrap()
}

#[test]
fn lan_sightings_are_bounded_and_the_oldest_goes_first() {
    let start = std::time::Instant::now();
    let mut seen: HashMap<DeviceId, std::time::Instant> = HashMap::new();
    let id = |n: usize| {
        let mut bytes = [0u8; 32];
        bytes[..8].copy_from_slice(&(n as u64).to_le_bytes());
        DeviceId(bytes)
    };
    for n in 0..MAX_LAN_SIGHTINGS {
        remember_sighting(&mut seen, id(n), start + Duration::from_secs(n as u64 + 1), |at| *at);
    }
    // Heard again: kept, and now the newest.
    remember_sighting(&mut seen, id(0), start + Duration::from_secs(10_000), |at| *at);
    assert_eq!(seen.len(), MAX_LAN_SIGHTINGS);
    // Someone new: the one heard from longest ago makes room.
    remember_sighting(&mut seen, id(MAX_LAN_SIGHTINGS), start + Duration::from_secs(10_001), |at| *at);
    assert_eq!(seen.len(), MAX_LAN_SIGHTINGS);
    assert!(seen.contains_key(&id(0)), "heard again recently");
    assert!(!seen.contains_key(&id(1)), "the oldest went");
    assert!(seen.contains_key(&id(MAX_LAN_SIGHTINGS)));
}

/// A device that's off is still found in mDNS's cache by every dial: that isn't hearing it.
#[tokio::test]
async fn the_doctor_goes_by_when_a_device_was_heard() {
    let dir = tempfile::tempdir().unwrap();
    let node = sighting_node(&dir).await;
    let peer = DeviceId([7; 32]);
    let addrs: Vec<SocketAddr> = vec!["192.168.1.9:4242".parse().unwrap()];
    remember_sighting(
        &mut lock(&node.shared.lan_seen),
        peer,
        (std::time::Instant::now(), addrs.clone()),
        |(at, _)| *at,
    );
    let diag = node.peer_diagnostics(&peer);
    assert_eq!((diag.mdns_seen_ago_secs, diag.mdns_addrs), (None, addrs));
    node.shutdown().await;
}

/// A frozen phone goes quiet at the address it was reached at; a phone the
/// router keeps apart was never reached (#1555).
#[tokio::test]
async fn the_doctor_knows_an_address_the_device_was_reached_at() {
    let dir = tempfile::tempdir().unwrap();
    let node = sighting_node(&dir).await;
    let peer = DeviceId([7; 32]);
    let phone = DeviceInfo {
        name: "Phone".into(),
        kind: DeviceKind::Phone,
        os: "android".into(),
        os_ver: "15".into(),
        model: None,
        accent: None,
        screen: None,
        install_id: None,
        app: None,
    };
    node.shared.store.upsert_peer(&peer, &phone, 100).unwrap();
    let at = |addr: &str| -> Vec<SocketAddr> { vec![addr.parse().unwrap()] };
    node.record_lan_sighting(peer, at("192.168.1.9:4242"));
    assert!(!node.peer_diagnostics(&peer).reached_here_before, "never connected");

    node.shared.store.record_seen(&peer, 200, &at("192.168.1.9:5353")).unwrap();
    assert!(node.peer_diagnostics(&peer).reached_here_before, "whatever the port");

    node.record_lan_sighting(peer, at("10.0.0.9:4242"));
    assert!(!node.peer_diagnostics(&peer).reached_here_before, "another network");
    node.shutdown().await;
}

#[tokio::test]
async fn the_nearby_list_is_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let node = sighting_node(&dir).await;
    let id = |n: usize| {
        let mut bytes = [0u8; 32];
        bytes[..8].copy_from_slice(&(n as u64 + 1).to_le_bytes());
        DeviceId(bytes)
    };
    for n in 0..MAX_LAN_SIGHTINGS + 40 {
        remember_sighting(&mut lock(&node.shared.lan_heard), id(n), std::time::Instant::now(), |at| *at);
        node.shared.lan_device_seen(id(n), Some(format!("Phone {n}")));
    }
    let nearby = node.discovered_devices();
    assert_eq!(nearby.len(), MAX_LAN_SIGHTINGS);
    assert!(nearby.iter().any(|d| d.id == id(MAX_LAN_SIGHTINGS + 39)), "the newest is there");
    node.shutdown().await;
}
