// SPDX-License-Identifier: MPL-2.0

use super::only_added;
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
    assert!(only_added(Some(&wifi[..]), &both));
}

#[test]
fn a_change_that_takes_an_address_away_is_checked() {
    let both = nets(&["10.111.193.110/24", "192.168.138.1/24"]);
    assert!(!only_added(Some(&both[..]), &nets(&["10.111.193.110/24"])), "an interface went away");
    assert!(
        !only_added(Some(&both[..]), &nets(&["10.111.193.57/24", "192.168.138.1/24", "192.168.1.20/24"])),
        "a new address in place of an old one, even with one more"
    );
    assert!(!only_added(Some(&both[..]), &[]), "every address gone");
}

#[test]
fn the_same_addresses_or_nothing_seen_yet_are_checked() {
    let wifi = nets(&["192.168.1.20/24"]);
    assert!(!only_added(Some(&wifi[..]), &wifi), "same addresses, as after a resume from sleep");
    assert!(!only_added(None, &wifi), "the first change after start");
    assert!(!only_added(Some(&wifi[..]), &nets(&["192.168.1.20/16"])), "only the prefix changed");
}

#[test]
fn coming_back_from_no_network_only_adds() {
    assert!(only_added(Some(&[][..]), &nets(&["192.168.1.20/24"])));
}
