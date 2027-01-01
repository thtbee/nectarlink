// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::sync::atomic::{AtomicUsize, Ordering};

use nectarlink_core::{ConnectionPath, DeviceKind};

use super::*;

fn paired(n: u8, at: i64) -> PairedDevice {
    PairedDevice {
        id: DeviceId([n; 32]),
        info: DeviceInfo {
            name: format!("Phone {n}"),
            kind: DeviceKind::Phone,
            os: "android".into(),
            os_ver: "16".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
            app: None,
        },
        paired_at: at,
        link: LinkState::Offline { last_seen: None },
        can_wake: false,
        reconnect: true,
        removed_by_peer: false,
        bluetooth_only: false,
        bluetooth_only_there: false,
        can_be_bluetooth_only: false,
        sleeps: false,
        asleep: false,
        too_old: false,
    }
}

/// The core says a phone fell asleep before it says that it's gone, so its
/// card never shows a plain "Offline" in between.
#[test]
fn a_phone_that_sleeps_is_asleep_until_its_back_or_gone_for_good() {
    let mut s = AppState::default();
    let mut iphone = paired(1, 10);
    iphone.info.os = "ios".into();
    iphone.sleeps = true;
    iphone.link = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 };
    let id = iphone.id;
    s.set_devices(vec![iphone, paired(2, 20)]);
    let now = |s: &AppState| s.device(&id).map(|d| (d.sleeps, d.asleep)).unwrap();
    assert!(s.device(&id).unwrap().is_iphone() && !s.device(&DeviceId([2; 32])).unwrap().is_iphone());
    assert_eq!(now(&s), (true, false));

    let changed = s.apply(&NodeEvent::AsleepChanged { device: id, asleep: true });
    assert!(changed.intersects(Changes::DEVICES));
    s.apply(&NodeEvent::LinkChanged { device: id, link: LinkState::Offline { last_seen: Some(1) } });
    assert_eq!(now(&s), (true, true));
    // Half a day later it's plain offline, and it still sleeps.
    s.apply(&NodeEvent::AsleepChanged { device: id, asleep: false });
    assert_eq!(now(&s), (true, false));
}

#[test]
fn pcs_are_told_from_phones_by_kind_then_os() {
    let view = |kind, os: &str| {
        let mut d = paired(1, 10);
        d.info.kind = kind;
        d.info.os = os.into();
        DeviceView::from(d)
    };
    assert!(view(DeviceKind::Desktop, "windows").is_pc());
    assert!(view(DeviceKind::Laptop, "macos").is_pc());
    assert!(view(DeviceKind::Server, "linux").is_pc());
    assert!(!view(DeviceKind::Phone, "android").is_pc());
    assert!(!view(DeviceKind::Tablet, "android").is_pc());
    // A kind from a newer version: by its OS.
    assert!(view(DeviceKind::Unknown, "linux").is_pc());
    assert!(!view(DeviceKind::Unknown, "android").is_pc());
    assert!(!view(DeviceKind::Unknown, "plan9").is_pc());
}

#[test]
fn the_phone_is_never_another_pc_and_never_a_guess() {
    let online = |n: u8, kind| {
        let mut d = paired(n, 10);
        d.info.kind = kind;
        d.link = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 };
        DeviceView::from(d)
    };
    let id = |n: u8| DeviceId([n; 32]);
    let mut s = AppState {
        devices: vec![online(1, DeviceKind::Desktop), online(2, DeviceKind::Phone)],
        ..AppState::default()
    };
    let phone = |s: &AppState, selected: u8| s.the_phone(Some(&id(selected))).map(|d| d.id);
    assert_eq!(phone(&s, 1), Some(id(2)), "a PC comes first, and is even selected");
    s.devices.push(online(3, DeviceKind::Phone));
    assert_eq!(phone(&s, 3), Some(id(3)));
    assert_eq!(phone(&s, 1), None, "either of two");
    s.devices[2].link = LinkState::Offline { last_seen: None };
    assert_eq!(phone(&s, 3), Some(id(2)), "the selected one isn't connected");
}

#[test]
fn a_phones_word_on_being_near_is_kept_until_it_goes() {
    use nectarlink_core::{ProximityGates, ProximityLevel, ProximityState, ProximityView};
    let mut s = AppState::default();
    s.apply(&NodeEvent::DeviceAdded(paired(1, 10)));
    let id = DeviceId([1; 32]);
    let view = |state, clipboard| ProximityView {
        state,
        reason: None,
        level: ProximityLevel::Room,
        gates: ProximityGates { notify: true, control: false, clipboard },
        override_until_ms: None,
        rssi_dbm: None,
        pc_beacon: None,
        scanning: false,
    };
    let away = view(ProximityState::Away, true);
    assert_eq!(
        s.apply(&NodeEvent::Proximity { device: id, view: Some(away.clone()) }),
        Changes::DEVICE_METRICS
    );
    assert_eq!(s.device(&id).unwrap().proximity, Some(away.clone()));
    assert!(s.device(&id).unwrap().clipboard_paused_away());
    s.apply(&NodeEvent::Proximity { device: id, view: Some(view(ProximityState::Near, true)) });
    assert!(!s.device(&id).unwrap().clipboard_paused_away());
    s.apply(&NodeEvent::Proximity { device: id, view: Some(view(ProximityState::Unknown, false)) });
    assert!(!s.device(&id).unwrap().clipboard_paused_away(), "clipboard sync isn't limited");

    // Going offline forgets it, as does the session ending.
    s.apply(&NodeEvent::LinkChanged {
        device: id,
        link: LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 },
    });
    s.apply(&NodeEvent::Proximity { device: id, view: Some(away) });
    s.apply(&NodeEvent::LinkChanged { device: id, link: LinkState::Offline { last_seen: None } });
    assert_eq!(s.device(&id).unwrap().proximity, None);
}

#[test]
fn set_devices_preserves_proximity_and_battery_while_online_and_clears_proximity_offline() {
    use nectarlink_core::{Battery, ProximityGates, ProximityLevel, ProximityState, ProximityView};
    let mut s = AppState::default();
    let mut online = paired(1, 10);
    online.link = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 };
    let id = online.id;
    s.set_devices(vec![online.clone()]);

    let away = ProximityView {
        state: ProximityState::Away,
        reason: None,
        level: ProximityLevel::Room,
        gates: ProximityGates { notify: true, control: false, clipboard: true },
        override_until_ms: None,
        rssi_dbm: None,
        pc_beacon: None,
        scanning: false,
    };
    let battery = Battery {
        level: 74,
        charging: false,
        plugged: None,
        full_in: None,
        cell_bars: None,
        cell_type: None,
        wifi_bars: None,
        unplug_at: None,
        plug_in_at: None,
        saver: false,
    };
    s.apply(&NodeEvent::Proximity { device: id, view: Some(away.clone()) });
    s.apply(&NodeEvent::Battery { device: id, battery: battery.clone() });

    // Lag resync reloads paired devices while the phone is still online:
    // away proximity (and its clipboard gate) and battery must survive.
    s.set_devices(vec![online.clone()]);
    let dev = s.device(&id).unwrap();
    assert_eq!(dev.proximity, Some(away));
    assert!(dev.clipboard_paused_away());
    assert_eq!(dev.battery, Some(battery.clone()));

    // If the phone went offline during the lag, proximity clears.
    let mut offline = online;
    offline.link = LinkState::Offline { last_seen: None };
    s.set_devices(vec![offline]);
    let dev = s.device(&id).unwrap();
    assert_eq!(dev.proximity, None);
    assert!(!dev.clipboard_paused_away());
    assert_eq!(dev.battery, Some(battery));
}

#[test]
fn devices_follow_core_events() {
    let mut s = AppState::default();
    assert_eq!(s.apply(&NodeEvent::DeviceAdded(paired(2, 20))), Changes::DEVICES);
    assert_eq!(s.apply(&NodeEvent::DeviceAdded(paired(1, 10))), Changes::DEVICES);
    assert_eq!(s.devices.iter().map(|d| d.paired_at).collect::<Vec<_>>(), [10, 20], "kept in pairing order");

    let online = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 };
    let id = DeviceId([1; 32]);
    assert_eq!(
        s.apply(&NodeEvent::LinkChanged { device: id, link: online.clone() }),
        Changes::DEVICES | Changes::DEVICE_METRICS
    );
    assert_eq!(
        s.apply(&NodeEvent::LinkChanged { device: id, link: online }),
        Changes::NONE,
        "no change, no refresh"
    );
    assert_eq!(
        s.apply(&NodeEvent::LinkChanged {
            device: id,
            link: LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 9 }
        }),
        Changes::DEVICE_METRICS,
        "RTT-only update emits DEVICE_METRICS without DEVICES"
    );
    let battery = Battery {
        level: 50,
        charging: false,
        plugged: None,
        full_in: None,
        cell_bars: None,
        cell_type: None,
        wifi_bars: None,
        unplug_at: None,
        plug_in_at: None,
        saver: false,
    };
    assert_eq!(
        s.apply(&NodeEvent::Battery { device: id, battery: battery.clone() }),
        Changes::DEVICE_METRICS
    );
    assert_eq!(s.device(&id).unwrap().battery, Some(battery));

    // Events about unknown devices are ignored.
    assert_eq!(
        s.apply(&NodeEvent::PeerPowerChanged { device: DeviceId([9; 32]), power: PowerLevel::Elevated }),
        Changes::NONE
    );

    assert_eq!(s.apply(&NodeEvent::DeviceRemoved(id)), Changes::DEVICES);
    assert_eq!(s.devices.len(), 1);
}

#[test]
fn online_devices_sort_before_offline_devices() {
    let mut s = AppState::default();
    s.apply(&NodeEvent::DeviceAdded(paired(1, 10)));
    s.apply(&NodeEvent::DeviceAdded(paired(2, 20)));
    assert_eq!(s.devices[0].id, DeviceId([1; 32]));
    assert_eq!(s.devices[1].id, DeviceId([2; 32]));

    let online = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 3 };
    assert_eq!(
        s.apply(&NodeEvent::LinkChanged { device: DeviceId([2; 32]), link: online }),
        Changes::DEVICES | Changes::DEVICE_METRICS
    );
    assert_eq!(s.devices[0].id, DeviceId([2; 32]), "online device moves to index 0");
    assert_eq!(s.devices[1].id, DeviceId([1; 32]));
}

#[test]
fn a_second_ask_doesnt_replace_the_one_on_screen() {
    let mut s = AppState::default();
    let (mine, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
    s.set_devices(vec![paired(1, 10), paired(2, 20)]);
    let control = |device| NodeEvent::RemoteInputRequested { device };
    assert_eq!(s.apply(&control(mine)), Changes::REMOTE);
    assert_eq!(s.apply(&control(mine)), Changes::NONE);
    s.apply(&control(other));
    assert_eq!(s.asks.open().map(|a| (a.device, a.kind)), Some((mine, AskKind::Control)));
    s.apply(&NodeEvent::DeviceRemoved(mine));
    assert_eq!(s.asks.open().map(|a| a.device), Some(other));
}

#[test]
fn devices_with_one_name_are_told_apart_in_a_question() {
    let mut s = AppState::default();
    let named = |n: u8, name: &str, model: Option<&str>| {
        let mut d = paired(n, i64::from(n));
        d.info.name = name.into();
        d.info.model = model.map(str::to_owned);
        d
    };
    s.set_devices(vec![
        named(1, "Pixel", Some("Pixel 9")),
        named(2, "pixel", Some("Pixel Tablet")),
        named(3, "Fold", None),
        named(4, "Fold", None),
        named(5, "Galaxy", None),
    ]);
    let shown = |n: u8| s.distinct_name(&DeviceId([n; 32]));
    assert_eq!([shown(1), shown(2)], ["Pixel (Pixel 9)", "pixel (Pixel Tablet)"]);
    assert_eq!([shown(3), shown(4)], ["Fold", "Fold (2)"]);
    assert_eq!(shown(5), "Galaxy");
}

#[test]
fn pairing_flow() {
    let mut s = AppState::default();
    let peer = DeviceId([3; 32]);
    // A failure nobody is looking at doesn't open the pairing screen.
    assert_eq!(s.apply(&NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::Rejected))), Changes::NONE);

    s.set_pairing(PairingView::Starting);
    let phone = nectarlink_core::DeviceInfo {
        name: "Pixel".into(),
        kind: DeviceKind::Phone,
        os: "android".into(),
        os_ver: "16".into(),
        model: None,
        accent: None,
        screen: None,
        install_id: None,
        app: None,
    };
    let code = PairingEvent::SasCode { peer, code: "123456".into(), device: phone.clone(), asked: false };
    assert_eq!(s.apply(&NodeEvent::Pairing(code)), Changes::PAIRING);
    assert_eq!(s.pairing, PairingView::Comparing { peer, code: "123456".into(), kind: DeviceKind::Phone });

    let mut device = paired(3, 30);
    device.info.name = "Pixel".into();
    s.apply(&NodeEvent::Pairing(PairingEvent::Paired(device)));
    assert_eq!(
        s.pairing,
        PairingView::Paired { device: peer, name: "Pixel".into(), kind: DeviceKind::Phone }
    );

    // A QR code that runs out once it's off the screen changes nothing there.
    let expired = NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::Expired));
    for shown in [
        s.pairing.clone(),
        PairingView::Connecting { peer },
        PairingView::Failed(PairingFailure::Unreachable),
    ] {
        s.set_pairing(shown.clone());
        assert_eq!(s.apply(&expired), Changes::NONE);
        assert_eq!(s.pairing, shown);
    }

    // While the QR code shows, a device that asks waits beside it.
    let hosting =
        PairingView::Hosting { uri: "nectarlink://pair".into(), expires_at: SystemTime::UNIX_EPOCH };
    s.set_pairing(hosting.clone());
    let asks =
        NodeEvent::Pairing(PairingEvent::SasCode { peer, code: "654321".into(), device: phone, asked: true });
    assert_eq!(s.apply(&asks), Changes::PAIRING);
    assert_eq!(s.pairing, hosting);
    assert_eq!(s.pairing_ask.as_ref().map(|a| a.code.as_str()), Some("654321"));
    // The QR code runs out and a new one takes its place: the device still waits.
    s.apply(&expired);
    assert_eq!(s.pairing, PairingView::Failed(PairingFailure::Expired));
    for renewed in [PairingView::Starting, hosting.clone()] {
        assert!(s.pairing_ask.is_some());
        s.set_pairing(renewed);
    }
    assert_eq!(s.pairing_ask.as_ref().map(|a| a.code.as_str()), Some("654321"));
    // It gives up: the QR code stays. What follows a "no" here changes nothing.
    let over = |why| NodeEvent::Pairing(PairingEvent::Failed(why));
    s.apply(&over(PairingFailure::Unreachable));
    assert_eq!((&s.pairing, &s.pairing_ask), (&hosting, &None));
    assert_eq!(s.apply(&over(PairingFailure::Declined)), Changes::NONE);
    s.apply(&expired);
    assert_eq!(s.pairing, PairingView::Failed(PairingFailure::Expired));
    s.set_pairing(hosting);
    // Pairing mode itself ended: the code on screen wouldn't work any more.
    s.apply(&over(PairingFailure::Rejected));
    assert_eq!(s.pairing, PairingView::Failed(PairingFailure::Rejected));
}

#[test]
fn ringing_and_discovery() {
    let mut s = AppState::default();
    let id = DeviceId([4; 32]);
    assert_eq!(s.apply(&NodeEvent::Ring { device: id, on: true }), Changes::RINGING);
    assert_eq!(s.ringing_from, Some(id));
    assert_eq!(s.apply(&NodeEvent::Ring { device: id, on: true }), Changes::NONE);
    s.apply(&NodeEvent::Ring { device: id, on: false });
    assert_eq!(s.ringing_from, None);

    let found = DiscoveredDevice { id, name: Some("Pixel".into()) };
    assert_eq!(s.apply(&NodeEvent::Discovered(found.clone())), Changes::DISCOVERED);
    assert_eq!(s.apply(&NodeEvent::Discovered(found)), Changes::NONE);
    assert_eq!(s.name_of(&id).as_deref(), Some("Pixel"));
    assert_eq!(s.apply(&NodeEvent::DiscoveryExpired(id)), Changes::DISCOVERED);
    assert!(s.discovered.is_empty());
}

fn note(key: &str, when: i64) -> Notification {
    Notification {
        key: key.into(),
        app: "com.chat".into(),
        app_name: "Chat".into(),
        title: Some(key.to_uppercase()),
        text: Some("hi".into()),
        sub: None,
        when,
        actions: Vec::new(),
        silent: false,
        ongoing: false,
        sounded: false,
        lock_screen: Default::default(),
        icon: Some(vec![1, 2, 3]),
        image: None,
        live: None,
        conversation: None,
    }
}

#[test]
fn notification_pictures_follow_removal_reset_and_undo() {
    let mut s = AppState::default();
    let phone = DeviceId([1; 32]);
    for i in 0..500 {
        let key = i.to_string();
        s.apply_with_images(
            &NodeEvent::NotificationPosted { device: phone, notification: note(&key, 10) },
            vec![((phone, key.clone()), Some("pic.jpg".into()))],
        );
        if i % 2 == 0 {
            s.apply(&NodeEvent::NotificationRemoved { device: phone, key });
        }
    }
    assert_eq!(s.notification_images.len(), 250);
    let view = s.notifications[0].clone();
    s.record_dismissed(vec![view], String::new());
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: vec![] });
    assert_eq!(s.notification_images.len(), 1);
    s.clear_undo();
    assert!(s.notification_images.is_empty());
}

#[test]
fn a_new_post_under_a_reused_key_never_shows_the_old_picture() {
    let mut s = AppState::default();
    let phone = DeviceId([1; 32]);
    let key = (phone, "x".to_owned());
    let pic = PathBuf::from("helicopter.jpg");
    let mut first = note("x", 100);
    first.image = Some(vec![9]);
    s.apply_with_images(
        &NodeEvent::NotificationPosted { device: phone, notification: first.clone() },
        vec![(key.clone(), Some(pic.clone()))],
    );
    assert_eq!(s.notification_images.get(&key), Some(&pic));

    // A reconnect snapshot that left the same post's picture out keeps it.
    let mut same = first.clone();
    same.image = None;
    s.apply_with_images(
        &NodeEvent::NotificationsReset { device: phone, items: vec![same] },
        vec![(key.clone(), None)],
    );
    assert_eq!(s.notification_images.get(&key), Some(&pic), "same post, picture kept");

    // A new post under the same key without a picture drops the old one.
    let mut next = note("x", 200);
    next.text = Some("Day 8".into());
    s.apply_with_images(
        &NodeEvent::NotificationPosted { device: phone, notification: next.clone() },
        vec![(key.clone(), None)],
    );
    assert_eq!(s.notification_images.get(&key), None, "new post, no stale picture");

    // And a snapshot with a different post under that key does the same.
    s.set_notification_image(key.clone(), pic);
    let mut other = note("x", 300);
    other.text = Some("another post".into());
    s.apply_with_images(
        &NodeEvent::NotificationsReset { device: phone, items: vec![other] },
        vec![(key.clone(), None)],
    );
    assert_eq!(s.notification_images.get(&key), None);
}

fn keys(s: &AppState) -> Vec<&str> {
    s.notifications.iter().map(|n| n.notification.key.as_str()).collect()
}

#[test]
fn live_notifications_stay_at_top_and_update_in_place() {
    let mut s = AppState::default();
    let phone = DeviceId([1; 32]);
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("msg1", 100) });

    let mut live1 = note("ride", 50);
    live1.live = Some(nectarlink_core::NotificationLive {
        v: 1,
        progress: Some(20),
        max: Some(100),
        indeterminate: false,
        chip: Some("8 min".into()),
        segments: Vec::new(),
        points: Vec::new(),
        chronometer: false,
        countdown: false,
    });
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: live1.clone() });
    assert_eq!(keys(&s), ["ride", "msg1"], "live notification sits above newer regular notification");

    // Even when a newer regular notification arrives, live stays at the top.
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("msg2", 200) });
    assert_eq!(keys(&s), ["ride", "msg2", "msg1"]);

    // Updating live progress keeps it in place at index 0.
    let mut live2 = live1;
    live2.live.as_mut().unwrap().progress = Some(65);
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: live2 });
    assert_eq!(keys(&s), ["ride", "msg2", "msg1"]);
    assert_eq!(s.notifications[0].notification.live.as_ref().unwrap().progress, Some(65));
}

#[test]
fn notifications_stay_newest_first_and_follow_the_phone() {
    let mut s = AppState::default();
    let (phone, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
    let reset = NodeEvent::NotificationsReset { device: phone, items: vec![note("a", 10), note("b", 30)] };
    assert_eq!(s.apply(&reset), Changes::NOTIFICATIONS | Changes::APPS, "and the app is new");
    s.apply(&NodeEvent::NotificationPosted { device: other, notification: note("c", 20) });
    assert_eq!(keys(&s), ["b", "c", "a"]);
    assert!(s.notifications.iter().all(|n| n.notification.icon.is_none()), "icons live on disk");

    // An update replaces the old version and moves to its new time.
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("a", 40) });
    assert_eq!(keys(&s), ["a", "b", "c"]);

    assert_eq!(
        s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "b".into() }),
        Changes::NOTIFICATIONS
    );
    assert_eq!(s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "b".into() }), Changes::NONE);

    // A snapshot replaces only that phone's notifications.
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: Vec::new() });
    assert_eq!(keys(&s), ["c"]);
    assert_eq!(s.apply(&NodeEvent::NotificationsReset { device: phone, items: Vec::new() }), Changes::NONE);

    // Unpairing forgets them.
    assert!(s.apply(&NodeEvent::DeviceRemoved(other)).intersects(Changes::NOTIFICATIONS));
    assert!(s.notifications.is_empty());
}

#[test]
fn replies_show_until_their_notification_goes() {
    let mut s = AppState::default();
    let phone = DeviceId([1; 32]);
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("a", 10) });
    s.reply_sending(phone, "a", "On my way");
    s.reply_sending(phone, "a", "Five minutes");
    s.reply_done(phone, "a", "On my way", ReplyState::Sent);
    s.reply_done(phone, "a", "Five minutes", ReplyState::Failed);
    let reply = |text: &str, state| SentReply { text: text.into(), state };
    let sent = reply("On my way", ReplyState::Sent);
    let replies = |s: &AppState| s.replies[&(phone, "a".to_owned())].clone();
    assert_eq!(replies(&s), [sent.clone(), reply("Five minutes", ReplyState::Failed)], "none is lost");
    // Sent again, and this time it goes out.
    s.reply_sending(phone, "a", "Five minutes");
    s.reply_done(phone, "a", "Five minutes", ReplyState::Sent);
    assert_eq!(replies(&s), [sent, reply("Five minutes", ReplyState::Sent)]);

    s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "a".into() });
    assert!(s.replies.is_empty());
}

fn transfer(id: &str, done: u64, state: TransferState) -> Transfer {
    Transfer {
        id: id.into(),
        device: DeviceId([1; 32]),
        direction: nectarlink_core::Direction::Outgoing,
        names: vec!["a.bin".into()],
        files: 1,
        total: 1000,
        done,
        reading: None,
        state,
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: false,
    }
}

#[test]
fn transfers_update_in_place_with_a_speed() {
    let mut s = AppState::default();
    let t0 = Instant::now();
    s.update_transfer(transfer("a", 0, TransferState::Running), t0);
    s.update_transfer(transfer("b", 0, TransferState::Waiting), t0);
    assert_eq!(s.transfers.iter().map(|t| t.transfer.id.as_str()).collect::<Vec<_>>(), ["b", "a"]);
    s.update_transfer(transfer("a", 500, TransferState::Running), t0 + std::time::Duration::from_secs(1));
    let a = s.transfers.iter().find(|t| t.transfer.id == "a").unwrap();
    assert_eq!((a.transfer.done, a.rate), (500, 500.0));
    s.update_transfer(transfer("a", 1000, TransferState::Done { saved: Vec::new() }), t0);
    assert_eq!(s.transfers[1].rate, 0.0, "no speed once finished");

    assert_eq!(s.clear_finished_transfers(), Changes::TRANSFERS);
    assert_eq!(s.transfers.len(), 1, "the waiting one stays");
    for i in 0..(MAX_FINISHED_TRANSFERS + 5) {
        s.update_transfer(transfer(&i.to_string(), 1000, TransferState::Done { saved: Vec::new() }), t0);
    }
    assert_eq!(s.transfers.len(), MAX_FINISHED_TRANSFERS + 1);
}

#[test]
fn update_transfer_saved_rewrites_done_paths_and_names() {
    let mut s = AppState::default();
    let t0 = Instant::now();
    let initial = PathBuf::from("/downloads/video.mp4");
    let moved = PathBuf::from("/pictures/video (2).mp4");
    s.update_transfer(transfer("running", 100, TransferState::Running), t0);
    s.update_transfer(transfer("done", 1000, TransferState::Done { saved: vec![initial] }), t0);

    assert_eq!(s.update_transfer_saved("missing", vec![moved.clone()]), Changes::NONE);
    assert_eq!(s.update_transfer_saved("running", vec![moved.clone()]), Changes::NONE);
    assert_eq!(s.update_transfer_saved("done", Vec::new()), Changes::NONE);

    assert_eq!(s.update_transfer_saved("done", vec![moved.clone()]), Changes::TRANSFERS);
    let row = s.transfers.iter().find(|t| t.transfer.id == "done").unwrap();
    assert_eq!(row.transfer.state, TransferState::Done { saved: vec![moved.clone()] });
    assert_eq!(row.transfer.names, vec!["video (2).mp4"]);

    assert_eq!(s.update_transfer_saved("done", vec![moved]), Changes::NONE);
}

#[test]
fn the_feed_is_bounded() {
    let mut s = AppState::default();
    for i in 0..(MAX_NOTIFICATIONS as i64 + 10) {
        s.apply(&NodeEvent::NotificationPosted {
            device: DeviceId([1; 32]),
            notification: note(&i.to_string(), i),
        });
    }
    assert_eq!(s.notifications.len(), MAX_NOTIFICATIONS);
    assert_eq!(s.notifications[0].notification.when, MAX_NOTIFICATIONS as i64 + 9, "the oldest go first");
}

#[test]
fn hub_notifies_interested_listeners_and_drops_dead_ones() {
    let hub = Hub::new();
    let devices = Arc::new(AtomicUsize::new(0));
    let pairing = Arc::new(AtomicUsize::new(0));
    let d = devices.clone();
    hub.subscribe(Changes::DEVICES, move || {
        d.fetch_add(1, Ordering::SeqCst);
        true
    });
    let p = pairing.clone();
    hub.subscribe(Changes::PAIRING, move || p.fetch_add(1, Ordering::SeqCst) < 1);
    assert_eq!((devices.load(Ordering::SeqCst), pairing.load(Ordering::SeqCst)), (1, 1), "initial sync");

    hub.update(|s| s.apply(&NodeEvent::DeviceAdded(paired(1, 1))));
    assert_eq!(devices.load(Ordering::SeqCst), 2);
    assert_eq!(pairing.load(Ordering::SeqCst), 1, "not interested");

    // The pairing listener reports it's gone on its next call...
    hub.update(|s| s.set_pairing(PairingView::Starting));
    hub.update(|s| s.set_pairing(PairingView::Idle));
    // ...and isn't called again.
    assert_eq!(pairing.load(Ordering::SeqCst), 2);
    hub.update(|_| Changes::NONE);
    assert_eq!(devices.load(Ordering::SeqCst), 2, "empty changes notify nobody");
}

#[test]
fn history_lasts_as_long_as_chosen() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState { history_enabled: true, ..AppState::default() };
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: vec![note("a", 10)] });
    s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "a".into() });
    let two_days_on = s.history[0].removed_at + days_ms(2);
    // Kept for three days: still there after two.
    assert_eq!(s.prune_history_for(two_days_on, 3), Changes::NONE);
    assert_eq!(s.history.len(), 1);
    // Down to a day: gone.
    assert!(s.prune_history_for(two_days_on, 1).intersects(Changes::HISTORY));
    assert!(s.history.is_empty());
    // Longer history holds more, up to a limit; unknown choices keep a day.
    assert_eq!(max_history_for(1), HISTORY_PER_DAY);
    assert_eq!(max_history_for(7), 7 * HISTORY_PER_DAY);
    assert_eq!(max_history_for(30), MAX_HISTORY_EVER);
    assert_eq!(valid_history_days(5), 1);
    assert_eq!(valid_history_days(30), 30);
}

#[test]
fn a_kept_notification_has_no_one_time_code() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState { history_enabled: true, ..AppState::default() };
    let mut code = note("code", 10);
    code.title = Some("Your verification code".into());
    code.text = Some("482913 expires in 10 minutes".into());
    code.actions = vec![nectarlink_core::NotificationAction {
        id: "0".into(),
        title: "Copy \"482913\"".into(),
        reply: false,
    }];
    code.image = Some(vec![1]);
    let mut plain = note("plain", 20);
    plain.text = Some("See you at 1830".into());
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: vec![code, plain] });
    assert!(s.notifications.iter().any(|n| n.notification.text.as_deref().unwrap().contains("482913")));
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: Vec::new() });

    let kept = |key: &str| s.history.iter().find(|h| h.notification.key == key).unwrap().notification.clone();
    let code = kept("code");
    assert!(!serde_json::to_string(&code).unwrap().contains("482913"));
    assert_eq!(code.text.as_deref(), Some("•••••• expires in 10 minutes"));
    assert_eq!((code.sub, code.image), (None, None));
    assert_eq!(kept("plain").text.as_deref(), Some("See you at 1830"));
}

#[test]
fn gone_notifications_are_kept_for_a_day() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState { history_enabled: true, ..AppState::default() };
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: vec![note("a", 10), note("b", 20)] });
    assert!(s.history.is_empty());

    // Removed on the phone (or dismissed here).
    let changes = s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "a".into() });
    assert!(changes.intersects(Changes::HISTORY));
    assert_eq!(s.history.iter().map(|h| h.notification.key.as_str()).collect::<Vec<_>>(), ["a"]);

    // Gone while disconnected: the next full list leaves it out.
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: vec![note("c", 30)] });
    assert_eq!(s.history.iter().map(|h| h.notification.key.as_str()).collect::<Vec<_>>(), ["b", "a"]);

    // Old entries go.
    let later = s.history[0].removed_at + history_ms() + 1;
    assert!(s.prune_history(later).intersects(Changes::HISTORY));
    assert!(s.history.is_empty());

    // Turned off: nothing kept, and what was is cleared.
    s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "c".into() });
    assert_eq!(s.history.len(), 1);
    s.set_history_enabled(false);
    assert!(s.history.is_empty());
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("d", 40) });
    s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "d".into() });
    assert!(s.history.is_empty());
}

#[test]
fn apps_and_their_rules() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState::default();
    let changes = s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("a", 10) });
    assert!(changes.intersects(Changes::APPS), "a new app");
    let app = s.notifications[0].notification.app.clone();
    assert!(s.app_names.contains_key(&app));
    assert_eq!(s.app_rule(&app), AppRule::Show);
    let hiding = s.set_app_rule(&app, AppRule::Hidden);
    assert!(hiding.intersects(Changes::NOTIFICATIONS));
    assert!(hiding.intersects(Changes::MESSAGES), "Messages drops the app's chats (#530)");
    assert_eq!(s.app_rule(&app), AppRule::Hidden);
    assert_eq!(s.hidden_apps().into_iter().collect::<Vec<_>>(), std::slice::from_ref(&app));
    s.set_app_rule("com.example.quiet", AppRule::Quiet);
    assert!(!s.hidden_apps().contains("com.example.quiet"), "quiet apps keep their chats");
    s.set_app_rule("com.example.quiet", AppRule::Show);
    assert_eq!(s.set_app_rule(&app, AppRule::Hidden), Changes::NONE);
    s.set_app_rule(&app, AppRule::Show);
    assert!(s.app_rules.is_empty(), "the default isn't stored");
}

#[test]
fn a_removed_app_comes_back_new_with_its_next_notification() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState::default();
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("a", 10) });
    let app = s.notifications[0].notification.app.clone();
    s.set_app_rule(&app, AppRule::Hidden);
    s.set_app_expanded(&app, true);
    assert!(s.set_own_popups(&app, true).intersects(Changes::APPS), "Settings and the saved rules follow");
    assert_eq!(s.set_own_popups(&app, true), Changes::NONE);

    let removed = s.forget_app(&app);
    assert!(removed.intersects(Changes::APPS), "Settings and the saved rules follow");
    assert!(removed.intersects(Changes::MESSAGES), "a hidden app's chats come back to Messages");
    assert!(!s.app_names.contains_key(&app));
    assert_eq!(s.app_rule(&app), AppRule::Show, "its rule went with it");
    assert!(!s.is_app_expanded(&app));
    assert!(s.own_popup_apps.is_empty());
    assert!(s.hidden_apps().is_empty(), "the phones are no longer told to keep it");
    assert_eq!(s.forget_app(&app), Changes::NONE, "nothing left to remove");
    assert_eq!(s.forget_app("com.never.seen"), Changes::NONE);

    // It posts again: a new entry, shown normally.
    let back = s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("b", 20) });
    assert!(back.intersects(Changes::APPS));
    assert_eq!(s.app_names.get(&app).map(String::as_str), Some("Chat"));
    assert_eq!(s.app_rule(&app), AppRule::Show);

    // A phone's whole list, when it reconnects, brings it back too.
    s.forget_app(&app);
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: vec![note("c", 30)] });
    assert!(s.app_names.contains_key(&app));
}

#[test]
fn removing_an_app_with_only_a_name_leaves_the_feed_alone() {
    let mut s = AppState::default();
    s.app_names.insert("com.gone".into(), "Gone".into());
    assert_eq!(s.forget_app("com.gone"), Changes::APPS);
    assert!(s.app_names.is_empty());
}

#[test]
fn phone_toggles_follow_events_and_clear_on_offline_or_unpair() {
    let mut s = AppState::default();
    let phone = DeviceId([1; 32]);
    s.apply(&NodeEvent::DeviceAdded(paired(1, 10)));
    let online = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 };
    s.apply(&NodeEvent::LinkChanged { device: phone, link: online });

    let toggles = PhoneToggles {
        dnd: false,
        ringer: "ring".into(),
        flashlight: Some(false),
        volume: 60,
        brightness: 70,
        wifi: true,
        bluetooth: true,
        location: Some(false),
        ring_volume: Some(70),
        notification_volume: Some(50),
        alarm_volume: Some(90),
        auto_brightness: Some(true),
    };
    assert_eq!(
        s.apply(&NodeEvent::PhoneToggles { device: phone, toggles: toggles.clone() }),
        Changes::TOGGLES
    );
    assert_eq!(s.toggles.get(&phone), Some(&toggles));
    assert_eq!(s.apply(&NodeEvent::PhoneToggles { device: phone, toggles: toggles.clone() }), Changes::NONE);

    let offline = LinkState::Offline { last_seen: Some(100) };
    let changes = s.apply(&NodeEvent::LinkChanged { device: phone, link: offline });
    assert!(changes.intersects(Changes::TOGGLES));
    assert!(!s.toggles.contains_key(&phone));

    s.apply(&NodeEvent::PhoneToggles { device: phone, toggles });
    assert!(s.apply(&NodeEvent::DeviceRemoved(phone)).intersects(Changes::TOGGLES));
    assert!(s.toggles.is_empty());
}

#[test]
fn cleared_notifications_stay_cleared_until_a_new_post() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState::default();
    let missed_call = note("call", 10);
    let alarm = note("alarm", 20);
    s.apply(&NodeEvent::NotificationsReset {
        device: phone,
        items: vec![missed_call.clone(), alarm.clone()],
    });

    // Cleared here; the phone couldn't remove it (or wasn't reachable).
    s.mark_cleared(phone, "call");
    s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "call".into() });
    assert_eq!(keys(&s), ["alarm"]);

    // A reconnect or Refresh sends the phone's list again: it stays gone.
    s.apply(&NodeEvent::NotificationsReset {
        device: phone,
        items: vec![missed_call.clone(), alarm.clone()],
    });
    assert_eq!(keys(&s), ["alarm"]);
    // So does the same post sent again on its own.
    assert_eq!(
        s.apply(&NodeEvent::NotificationPosted { device: phone, notification: missed_call.clone() }),
        Changes::NONE
    );
    assert_eq!(keys(&s), ["alarm"]);

    // A newer post under the same key (another missed call) shows.
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("call", 30) });
    assert!(keys(&s).contains(&"call"));
    assert!(s.cleared.is_empty());
}

/// A step of a download, with the new time apps give each.
fn step(key: &str, when: i64, progress: u32) -> Notification {
    let live = nectarlink_core::NotificationLive {
        v: 1,
        progress: Some(progress),
        max: Some(100),
        indeterminate: false,
        chip: None,
        segments: Vec::new(),
        points: Vec::new(),
        chronometer: false,
        countdown: false,
    };
    Notification { live: Some(live), ..note(key, when) }
}

/// Clears a notification as `notifications::dismiss` does.
fn clear_here(s: &mut AppState, device: DeviceId, key: &str) {
    assert!(s.mark_cleared(device, key));
    s.apply(&NodeEvent::NotificationRemoved { device, key: key.into() });
}

#[test]
fn a_cleared_download_stays_away_until_it_ends() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState::default();
    let posted = |notification| NodeEvent::NotificationPosted { device: phone, notification };
    let removed = NodeEvent::NotificationRemoved { device: phone, key: "file".into() };
    s.apply(&posted(step("file", 10, 5)));
    clear_here(&mut s, phone, "file");
    // One was on its way; the phone removes it, and the app posts its next steps (#1723).
    assert_eq!(s.apply(&posted(step("file", 11, 6))), Changes::NONE);
    assert_eq!(s.apply(&removed), Changes::NONE);
    for i in 0..5 {
        assert_eq!(s.apply(&posted(step("file", 12 + i, 10))), Changes::NONE);
    }
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: vec![step("file", 20, 50)] });
    assert!(keys(&s).is_empty(), "nor with the phone's list");
    // Its end shows, even under the time it began with, and so does another download after it.
    s.apply(&posted(note("file", 10)));
    assert_eq!(keys(&s), ["file"]);
    s.apply(&posted(step("file", 40, 1)));
    assert!(s.notifications[0].notification.live.is_some());
}

#[test]
fn a_cleared_download_that_just_goes_away_does_not_hold_back_the_next() {
    let phone = DeviceId([1; 32]);
    let posted = |when| NodeEvent::NotificationPosted { device: phone, notification: step("file", when, 5) };
    let removed = NodeEvent::NotificationRemoved { device: phone, key: "file".into() };
    let mut s = AppState::default();
    s.apply(&posted(10));
    clear_here(&mut s, phone, "file");
    s.apply(&removed);
    s.apply(&posted(11));
    s.apply(&removed);
    s.apply(&posted(12));
    assert_eq!(keys(&s), ["file"]);

    // Android doesn't let the phone remove an ongoing one: the first removal is its end.
    let mut s = AppState::default();
    let ongoing = Notification { ongoing: true, ..step("file", 10, 5) };
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: ongoing });
    clear_here(&mut s, phone, "file");
    s.apply(&posted(11));
    assert!(keys(&s).is_empty());
    s.apply(&removed);
    s.apply(&posted(12));
    assert_eq!(keys(&s), ["file"]);
}

#[test]
fn a_cleared_ride_shows_its_next_step() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState::default();
    let ride = |when| {
        let mut n = step("ride", when, 20);
        n.live.as_mut().unwrap().segments = vec![nectarlink_core::LiveSegment { length: 50, color: None }];
        NodeEvent::NotificationPosted { device: phone, notification: n }
    };
    s.apply(&ride(10));
    clear_here(&mut s, phone, "ride");
    s.apply(&ride(11));
    assert_eq!(keys(&s), ["ride"]);
}

#[test]
fn clears_are_forgotten_once_the_phone_drops_them() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState::default();
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: vec![note("a", 10)] });
    s.mark_cleared(phone, "a");
    s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "a".into() });
    assert_eq!(s.cleared.len(), 1);
    // Gone from the phone too: nothing left to hold back.
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: vec![] });
    assert!(s.cleared.is_empty());
}

#[test]
fn undo_brings_a_cleared_notification_back_for_good() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState { history_enabled: true, ..AppState::default() };
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: vec![note("a", 10)] });
    let views = s.notifications.clone();
    s.mark_cleared(phone, "a");
    s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "a".into() });
    s.record_dismissed(views, "Notification dismissed".into());
    s.undo_dismiss();
    assert_eq!(keys(&s), ["a"]);
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: vec![note("a", 10)] });
    assert_eq!(keys(&s), ["a"]);
}

#[test]
fn app_group_expansion_and_undo_dismiss_work() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState { history_enabled: true, ..AppState::default() };
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("a", 10) });
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("b", 20) });
    let app = s.notifications[0].notification.app.clone();

    assert!(!s.is_app_expanded(&app));
    assert!(s.toggle_app_expanded(&app).intersects(Changes::NOTIFICATIONS | Changes::APPS));
    assert!(s.is_app_expanded(&app));
    assert!(s.toggle_app_expanded(&app).intersects(Changes::NOTIFICATIONS | Changes::APPS));
    assert!(!s.is_app_expanded(&app));

    let dismissed = s.notifications.clone();
    s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "a".into() });
    s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "b".into() });
    s.record_dismissed(dismissed, "Dismissed 2 from Chat".into());
    assert!(s.notifications.is_empty());
    assert_eq!(s.history.len(), 2);
    assert_eq!(s.last_dismissed_label, "Dismissed 2 from Chat");

    let changes = s.undo_dismiss();
    assert!(changes.intersects(Changes::NOTIFICATIONS));
    assert_eq!(keys(&s), ["b", "a"]);
    assert!(s.history.is_empty());
    assert!(s.last_dismissed_label.is_empty());
}

#[test]
fn unpairing_a_phone_removes_its_transfers_for_good() {
    let mut s = AppState::default();
    let phone = DeviceId([1; 32]);
    s.apply(&NodeEvent::Transfer(transfer("t1", 450, TransferState::Running)));
    let mut other = transfer("t2", 450, TransferState::Running);
    other.device = DeviceId([2; 32]);
    s.apply(&NodeEvent::Transfer(other));

    assert!(s.apply(&NodeEvent::DeviceRemoved(phone)).intersects(Changes::TRANSFERS));
    assert_eq!(s.transfers.len(), 1);
    assert_eq!(s.transfers[0].transfer.id, "t2");

    // Unpairing cancels it, and that news arrives after the row has gone.
    assert_eq!(s.apply(&NodeEvent::Transfer(transfer("t1", 450, TransferState::Cancelled))), Changes::NONE);
    assert_eq!(s.transfers.len(), 1);
}

#[test]
fn transfer_events_update_matching_send_queue_item_in_place() {
    let mut s = AppState::default();
    let peer = DeviceId([1; 32]);
    s.set_send_queue(vec![nectarlink_core::QueueItem {
        id: "q-transfer-1".into(),
        seq: 1,
        peer,
        peer_name: "Pixel".into(),
        kind: nectarlink_core::QueueKind::Files,
        status: nectarlink_core::QueueStatus::Sending,
        created_at: 100,
        expires_at: 200,
        attempts: 1,
        title: "a.bin".into(),
        detail: "1000 B".into(),
        bytes_total: 1000,
        bytes_done: 0,
        files_total: 1,
        files_done: 0,
        files: Vec::new(),
        started: false,
    }]);

    let t = transfer("q-transfer-1", 450, TransferState::Running);
    let changes = s.apply(&NodeEvent::Transfer(t));
    assert_eq!(changes, Changes::TRANSFERS | Changes::QUEUE);
    assert_eq!(s.send_queue[0].bytes_done, 450);
    assert_eq!(s.send_queue[0].bytes_total, 1000);
}

#[test]
fn notification_alert_revision_tracks_alertable_posts_and_skips_live_quiet_and_snapshots() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState::default();

    // Live updates (new and updated) never bump the Island alert revision.
    let mut live = note("timer", 100);
    live.live = Some(nectarlink_core::NotificationLive {
        v: 1,
        progress: Some(20),
        max: Some(100),
        indeterminate: false,
        chip: Some("2m".into()),
        segments: Vec::new(),
        points: Vec::new(),
        chronometer: false,
        countdown: false,
    });
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: live.clone() });
    assert_eq!(s.notification_alert_revision, 0);
    assert_eq!(s.last_alert_notification, None);
    live.live.as_mut().unwrap().progress = Some(50);
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: live.clone() });
    assert_eq!(s.notification_alert_revision, 0);

    // Snapshots do not fire alerts.
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: vec![note("old", 10)] });
    assert_eq!(s.notification_alert_revision, 0);

    // A real incoming regular notification bumps the revision.
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("chat", 200) });
    assert_eq!(s.notification_alert_revision, 1);
    assert_eq!(s.last_alert_notification, Some((phone, "chat".into())));

    // An identical no-op re-post does not re-alert.
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("chat", 200) });
    assert_eq!(s.notification_alert_revision, 1);

    // A same-key chat update with changed text or timestamp does re-alert.
    let mut updated = note("chat", 250);
    updated.text = Some("Second message".into());
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: updated });
    assert_eq!(s.notification_alert_revision, 2);
    assert_eq!(s.last_alert_notification, Some((phone, "chat".into())));

    // Quiet and Hidden apps never bump the Island alert revision.
    s.set_app_rule("com.quiet", AppRule::Quiet);
    s.set_app_rule("com.hidden", AppRule::Hidden);
    let mut quiet = note("q1", 300);
    quiet.app = "com.quiet".into();
    let mut hidden = note("h1", 310);
    hidden.app = "com.hidden".into();
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: quiet });
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: hidden });
    assert_eq!(s.notification_alert_revision, 2);
    assert_eq!(s.last_alert_notification, Some((phone, "chat".into())));

    // Undoing a dismiss restores to the feed without firing a fresh alert.
    let dismissed = s.notifications.iter().filter(|v| v.notification.key == "chat").cloned().collect();
    s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "chat".into() });
    assert_eq!(s.last_alert_notification, None);
    s.record_dismissed(dismissed, "Dismissed".into());
    s.undo_dismiss();
    assert_eq!(s.notification_alert_revision, 2);

    // A Live Update turning into a regular completion notification alerts once.
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: live });
    assert_eq!(s.notification_alert_revision, 2);
    let mut done = note("timer", 400);
    done.title = Some("Download complete".into());
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: done });
    assert_eq!(s.notification_alert_revision, 3);
    assert_eq!(s.last_alert_notification, Some((phone, "timer".into())));

    // Even when the feed is full (MAX_NOTIFICATIONS), a newer post still alerts,
    // while an older post dropped by truncation does not.
    for i in 0..MAX_NOTIFICATIONS {
        s.apply(&NodeEvent::NotificationPosted {
            device: phone,
            notification: note(&format!("fill-{i}"), 1_000 + i as i64),
        });
    }
    let rev_before = s.notification_alert_revision;
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("newest-at-cap", 5_000) });
    assert_eq!(s.notification_alert_revision, rev_before + 1);
    assert_eq!(s.last_alert_notification, Some((phone, "newest-at-cap".into())));

    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("too-old", 1) });
    assert_eq!(s.notification_alert_revision, rev_before + 1);

    // Removing the device clears the tracked last alert.
    let mut silent_refresh = note("newest-at-cap", 6_000);
    silent_refresh.silent = true;
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: silent_refresh });
    assert_eq!(
        s.notification_alert_revision,
        rev_before + 1,
        "silent update of existing key does not re-alert"
    );

    s.apply(&NodeEvent::DeviceRemoved(phone));
    assert_eq!(s.last_alert_notification, None);
}

#[test]
fn a_list_sent_anew_keeps_the_alert_only_while_its_notification_is_there() {
    let phone = DeviceId([1; 32]);
    let other = DeviceId([2; 32]);
    let mut s = AppState::default();
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("old", 10) });
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("chat", 20) });

    s.apply(&NodeEvent::NotificationsReset { device: other, items: Vec::new() });
    s.apply(&NodeEvent::NotificationsReset { device: phone, items: vec![note("chat", 20), note("old", 10)] });
    assert_eq!(s.last_alert_notification, Some((phone, "chat".into())));
    assert_eq!(s.notification_alert_revision, 2, "the list itself is no alert");

    s.apply(&NodeEvent::NotificationsReset { device: phone, items: vec![note("old", 10)] });
    assert_eq!(s.last_alert_notification, None);
}

#[test]
fn the_users_own_message_does_not_alert() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState::default();
    let message = |text: &str, self_sent: bool| nectarlink_core::NotificationChatMessage {
        sender: (!self_sent).then(|| "Sam".to_owned()),
        text: text.into(),
        time: 1,
        self_sent,
        avatar: None,
    };
    let chat = |when: i64, messages: Vec<nectarlink_core::NotificationChatMessage>| {
        let mut n = note("chat", when);
        n.text = messages.last().map(|m| m.text.clone());
        n.conversation = Some(nectarlink_core::NotificationConversation {
            v: 1,
            id: None,
            unnamed: false,
            title: "Sam".into(),
            group: false,
            avatar: None,
            messages,
        });
        n
    };
    let post = |s: &mut AppState, notification: Notification| {
        s.apply(&NodeEvent::NotificationPosted { device: phone, notification });
    };
    post(&mut s, chat(10, vec![message("Lunch?", false)]));
    assert_eq!(s.notification_alert_revision, 1);

    let answered = chat(20, vec![message("Lunch?", false), message("Sure", true)]);
    assert!(is_own_message(&answered));
    post(&mut s, answered);
    assert_eq!(s.notification_alert_revision, 1);
    assert_eq!(s.last_alert_notification, None, "it's answered");
    assert_eq!(s.notifications[0].notification.text.as_deref(), Some("Sure"), "the list still follows");

    // The next one from the other side alerts again.
    post(&mut s, chat(30, vec![message("Sure", true), message("At one?", false)]));
    assert_eq!(s.notification_alert_revision, 2);
    assert_eq!(s.last_alert_notification, Some((phone, "chat".into())));

    // Also with nothing of the conversation in the list yet.
    s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "chat".into() });
    post(&mut s, chat(40, vec![message("On my way", true)]));
    assert_eq!(s.notification_alert_revision, 2);
}

#[test]
fn not_when_open_is_quiet_only_while_the_app_is_open_here() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState { history_enabled: true, ..AppState::default() };
    let app = note("a", 1).app;
    s.set_app_rule(&app, AppRule::NotWhenOpen);
    assert!(s.hidden_apps().is_empty(), "the phone still sends them");

    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("a", 10) });
    assert_eq!(s.notification_alert_revision, 1, "not open: it alerts");

    s.set_open_here(&app, true);
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: note("b", 20) });
    assert!(!s.pops_up(&note("b", 20)));
    assert_eq!(s.notification_alert_revision, 1);
    assert_eq!(s.notifications.len(), 2, "it's in the list all the same");

    // A one-time code comes through.
    let mut code = note("c", 30);
    code.text = Some("Your verification code is 482913".into());
    assert!(s.pops_up(&code));
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: code });
    assert_eq!(s.notification_alert_revision, 2);

    // Cleared on the phone: gone here, and in the history.
    s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "b".into() });
    assert_eq!(s.notifications.len(), 2);
    assert_eq!(s.history[0].notification.key, "b");

    s.set_open_here(&app, false);
    assert!(s.pops_up(&note("d", 40)), "closed again");
    // Another rule doesn't ask whether it's open.
    s.set_open_here(&app, true);
    s.set_app_rule(&app, AppRule::Show);
    assert!(s.pops_up(&note("d", 40)));
}

#[test]
fn offline_and_removal_clear_only_that_peers_laser_via_laser_change() {
    let presenter = DeviceId([1; 32]);
    let bystander = DeviceId([2; 32]);
    let mut s = AppState::default();
    s.apply(&NodeEvent::DeviceAdded(paired(1, 1)));
    s.apply(&NodeEvent::DeviceAdded(paired(2, 2)));
    // Mark both online first so Offline is a real link transition.
    let online = LinkState::Online { path: nectarlink_core::ConnectionPath::Lan, rtt_ms: 5 };
    s.apply(&NodeEvent::LinkChanged { device: presenter, link: online.clone() });
    s.apply(&NodeEvent::LinkChanged { device: bystander, link: online });
    s.laser = Some((presenter, 0.5, 0.25));

    // Another peer going offline must not clear the presenter's laser.
    let bystander_offline =
        s.apply(&NodeEvent::LinkChanged { device: bystander, link: LinkState::Offline { last_seen: None } });
    assert_eq!(s.laser, Some((presenter, 0.5, 0.25)));
    assert!(!bystander_offline.intersects(Changes::LASER));
    assert!(!bystander_offline.intersects(Changes::REMOTE));

    // The presenter going offline clears the laser via Changes::LASER alone (not REMOTE).
    let presenter_offline =
        s.apply(&NodeEvent::LinkChanged { device: presenter, link: LinkState::Offline { last_seen: None } });
    assert_eq!(s.laser, None);
    assert!(presenter_offline.intersects(Changes::LASER));
    assert!(!presenter_offline.intersects(Changes::REMOTE));

    // Unpairing clears only the matching owner's laser via Changes::LASER (not REMOTE).
    s.laser = Some((presenter, 0.3, 0.7));
    let remove_bystander = s.apply(&NodeEvent::DeviceRemoved(bystander));
    assert_eq!(s.laser, Some((presenter, 0.3, 0.7)));
    assert!(!remove_bystander.intersects(Changes::LASER));

    let remove_presenter = s.apply(&NodeEvent::DeviceRemoved(presenter));
    assert_eq!(s.laser, None);
    assert!(remove_presenter.intersects(Changes::LASER));
    assert!(!remove_presenter.intersects(Changes::REMOTE));
}

#[test]
fn set_media_suppresses_empty_to_empty_and_preserves_device_order() {
    let a = DeviceId([1; 32]);
    let b = DeviceId([2; 32]);
    let view = |device: DeviceId, id: &str| PlayerView {
        device,
        player: MediaPlayer {
            id: id.into(),
            app: id.into(),
            title: None,
            artist: None,
            album: None,
            playing: false,
            duration: None,
            position: None,
            actions: Vec::new(),
            art_key: None,
            art: None,
        },
        art: None,
        at: std::time::UNIX_EPOCH,
    };
    let mut s = AppState::default();
    assert_eq!(s.set_media(a, Vec::new()), Changes::NONE);

    assert_eq!(s.set_media(a, vec![view(a, "a1")]), Changes::MEDIA);
    assert_eq!(s.set_media(b, vec![view(b, "b1")]), Changes::MEDIA);
    // Updating a keeps a's players before b's.
    assert_eq!(s.set_media(a, vec![view(a, "a2"), view(a, "a3")]), Changes::MEDIA);
    let ids: Vec<&str> = s.media.iter().map(|p| p.player.id.as_str()).collect();
    assert_eq!(ids, vec!["a2", "a3", "b1"]);

    // Clearing a emits MEDIA once, then suppresses empty-to-empty.
    assert_eq!(s.set_media(a, Vec::new()), Changes::MEDIA);
    assert_eq!(s.set_media(a, Vec::new()), Changes::NONE);
    let ids: Vec<&str> = s.media.iter().map(|p| p.player.id.as_str()).collect();
    assert_eq!(ids, vec!["b1"]);
}

/// Two kinds of change with one bit would each wake what waits for the other.
#[test]
fn every_kind_of_change_has_its_own_bit() {
    let source = include_str!("mod.rs");
    let mut bits: Vec<&str> = source
        .lines()
        .filter_map(|l| l.trim().strip_prefix("pub const ")?.split_once(": Changes = Changes(1 << "))
        .filter_map(|(_, bit)| bit.strip_suffix(");"))
        .collect();
    let all = bits.len();
    assert!(all > 30, "the list is read: {all}");
    bits.sort_unstable();
    bits.dedup();
    assert_eq!(bits.len(), all, "two kinds of change share a bit in state/mod.rs");
}

#[test]
fn another_pc_is_never_taken_for_the_phone() {
    let device = |n: u8, kind: DeviceKind, online: bool| {
        let mut d = DeviceView::from(paired(n, i64::from(n)));
        d.info.kind = kind;
        if online {
            d.link = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 3 };
        }
        d
    };
    let id = |d: Option<&DeviceView>| d.map(|d| d.id.0[0]);
    let pc = device(1, DeviceKind::Desktop, true);
    let away = device(2, DeviceKind::Phone, false);
    let near = device(3, DeviceKind::Tablet, true);

    let all = [pc.clone(), away.clone(), near.clone()];
    assert_eq!(id(phone_to_use(&all, None)), Some(3));
    assert_eq!(id(phone_to_use(&all, Some(pc.id))), Some(3));
    assert_eq!(id(phone_to_use(&all, Some(away.id))), Some(3));
    // Only the PC is connected: the phone is still the phone.
    let one = [pc.clone(), away.clone()];
    assert_eq!(id(phone_to_use(&one, None)), Some(2));
    assert_eq!(id(phone_to_use(&[pc], None)), None);
}

#[test]
fn evicting_a_cleared_download_signals_notifications_change_for_persistence() {
    let phone = DeviceId([9; 32]);
    let download = |key: &str, when: i64, ongoing: bool| {
        let mut n = note(key, when);
        n.ongoing = ongoing;
        n.live = Some(nectarlink_core::NotificationLive {
            v: 1,
            progress: Some(25),
            max: Some(100),
            indeterminate: false,
            chip: None,
            segments: Vec::new(),
            points: Vec::new(),
            chronometer: false,
            countdown: false,
        });
        n
    };

    // Case 1: Ongoing download cleared on PC, then removed on phone -> must emit
    // Changes::NOTIFICATIONS so notification_store persists the eviction.
    let mut s = AppState::default();
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: download("dl-1", 100, true) });
    assert!(s.mark_cleared(phone, "dl-1"));
    s.notifications.clear();
    assert!(s.cleared.contains_key(&(phone, "dl-1".into())));

    let changes = s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "dl-1".into() });
    assert!(changes.intersects(Changes::NOTIFICATIONS));
    assert!(!s.cleared.contains_key(&(phone, "dl-1".into())));

    // A non-ongoing download's first removal is the dismissal echo (`echo = true`)
    // and keeps the entry; the second removal evicts it and emits NOTIFICATIONS.
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: download("dl-2", 200, false) });
    assert!(s.mark_cleared(phone, "dl-2"));
    s.notifications.clear();
    assert_eq!(s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "dl-2".into() }), Changes::NONE);
    assert!(s.cleared.contains_key(&(phone, "dl-2".into())));
    assert!(
        s.apply(&NodeEvent::NotificationRemoved { device: phone, key: "dl-2".into() })
            .intersects(Changes::NOTIFICATIONS)
    );
    assert!(!s.cleared.contains_key(&(phone, "dl-2".into())));

    // Case 2: Empty NotificationsReset pruning a cleared download must also emit
    // Changes::NOTIFICATIONS even when `self.notifications` is already empty.
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: download("dl-3", 300, true) });
    assert!(s.mark_cleared(phone, "dl-3"));
    s.notifications.clear();
    let reset = s.apply(&NodeEvent::NotificationsReset { device: phone, items: Vec::new() });
    assert!(reset.intersects(Changes::NOTIFICATIONS));
    assert!(!s.cleared.contains_key(&(phone, "dl-3".into())));

    // Case 3: Removing a device that still has entries in `self.cleared` must
    // also emit Changes::NOTIFICATIONS even when `self.notifications` is empty.
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: download("dl-4", 400, true) });
    assert!(s.mark_cleared(phone, "dl-4"));
    s.notifications.clear();
    let removed = s.apply(&NodeEvent::DeviceRemoved(phone));
    assert!(removed.intersects(Changes::NOTIFICATIONS));
    assert!(!s.cleared.contains_key(&(phone, "dl-4".into())));
}

/// A notification of `app`, whose name is the same.
fn from_app(app: &str) -> Notification {
    Notification { app: app.into(), app_name: app.into(), ..note(app, 10) }
}

fn listed(s: &AppState) -> Vec<&str> {
    s.app_names.keys().map(String::as_str).collect()
}

#[test]
fn unpairing_takes_the_apps_only_that_phone_sent() {
    let (old, new) = (DeviceId([1; 32]), DeviceId([2; 32]));
    let mut s = AppState::default();
    s.set_devices(vec![paired(1, 10), paired(2, 20)]);
    for app in ["bank", "mail", "whatsapp"] {
        s.apply(&NodeEvent::NotificationPosted { device: old, notification: from_app(app) });
    }
    s.apply(&NodeEvent::NotificationPosted { device: new, notification: from_app("mail") });
    s.set_app_rule("whatsapp", AppRule::Quiet);

    assert!(s.apply(&NodeEvent::DeviceRemoved(old)).intersects(Changes::APPS));
    assert_eq!(listed(&s), ["mail", "whatsapp"], "the other phone's, and the one with a rule");
    assert_eq!(s.app_rule("whatsapp"), AppRule::Quiet);

    // Paired again: back with what it sends next.
    s.apply(&NodeEvent::DeviceAdded(paired(1, 30)));
    s.apply(&NodeEvent::NotificationPosted { device: old, notification: from_app("bank") });
    assert_eq!(listed(&s), ["bank", "mail", "whatsapp"]);
}

#[test]
fn a_rule_a_newer_version_made_keeps_its_app() {
    let phone = DeviceId([1; 32]);
    let mut s = AppState::default();
    s.set_devices(vec![paired(1, 10)]);
    s.apply(&NodeEvent::NotificationPosted { device: phone, notification: from_app("chat") });
    s.newer_app_rules.insert("chat".into(), "future".into());
    s.apply(&NodeEvent::DeviceRemoved(phone));
    assert_eq!(listed(&s), ["chat"]);
}

#[test]
fn apps_follow_a_phone_that_was_paired_again_as_a_new_device() {
    let (old, new) = (DeviceId([1; 32]), DeviceId([2; 32]));
    let mut s = AppState::default();
    s.set_devices(vec![paired(1, 10), paired(2, 20)]);
    s.apply(&NodeEvent::NotificationPosted { device: old, notification: from_app("bank") });
    s.move_app_senders(old, new);
    s.apply(&NodeEvent::DeviceRemoved(old));
    assert_eq!(listed(&s), ["bank"]);
    // Unpaired while the app wasn't there to hear of it.
    assert_eq!(s.keep_apps_of(&[new]), Changes::NONE);
    s.set_devices(Vec::new());
    assert!(s.keep_apps_of(&[]).intersects(Changes::APPS));
    assert!(s.app_names.is_empty());
}

/// Apps kept before their senders were: a phone paired at 100, and the icons' times.
fn with_old_apps() -> AppState {
    let mut s = AppState { history_enabled: true, history_whole: true, ..AppState::default() };
    s.set_devices(vec![paired(2, 100)]);
    for (app, icon) in [
        ("gone", Some(50)),
        ("in history", Some(50)),
        ("on the phone", Some(50)),
        ("ruled", Some(50)),
        ("later", Some(150)),
        ("no icon", None),
    ] {
        s.app_names.insert(app.into(), app.into());
        if let Some(at) = icon {
            s.old_app_icons.insert(app.into(), at);
        }
    }
    s.set_app_rule("ruled", AppRule::Hidden);
    s.history.push(HistoryEntry {
        device: DeviceId([2; 32]),
        notification: from_app("in history"),
        removed_at: unix_ms(SystemTime::now()),
    });
    s.note_senders_from_history();
    s
}

#[test]
fn old_apps_go_only_when_no_paired_phone_can_have_brought_them() {
    let phone = DeviceId([2; 32]);
    let list = NodeEvent::NotificationsReset { device: phone, items: vec![from_app("on the phone")] };
    let mut s = with_old_apps();
    assert_eq!(s.keep_apps_of(&[phone]), Changes::NONE, "not before the phone said what it has");
    assert_eq!(s.app_names.len(), 6);
    assert!(s.apply(&list).intersects(Changes::APPS));
    assert_eq!(listed(&s), ["in history", "later", "no icon", "on the phone", "ruled"]);
    assert_eq!(s.app_rule("ruled"), AppRule::Hidden);

    // Nothing to go by: all stay.
    let unsure: [fn(&mut AppState); 5] = [
        |s| {
            s.set_history_enabled(false);
        },
        |s| s.history_whole = false,
        |s| s.history.clear(),
        // Another phone hasn't connected yet, or was there before the icons.
        |s| {
            s.set_devices(vec![paired(2, 100), paired(3, 100)]);
        },
        |s| {
            s.set_devices(vec![paired(2, 40)]);
        },
    ];
    for (i, change) in unsure.into_iter().enumerate() {
        let mut s = with_old_apps();
        change(&mut s);
        s.apply(&list);
        assert_eq!(s.app_names.len(), 6, "{i}");
    }

    // No device is left: none of them can be anybody's.
    let mut s = with_old_apps();
    s.apply(&NodeEvent::DeviceRemoved(phone));
    assert_eq!(listed(&s), ["ruled"]);
}
