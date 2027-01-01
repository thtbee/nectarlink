// SPDX-License-Identifier: MPL-2.0
//! The ones marked "needs the real network" run mDNS, which test builds leave
//! off (`crate::loopback`). CI runs them by name, with `NECTARLINK_LOOPBACK_ONLY=0`.

use super::*;
use crate::config::NoopPlatform;
use nectarlink_protocol::messages::{DeviceInfo, DeviceKind};

async fn node(dir: &tempfile::TempDir, away: bool) -> Node {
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
    config.away_mode = away;
    config.localsend_port = 0;
    Node::start(config, Arc::new(NoopPlatform)).await.unwrap()
}

fn lookups(node: &Node) -> usize {
    node.shared.endpoint.address_lookup().unwrap().len()
}

fn relays(node: &Node) -> usize {
    node.shared.endpoint.home_relay_status().get().len()
}

/// Waits for the switch, which runs in the background.
async fn settled(node: &Node) {
    for _ in 0..200 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        if node.shared.away_switch.try_lock().is_ok() {
            tokio::time::sleep(Duration::from_millis(50)).await;
            if node.shared.away_switch.try_lock().is_ok() {
                return;
            }
        }
    }
    panic!("the switch never finished");
}

/// The relays the endpoint may use.
fn relay_urls(node: &Node) -> usize {
    node.shared.relay_map.urls::<Vec<_>>().len()
}

#[test]
fn only_local_paths_let_relays_be_trimmed() {
    use ConnectionPath::*;
    assert!(all_local(&[Some(Lan)]));
    assert!(all_local(&[Some(Lan), Some(Usb), Some(Bluetooth)]));
    assert!(all_local(&[Some(UsbNetwork)]), "a phone on the cable through its USB tethering");
    assert!(!all_local(&[]), "nothing connected to keep");
    assert!(!all_local(&[Some(Lan), None]), "a device still to reach");
    assert!(!all_local(&[Some(Relay)]), "a device reached through a relay");
}

/// A phone with Connect over mobile data on.
async fn away_phone(dir: &tempfile::TempDir) -> Node {
    let mut config = NodeConfig::new(
        dir.path().to_path_buf(),
        DeviceInfo {
            name: "Phone".into(),
            kind: DeviceKind::Phone,
            os: "android".into(),
            os_ver: "16".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
            app: None,
        },
        "0.0.0-test",
    );
    config.lan_discovery = false;
    config.away_mode = true;
    config.localsend_port = 0;
    Node::start(config, Arc::new(NoopPlatform)).await.unwrap()
}

#[tokio::test]
async fn a_phone_trims_relays_only_while_its_pc_is_on_the_lan() {
    let (phone_dir, pc_dir) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
    let phone = away_phone(&phone_dir).await;
    let pc = node(&pc_dir, false).await;
    assert!(!phone.shared.trims_relays(), "nothing paired yet");

    let uri = pc.pairing_start_qr().await.unwrap();
    phone.pairing_join(&uri.to_uri()).await.unwrap();
    let pc_id = pc.shared.id;
    let until = |want: bool| {
        let phone = &phone;
        async move {
            for _ in 0..400 {
                if phone.shared.trims_relays() == want {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            false
        }
    };
    assert!(until(true).await, "the PC is connected over the LAN");
    assert_eq!(phone.shared.session(&pc_id).map(|s| s.path()), Some(ConnectionPath::Lan));

    phone.set_discovery_fast(true);
    assert!(!phone.shared.trims_relays(), "a pairing screen checks every relay");
    phone.set_discovery_fast(false);
    assert!(phone.shared.trims_relays());

    phone.set_reconnect(pc_id, false).unwrap();
    assert!(until(false).await, "no device left to keep connected");
    phone.set_reconnect(pc_id, true).unwrap();
    assert!(until(true).await, "connected again");

    pc.shutdown().await;
    assert!(until(false).await, "the PC dropped off");
    phone.shutdown().await;
}

#[tokio::test]
async fn turning_away_off_stops_internet_services_without_a_restart() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir, true).await;
    let with_away = lookups(&node);
    assert!(with_away > 1, "started with internet lookups");
    assert!(relay_urls(&node) > 0, "started with relays");

    node.set_away_mode(false);
    settled(&node).await;
    assert_eq!(lookups(&node), 1, "only the in-memory lookup is left");
    assert_eq!(relay_urls(&node), 0, "no relay is left to use");
    assert!(!node.shared.internet_on());
    node.shutdown().await;
}

#[tokio::test]
#[ignore = "needs the real network"]
async fn the_home_relay_publisher_outlives_mdns_pace_changes() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut config = NodeConfig::new(
        dir.path().to_path_buf(),
        DeviceInfo {
            name: "Phone".into(),
            kind: DeviceKind::Phone,
            os: "android".into(),
            os_ver: "16".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
            app: None,
        },
        "0.0.0-test",
    );
    config.away_mode = true;
    config.localsend_port = 0;
    let node = Node::start(config, Arc::new(NoopPlatform)).await.unwrap();
    let publisher = |node: &Node| lock(&node.shared.pkarr).clone();
    let first = publisher(&node).expect("Away mode publishes the home relay");

    // Each of these swaps mDNS for one at another pace, which rebuilds the lookups.
    node.set_screen_interactive(false);
    node.set_screen_interactive(true);
    node.set_discovery_fast(true);
    node.set_discovery_fast(false);
    let after = publisher(&node).expect("still publishing");
    assert!(Arc::ptr_eq(&first, &after), "the same publisher, its wait after failures kept");
    assert!(lookups(&node) > 1, "internet lookups still on");
    drop(after);

    node.set_away_mode(false);
    settled(&node).await;
    assert!(publisher(&node).is_none(), "nothing is published with Away mode off");
    assert_eq!(Arc::strong_count(&first), 1, "no lookup holds it any more");
    node.shutdown().await;
}

#[tokio::test]
async fn turning_away_on_starts_internet_services_without_a_restart() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir, false).await;
    assert_eq!(lookups(&node), 1, "LAN only: nothing but the in-memory lookup");
    assert_eq!(relays(&node), 0);

    node.set_away_mode(true);
    settled(&node).await;
    assert!(lookups(&node) > 1, "internet lookups are on");
    assert!(relay_urls(&node) > 0, "relays are on");

    node.set_away_mode(false);
    settled(&node).await;
    assert_eq!(lookups(&node), 1);
    assert_eq!(relay_urls(&node), 0);
    node.shutdown().await;
}

#[tokio::test]
async fn usb_only_stops_internet_services_and_dialing_until_turned_off() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir, true).await;
    assert!(lookups(&node) > 1, "started with internet lookups");
    let peer = DeviceId([9; 32]);
    assert!(!node.shared.nothing_to_dial(&peer), "a network and Away mode: worth dialing");

    node.set_usb_only(true);
    settled(&node).await;
    assert!(node.usb_only());
    assert_eq!(lookups(&node), 1, "only the in-memory lookup is left");
    assert!(node.shared.nothing_to_dial(&peer), "no cable: nothing to dial, whatever Away mode says");
    assert!(node.away_mode(), "Away mode keeps its own setting");

    node.set_usb_only(false);
    settled(&node).await;
    assert!(lookups(&node) > 1, "internet lookups are back");
    assert!(!node.shared.nothing_to_dial(&peer));
    node.shutdown().await;
}

#[tokio::test]
#[ignore = "needs the real network"]
async fn usb_only_stops_mdns_that_is_already_running_and_turning_it_off_starts_it_again() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut config = NodeConfig::new(
        dir.path().to_path_buf(),
        DeviceInfo {
            name: "Test".into(),
            kind: DeviceKind::Phone,
            os: "android".into(),
            os_ver: "14".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
            app: None,
        },
        "0.0.0-test",
    );
    config.localsend_port = 0;
    let node = Node::start(config, Arc::new(NoopPlatform)).await.unwrap();
    let running = |node: &Node| lock(&node.shared.lan_discovery).is_some();
    // mDNS can fail to start where there's no multicast (a sandbox); that
    // can't say anything about the switch.
    if !running(&node) {
        node.shutdown().await;
        return;
    }

    node.set_usb_only(true);
    settled(&node).await;
    assert!(!running(&node), "mDNS keeps announcing the device while USB only is on");

    node.set_usb_only(false);
    settled(&node).await;
    assert!(running(&node), "mDNS is back once USB only is off");
    node.shutdown().await;
}

#[test]
fn mdns_recovery_needs_three_timeouts_and_a_minute_without_a_sighting() {
    let seconds = |s| Some(Duration::from_secs(s));
    assert!(!should_restart_mdns(2, None, None, false));
    assert!(should_restart_mdns(3, None, None, false));
    assert!(!should_restart_mdns(8, seconds(59), None, false));
    assert!(should_restart_mdns(3, seconds(60), None, false));
}

#[test]
fn mdns_recovery_respects_pairing_and_the_node_cooldown() {
    let seconds = |s| Some(Duration::from_secs(s));
    assert!(!should_restart_mdns(3, None, None, true));
    assert!(!should_restart_mdns(8, seconds(90), seconds(120), true));
    assert!(!should_restart_mdns(8, None, seconds(119), false));
    assert!(should_restart_mdns(8, None, seconds(120), false));
}

/// A node with LAN discovery on and a paired peer it has a supervisor
/// for, or `None` where mDNS can't start (no multicast in a sandbox).
async fn node_with_offline_peer(dir: &tempfile::TempDir) -> Option<(Node, DeviceId, Arc<Notify>)> {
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
    let mut config = NodeConfig::new(dir.path().to_path_buf(), info.clone(), "0.0.0-test");
    config.localsend_port = 0;
    let node = Node::start(config, Arc::new(NoopPlatform)).await.unwrap();
    if lock(&node.shared.lan_discovery).is_none() {
        node.shutdown().await;
        return None;
    }
    let peer = DeviceId([9; 32]);
    node.shared.store.upsert_peer(&peer, &DeviceInfo { name: "Phone".into(), ..info }, 1).unwrap();
    let wake = supervise(&node, peer);
    Some((node, peer, wake))
}

/// Gives `peer` a supervisor without its loop: only what wakes that.
fn supervise(node: &Node, peer: DeviceId) -> Arc<Notify> {
    let wake = Arc::new(Notify::new());
    let cancel = node.shared.cancel.child_token();
    lock(&node.shared.supervisors).insert(
        peer,
        Supervisor {
            wake: wake.clone(),
            own_change: Default::default(),
            reconnect_on: Default::default(),
            give_up_dial: Default::default(),
            by_pairing: Default::default(),
            cancel,
        },
    );
    wake
}

/// What `maintain` does for a peer that is off: `dials` LAN dials in a row
/// each time out after [`DIAL_TIMEOUT`] (counted as `Shared::dial` counts
/// them), go through the real `dial_failed`, then sleep the backoff unless
/// woken, on simulated time from `*now`. Returns the backoff after the last
/// one and when (from `start`) mDNS was restarted.
async fn time_out_dials(
    node: &Node,
    peer: DeviceId,
    wake: &Notify,
    start: std::time::Instant,
    now: &mut std::time::Instant,
    dials: usize,
) -> (Duration, Vec<Duration>) {
    let (mut backoff, mut timeouts, mut last_wake_reset) = (BACKOFF_MIN, 0u32, None);
    let mut restarts = Vec::new();
    for _ in 0..dials {
        *now += DIAL_TIMEOUT;
        timeouts += 1;
        let before = *lock(&node.shared.mdns_switch);
        dial_failed(&node.shared, peer, &Error::Timeout, backoff, &mut timeouts, *now);
        if *lock(&node.shared.mdns_switch) != before {
            restarts.push(now.duration_since(start));
        }
        // A stored wake ends the backoff sleep at once.
        let woken = tokio::time::timeout(Duration::from_millis(5), wake.notified()).await.is_ok();
        if !woken {
            *now += backoff;
        }
        backoff = next_dial_backoff(backoff, woken, *now, &mut last_wake_reset);
    }
    (backoff, restarts)
}

#[tokio::test]
#[ignore = "needs the real network"]
async fn an_offline_peer_backs_off_to_the_max_with_one_mdns_restart() {
    let dir = tempfile::TempDir::new().unwrap();
    let Some((node, peer, wake)) = node_with_offline_peer(&dir).await else { return };
    let start = std::time::Instant::now();
    let mut now = start;

    // Three timeouts (about 48 s in) restart mDNS once. It used to wake the
    // supervisor too, which put the backoff back to 1 s, and the cooldowns
    // ran out together every ~121 s: dialing and restarting all night.
    let (backoff, restarts) = time_out_dials(&node, peer, &wake, start, &mut now, 12).await;
    assert_eq!(restarts.len(), 1, "one mDNS restart for the offline stretch: {restarts:?}");
    assert!(restarts[0] < Duration::from_secs(60), "the restart came after three timeouts: {restarts:?}");
    assert_eq!(backoff, BACKOFF_MAX, "the backoff reached its max");
    assert!(
        now.duration_since(start) > Duration::from_secs(10 * 60),
        "12 dials span well past the cooldowns"
    );

    // Still off: no more restarts, however long it stays away.
    let (_, restarts) = time_out_dials(&node, peer, &wake, start, &mut now, 12).await;
    assert!(restarts.is_empty(), "no restart every cooldown: {restarts:?}");

    // A network change (a PC back from hibernate on a new address) is worth
    // one more search.
    node.network_changed().await;
    let _ = tokio::time::timeout(Duration::from_millis(5), wake.notified()).await;
    let (_, restarts) = time_out_dials(&node, peer, &wake, start, &mut now, 3).await;
    assert_eq!(restarts.len(), 1, "mDNS restarts again after a network change");
    node.shutdown().await;
}

#[tokio::test]
#[ignore = "needs the real network"]
async fn a_phone_with_its_screen_off_does_not_restart_mdns_for_an_offline_peer() {
    let dir = tempfile::TempDir::new().unwrap();
    let Some((node, peer, wake)) = node_with_offline_peer(&dir).await else { return };
    node.set_screen_interactive(false);
    let start = std::time::Instant::now();
    let mut now = start;
    let (backoff, restarts) = time_out_dials(&node, peer, &wake, start, &mut now, 12).await;
    assert!(restarts.is_empty(), "no mDNS restart with the screen off (#800): {restarts:?}");
    assert_eq!(backoff, BACKOFF_MAX);
    node.shutdown().await;
}

#[tokio::test]
async fn the_screen_coming_on_wakes_the_reconnect_loops() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir, false).await;
    let wake = supervise(&node, DeviceId([9; 32]));
    let woken = async || tokio::time::timeout(Duration::from_millis(50), wake.notified()).await.is_ok();

    node.set_screen_interactive(false);
    assert!(!woken().await, "not when it goes off");
    // Before anyone waits: the wake is kept for a loop that has only looked at the screen.
    node.set_screen_interactive(true);
    assert!(woken().await);
    node.set_screen_interactive(true);
    assert!(!woken().await, "it was on already");
    node.shutdown().await;
}

#[test]
fn mdns_cadence_follows_pairing_and_screen_interactive_state() {
    assert_eq!(mdns_cadence(false, true), MDNS_SLOW);
    assert_eq!(mdns_cadence(false, false), MDNS_SCREEN_OFF);
    assert_eq!(mdns_cadence(true, true), MDNS_FAST);
    assert_eq!(mdns_cadence(true, false), MDNS_FAST);
    assert!(MDNS_SCREEN_OFF > MDNS_SLOW);
}

#[tokio::test]
async fn screen_off_does_not_start_mdns_when_lan_discovery_is_disabled() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir, false).await;
    assert!(lock(&node.shared.lan_discovery).is_none());

    node.set_screen_interactive(false);
    assert!(!node.screen_interactive());
    assert!(lock(&node.shared.lan_discovery).is_none());

    node.set_screen_interactive(true);
    assert!(node.screen_interactive());
    assert!(lock(&node.shared.lan_discovery).is_none());
    node.shutdown().await;
}

#[tokio::test]
#[ignore = "needs the real network"]
async fn screen_off_slows_mdns_without_stopping_discovery_and_screen_on_restores_it() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut config = NodeConfig::new(
        dir.path().to_path_buf(),
        DeviceInfo {
            name: "Test".into(),
            kind: DeviceKind::Phone,
            os: "android".into(),
            os_ver: "14".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
            app: None,
        },
        "0.0.0-test",
    );
    config.localsend_port = 0;
    let node = Node::start(config, Arc::new(NoopPlatform)).await.unwrap();
    let cadence = |node: &Node| lock(&node.shared.lan_discovery).as_ref().map(|(_, c)| *c);
    if cadence(&node).is_none() {
        node.shutdown().await;
        return;
    }

    assert!(node.screen_interactive());
    assert_eq!(cadence(&node), Some(MDNS_SLOW));
    assert_eq!(lookups(&node), 2, "memory + mDNS");

    node.set_screen_interactive(false);
    assert!(!node.screen_interactive());
    assert_eq!(cadence(&node), Some(MDNS_SCREEN_OFF));
    assert_eq!(lookups(&node), 2, "mDNS must stay registered while screen is off");

    let screen_off_token = lock(&node.shared.lan_discovery).as_ref().map(|(c, _)| c.clone()).unwrap();
    node.set_screen_interactive(false);
    assert!(!screen_off_token.is_cancelled(), "redundant screen-off call must not restart mDNS");

    node.set_screen_interactive(true);
    assert!(node.screen_interactive());
    assert!(screen_off_token.is_cancelled(), "screen-on replaces the slow mDNS task");
    assert_eq!(cadence(&node), Some(MDNS_SLOW));
    assert_eq!(lookups(&node), 2);

    // Pairing fast mode overrides screen-off, and closing pairing while still
    // screen-off returns to MDNS_SCREEN_OFF rather than MDNS_SLOW.
    node.set_screen_interactive(false);
    assert_eq!(cadence(&node), Some(MDNS_SCREEN_OFF));
    node.set_discovery_fast(true);
    assert_eq!(cadence(&node), Some(MDNS_FAST));
    node.set_discovery_fast(false);
    assert_eq!(cadence(&node), Some(MDNS_SCREEN_OFF));

    // Toggling USB-only while screen-off resumes mDNS at MDNS_SCREEN_OFF.
    node.set_usb_only(true);
    settled(&node).await;
    assert!(cadence(&node).is_none());
    node.set_usb_only(false);
    settled(&node).await;
    assert_eq!(cadence(&node), Some(MDNS_SCREEN_OFF));

    node.shutdown().await;
}

/// Needs the internet: `cargo test -p nectarlink-core --lib -- --ignored away_switch`
/// with `NECTARLINK_LOOPBACK_ONLY=0`.
#[tokio::test]
#[ignore = "reaches the real relays"]
async fn away_switch_reaches_a_real_relay_while_running() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir, false).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(relays(&node), 0, "LAN only reaches no relay");

    node.set_away_mode(true);
    let mut connected = false;
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        connected = relays(&node) > 0;
        if connected {
            break;
        }
    }
    assert!(connected, "turning it on while running reaches a relay");

    node.set_away_mode(false);
    settled(&node).await;
    for _ in 0..20 {
        if relays(&node) == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(relays(&node), 0, "turning it off gives up the home relay");
    node.shutdown().await;
}

/// Needs the internet: `cargo test -p nectarlink-core --lib -- --ignored home_relay`
/// with `NECTARLINK_LOOPBACK_ONLY=0`.
#[tokio::test]
#[ignore = "reaches the real relays"]
async fn a_phone_on_the_lan_checks_only_its_home_relay() {
    let (phone_dir, pc_dir) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
    let phone = away_phone(&phone_dir).await;
    let pc = node(&pc_dir, false).await;
    let all = relay_urls(&phone);
    assert!(all > 1, "starts with every enabled relay");
    let wait_for = |want: usize| {
        let phone = &phone;
        async move {
            for _ in 0..120 {
                if relay_urls(phone) == want {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            false
        }
    };
    // A home relay first, then the PC on the LAN.
    for _ in 0..60 {
        if relays(&phone) > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let home = phone.shared.endpoint.home_relay_status().get().first().map(|r| r.url().clone());
    assert!(home.is_some(), "a home relay was picked");
    let uri = pc.pairing_start_qr().await.unwrap();
    phone.pairing_join(&uri.to_uri()).await.unwrap();

    assert!(wait_for(1).await, "only the home relay is checked while the PC is on the LAN");
    assert_eq!(phone.shared.relay_map.urls::<Vec<_>>().first(), home.as_ref());
    assert!(relays(&phone) > 0, "the home relay stays connected");

    pc.shutdown().await;
    assert!(wait_for(all).await, "every relay again once the PC is gone");
    phone.shutdown().await;
}

#[tokio::test]
async fn a_new_attempt_at_a_transfer_waits_for_the_old_one_to_stop() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir, false).await;
    let shared = node.shared.clone();

    const PEER: DeviceId = DeviceId([0x11; 32]);
    let first = shared.incoming_turn(PEER, "t1").await;
    assert!(!first.stop.is_cancelled());
    let waiting = {
        let shared = shared.clone();
        tokio::spawn(async move { shared.incoming_turn(PEER, "t1").await })
    };

    // The old attempt is told to stop, and the new one doesn't start until it has.
    tokio::time::timeout(Duration::from_secs(5), first.stop.cancelled()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!waiting.is_finished(), "two attempts on one part file");

    // Another transfer isn't held up by it.
    let other = tokio::time::timeout(Duration::from_secs(5), shared.incoming_turn(PEER, "t2")).await.unwrap();
    drop(other);

    drop(first);
    let second = tokio::time::timeout(Duration::from_secs(5), waiting).await.unwrap().unwrap();
    assert!(!second.stop.is_cancelled());
    drop(second);
    assert!(lock(&shared.incoming_turns).is_empty(), "nothing left behind");
    node.shutdown().await;
}

#[test]
fn a_long_name_is_cut_to_what_mdns_carries() {
    assert_eq!(lan_name("Bee's PC").map(|d| d.to_string()).as_deref(), Some("Bee's PC"));
    // Two bytes a character: cut on a character boundary, not mid-character.
    let long = "é".repeat(UserData::MAX_LENGTH);
    let cut = lan_name(&long).expect("still a name").to_string();
    assert!(cut.len() <= UserData::MAX_LENGTH);
    assert!(cut.len() >= UserData::MAX_LENGTH - 1);
    assert!(long.starts_with(&cut));
}

#[tokio::test]
#[ignore = "needs the real network"]
async fn the_name_is_on_the_lan_only_while_pairing_is_possible() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut config = NodeConfig::new(
        dir.path().to_path_buf(),
        DeviceInfo {
            name: "Bee's PC".into(),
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
    config.localsend_port = 0;
    let node = Node::start(config, Arc::new(NoopPlatform)).await.unwrap();
    // mDNS can fail to start where there's no multicast (a sandbox).
    if lock(&node.shared.lan_discovery).is_none() {
        node.shutdown().await;
        return;
    }
    let announced = |node: &Node| node.shared.lan_announcement().map(|d| d.to_string());
    assert_eq!(announced(&node), None, "nothing open: no name on the network");

    node.set_discovery_fast(true);
    assert_eq!(announced(&node).as_deref(), Some("Bee's PC"), "a nearby list is open");
    node.set_discovery_fast(false);
    assert_eq!(announced(&node), None, "the nearby list closed");

    node.pairing_start_qr().await.unwrap();
    assert_eq!(announced(&node).as_deref(), Some("Bee's PC"), "a pairing code is shown");
    node.pairing_cancel();
    assert_eq!(announced(&node), None, "the pairing screen closed");

    node.set_usb_only(true);
    settled(&node).await;
    node.set_discovery_fast(true);
    assert_eq!(announced(&node), None, "no LAN discovery: nothing to announce on");
    node.set_discovery_fast(false);
    node.shutdown().await;
}

#[tokio::test]
async fn only_devices_announcing_a_name_are_listed_nearby() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir, false).await;
    let mut events = node.events();
    let mut nearby_events = move || {
        let mut seen = Vec::new();
        while let Ok(event) = events.try_recv() {
            if matches!(event, NodeEvent::Discovered(_) | NodeEvent::DiscoveryExpired(_)) {
                seen.push(event);
            }
        }
        seen
    };
    let (open, closed) = (DeviceId([3; 32]), DeviceId([4; 32]));

    node.shared.lan_device_seen(closed, None);
    assert!(node.discovered_devices().is_empty(), "a device not open to pairing isn't listed");
    assert!(nearby_events().is_empty(), "nothing about a device that never announced a name");

    node.shared.lan_device_seen(open, Some("Pixel".into()));
    assert_eq!(node.discovered_devices(), vec![DiscoveredDevice { id: open, name: Some("Pixel".into()) }]);
    assert!(matches!(nearby_events().as_slice(), [NodeEvent::Discovered(d)] if d.id == open));

    // Its pairing screen closed: it announces no name any more.
    node.shared.lan_device_seen(open, None);
    assert!(node.discovered_devices().is_empty());
    assert!(matches!(nearby_events().as_slice(), [NodeEvent::DiscoveryExpired(id)] if *id == open));
    node.shutdown().await;
}

#[tokio::test]
async fn turning_mobile_data_off_or_the_cable_only_on_stops_dialing_the_old_addresses() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir, true).await;
    let peer = crate::device_id(&iroh::SecretKey::from_bytes(&[7; 32]).public());
    let dialed = || -> Vec<SocketAddr> {
        let key = crate::public_key(&peer).unwrap();
        node.shared
            .memory
            .get_endpoint_info(key)
            .map(|info| info.ip_addrs().copied().collect())
            .unwrap_or_default()
    };
    let (home, outside): (SocketAddr, SocketAddr) =
        ("192.168.77.20:4000".parse().unwrap(), "203.0.113.9:4000".parse().unwrap());
    node.shared.remember_addrs(&peer, &[home]);
    // A session over mobile data adds its address; the one at home stays.
    node.shared.remember_addrs(&peer, &[outside]);
    assert_eq!(dialed(), [outside, home]);

    node.set_away_mode(false);
    settled(&node).await;
    node.shared.remember_addrs(&peer, &[]);
    assert_eq!(dialed(), [home]);
    node.set_usb_only(true);
    settled(&node).await;
    node.shared.remember_addrs(&peer, &[]);
    assert!(dialed().is_empty(), "nothing but the cable");
    node.shutdown().await;
}

#[tokio::test]
async fn a_start_without_mobile_data_keeps_the_ipv6_port_and_none_saved_asks_for_any() {
    let dir = tempfile::TempDir::new().unwrap();
    let first = node(&dir, false).await;
    let v4 = first.shared.endpoint.bound_sockets()[0].port();
    first.shutdown().await;
    let saved = Ports::load(dir.path()).unwrap();
    assert_eq!((saved.v4, saved.v6), (v4, None));
    assert_eq!(saved.v6_socket(), ("[::]:0".parse().unwrap(), false));

    Ports { v4, v6: Some(4123) }.save(dir.path());
    node(&dir, false).await.shutdown().await;
    let saved = Ports::load(dir.path()).unwrap();
    assert_eq!(saved.v6_socket(), ("[::]:4123".parse().unwrap(), true));
}

#[tokio::test]
async fn the_first_start_takes_its_first_port_and_another_when_thats_taken() {
    let start = |dir: &tempfile::TempDir, first_port| {
        let info = DeviceInfo {
            name: "Test".into(),
            kind: DeviceKind::Desktop,
            os: "linux".into(),
            os_ver: String::new(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
            app: None,
        };
        let mut config = NodeConfig::new(dir.path().to_path_buf(), info, "0.0.0-test");
        config.lan_discovery = false;
        config.localsend_port = 0;
        config.first_port = Some(first_port);
        Node::start(config, Arc::new(NoopPlatform))
    };
    let port = |node: &Node| Ports::of(&node.shared.endpoint.bound_sockets()).unwrap().v4;
    let (a, b) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
    let free = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();

    let first = start(&a, free).await.unwrap();
    assert_eq!(port(&first), free);
    let second = start(&b, free).await.unwrap();
    let others = port(&second);
    assert_ne!(others, free, "taken");
    first.shutdown().await;
    second.shutdown().await;
    // Their sockets go with them.
    drop((first, second));
    // It keeps the one it had, which the firewall may be open for.
    let again = start(&b, free).await.unwrap();
    assert_eq!(port(&again), others);
    again.shutdown().await;
}
