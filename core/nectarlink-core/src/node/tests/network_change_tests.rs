// SPDX-License-Identifier: MPL-2.0

use super::{Arc, DeviceInfo, DeviceKind, NetworkChange, Node, NodeConfig, network_change};
use netdev::ipnet::IpNet;

fn nets(list: &[&str]) -> Vec<IpNet> {
    list.iter().map(|n| n.parse().unwrap()).collect()
}

#[test]
fn the_pcs_own_hotspot_coming_up_only_adds() {
    // #1418: the PC on a phone's hotspot, then its Bluetooth hotspot's
    // adapter appears.
    let wifi = nets(&["10.111.193.110/24", "fe80::1/64"]);
    let both = nets(&["10.111.193.110/24", "fe80::1/64", "192.168.138.1/24"]);
    assert_eq!(network_change(Some(&wifi[..]), &both), NetworkChange::Added);
}

#[test]
fn a_change_that_takes_an_address_away_is_checked() {
    let both = nets(&["10.111.193.110/24", "192.168.138.1/24"]);
    let now = |list: &[&str]| network_change(Some(&both[..]), &nets(list));
    assert_eq!(now(&["10.111.193.110/24"]), NetworkChange::Moved, "an interface went away");
    assert_eq!(
        now(&["10.111.193.57/24", "192.168.138.1/24", "192.168.1.20/24"]),
        NetworkChange::Moved,
        "a new address in place of an old one, even with one more"
    );
    assert_eq!(now(&[]), NetworkChange::Moved, "every address gone");
}

#[test]
fn the_same_addresses_or_nothing_seen_yet_are_no_change() {
    let wifi = nets(&["192.168.1.20/24"]);
    let same = NetworkChange::Same;
    assert_eq!(network_change(Some(&wifi[..]), &wifi), same, "as after a resume from sleep");
    assert_eq!(network_change(None, &wifi), same, "the first look after start");
    assert_eq!(network_change(Some(&wifi[..]), &nets(&["192.168.1.20/16"])), same, "only the prefix");
}

#[test]
fn coming_back_from_no_network_only_adds() {
    assert_eq!(network_change(Some(&[][..]), &nets(&["192.168.1.20/24"])), NetworkChange::Added);
}

/// The first change after the start is one from where the start was.
#[tokio::test]
async fn the_networks_at_the_start_are_what_the_first_change_compares_with() {
    let dir = tempfile::tempdir().unwrap();
    let info = DeviceInfo {
        name: "Mac".into(),
        kind: DeviceKind::Laptop,
        os: "macos".into(),
        os_ver: "26".into(),
        model: None,
        accent: None,
        screen: None,
        install_id: None,
        app: None,
    };
    let mut config = NodeConfig::new(dir.path().to_path_buf(), info, "0.0.0-test");
    config.localsend_port = 0;
    let node = Node::start(config, Arc::new(crate::config::NoopPlatform)).await.unwrap();
    let seen = node.shared.networks_seen.lock().unwrap().clone().expect("read at the start");
    let read = node.shared.local_nets.settled().await.ips.clone();
    assert_eq!(seen, read);
    node.shutdown().await;
}
