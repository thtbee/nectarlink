// SPDX-License-Identifier: MPL-2.0

use super::{
    Gateway, address_kind, asks_when_unsure, bad_message_reply, encode_outgoing_into, gateway_at,
    is_background_rpc, is_current_gateway, is_cut, is_lan_ip, is_lan_peer_ip, is_on_own_link, is_peer_router,
    is_private_lan_ip, is_same_ipv6_subnet, is_same_subnet, is_tailnet_ip, is_tunnel_path, link_news,
    outgoing_frame, path_changed, paths_avoid_tunnel, paths_use_tunnel, pcm_frame_ok, unsent_request_answer,
};
use crate::events::{ConnectionPath, LinkState};
use std::net::{IpAddr, Ipv6Addr, SocketAddr};

#[test]
fn only_the_tunnels_own_loopback_port_is_its_path() {
    let tunnel: SocketAddr = "127.0.0.1:40100".parse().unwrap();
    let ip = |s: &str| iroh::TransportAddr::Ip(s.parse().unwrap());
    assert!(is_tunnel_path(&ip("127.0.0.1:40100"), tunnel));
    assert!(is_tunnel_path(&ip("[::1]:40100"), tunnel));
    assert!(is_tunnel_path(&ip("[::ffff:127.0.0.1]:40100"), tunnel));
    // The tunnel that replaced it, the LAN on the same port and the relay
    // are other paths: a session on one of them keeps going.
    assert!(!is_tunnel_path(&ip("127.0.0.1:40200"), tunnel));
    assert!(!is_tunnel_path(&ip("192.168.1.20:40100"), tunnel));
    let relay = iroh::TransportAddr::Relay("https://relay.example/".parse().unwrap());
    assert!(!is_tunnel_path(&relay, tunnel));
}

#[test]
fn paths_avoid_and_use_tunnel_handle_unselected_open_paths() {
    let tunnel: SocketAddr = "127.0.0.1:40100".parse().unwrap();
    let tunnel_v4 = iroh::TransportAddr::Ip(tunnel);
    let tunnel_v6_mapped = iroh::TransportAddr::Ip("[::ffff:127.0.0.1]:40100".parse().unwrap());
    let lan = iroh::TransportAddr::Ip("192.168.1.20:51234".parse().unwrap());
    let relay = iroh::TransportAddr::Relay("https://relay.example/".parse().unwrap());
    let avoids = |paths: &[(&iroh::TransportAddr, bool)]| {
        paths_avoid_tunnel(paths.iter().map(|&(addr, selected)| (is_tunnel_path(addr, tunnel), selected)))
    };
    let uses = |paths: &[(&iroh::TransportAddr, bool)]| {
        paths_use_tunnel(paths.iter().map(|&(addr, selected)| (is_tunnel_path(addr, tunnel), selected)))
    };

    // Selected non-tunnel path keeps the session.
    assert!(avoids(&[(&lan, true)]));
    assert!(!uses(&[(&lan, true)]));
    assert!(avoids(&[(&lan, true), (&tunnel_v4, false)]));
    assert!(!uses(&[(&lan, true), (&tunnel_v4, false)]));

    // Non-empty open LAN or relay path with no selected entry (iroh 1.3 after
    // a probe or Windows local address change) still avoids the tunnel.
    assert!(avoids(&[(&lan, false)]));
    assert!(!uses(&[(&lan, false)]));
    assert!(avoids(&[(&relay, false)]));
    assert!(avoids(&[(&tunnel_v4, false), (&lan, false)]));
    assert!(!uses(&[(&tunnel_v4, false), (&lan, false)]));

    // Dead tunnel only (selected or unselected) or empty paths do not avoid it,
    // so real tunnel drops close promptly.
    assert!(!avoids(&[(&tunnel_v4, true)]));
    assert!(uses(&[(&tunnel_v4, true)]));
    assert!(!avoids(&[(&tunnel_v4, false)]));
    assert!(uses(&[(&tunnel_v4, false)]));
    assert!(!avoids(&[(&tunnel_v6_mapped, false)]));
    assert!(uses(&[(&tunnel_v6_mapped, false)]));
    assert!(!avoids(&[]));
    assert!(!uses(&[]));

    // Explicitly selected tunnel path does not avoid it even with a backup path.
    assert!(!avoids(&[(&tunnel_v4, true), (&lan, false)]));
    assert!(uses(&[(&tunnel_v4, true), (&lan, false)]));
}

#[test]
fn a_relay_address_is_not_a_direct_path_for_phone_unlock() {
    let relay = iroh::TransportAddr::Relay("https://relay.example/".parse().unwrap());
    assert_eq!(super::direct_ip_addr(&relay), None);
}

#[test]
fn private_lan_ip_leaves_out_tailnet_cgnat_and_wan() {
    for ok in
        ["127.0.0.1", "10.1.2.3", "172.16.0.9", "192.168.1.20", "169.254.3.4", "::1", "fe80::1", "fd00::5"]
    {
        assert!(is_private_lan_ip(ok.parse().unwrap()), "expected {ok} to be private");
    }
    for no in [
        "100.64.0.1",
        "100.100.100.100",
        "100.127.255.254",
        "fd7a:115c:a1e0::1",
        "8.8.8.8",
        "2001:4860::8888",
        "::ffff:100.64.0.1",
    ] {
        assert!(!is_private_lan_ip(no.parse().unwrap()), "expected {no} not to be private");
    }
    assert!(is_private_lan_ip("::ffff:192.168.1.2".parse().unwrap()));
}

#[test]
fn frames_built_in_place_match_encode_frame_up_to_the_limit() {
    use nectarlink_protocol::{
        Envelope, ErrorCode, MAX_FRAME_LEN, decode_frame, encode_frame,
        messages::{ErrorBody, types},
    };
    let message = |len: usize| Envelope::new(types::NOTIFY_POSTED, &"x".repeat(len)).unwrap().with_id(3);
    // A text body takes a 5-byte head past 65,535 bytes, and 1 byte when empty.
    let at_limit = MAX_FRAME_LEN - (message(0).to_cbor().len() - 1 + 5);
    assert_eq!(message(at_limit).to_cbor().len(), MAX_FRAME_LEN);
    let mut buf = Vec::new();
    for len in [0usize, 100, 16_000, 70_000, at_limit] {
        let env = message(len);
        let start = encode_outgoing_into(&env, &mut buf).expect("it fits");
        assert_eq!(&buf[start..], &encode_frame(&env.to_cbor()).unwrap()[..], "len {len}");
    }
    // One byte more is left out, or answered with an error if it was a reply.
    assert_eq!(encode_outgoing_into(&message(at_limit + 1), &mut buf), None);
    let start = encode_outgoing_into(&message(at_limit + 1).reply_to(Some(9)), &mut buf)
        .expect("an error in its place");
    let (payload, used) = decode_frame(&buf[start..]).unwrap().unwrap();
    assert_eq!(start + used, buf.len());
    let error = Envelope::from_cbor(payload).unwrap();
    assert_eq!((error.t.as_str(), error.re), (types::ERROR, Some(9)));
    assert_eq!(error.body::<ErrorBody>().unwrap().code, ErrorCode::FrameTooLarge);
}

#[test]
fn a_move_to_another_path_is_news_even_at_the_same_round_trip() {
    let wifi = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 12 };
    assert!(!link_news(12, 14, &wifi, ConnectionPath::Lan), "a small change on the same path");
    assert!(link_news(12, 20, &wifi, ConnectionPath::Lan), "5 ms or more");
    assert!(link_news(12, 12, &wifi, ConnectionPath::UsbNetwork), "Wi-Fi to USB tethering");
    assert!(link_news(12, 12, &LinkState::Connecting, ConnectionPath::Lan));
}

#[test]
fn path_changed_detects_only_different_or_unpublished_paths() {
    let bt = LinkState::Online { path: ConnectionPath::Bluetooth, rtt_ms: 40 };
    assert!(!path_changed(&bt, ConnectionPath::Bluetooth));
    assert!(path_changed(&bt, ConnectionPath::Lan));
    assert!(path_changed(&bt, ConnectionPath::Relay));
    assert!(path_changed(&LinkState::Connecting, ConnectionPath::Lan));
    assert!(path_changed(&LinkState::Offline { last_seen: None }, ConnectionPath::Lan));
}

#[test]
fn a_message_too_large_to_send_fails_alone() {
    use nectarlink_protocol::{Envelope, ErrorCode, messages::types};
    let small = Envelope::empty(types::OK).reply_to(Some(4));
    assert_eq!(outgoing_frame(&small), Some(small.to_cbor()));
    let huge = Envelope::new(types::NOTIFY_POSTED, &"x".repeat(2 << 20)).unwrap();
    assert_eq!(outgoing_frame(&huge), None, "left out");
    let reply = outgoing_frame(&huge.clone().reply_to(Some(7))).expect("an error in its place");
    let error = Envelope::from_cbor(&reply).unwrap();
    assert_eq!((error.t.as_str(), error.re), (types::ERROR, Some(7)));
    let body: nectarlink_protocol::messages::ErrorBody = error.body().unwrap();
    assert_eq!(body.code, ErrorCode::FrameTooLarge);

    // A request left out is answered here, so its asker doesn't wait it out.
    let request = huge.clone().with_id(11);
    assert_eq!(outgoing_frame(&request), None);
    let answer = unsent_request_answer(&request).expect("answered");
    assert_eq!((answer.t.as_str(), answer.re), (types::ERROR, Some(11)));
    let body: nectarlink_protocol::messages::ErrorBody = answer.body().unwrap();
    assert_eq!(body.code, ErrorCode::FrameTooLarge);
    assert!(unsent_request_answer(&huge).is_none(), "nobody waits on a one-way message");
    assert!(unsent_request_answer(&huge.reply_to(Some(7))).is_none());
}

#[test]
fn slow_phone_requests_run_beside_the_control_stream() {
    use nectarlink_protocol::messages::types;
    for t in [
        types::DIAG_ASK,
        types::ELEVATED_USB_START,
        types::ADB_PROVE,
        types::MIRROR_APPS,
        types::MIRROR_APP_ICONS,
        types::MIRROR_APP_UNINSTALL,
        types::MIRROR_APP_MANAGE,
        types::MIRROR_WINDOWS,
        types::MIRROR_DISPLAYS,
        types::POINTER_WHERE,
        types::UNLOCK_REQUEST,
        types::DOORBELL_SETUP,
    ] {
        assert!(is_background_rpc(t), "{t}");
    }
    // Order matters for these.
    for t in [types::PING, types::MEDIA_COMMAND, types::POINTER_MOVE, types::MIRROR_MOUSE] {
        assert!(!is_background_rpc(t), "{t}");
    }
    // Every request the phone may ask its owner about first ("Allow
    // once?") runs beside the stream, at least while it would ask.
    for t in [
        types::MIRROR_START,
        types::WEBCAM_START,
        types::STORAGE_LIST,
        types::MIC_START,
        types::PHOTOS_DELETE,
        types::PHONE_TOGGLE_SET,
    ] {
        assert!(is_background_rpc(t) || asks_when_unsure(t), "{t}");
    }
    assert!(!asks_when_unsure(types::PING));
}

/// What waits for the system goes one after another in its own line, and no line waits for
/// another.
#[tokio::test]
async fn a_line_keeps_its_order_and_holds_up_no_other() {
    use super::{
        dispatch::Lines,
        rules::{Line, Runs, runs},
    };
    use nectarlink_protocol::messages::types;
    for (t, line) in [
        (types::CALL_AUDIO_START, Line::CallSound),
        (types::CALL_AUDIO_STOP, Line::CallSound),
        (types::PC_RADIO_SET, Line::Radios),
        (types::PC_BACKLIGHT_SET, Line::Screens),
    ] {
        assert_eq!(runs(t), Runs::Queued(line), "{t}");
    }
    assert_eq!(runs(types::CALL_ACTION), Runs::InOrder, "hanging up waits for none of them");

    let mut lines = Lines::new();
    let (start, stop, radio) =
        (lines.next(Line::CallSound), lines.next(Line::CallSound), lines.next(Line::Radios));
    start.comes().await;
    radio.comes().await;
    let mut stops = std::pin::pin!(stop.comes());
    let early = tokio::time::timeout(std::time::Duration::from_millis(20), &mut stops).await;
    assert!(early.is_err(), "the start isn't over yet");
    drop(start);
    stops.await;
}

/// A flood of folder listings takes its share of the slots, and an app
/// window still starts beside it (#1283).
#[test]
fn folder_requests_cant_take_every_background_slot() {
    use super::{MAX_BACKGROUND_RPCS, MAX_STORAGE_RPCS, Slots, is_storage_rpc};
    use nectarlink_protocol::messages::types;
    let slots = Slots::new();
    let listings: Vec<_> =
        (0..MAX_STORAGE_RPCS).map(|_| slots.take(types::STORAGE_LIST, false).unwrap()).collect();
    assert!(slots.take(types::STORAGE_LIST, false).is_none(), "the folders' share is full");
    assert!(slots.take(types::STORAGE_DELETE, false).is_none(), "every storage request shares it");
    assert!(slots.take(types::STORAGE_THUMB, false).is_none(), "thumbnails share the storage budget");
    let others: Vec<_> = (MAX_STORAGE_RPCS..MAX_BACKGROUND_RPCS)
        .map(|_| slots.take(types::MIRROR_START, false).expect("an app window starts"))
        .collect();
    assert!(slots.take(types::MIRROR_APPS, false).is_none(), "the overall limit still holds");
    assert!(slots.take(types::LINUX_UNLOCK_FORGET, true).is_some(), "the opt-out has its own");
    drop(listings);
    assert!(slots.take(types::STORAGE_LIST, false).is_some(), "a slot back once one ends");
    drop(others);
    for t in [
        types::STORAGE_LIST,
        types::STORAGE_MKDIR,
        types::STORAGE_RENAME,
        types::STORAGE_DELETE,
        types::STORAGE_THUMB,
    ] {
        assert!(is_storage_rpc(t), "{t}");
    }
    for t in [types::MIRROR_START, types::MIRROR_APPS, types::CALL_LOG, types::PHOTOS_LIST] {
        assert!(!is_storage_rpc(t), "{t}");
    }
}

#[test]
fn an_address_inside_this_devices_own_networks_is_on_this_network() {
    let ip = |s: &str| -> IpAddr { s.parse().unwrap() };
    let net = |s: &str| -> netdev::ipnet::IpNet { s.parse().unwrap() };
    let own = [
        net("2401:4900:1c3a:7d10::25/64"),
        net("fe80::1/64"),
        net("192.168.1.5/24"),
        net("134.136.20.15/22"),
    ];
    // The phone's (temporary) IPv6 address on the same router.
    assert!(is_on_own_link(ip("2401:4900:1c3a:7d10:9f3e:21aa:4b0c:77d2"), &own));
    // The phone on mobile data: the carrier gives it another prefix.
    assert!(!is_on_own_link(ip("2401:4900:51c2:88e1::1"), &own));
    assert!(!is_on_own_link(ip("2401:4900:1c3a:7d11::9"), &own));
    // A network numbered from a public IPv4 range, with its real prefix (#774).
    assert!(is_on_own_link(ip("134.136.22.88"), &own));
    assert!(!is_on_own_link(ip("134.136.24.88"), &own));
    assert!(!is_on_own_link(ip("49.36.10.2"), &own));
    assert!(is_on_own_link(ip("::ffff:134.136.21.3"), &own));
    // Odd addresses never match.
    assert!(!is_on_own_link(ip("::1"), &own));
    assert!(!is_on_own_link(ip("ff02::1"), &own));
    assert!(!is_on_own_link(ip("255.255.255.255"), &own));
    assert!(!is_on_own_link(ip("224.0.0.251"), &own));
    // Implausibly wide prefixes (a VPN's) don't make the internet local.
    assert!(!is_on_own_link(ip("8.8.8.8"), &[net("10.2.0.2/1")]));
    assert!(!is_on_own_link(ip("2a00::1"), &[net("2a00::5/16")]));
}

/// A PC on the phone's hotspot: the phone is its router, at its hotspot
/// address, and its mobile addresses (CLAT's 192.0.0.4, the carrier's
/// IPv6) are reached through it too (#945).
#[test]
fn a_peer_found_at_the_default_gateway_stays_this_devices_router_only_on_that_network() {
    let ip = |s: &str| -> IpAddr { s.parse().unwrap() };
    let hotspot = [
        Gateway { ip: ip("192.168.43.1"), mac: [0x2a, 1, 2, 3, 4, 5] },
        Gateway { ip: ip("fe80::28:1ff:fe02:304"), mac: [0x2a, 1, 2, 3, 4, 5] },
    ];
    // Found at the hotspot address, as IPv4 or IPv4-mapped; the mobile ones aren't routers.
    let seen = gateway_at(ip("192.168.43.1"), &hotspot).expect("the phone is the router");
    assert_eq!(gateway_at(ip("::ffff:192.168.43.1"), &hotspot), Some(seen));
    assert_eq!(gateway_at(ip("192.0.0.4"), &hotspot), None);
    assert_eq!(gateway_at(ip("2409:4060:2e8a:51c4::1a"), &hotspot), None);
    assert!(is_current_gateway(&seen, &hotspot));

    // Another network whose router has the same address isn't the phone.
    let other_router = [Gateway { ip: ip("192.168.43.1"), mac: [0x70, 9, 8, 7, 6, 5] }];
    assert!(!is_current_gateway(&seen, &other_router));
    // Off the hotspot, at home: no longer its router.
    let home = [Gateway { ip: ip("192.168.1.1"), mac: [0x70, 9, 8, 7, 6, 5] }];
    assert!(!is_current_gateway(&seen, &home));
    assert!(!is_current_gateway(&seen, &[]));
    // A link-layer address the OS didn't resolve compares by address alone.
    let unresolved = [Gateway { ip: ip("192.168.43.1"), mac: [0; 6] }];
    assert!(is_current_gateway(&seen, &unresolved));
}

/// The Connection Doctor doesn't blame a router for keeping a PC and a
/// phone apart when the phone is the PC's router (#1418).
#[test]
fn a_peer_announcing_the_gateway_address_is_this_devices_router() {
    let ip = |s: &str| -> IpAddr { s.parse().unwrap() };
    let addr = |s: &str| -> SocketAddr { s.parse().unwrap() };
    let hotspot = [
        Gateway { ip: ip("192.168.43.1"), mac: [0x2a, 1, 2, 3, 4, 5] },
        Gateway { ip: ip("fe80::28:1ff:fe02:304"), mac: [0x2a, 1, 2, 3, 4, 5] },
    ];
    // The phone announces its hotspot address among its mobile ones.
    let announced = [addr("[2409:4060:2e8a:51c4::1a]:4242"), addr("192.168.43.1:4242")];
    assert!(is_peer_router(&announced, None, &hotspot));
    // A phone on the same Wi-Fi as the PC, at another address: a router sits between them.
    let home = [Gateway { ip: ip("192.168.1.1"), mac: [0x70, 9, 8, 7, 6, 5] }];
    assert!(!is_peer_router(&[addr("192.168.1.55:4242")], None, &home));
    // Announcing nothing that's a gateway, but found at the gateway in use by a connection.
    let seen = Gateway { ip: ip("192.168.43.1"), mac: [0x2a, 1, 2, 3, 4, 5] };
    assert!(is_peer_router(&[addr("192.0.0.4:4242")], Some(&seen), &hotspot));
    // Found there once, but this PC has moved to another network since.
    assert!(!is_peer_router(&[], Some(&seen), &home));
    // The OS names no gateway: it can't be told, so it isn't.
    assert!(!is_peer_router(&announced, Some(&seen), &[]));
}

#[test]
fn address_kinds_say_what_a_path_is_without_the_address() {
    let kind = |s: &str| address_kind(s.parse().unwrap());
    assert_eq!(kind("192.168.1.9"), "v4-private");
    assert_eq!(kind("100.101.102.103"), "v4-tailnet");
    assert_eq!(kind("49.36.10.2"), "v4-public");
    assert_eq!(kind("fe80::1"), "v6-link-local");
    assert_eq!(kind("fd7a:115c:a1e0::1"), "v6-tailnet");
    assert_eq!(kind("fd00::5"), "v6-ula");
    assert_eq!(kind("2401:4900:1c3a:7d10::25"), "v6-global");
    assert_eq!(kind("::ffff:10.0.0.2"), "v4-private");
}

#[test]
fn same_subnet_compares_v4_24_and_v6_64() {
    let ip = |s: &str| s.parse::<IpAddr>().unwrap();
    assert!(is_same_subnet(ip("203.0.113.5"), ip("203.0.113.200")));
    assert!(!is_same_subnet(ip("203.0.113.5"), ip("203.0.114.5")));
    assert!(is_same_subnet(ip("2001:db8:1:2::a"), ip("2001:db8:1:2:ffff::1")));
    assert!(!is_same_subnet(ip("2001:db8:1:2::a"), ip("2001:db8:1:3::a")));
    assert!(is_same_subnet(ip("::ffff:203.0.113.5"), ip("203.0.113.9")));
    assert!(!is_same_subnet(ip("203.0.113.5"), ip("2001:db8::1")));
}

#[test]
fn lan_ip_accepts_private_local_and_tailnet_and_rejects_wan() {
    for ok in [
        "127.0.0.1",
        "192.168.1.42",
        "10.0.0.15",
        "172.16.5.2",
        "169.254.10.20",
        "::1",
        "fe80::1234",
        "fd12:3456:789a::1",
        "100.64.0.1",
        "100.101.102.103",
        "100.127.255.254",
        "fd7a:115c:a1e0::1",
    ] {
        let ip: IpAddr = ok.parse().unwrap();
        assert!(is_lan_ip(ip), "expected {ok} to be treated as LAN IP");
    }

    for bad in ["8.8.8.8", "100.63.255.255", "100.128.0.1", "2001:4860:4860::8888", "2401:4900:1c2a:8b00::1"]
    {
        let ip: IpAddr = bad.parse().unwrap();
        assert!(!is_lan_ip(ip), "expected {bad} to be rejected as non-LAN IP");
    }
}

#[test]
fn a_public_address_the_peer_announced_over_mdns_counts_as_lan() {
    let announced: Vec<SocketAddr> = vec!["192.1.1.208:49806".parse().unwrap()];
    // The peer's own address, on any port and IPv4-mapped too.
    for ok in ["192.1.1.208", "::ffff:192.1.1.208"] {
        assert!(is_lan_peer_ip(ok.parse().unwrap(), &announced), "expected {ok} to be LAN");
    }
    // Private addresses need no announcement.
    assert!(is_lan_peer_ip("192.168.1.42".parse().unwrap(), &[]));
    // Other public addresses, even next to it, stay out.
    for bad in ["192.1.1.209", "8.8.8.8", "2001:4860:4860::8888"] {
        assert!(!is_lan_peer_ip(bad.parse().unwrap(), &announced), "expected {bad} not to be LAN");
    }
    assert!(!is_lan_peer_ip("192.1.1.208".parse().unwrap(), &[]));
}

#[test]
fn tailnet_ip_matches_only_tailscale_ranges() {
    for ok in
        ["100.64.0.0", "100.100.100.100", "100.127.255.255", "fd7a:115c:a1e0:ab12::1", "::ffff:100.64.1.2"]
    {
        assert!(is_tailnet_ip(ok.parse().unwrap()), "expected {ok} to be a tailnet IP");
    }
    for bad in ["100.63.0.1", "100.128.0.1", "192.168.1.1", "fd7a:115c:a1e1::1", "fd12::1"] {
        assert!(!is_tailnet_ip(bad.parse().unwrap()), "expected {bad} not to be a tailnet IP");
    }
}

#[test]
fn ipv6_same_subnet_matches_dual_stack_router_prefix_and_rejects_cellular() {
    let pc_wifi: Ipv6Addr = "2001:db8:2042:8b43:894c:6df4:ca1c:7561".parse().unwrap();
    let phone_wifi: Ipv6Addr = "2001:db8:2042:8b43:a9eb:bf3f:78e8:35bf".parse().unwrap();
    let phone_lte: Ipv6Addr = "2001:db8:1c2a:9911:1122:3344:5566:7788".parse().unwrap();
    assert!(is_same_ipv6_subnet(pc_wifi, phone_wifi));
    assert!(!is_same_ipv6_subnet(pc_wifi, phone_lte));
}

#[test]
fn pc_audio_frames_must_be_whole_16_bit_frames_at_a_sane_rate() {
    assert!(pcm_frame_ok(48_000, 2, 960));
    assert!(pcm_frame_ok(8_000, 1, 2));
    assert!(!pcm_frame_ok(48_000, 2, 962), "half a stereo frame");
    assert!(!pcm_frame_ok(48_000, 1, 3), "half a sample");
    assert!(!pcm_frame_ok(48_000, 2, 0));
    assert!(!pcm_frame_ok(7_999, 1, 2));
    assert!(!pcm_frame_ok(4_000_000_000, 2, 4));
    assert!(!pcm_frame_ok(48_000, 3, 6));
    assert!(!pcm_frame_ok(48_000, 0, 4));
}

#[test]
fn bad_message_reply_only_triggers_for_identified_decode_failures() {
    use crate::Error;
    use nectarlink_protocol::{
        Envelope, ErrorCode,
        messages::{ErrorBody, Ping, types},
    };

    let bad_ping = Envelope::new(types::PING, &"not-a-ping-map").unwrap().with_id(42);
    let decode_err: Error = bad_ping.body::<Ping>().unwrap_err().into();

    let reply = bad_message_reply(bad_ping.id, &bad_ping.t, &decode_err)
        .expect("identified decode failure gets a BadMessage reply");
    assert_eq!((reply.t.as_str(), reply.re), (types::ERROR, Some(42)));
    assert_eq!(reply.body::<ErrorBody>().unwrap().code, ErrorCode::BadMessage);

    assert_eq!(bad_message_reply(None, types::PING, &decode_err), None);
    assert_eq!(bad_message_reply(Some(42), types::PING, &Error::Offline), None);
    assert_eq!(bad_message_reply(Some(42), types::PING, &Error::Storage("db".into())), None);
    assert_eq!(bad_message_reply(Some(42), types::PING, &Error::Protocol("unrelated".into())), None);
}

/// The daily count tells a connection that was cut from one a device ended.
#[test]
fn only_a_connection_nobody_ended_was_cut() {
    use iroh::endpoint::ConnectionError;
    assert!(is_cut(&ConnectionError::TimedOut));
    assert!(is_cut(&ConnectionError::Reset));
    // Closed here: `Session::close` knows why.
    assert!(!is_cut(&ConnectionError::LocallyClosed));
    assert!(super::LOST.contains(&&b"heartbeat timeout"[..]));
    assert!(!super::LOST.contains(&&b"shutdown"[..]), "quitting ends it");
}

/// A message waiting for room gives up only when nothing at all moves: each piece the other
/// side takes starts the count over, so a slow link is never taken for a stuck one.
#[tokio::test(start_paused = true)]
async fn a_full_outbox_gives_up_only_on_a_standstill() {
    use std::{
        sync::atomic::{AtomicU64, Ordering},
        time::Duration,
    };
    let limit = Duration::from_secs(20);
    let written = AtomicU64::new(7);

    let from = tokio::time::Instant::now();
    assert_eq!(super::wait_for_room(std::future::pending::<()>(), &written, || limit).await, None);
    let waited = from.elapsed().as_secs();
    assert_eq!(waited, 20, "nothing moved");

    // Something moves every 19 s, for five minutes, and then there's room.
    let slow = async {
        for _ in 0..16 {
            tokio::time::sleep(Duration::from_secs(19)).await;
            written.fetch_add(1, Ordering::Relaxed);
        }
    };
    let queued = tokio::time::sleep(Duration::from_secs(300));
    let (room, ()) = tokio::join!(super::wait_for_room(queued, &written, || limit), slow);
    assert_eq!(room, Some(()));

    // It moved to a relay while it waited: the longer limit counts.
    let from = tokio::time::Instant::now();
    let limit = || if from.elapsed() < Duration::from_secs(10) { limit } else { 3 * limit };
    assert_eq!(super::wait_for_room(std::future::pending::<()>(), &written, limit).await, None);
    assert_eq!(from.elapsed().as_secs(), 60);
}
