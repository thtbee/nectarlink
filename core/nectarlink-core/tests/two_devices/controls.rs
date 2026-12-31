// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Waits for a capability matrix of `peer` whose `feature` is in a state
/// matching `want`.
async fn wait_feature(
    dev: &mut TestDevice,
    peer: nectarlink_core::DeviceId,
    feature: &str,
    want: impl Fn(&FeatureState) -> bool,
) -> FeatureState {
    wait_for(dev, feature, |e| match e {
        NodeEvent::Capabilities(m) if m.device == peer => m.state(feature).filter(|s| want(s)),
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn capabilities_follow_power_and_toggles() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Right after connecting, the PC knows what the phone offers.
    let matrix = pc.node.capabilities(phone_id).unwrap();
    assert_eq!(matrix.state("device.find_phone"), Some(FeatureState::Available));
    let elevated =
        Upgrade { action: UpgradeAction::RaisePower(PowerLevel::Elevated), effort: Effort::Minutes(2) };
    assert_eq!(matrix.state("clipboard.auto_phone_to_pc"), Some(FeatureState::Locked { upgrade: elevated }));
    // Both devices compute the same matrix for the pair, except that what the
    // phone has to allow for this PC is the phone's own switch on the phone.
    // Whether the PC has heard what the phone allows yet is a race here.
    let as_on_phone = |state: FeatureState| match state {
        FeatureState::Locked { upgrade: Upgrade { action: UpgradeAction::AllowOnPhone(toggle), effort } } => {
            FeatureState::Locked {
                upgrade: Upgrade { action: UpgradeAction::EnableDeviceToggle(toggle), effort },
            }
        }
        other => other,
    };
    let mut from_pc: std::collections::BTreeMap<_, _> =
        matrix.features.iter().map(|(feature, state)| (*feature, as_on_phone(*state))).collect();
    let mut on_phone = phone.node.capabilities(pc_id).unwrap().features;
    // This phone doesn't offer it, and the PC takes that for an app too old to have the switch.
    for features in [&mut from_pc, &mut on_phone] {
        assert!(features.remove("contacts.backup").is_some());
    }
    assert_eq!(on_phone, from_pc);

    // The phone is raised to Elevated and now offers automatic clipboard.
    phone.node.update_power(PowerLevel::Elevated, vec!["clip.read.auto".into(), "clip.write".into()]).await;
    wait_feature(&mut pc, phone_id, "clipboard.auto_phone_to_pc", |s| *s == FeatureState::Available).await;

    // The PC user turns clipboard off for this phone.
    pc.node.set_device_toggle(phone_id, "clipboard", false).unwrap();
    let state =
        wait_feature(&mut pc, phone_id, "clipboard.pc_to_phone", |s| *s != FeatureState::Available).await;
    assert_eq!(
        state,
        FeatureState::Locked {
            upgrade: Upgrade {
                action: UpgradeAction::EnableDeviceToggle("clipboard"),
                effort: Effort::Instant
            }
        }
    );
    let toggles = pc.node.device_toggles(phone_id).unwrap();
    assert!(toggles.contains(&("clipboard", false)) && toggles.contains(&("photos", true)));
    assert!(matches!(pc.node.set_device_toggle(phone_id, "no-such-toggle", true), Err(Error::Unsupported)));

    // What the phone offered is remembered while it's offline.
    phone.node.shutdown().await;
    wait_for(&mut pc, "peer offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    pc.node.set_device_toggle(phone_id, "clipboard", true).unwrap();
    let matrix = pc.node.capabilities(phone_id).unwrap();
    assert_eq!(matrix.state("clipboard.auto_phone_to_pc"), Some(FeatureState::Available));
}

#[tokio::test(flavor = "multi_thread")]
async fn phones_lock_pcs_and_links_open_on_either_side() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &["pc.power"]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    with_timeout("lock", phone.node.pc_power(pc_id, PowerAction::Lock)).await.expect("locked");
    with_timeout("sleep", phone.node.pc_power(pc_id, PowerAction::Sleep)).await.expect("asleep");
    // A PC that can't hibernate (turned off there), or doesn't offer shutting
    // down (a Mac), isn't asked to.
    let refused = phone.node.pc_power(pc_id, PowerAction::Hibernate).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    let refused = phone.node.pc_power(pc_id, PowerAction::Shutdown).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    let refused = phone.node.pc_power(pc_id, PowerAction::Restart).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    let refused = phone.node.pc_power(pc_id, PowerAction::ScreenOff).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    pc.node
        .update_power(
            PowerLevel::Basic,
            vec![
                "pc.power".into(),
                nectarlink_core::PC_HIBERNATE.into(),
                nectarlink_core::PC_SHUTDOWN.into(),
                nectarlink_core::PC_RESTART.into(),
                nectarlink_core::PC_SCREEN_OFF.into(),
            ],
        )
        .await;
    for action in
        [PowerAction::Hibernate, PowerAction::Shutdown, PowerAction::Restart, PowerAction::ScreenOff]
    {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            match phone.node.pc_power(pc_id, action).await {
                Ok(()) => break,
                Err(Error::Unsupported) if tokio::time::Instant::now() < deadline => {
                    tokio::time::sleep(Duration::from_millis(50)).await
                }
                Err(e) => panic!("didn't {}: {e}", action.as_str()),
            }
        }
    }
    // The PC answers first and acts a moment later, so wait for all six and
    // test the actions in any order.
    eventually("the PC's power actions", || pc.platform.power.lock().unwrap().len() >= 6).await;
    let mut done: Vec<_> = pc.platform.power.lock().unwrap().iter().map(|a| a.as_str()).collect();
    done.sort_unstable();
    assert_eq!(done, ["hibernate", "lock", "restart", "screen_off", "shutdown", "sleep"]);

    // A phone doesn't lock or sleep on request.
    let phone_power = pc.node.pc_power(phone_id, PowerAction::Lock).await;
    assert!(matches!(phone_power, Err(Error::Unsupported)), "{phone_power:?}");

    // A lock the PC couldn't do is an error on the phone, not "locked" (#1160).
    pc.platform.lock_fails.store(true, std::sync::atomic::Ordering::SeqCst);
    let failed = with_timeout("failed lock", phone.node.pc_power(pc_id, PowerAction::Lock)).await;
    assert!(matches!(failed, Err(Error::Protocol(_))), "{failed:?}");
    pc.platform.lock_fails.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(pc.platform.power.lock().unwrap().iter().filter(|a| **a == PowerAction::Lock).count(), 1);

    // The PC's user turned PC actions off for the phone.
    pc.node.set_device_toggle(phone_id, "pc_actions", false).unwrap();
    let denied = phone.node.pc_power(pc_id, PowerAction::Lock).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");

    // Links both ways; only web links.
    with_timeout("to pc", phone.node.open_link(pc_id, "https://example.com/a".into())).await.expect("opened");
    with_timeout("to phone", pc.node.open_link(phone_id, "http://example.org".into())).await.expect("opened");
    assert_eq!(*pc.platform.links.lock().unwrap(), ["https://example.com/a"]);
    assert_eq!(*phone.platform.links.lock().unwrap(), ["http://example.org"]);
    let script = pc.node.open_link(phone_id, "javascript:alert(1)".into()).await;
    assert!(script.is_err());
    assert_eq!(phone.platform.links.lock().unwrap().len(), 1);

    // The PC's user turned links off for the phone: nothing opens, and the phone hears why.
    pc.node.set_device_toggle(phone_id, "links", false).unwrap();
    let refused = with_timeout("refused", phone.node.open_link(pc_id, "https://example.com/b".into())).await;
    assert!(matches!(refused, Err(Error::Denied)), "{refused:?}");
    assert_eq!(*pc.platform.links.lock().unwrap(), ["https://example.com/a"]);
    // Each side decides for itself: the phone still opens what the PC sends.
    with_timeout("to phone", pc.node.open_link(phone_id, "https://example.org/c".into()))
        .await
        .expect("opened");
    assert_eq!(phone.platform.links.lock().unwrap().len(), 2);
    pc.node.set_device_toggle(phone_id, "links", true).unwrap();
    with_timeout("on again", phone.node.open_link(pc_id, "https://example.com/d".into()))
        .await
        .expect("opened");
    assert_eq!(pc.platform.links.lock().unwrap().len(), 2);
}

/// Two PCs open links on each other (#731): `pc.links` follows what the
/// other PC offers, and each PC's own `links` switch for the other decides
/// what opens there.
#[tokio::test(flavor = "multi_thread")]
async fn two_pcs_open_links_on_each_other() {
    let mut desktop = device("Desktop", DeviceKind::Desktop).await;
    let mut laptop = device("Laptop", DeviceKind::Laptop).await;
    pair_qr(&mut desktop, &mut laptop).await;
    let (desktop_id, laptop_id) = (desktop.node.device_id(), laptop.node.device_id());

    for (node, peer) in [(&desktop.node, laptop_id), (&laptop.node, desktop_id)] {
        let matrix = node.capabilities(peer).unwrap();
        assert_eq!(matrix.state("pc.links"), Some(FeatureState::Available));
        // The phone's own links feature doesn't apply between PCs.
        assert!(matches!(matrix.state("device.links_to_phone"), Some(FeatureState::Unsupported { .. })));
    }

    with_timeout("to laptop", desktop.node.open_link(laptop_id, "https://example.com/a".into()))
        .await
        .expect("opened");
    with_timeout("to desktop", laptop.node.open_link(desktop_id, "geo:51.5072,-0.1276".into()))
        .await
        .expect("opened");
    assert_eq!(*laptop.platform.links.lock().unwrap(), ["https://example.com/a"]);
    assert_eq!(*desktop.platform.links.lock().unwrap(), ["geo:51.5072,-0.1276"]);
    let script = desktop.node.open_link(laptop_id, "javascript:alert(1)".into()).await;
    assert!(script.is_err());
    assert_eq!(laptop.platform.links.lock().unwrap().len(), 1);

    // The laptop's user turned links off for the desktop: nothing opens
    // there, and the desktop hears why. The laptop still sends its own.
    laptop.node.set_device_toggle(desktop_id, "links", false).unwrap();
    let refused =
        with_timeout("refused", desktop.node.open_link(laptop_id, "https://example.com/b".into())).await;
    assert!(matches!(refused, Err(Error::Denied)), "{refused:?}");
    assert_eq!(laptop.platform.links.lock().unwrap().len(), 1);
    with_timeout("to desktop", laptop.node.open_link(desktop_id, "https://example.org/c".into()))
        .await
        .expect("opened");
    assert_eq!(desktop.platform.links.lock().unwrap().len(), 2);

    laptop.node.set_device_toggle(desktop_id, "links", true).unwrap();
    with_timeout("on again", desktop.node.open_link(laptop_id, "https://example.com/d".into()))
        .await
        .expect("opened");
    assert_eq!(*laptop.platform.links.lock().unwrap(), ["https://example.com/a", "https://example.com/d"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn phone_toggles_arrive_on_connect_change_and_respect_capabilities_and_toggle() {
    use nectarlink_core::{
        PhoneToggleValue, PhoneToggles, TOGGLES_AUTO_BRIGHTNESS, TOGGLES_BLUETOOTH, TOGGLES_BRIGHTNESS,
        TOGGLES_DND, TOGGLES_FLASHLIGHT, TOGGLES_READ, TOGGLES_RINGER, TOGGLES_SHOW, TOGGLES_VOLUME,
        TOGGLES_VOLUMES, TOGGLES_WIFI, ringer_modes, toggle_ids,
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[TOGGLES_SHOW]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[TOGGLES_READ, TOGGLES_RINGER, TOGGLES_VOLUME, TOGGLES_FLASHLIGHT],
    )
    .await;

    let initial = PhoneToggles {
        dnd: false,
        ringer: ringer_modes::RING.into(),
        flashlight: Some(false),
        volume: 65,
        brightness: 40,
        wifi: true,
        bluetooth: true,
        location: None,
        ring_volume: None,
        notification_volume: None,
        alarm_volume: None,
        auto_brightness: None,
    };
    phone.node.toggles_changed(initial.clone()).await.unwrap();

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Initial state arrives on connect.
    let got = wait_for(&mut pc, "initial toggles", |e| match e {
        NodeEvent::PhoneToggles { device, toggles } if *device == phone_id => Some(toggles.clone()),
        _ => None,
    })
    .await;
    assert_eq!(got, initial);

    // Volume, ringer (vibrate), and flashlight work at Basic without extra permissions.
    with_timeout(
        "set volume",
        pc.node.set_phone_toggle(phone_id, toggle_ids::VOLUME.into(), PhoneToggleValue::Level(80)),
    )
    .await
    .unwrap();
    with_timeout(
        "set ringer vibrate",
        pc.node.set_phone_toggle(
            phone_id,
            toggle_ids::RINGER.into(),
            PhoneToggleValue::Mode(ringer_modes::VIBRATE.into()),
        ),
    )
    .await
    .unwrap();
    with_timeout(
        "set flashlight on",
        pc.node.set_phone_toggle(phone_id, toggle_ids::FLASHLIGHT.into(), PhoneToggleValue::Bool(true)),
    )
    .await
    .unwrap();

    // Silent ringer and DND require `toggles.dnd`; brightness requires `toggles.brightness`;
    // Wi-Fi requires `toggles.wifi` (Elevated).
    assert!(matches!(
        pc.node
            .set_phone_toggle(
                phone_id,
                toggle_ids::RINGER.into(),
                PhoneToggleValue::Mode(ringer_modes::SILENT.into()),
            )
            .await,
        Err(Error::Unsupported)
    ));
    assert!(matches!(
        pc.node.set_phone_toggle(phone_id, toggle_ids::DND.into(), PhoneToggleValue::Bool(true)).await,
        Err(Error::Unsupported)
    ));
    assert!(matches!(
        pc.node.set_phone_toggle(phone_id, toggle_ids::BRIGHTNESS.into(), PhoneToggleValue::Level(50)).await,
        Err(Error::Unsupported)
    ));
    assert!(matches!(
        pc.node.set_phone_toggle(phone_id, toggle_ids::WIFI.into(), PhoneToggleValue::Bool(false)).await,
        Err(Error::Unsupported)
    ));

    // Invalid IDs or out-of-range values are rejected as protocol errors.
    assert!(matches!(
        pc.node.set_phone_toggle(phone_id, "unknown".into(), PhoneToggleValue::Bool(true)).await,
        Err(Error::Protocol(_))
    ));
    assert!(matches!(
        pc.node.set_phone_toggle(phone_id, toggle_ids::VOLUME.into(), PhoneToggleValue::Level(101)).await,
        Err(Error::Protocol(_))
    ));

    // Phone unlocks DND, brightness, and Elevated toggles.
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![
                "media.control".into(),
                TOGGLES_READ.into(),
                TOGGLES_RINGER.into(),
                TOGGLES_VOLUME.into(),
                TOGGLES_FLASHLIGHT.into(),
                TOGGLES_DND.into(),
                TOGGLES_BRIGHTNESS.into(),
                TOGGLES_WIFI.into(),
                TOGGLES_BLUETOOTH.into(),
            ],
        )
        .await;
    wait_for(&mut pc, "toggles.wifi available", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == phone_id && m.state("toggles.wifi") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    with_timeout(
        "set ringer silent",
        pc.node.set_phone_toggle(
            phone_id,
            toggle_ids::RINGER.into(),
            PhoneToggleValue::Mode(ringer_modes::SILENT.into()),
        ),
    )
    .await
    .unwrap();
    with_timeout(
        "set dnd on",
        pc.node.set_phone_toggle(phone_id, toggle_ids::DND.into(), PhoneToggleValue::Bool(true)),
    )
    .await
    .unwrap();
    with_timeout(
        "set brightness",
        pc.node.set_phone_toggle(phone_id, toggle_ids::BRIGHTNESS.into(), PhoneToggleValue::Level(90)),
    )
    .await
    .unwrap();
    with_timeout(
        "set wifi off",
        pc.node.set_phone_toggle(phone_id, toggle_ids::WIFI.into(), PhoneToggleValue::Bool(false)),
    )
    .await
    .unwrap();

    let recorded = phone.platform.phone_toggles.lock().unwrap().clone();
    assert_eq!(
        recorded,
        vec![
            (toggle_ids::VOLUME.into(), PhoneToggleValue::Level(80)),
            (toggle_ids::RINGER.into(), PhoneToggleValue::Mode(ringer_modes::VIBRATE.into())),
            (toggle_ids::FLASHLIGHT.into(), PhoneToggleValue::Bool(true)),
            (toggle_ids::RINGER.into(), PhoneToggleValue::Mode(ringer_modes::SILENT.into())),
            (toggle_ids::DND.into(), PhoneToggleValue::Bool(true)),
            (toggle_ids::BRIGHTNESS.into(), PhoneToggleValue::Level(90)),
            (toggle_ids::WIFI.into(), PhoneToggleValue::Bool(false)),
        ]
    );

    // Phone pushes updated toggles state; PC receives it.
    let updated = PhoneToggles {
        dnd: true,
        ringer: ringer_modes::SILENT.into(),
        flashlight: Some(true),
        volume: 80,
        brightness: 90,
        wifi: false,
        bluetooth: true,
        // Location travels too (#746).
        location: Some(true),
        ring_volume: Some(70),
        notification_volume: Some(50),
        alarm_volume: Some(90),
        auto_brightness: Some(true),
    };
    phone.node.toggles_changed(updated.clone()).await.unwrap();
    let got_updated = wait_for(&mut pc, "updated toggles", |e| match e {
        NodeEvent::PhoneToggles { device, toggles } if *device == phone_id && *toggles == updated => {
            Some(toggles.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(got_updated, updated);

    // The newer volumes and automatic brightness (#1447) need their own capabilities.
    assert!(matches!(
        pc.node.set_phone_toggle(phone_id, toggle_ids::RING_VOLUME.into(), PhoneToggleValue::Level(30)).await,
        Err(Error::Unsupported)
    ));
    phone
        .node
        .update_power(
            PowerLevel::Basic,
            vec![
                TOGGLES_READ.into(),
                TOGGLES_VOLUME.into(),
                TOGGLES_VOLUMES.into(),
                TOGGLES_BRIGHTNESS.into(),
                TOGGLES_AUTO_BRIGHTNESS.into(),
            ],
        )
        .await;
    wait_for(&mut pc, "toggles.auto_brightness available", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == phone_id
                && m.state("toggles.auto_brightness") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    for (id, value) in [
        (toggle_ids::RING_VOLUME, PhoneToggleValue::Level(30)),
        (toggle_ids::ALARM_VOLUME, PhoneToggleValue::Level(100)),
        (toggle_ids::AUTO_BRIGHTNESS, PhoneToggleValue::Bool(false)),
    ] {
        with_timeout("set a newer toggle", pc.node.set_phone_toggle(phone_id, id.into(), value.clone()))
            .await
            .unwrap();
        assert_eq!(phone.platform.phone_toggles.lock().unwrap().last(), Some(&(id.into(), value)));
    }
    // A phone without automatic brightness refuses to switch it.
    phone.node.toggles_changed(PhoneToggles { auto_brightness: None, ..updated }).await.unwrap();
    assert!(
        pc.node
            .set_phone_toggle(phone_id, toggle_ids::AUTO_BRIGHTNESS.into(), PhoneToggleValue::Bool(true))
            .await
            .is_err()
    );

    // Turning off the `toggles` device toggle on the phone refuses `phone.toggle.set`.
    phone.node.set_device_toggle(pc_id, "toggles", false).unwrap();
    assert!(matches!(
        pc.node.set_phone_toggle(phone_id, toggle_ids::VOLUME.into(), PhoneToggleValue::Level(50)).await,
        Err(Error::Denied)
    ));
}

/// A device relays Wake-on-LAN only for an address one of its paired PCs
/// gave as its own (#74 audit), never for any MAC another device names.
#[tokio::test(flavor = "multi_thread")]
async fn wake_relay_is_only_for_a_paired_pcs_own_address() {
    use nectarlink_core::{PC_WAKE, PcWakeInfo};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC_WAKE]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pc.node
        .set_wake_info(PcWakeInfo { macs: vec!["00:00:5E:00:53:01".into()], broadcasts: Vec::new() })
        .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    wait_for(&mut phone, "wake info", |e| match e {
        NodeEvent::WakeInfoChanged { device, can_wake: true } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    // A paired PC's own address is authorized. The global broadcast can
    // still fail on a runner without a broadcast-capable network interface.
    let own = with_timeout(
        "relay own",
        pc.node.wake_via_relay(&phone_id, [0x00, 0x00, 0x5e, 0x00, 0x53, 0x01], None),
    )
    .await;
    match own {
        Ok(()) => {}
        Err(Error::Protocol(msg)) => assert_eq!(msg, "INTERNAL: couldn't send Wake-on-LAN packet"),
        other => panic!("unexpected result for a paired PC's own address: {other:?}"),
    }
    // Any other address: refused, regardless of whether broadcasting works.
    let other = with_timeout(
        "relay other",
        pc.node.wake_via_relay(&phone_id, [0x02, 0x11, 0x22, 0x33, 0x44, 0x55], None),
    )
    .await;
    assert!(matches!(other, Err(Error::Denied)), "{other:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn wake_info_syncs_persists_respects_toggle_and_sends_magic_packet() {
    use nectarlink_core::{PC_WAKE, PcWakeInfo, magic_packet};
    use std::net::Ipv4Addr;

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC_WAKE]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;

    pc.node
        .set_wake_info(PcWakeInfo {
            macs: vec!["00:00:5E:00:53:01".into()],
            broadcasts: vec!["192.168.1.255".into()],
        })
        .await;

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Initial wake info arrives on connect and is stored on the phone.
    wait_for(&mut phone, "initial wake info", |e| match e {
        NodeEvent::WakeInfoChanged { device, can_wake: true } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(
        phone.node.wake_info(pc_id).unwrap(),
        Some(PcWakeInfo { macs: vec!["00:00:5e:00:53:01".into()], broadcasts: vec!["192.168.1.255".into()] })
    );
    assert!(phone.node.paired_devices().unwrap().iter().any(|d| d.id == pc_id && d.can_wake));

    // Adapter change on the PC updates connected phones immediately.
    pc.node
        .set_wake_info(PcWakeInfo {
            macs: vec!["00:00:5E:00:53:01".into(), "aa-bb-cc-dd-ee-ff".into()],
            broadcasts: vec!["192.168.1.255".into(), "10.0.0.255".into()],
        })
        .await;
    let phone_node = phone.node.clone();
    wait_for(&mut phone, "updated wake info", |e| match e {
        NodeEvent::WakeInfoChanged { device, can_wake: true }
            if *device == pc_id
                && phone_node
                    .wake_info(pc_id)
                    .ok()
                    .flatten()
                    .is_some_and(|w| w.macs.len() == 2 && w.broadcasts.len() == 2) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // Turning `pc_actions` off on the PC clears the phone's stored wake info; turning it back on restores it.
    pc.node.set_device_toggle(phone_id, "pc_actions", false).unwrap();
    wait_for(&mut phone, "wake info cleared", |e| match e {
        NodeEvent::WakeInfoChanged { device, can_wake: false } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(phone.node.wake_info(pc_id).unwrap(), None);
    assert!(matches!(phone.node.wake(pc_id).await, Err(Error::Unsupported)));

    pc.node.set_device_toggle(phone_id, "pc_actions", true).unwrap();
    wait_for(&mut phone, "wake info restored", |e| match e {
        NodeEvent::WakeInfoChanged { device, can_wake: true } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;

    // The PC goes offline and the phone restarts: stored wake info survives across restarts.
    pc.node.shutdown().await;
    phone.node.shutdown().await;
    let TestDevice { node, dir, .. } = phone;
    drop(node);
    let phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    assert!(phone.node.paired_devices().unwrap().iter().any(|d| d.id == pc_id && d.can_wake));

    // Waking the offline PC sends the 102-byte magic packet over UDP.
    let listener = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    phone.node.wake_on_ports(pc_id, &[port], &[Ipv4Addr::LOCALHOST]).await.unwrap();

    let mut buf = [0u8; 256];
    let (n, _) = with_timeout("receive magic packet", listener.recv_from(&mut buf)).await.unwrap();
    assert_eq!(n, 102);
    assert_eq!(&buf[..102], &magic_packet(&[0x00, 0x00, 0x5E, 0x00, 0x53, 0x01])[..]);

    // When no packet can go out (e.g. no ports to send to), wake surfaces a Network error.
    let err = phone.node.wake_on_ports(pc_id, &[], &[]).await.unwrap_err();
    assert!(matches!(err, Error::Network(_)), "got {err:?}");
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deck_tiles_picture_reaches_the_phone_checked_against_its_id() {
    use nectarlink_core::{DECK_ACTIONS, DeckConfig, deck::image_id};

    // Only the header is read by the core: enough for a 64 x 64 PNG.
    let png = |seed: u8| {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend_from_slice(&64u32.to_be_bytes());
        bytes.extend_from_slice(&64u32.to_be_bytes());
        bytes.extend_from_slice(&[seed; 200]);
        bytes
    };
    let (picture, too_big) = (png(1), vec![0x89; 100_000]);
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[DECK_ACTIONS]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;

    let mut cfg = DeckConfig::default_deck();
    cfg.pages[0].tiles[0].image = Some(image_id(&picture));
    // A picture the PC doesn't have: that tile keeps its icon.
    cfg.pages[0].tiles[1].image = Some(image_id(&png(2)));
    pc.node.set_deck_images(vec![picture.clone(), too_big]);
    pc.node.set_deck_layout(cfg.to_wire_layout()).await.unwrap();

    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let id = image_id(&picture);
    // The layout arrives, then again once its picture is here.
    for _ in 0..3 {
        if phone.node.deck_image(pc_id, &id).is_some() {
            break;
        }
        wait_for(&mut phone, "a deck layout", |e| match e {
            NodeEvent::DeckLayout { device, .. } if *device == pc_id => Some(()),
            _ => None,
        })
        .await;
    }
    assert_eq!(phone.node.deck_image(pc_id, &id), Some(picture));
    assert_eq!(phone.node.deck_image(pc_id, &image_id(&png(2))), None);

    // Taken off the tile: the phone lets it go with the next layout.
    cfg.pages[0].tiles[0].image = None;
    pc.node.set_deck_layout(cfg.to_wire_layout()).await.unwrap();
    wait_for(&mut phone, "the layout without it", |e| match e {
        NodeEvent::DeckLayout { device, layout }
            if *device == pc_id && layout.pages[0].tiles[0].image.is_none() =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    assert_eq!(phone.node.deck_image(pc_id, &id), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn deck_layout_and_state_arrive_press_runs_action_and_respects_toggles_and_unknown_tile() {
    use nectarlink_core::{
        DECK_ACTIONS, DeckAction, DeckConfig, DeckLayout, DeckState, DeckTileConfig, deck_colors, deck_icons,
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[DECK_ACTIONS]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;

    let mut cfg = DeckConfig::default_deck();
    cfg.pages[0].tiles.push(DeckTileConfig {
        image: None,
        id: "run_build".into(),
        label: "Build".into(),
        icon: deck_icons::TERMINAL.into(),
        color: deck_colors::CORAL.into(),
        action: DeckAction::RunCommand { command: "cargo check".into() },
    });
    let expected_layout = cfg.to_wire_layout();
    pc.node.set_deck_layout(expected_layout.clone()).await.unwrap();
    let initial_state = DeckState {
        playing: true,
        volume: 60,
        muted: false,
        mic_muted: Some(false),
        output_devices: Vec::new(),
        toggles_on: Vec::new(),
        wifi: None,
        bluetooth: None,
        locked: None,
    };
    pc.node.set_deck_state(initial_state.clone()).await.unwrap();

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Initial layout and live state arrive on connect.
    let got_layout = wait_for(&mut phone, "initial deck layout", |e| match e {
        NodeEvent::DeckLayout { device, layout } if *device == pc_id => Some(layout.clone()),
        _ => None,
    })
    .await;
    assert_eq!(got_layout, expected_layout);
    assert_eq!(phone.node.deck_layout(pc_id), Some(expected_layout));

    let got_state = wait_for(&mut phone, "initial deck state", |e| match e {
        NodeEvent::DeckState { device, state } if *device == pc_id && *state == initial_state => {
            Some(state.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(got_state, initial_state);
    assert_eq!(phone.node.deck_state(pc_id), Some(initial_state));

    // Both `remote_input` and `commands` are off by default on the PC.
    let toggles = pc.node.device_toggles(phone_id).unwrap();
    assert!(toggles.contains(&("remote_input", false)));
    assert!(toggles.contains(&("commands", false)));

    // Pressing any tile while `remote_input` is off is denied and emits the one-time prompt.
    assert!(matches!(phone.node.deck_press(pc_id, "play_pause".into()).await, Err(Error::Denied)));
    wait_for(&mut pc, "remote input prompt from deck", |e| match e {
        NodeEvent::RemoteInputRequested { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert!(pc.platform.deck_presses.lock().unwrap().is_empty());

    // Enable `remote_input`: built-in tiles work, unknown tiles return NotFound,
    // and `run_command` tiles are still denied while `commands` is off.
    pc.node.set_device_toggle(phone_id, "remote_input", true).unwrap();
    with_timeout("press play_pause", phone.node.deck_press(pc_id, "play_pause".into())).await.unwrap();
    with_timeout("press mic_mute", phone.node.deck_press(pc_id, "mic_mute".into())).await.unwrap();
    assert!(matches!(phone.node.deck_press(pc_id, "no_such_tile".into()).await, Err(Error::NotFound)));
    assert!(matches!(phone.node.deck_press(pc_id, "bad tile!".into()).await, Err(Error::Protocol(_))));
    assert!(matches!(phone.node.deck_press(pc_id, "run_build".into()).await, Err(Error::Denied)));

    // Enable `commands`: the `run_build` tile now runs.
    pc.node.set_device_toggle(phone_id, "commands", true).unwrap();
    with_timeout("press run_build", phone.node.deck_press(pc_id, "run_build".into())).await.unwrap();

    assert_eq!(
        *pc.platform.deck_presses.lock().unwrap(),
        vec!["play_pause".to_owned(), "mic_mute".to_owned(), "run_build".to_owned()]
    );

    // Live state updates push to the phone.
    let updated_state = DeckState {
        playing: false,
        volume: 45,
        muted: true,
        mic_muted: Some(true),
        output_devices: Vec::new(),
        toggles_on: Vec::new(),
        wifi: None,
        bluetooth: None,
        locked: Some(true),
    };
    pc.node.set_deck_state(updated_state.clone()).await.unwrap();
    let got_updated = wait_for(&mut phone, "updated deck state", |e| match e {
        NodeEvent::DeckState { device, state } if *device == pc_id && *state == updated_state => {
            Some(state.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(got_updated, updated_state);

    // Layout edits push to the phone; removed tiles can no longer be pressed.
    let default_only = DeckLayout::default_layout();
    pc.node.set_deck_layout(default_only.clone()).await.unwrap();
    wait_for(&mut phone, "updated deck layout", |e| match e {
        NodeEvent::DeckLayout { device, layout } if *device == pc_id && *layout == default_only => Some(()),
        _ => None,
    })
    .await;
    assert!(matches!(phone.node.deck_press(pc_id, "run_build".into()).await, Err(Error::NotFound)));
}

/// A phone sees the PC's Wi-Fi and Bluetooth and switches them (#636), with
/// the PC's volume's permission.
#[tokio::test]
async fn a_phone_switches_the_pcs_wifi_and_bluetooth() {
    use nectarlink_core::{DECK_ACTIONS, DeckState, PC_RADIOS};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[DECK_ACTIONS, PC_RADIOS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    let initial = DeckState { wifi: Some(true), bluetooth: Some(false), ..DeckState::default() };
    pc.node.set_deck_state(initial.clone()).await.unwrap();

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    wait_for(&mut phone, "radios in the first deck state", |e| match e {
        NodeEvent::DeckState { device, state } if *device == pc_id && *state == initial => Some(()),
        _ => None,
    })
    .await;

    with_timeout("bluetooth on", phone.node.set_pc_radio(pc_id, None, Some(true))).await.unwrap();
    wait_for(&mut phone, "bluetooth on in the deck state", |e| match e {
        NodeEvent::DeckState { device, state }
            if *device == pc_id && state.bluetooth == Some(true) && state.wifi == Some(true) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    assert_eq!(*pc.platform.pc_radio_changes.lock().unwrap(), vec![(None, Some(true))]);

    // Nothing to switch is the phone's mistake.
    assert!(matches!(phone.node.set_pc_radio(pc_id, None, None).await, Err(Error::Protocol(_))));
    // With PC actions and remote input off, it's denied.
    pc.node.set_device_toggle(phone_id, "pc_actions", false).unwrap();
    assert!(matches!(phone.node.set_pc_radio(pc_id, Some(false), None).await, Err(Error::Denied)));
    assert_eq!(pc.platform.pc_radio_changes.lock().unwrap().len(), 1);
}

/// A PC may take seconds to switch a radio: the phone's touchpad and everything else goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_radio_holds_nothing_up() {
    use nectarlink_core::{DECK_ACTIONS, PC_RADIOS};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[DECK_ACTIONS, PC_RADIOS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (node, pc_id) = (phone.node.clone(), pc.node.device_id());
    let ask = async move { node.set_pc_radio(pc_id, None, Some(true)).await };
    let (answers, switched) =
        with_timeout("the radio", answers_during(&phone, &pc, "set_pc_radio", ask)).await;
    assert!(answers, "the PC answered nothing while it switched the radio");
    switched.unwrap();
}

/// A PC that doesn't offer `pc.radios` isn't asked.
#[tokio::test]
async fn a_pc_without_radio_controls_is_not_asked() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::DECK_ACTIONS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    assert!(matches!(phone.node.set_pc_radio(pc_id, Some(true), None).await, Err(Error::Unsupported)));
    assert!(pc.platform.pc_radio_changes.lock().unwrap().is_empty());
}

fn pc_output(id: &str, name: &str, volume: u8, is_default: bool) -> nectarlink_core::PcOutput {
    nectarlink_core::PcOutput {
        id: id.into(),
        name: name.into(),
        is_default,
        volume: Some(volume),
        muted: Some(false),
    }
}

/// The next list of a PC's outputs the phone gets that `fits`.
async fn outputs_that(
    phone: &mut TestDevice,
    what: &str,
    fits: impl Fn(&[nectarlink_core::PcOutput]) -> bool,
) -> Vec<nectarlink_core::PcOutput> {
    wait_for(phone, what, |e| match e {
        NodeEvent::PcOutputs { outputs, .. } if fits(outputs) => Some(outputs.clone()),
        _ => None,
    })
    .await
}

/// Waits until the PC's platform was told exactly this about whether someone looks.
async fn watched_becomes(pc: &TestDevice, told: &[bool]) {
    with_timeout("the PC hears whether someone looks", async {
        while *pc.platform.pc_outputs_watched.lock().unwrap() != told {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
}

/// A phone that opens the list of the PC's outputs gets each one's own
/// volume, changes one of them, and hears of what changes on the PC until it
/// closes the list (#1731).
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_sets_the_volume_of_each_of_the_pcs_outputs() {
    use std::sync::atomic::Ordering::SeqCst;

    use nectarlink_core::{DECK_ACTIONS, PC_AUDIO, PC_AUDIO_OUTPUTS};

    let mut pc =
        device_with("Desktop", DeviceKind::Desktop, &[DECK_ACTIONS, PC_AUDIO, PC_AUDIO_OUTPUTS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    let speakers = pc_output("{speakers}", "Speakers", 70, true);
    let headset = pc_output("{headset}", "Headset", 30, false);
    *pc.platform.pc_outputs.lock().unwrap() = vec![headset.clone(), speakers.clone()];
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    // Nobody looks: a change on the PC is neither read nor sent.
    pc.node.pc_outputs_changed();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(pc.platform.pc_output_reads.load(SeqCst), 0);
    assert!(pc.platform.pc_outputs_watched.lock().unwrap().is_empty());

    with_timeout("open the list", phone.node.watch_pc_outputs(pc_id, true)).await.unwrap();
    let first = outputs_that(&mut phone, "the PC's outputs", |_| true).await;
    assert_eq!(first, vec![headset.clone(), speakers.clone()]);

    // One output's volume, and only that one's.
    with_timeout("headset to 55", phone.node.set_pc_output(pc_id, "{headset}".into(), Some(55), None))
        .await
        .unwrap();
    let after = outputs_that(&mut phone, "the headset at 55", |o| o[0].volume == Some(55)).await;
    assert_eq!(after[1], speakers);
    with_timeout("mute the headset", phone.node.set_pc_output(pc_id, "{headset}".into(), None, Some(true)))
        .await
        .unwrap();
    outputs_that(&mut phone, "the headset muted", |o| o[0].muted == Some(true)).await;
    assert_eq!(
        *pc.platform.pc_output_changes.lock().unwrap(),
        vec![("{headset}".to_owned(), Some(55), None), ("{headset}".to_owned(), None, Some(true))]
    );
    assert!(pc.platform.pc_audio_changes.lock().unwrap().is_empty(), "the PC's own volume is left alone");

    // Another default: the list says so.
    with_timeout("switch to the headset", phone.node.set_pc_audio_output(pc_id, "{headset}".into()))
        .await
        .unwrap();
    let switched = outputs_that(&mut phone, "the headset as default", |o| o[0].is_default).await;
    assert!(!switched[1].is_default);

    // An ID the PC doesn't have now, and requests that make no sense.
    let gone = phone.node.set_pc_output(pc_id, "{gone}".into(), Some(10), None).await;
    assert!(matches!(gone, Err(Error::NotFound)), "{gone:?}");
    for (volume, muted) in [(Some(101), None), (None, None)] {
        let bad = phone.node.set_pc_output(pc_id, "{headset}".into(), volume, muted).await;
        assert!(matches!(bad, Err(Error::Protocol(_))), "{bad:?}");
    }
    assert_eq!(pc.platform.pc_output_changes.lock().unwrap().len(), 2);

    // Plugged in on the PC while the list is open.
    pc.platform.pc_outputs.lock().unwrap().push(pc_output("{tv}", "TV", 100, false));
    pc.node.pc_outputs_changed();
    outputs_that(&mut phone, "the TV", |o| o.len() == 3).await;

    // Closed: nothing more is read, and the PC stops following the volumes.
    with_timeout("close the list", phone.node.watch_pc_outputs(pc_id, false)).await.unwrap();
    watched_becomes(&pc, &[true, false]).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let reads = pc.platform.pc_output_reads.load(SeqCst);
    pc.node.pc_outputs_changed();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(pc.platform.pc_output_reads.load(SeqCst), reads);
}

/// The outputs go by the permission the PC's volume has.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_without_pc_actions_doesnt_get_the_pcs_outputs() {
    use nectarlink_core::{PC_AUDIO, PC_AUDIO_OUTPUTS};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC_AUDIO, PC_AUDIO_OUTPUTS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    *pc.platform.pc_outputs.lock().unwrap() = vec![pc_output("{speakers}", "Speakers", 70, true)];
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    pc.node.set_device_toggle(phone_id, "pc_actions", false).unwrap();
    assert!(matches!(phone.node.watch_pc_outputs(pc_id, true).await, Err(Error::Denied)));
    let set = phone.node.set_pc_output(pc_id, "{speakers}".into(), Some(10), None).await;
    assert!(matches!(set, Err(Error::Denied)), "{set:?}");
    assert!(pc.platform.pc_output_changes.lock().unwrap().is_empty());
    assert!(pc.platform.pc_outputs_watched.lock().unwrap().is_empty());

    // Turned off while the list is open: no more lists.
    pc.node.set_device_toggle(phone_id, "pc_actions", true).unwrap();
    with_timeout("open the list", phone.node.watch_pc_outputs(pc_id, true)).await.unwrap();
    outputs_that(&mut phone, "the PC's outputs", |_| true).await;
    pc.node.set_device_toggle(phone_id, "pc_actions", false).unwrap();
    pc.platform.pc_outputs.lock().unwrap()[0].volume = Some(5);
    let mut events = phone.node.events();
    pc.node.pc_outputs_changed();
    tokio::time::sleep(Duration::from_millis(400)).await;
    while let Ok(event) = events.try_recv() {
        assert!(!matches!(event, NodeEvent::PcOutputs { .. }), "sent with PC actions off");
    }
    // Nor is anything read for it.
    watched_becomes(&pc, &[true, false]).await;
    let reads = pc.platform.pc_output_reads.load(std::sync::atomic::Ordering::SeqCst);
    pc.node.pc_outputs_changed();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(pc.platform.pc_output_reads.load(std::sync::atomic::Ordering::SeqCst), reads);

    // Back on, from the app's own thread: the list that's still open goes on.
    std::thread::scope(|s| {
        s.spawn(|| pc.node.set_device_toggle(phone_id, "pc_actions", true)).join().unwrap().unwrap();
    });
    outputs_that(&mut phone, "the outputs as they are now", |o| o[0].volume == Some(5)).await;
    watched_becomes(&pc, &[true, false, true]).await;
}

/// A PC from before `pc.audio.outputs` isn't asked, and keeps the volume it
/// has; a phone from before it never asks, so a newer PC sends it nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_without_its_outputs_volumes_keeps_the_one_volume() {
    use nectarlink_core::PC_AUDIO;

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC_AUDIO]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    assert!(matches!(phone.node.watch_pc_outputs(pc_id, true).await, Err(Error::Unsupported)));
    let set = phone.node.set_pc_output(pc_id, "{speakers}".into(), Some(10), None).await;
    assert!(matches!(set, Err(Error::Unsupported)), "{set:?}");
    with_timeout("the PC's volume", phone.node.set_pc_audio(pc_id, Some(40), None)).await.unwrap();
    assert_eq!(*pc.platform.pc_audio_changes.lock().unwrap(), vec![(Some(40), None)]);
}

/// The phone going away closes the list on the PC too.
#[tokio::test(flavor = "multi_thread")]
async fn the_pc_stops_following_its_outputs_when_the_phone_goes() {
    use nectarlink_core::PC_AUDIO_OUTPUTS;

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC_AUDIO_OUTPUTS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    *pc.platform.pc_outputs.lock().unwrap() = vec![pc_output("{speakers}", "Speakers", 70, true)];
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    with_timeout("open the list", phone.node.watch_pc_outputs(pc_id, true)).await.unwrap();
    outputs_that(&mut phone, "the PC's outputs", |_| true).await;
    watched_becomes(&pc, &[true]).await;
    phone.node.shutdown().await;
    watched_becomes(&pc, &[true, false]).await;
}

/// The phone's app restarts with the list open and connects before the PC missed the old
/// one: the PC stops following its outputs, and the phone gets them by asking again.
#[tokio::test(flavor = "multi_thread")]
async fn the_pc_stops_following_its_outputs_when_a_new_session_replaces_the_phones() {
    use nectarlink_core::PC_AUDIO_OUTPUTS;

    // A dial replaces a session that's still up only from the lower ID.
    let (mut pc, mut phone) = loop {
        let pc = device_with("Desktop", DeviceKind::Desktop, &[PC_AUDIO_OUTPUTS]).await;
        let phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
        if phone.node.device_id() < pc.node.device_id() {
            break (pc, phone);
        }
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    };
    *pc.platform.pc_outputs.lock().unwrap() = vec![pc_output("{speakers}", "Speakers", 70, true)];
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    with_timeout("open the list", phone.node.watch_pc_outputs(pc_id, true)).await.unwrap();
    outputs_that(&mut phone, "the PC's outputs", |_| true).await;
    watched_becomes(&pc, &[true]).await;
    let first = pc.node.session_epoch(&phone_id).expect("connected");

    // The old app is gone without a word, and never dials again.
    let old_gone = phone.node.hold_at("supervisor.session_ended");
    let TestDevice { node: old_phone, dir, .. } = phone;
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    eventually("the new session replaced the old one", || {
        pc.node.session_epoch(&phone_id).is_some_and(|now| now != first)
    })
    .await;
    watched_becomes(&pc, &[true, false]).await;

    wait_online_after_start(&mut phone, pc_id).await;
    with_timeout("open the list again", phone.node.watch_pc_outputs(pc_id, true)).await.unwrap();
    outputs_that(&mut phone, "the PC's outputs again", |_| true).await;
    watched_becomes(&pc, &[true, false, true]).await;

    old_phone.shutdown().await;
    old_gone.release();
    phone.node.shutdown().await;
    pc.node.shutdown().await;
}

fn pc_backlight(id: &str, name: &str, brightness: u8) -> nectarlink_core::PcBacklight {
    nectarlink_core::PcBacklight { id: id.into(), name: name.into(), built_in: name.is_empty(), brightness }
}

async fn backlights_that(
    phone: &mut TestDevice,
    what: &str,
    fits: impl Fn(&[nectarlink_core::PcBacklight]) -> bool,
) -> Vec<nectarlink_core::PcBacklight> {
    wait_for(phone, what, |e| match e {
        NodeEvent::PcBacklights { backlights, .. } if fits(backlights) => Some(backlights.clone()),
        _ => None,
    })
    .await
}

async fn screens_watched_becomes(pc: &TestDevice, told: &[bool]) {
    with_timeout("the PC hears whether someone looks at its screens", async {
        while *pc.platform.pc_backlights_watched.lock().unwrap() != told {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_sets_the_brightness_of_each_of_the_pcs_screens() {
    use std::sync::atomic::Ordering::SeqCst;

    use nectarlink_core::PC_BRIGHTNESS;

    let mut pc = device_with("Laptop", DeviceKind::Laptop, &[PC_BRIGHTNESS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    let (panel, monitor) = (pc_backlight("{panel}", "", 60), pc_backlight("{monitor}", "Dell U2720Q", 35));
    *pc.platform.pc_backlights.lock().unwrap() = vec![panel.clone(), monitor.clone()];
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    pc.node.pc_backlights_changed();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(pc.platform.pc_backlight_reads.load(SeqCst), 0);

    with_timeout("show the brightness", phone.node.watch_pc_backlights(pc_id, true)).await.unwrap();
    let first = backlights_that(&mut phone, "the PC's screens", |_| true).await;
    assert_eq!(first, vec![panel.clone(), monitor.clone()]);
    screens_watched_becomes(&pc, &[true]).await;
    assert!(pc.platform.pc_outputs_watched.lock().unwrap().is_empty(), "its outputs are another list");

    with_timeout("monitor to 80", phone.node.set_pc_backlight(pc_id, "{monitor}".into(), 80)).await.unwrap();
    let after = backlights_that(&mut phone, "the monitor at 80", |d| d[1].brightness == 80).await;
    assert_eq!(after[0], panel);
    assert_eq!(*pc.platform.pc_backlight_changes.lock().unwrap(), vec![("{monitor}".to_owned(), 80)]);

    let gone = phone.node.set_pc_backlight(pc_id, "{gone}".into(), 10).await;
    assert!(matches!(gone, Err(Error::NotFound)), "{gone:?}");
    let bad = phone.node.set_pc_backlight(pc_id, "{panel}".into(), 101).await;
    assert!(matches!(bad, Err(Error::Protocol(_))), "{bad:?}");
    assert_eq!(pc.platform.pc_backlight_changes.lock().unwrap().len(), 1);

    pc.platform.pc_backlights.lock().unwrap()[0].brightness = 5;
    pc.node.pc_backlights_changed();
    backlights_that(&mut phone, "the panel at 5", |d| d[0].brightness == 5).await;
    pc.platform.pc_backlights.lock().unwrap().clear();
    pc.node.pc_backlights_changed();
    backlights_that(&mut phone, "no screens", |d| d.is_empty()).await;

    with_timeout("hide the brightness", phone.node.watch_pc_backlights(pc_id, false)).await.unwrap();
    screens_watched_becomes(&pc, &[true, false]).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let reads = pc.platform.pc_backlight_reads.load(SeqCst);
    pc.node.pc_backlights_changed();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(pc.platform.pc_backlight_reads.load(SeqCst), reads);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_without_pc_actions_doesnt_get_the_pcs_brightness() {
    use nectarlink_core::{DECK_INPUT_TOGGLE, PC_BRIGHTNESS};

    let mut pc = device_with("Laptop", DeviceKind::Laptop, &[PC_BRIGHTNESS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    *pc.platform.pc_backlights.lock().unwrap() = vec![pc_backlight("{panel}", "", 60)];
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    pc.node.set_device_toggle(phone_id, "pc_actions", false).unwrap();
    assert!(matches!(phone.node.watch_pc_backlights(pc_id, true).await, Err(Error::Denied)));
    let set = phone.node.set_pc_backlight(pc_id, "{panel}".into(), 10).await;
    assert!(matches!(set, Err(Error::Denied)), "{set:?}");
    assert!(pc.platform.pc_backlight_changes.lock().unwrap().is_empty());
    assert_eq!(pc.platform.pc_backlight_reads.load(std::sync::atomic::Ordering::SeqCst), 0);

    pc.node.set_device_toggle(phone_id, DECK_INPUT_TOGGLE, true).unwrap();
    with_timeout("show the brightness", phone.node.watch_pc_backlights(pc_id, true)).await.unwrap();
    backlights_that(&mut phone, "the PC's screens", |_| true).await;
    pc.node.set_device_toggle(phone_id, DECK_INPUT_TOGGLE, false).unwrap();
    screens_watched_becomes(&pc, &[true, false]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_without_a_brightness_to_set_is_not_asked() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::PC_AUDIO]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    assert!(matches!(phone.node.watch_pc_backlights(pc_id, true).await, Err(Error::Unsupported)));
    let set = phone.node.set_pc_backlight(pc_id, "{panel}".into(), 10).await;
    assert!(matches!(set, Err(Error::Unsupported)), "{set:?}");
    assert!(pc.platform.pc_backlight_changes.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pc_stops_following_its_brightness_when_the_phone_goes() {
    use nectarlink_core::PC_BRIGHTNESS;

    let mut pc = device_with("Laptop", DeviceKind::Laptop, &[PC_BRIGHTNESS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    *pc.platform.pc_backlights.lock().unwrap() = vec![pc_backlight("{panel}", "", 60)];
    pair_qr(&mut pc, &mut phone).await;
    with_timeout("show the brightness", phone.node.watch_pc_backlights(pc.node.device_id(), true))
        .await
        .unwrap();
    screens_watched_becomes(&pc, &[true]).await;
    phone.node.shutdown().await;
    screens_watched_becomes(&pc, &[true, false]).await;
}

/// What the phone allows a PC reaches the PC (`hello.update.allows`), its
/// matrix says what's waiting on the phone, and the PC can ask the phone to
/// show where to allow it (`perm.ask`).
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_sees_what_the_phone_allows_and_can_ask_for_it() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &["storage.mount"]).await;
    let mut phone =
        device_with("Pixel", DeviceKind::Phone, &["storage.read", "storage.write", "perm.ask"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // The PC shows the phone in File Explorer; the phone hasn't allowed it (off by default).
    pc.node.set_device_toggle(phone_id, "storage", true).unwrap();
    let waiting = |m: &nectarlink_core::CapabilityMatrix| {
        m.state("files.storage")
            == Some(FeatureState::Locked {
                upgrade: Upgrade { action: UpgradeAction::AllowOnPhone("storage"), effort: Effort::Instant },
            })
    };
    if !waiting(&pc.node.capabilities(phone_id).unwrap()) {
        wait_for(&mut pc, "waiting on the phone", |e| match e {
            NodeEvent::Capabilities(m) if m.device == phone_id && waiting(m) => Some(()),
            _ => None,
        })
        .await;
    }
    let perms = pc.node.peer_permissions(phone_id).unwrap();
    assert!(perms.can_ask);
    assert!(perms.allows.as_ref().is_some_and(|a| !a.contains("storage") && a.contains("clipboard")));

    // The PC asks; the phone hears it.
    with_timeout("ask", pc.node.ask_peer(phone_id, "allow:storage")).await.expect("ask is sent");
    let what = wait_for(&mut phone, "the ask", |e| match e {
        NodeEvent::PermissionAsked { device, what } if *device == pc_id => Some(what.clone()),
        _ => None,
    })
    .await;
    assert_eq!(what, "allow:storage");
    assert!(pc.node.ask_peer(phone_id, "allow:../x").await.is_err(), "malformed asks aren't sent");

    // The phone allows it: the PC's matrix follows.
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();
    wait_for(&mut pc, "allowed", |e| match e {
        NodeEvent::Capabilities(m) if m.device == phone_id => {
            (m.state("files.storage") == Some(FeatureState::Available)).then_some(())
        }
        _ => None,
    })
    .await;

    // A switch behind one that's already off changes nothing in the matrix,
    // but the matrix goes out again, so the PC's Settings shows it.
    for toggle in ["clipboard", "clipboard_receive"] {
        phone.node.set_device_toggle(pc_id, toggle, false).unwrap();
        loop {
            wait_for(&mut pc, toggle, |e| match e {
                NodeEvent::Capabilities(m) if m.device == phone_id => Some(()),
                _ => None,
            })
            .await;
            let allows = pc.node.peer_permissions(phone_id).unwrap().allows.unwrap_or_default();
            if !allows.contains(toggle) {
                break;
            }
        }
    }

    // A phone that doesn't offer perm.ask isn't asked.
    assert!(matches!(phone.node.ask_peer(pc_id, "power").await, Err(Error::Unsupported)));
}
