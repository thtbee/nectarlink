// SPDX-License-Identifier: MPL-2.0

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_usb_tunnel_adb_did_not_open_pairs_only_in_pairing_mode() {
    // Something on the phone reaches the tunnel's port while adb is on, with a hello that
    // carries no nonce, one the phone wasn't given, or one it was given for another PC
    // (learned by taking the tunnel's port before the app, say): it may not pair without
    // pairing mode.
    #[derive(Debug, Clone, Copy)]
    enum Hello {
        NoNonce,
        NotGiven,
        GivenForAnotherPc,
    }
    for case in [Hello::NoNonce, Hello::NotGiven, Hello::GivenForAnotherPc] {
        let mut phone = start_usb_device("Pixel USB", DeviceKind::Phone, Some(0), &[]).await;
        let mut pc = start_usb_device("Not adb", DeviceKind::Desktop, None, &[]).await;
        let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
        let usb_port = phone.node.usb_port().expect("phone bound ephemeral USB TCP listener");
        let tunnel_addr: SocketAddr = ("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), usb_port).into();
        let nonce = match case {
            Hello::NoNonce => None,
            Hello::NotGiven => Some(usb_nonce()),
            Hello::GivenForAnotherPc => {
                let nonce = usb_nonce();
                let real_pc = nectarlink_core::DeviceId([0x5a; 32]).to_string();
                assert!(phone.node.allow_usb_pairing(&real_pc, &nonce).is_some());
                Some(nonce)
            }
        };
        let nonce = nonce.as_deref();
        pc.node.connect_usb_tunnel(tunnel_addr, nonce).await.expect("the tunnel itself still opens");
        // Without a nonce adb didn't vouch for the listener, so the PC doesn't start pairing
        // on its own: start it by hand, once the tunnel is up.
        let by_hand = nonce.is_none();
        let start_by_hand = |pc: &TestDevice| {
            let node = pc.node.clone();
            tokio::spawn(async move {
                let _ = node.pairing_start_nearby(phone_id).await;
            });
        };
        if by_hand {
            wait_for(&mut pc, "the phone over the tunnel", |e| match e {
                NodeEvent::Discovered(d) if d.id == phone_id => Some(()),
                _ => None,
            })
            .await;
            start_by_hand(&pc);
        }

        let refused = wait_for(&mut pc, "pairing refused", |e| match e {
            NodeEvent::Pairing(PairingEvent::Failed(r)) => Some(r.clone()),
            NodeEvent::Pairing(PairingEvent::SasCode { .. }) => {
                panic!("a code without pairing mode ({case:?})")
            }
            _ => None,
        })
        .await;
        assert_eq!(refused, PairingFailure::NotPairing, "{case:?}");
        while let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(300), phone.events.recv()).await {
            assert!(
                !matches!(ev, NodeEvent::Pairing(PairingEvent::SasCode { .. })),
                "the phone showed a code"
            );
        }

        // In pairing mode the same tunnel pairs, with both users confirming the code.
        phone.node.pairing_start_qr().await.expect("phone pairing mode");
        if by_hand {
            start_by_hand(&pc);
        } else {
            pc.node.refresh().await;
        }
        for dev in [&mut pc, &mut phone] {
            wait_for(dev, "a code in pairing mode", |e| match e {
                NodeEvent::Pairing(PairingEvent::SasCode { .. }) => Some(()),
                _ => None,
            })
            .await;
        }
        pc.node.pairing_confirm(true).unwrap();
        phone.node.pairing_confirm(true).unwrap();
        wait_for(&mut phone, "phone paired in pairing mode", |e| match e {
            NodeEvent::Pairing(PairingEvent::Paired(d)) if d.id == pc_id => Some(()),
            _ => None,
        })
        .await;
        wait_for(&mut pc, "pc paired", |e| match e {
            NodeEvent::Pairing(PairingEvent::Paired(d)) if d.id == phone_id => Some(()),
            _ => None,
        })
        .await;

        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_tunnel_pairing_needs_adb_to_be_possible() {
    // Something on the phone that isn't adb (adb is off) reaches the tunnel's
    // port and asks to pair: the phone isn't in pairing mode, so it refuses
    // without showing a code.
    let mut phone = start_usb_device("Pixel USB", DeviceKind::Phone, Some(0), &[]).await;
    phone.platform.adb_off.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut pc = start_usb_device("Desktop USB", DeviceKind::Desktop, None, &[]).await;
    let phone_id = phone.node.device_id();
    usb_tunnel_from_adb(&pc, &phone).await;

    wait_for(&mut pc, "pc pairing refused", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(_)) => Some(()),
        NodeEvent::Pairing(PairingEvent::SasCode { peer, .. }) if *peer == phone_id => {
            panic!("the PC got a code from a phone that should have refused")
        }
        _ => None,
    })
    .await;
    while let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(500), phone.events.recv()).await {
        assert!(!matches!(ev, NodeEvent::Pairing(PairingEvent::SasCode { .. })), "the phone showed a code");
    }
    assert!(phone.node.paired_devices().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_usb_listener_adb_did_not_vouch_for_pairs_with_the_pc_only_in_pairing_mode() {
    // Something on the phone took the tunnel's port, and adb said it isn't the phone's
    // app, so the PC's hello carries no nonce. The tunnel still runs, but the PC doesn't
    // start pairing over it, and when that listener asks the PC to pair over it, the PC
    // refuses without pairing mode.
    let mut squatter = start_usb_device("Not the app", DeviceKind::Phone, Some(0), &[]).await;
    let mut pc = start_usb_device("Desktop USB", DeviceKind::Desktop, None, &[]).await;
    let pc_id = pc.node.device_id();
    let usb_port = squatter.node.usb_port().expect("the listener is up");
    let tunnel_addr: SocketAddr = ("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), usb_port).into();
    pc.node.connect_usb_tunnel(tunnel_addr, None).await.expect("the tunnel itself still opens");
    wait_for(&mut squatter, "the PC over the tunnel", |e| match e {
        NodeEvent::Discovered(d) if d.id == pc_id => Some(()),
        NodeEvent::Pairing(PairingEvent::SasCode { .. }) => panic!("the PC started pairing"),
        _ => None,
    })
    .await;
    // The PC's own endpoint has to have used the tunnel for anything to reach it back
    // through it: the user starts pairing with the listener by hand, which isn't pairing.
    let squatter_id = squatter.node.device_id();
    let node = pc.node.clone();
    tokio::spawn(async move {
        let _ = node.pairing_start_nearby(squatter_id).await;
    });
    let refused = wait_for(&mut pc, "the PC's pairing refused", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(r)) => Some(r.clone()),
        _ => None,
    })
    .await;
    assert_eq!(refused, PairingFailure::NotPairing);

    let initiator = squatter.node.clone();
    let task = tokio::spawn(async move { initiator.pairing_start_nearby(pc_id).await });
    wait_for(&mut squatter, "the PC refused", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::NotPairing)) => Some(()),
        NodeEvent::Pairing(PairingEvent::SasCode { .. }) => panic!("the PC took it without pairing mode"),
        NodeEvent::Pairing(PairingEvent::Failed(other)) => panic!("failed as {other:?}"),
        _ => None,
    })
    .await;
    let result = with_timeout("pairing towards the PC", task).await.unwrap();
    assert!(result.is_err(), "the PC isn't in pairing mode");
    while let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(300), pc.events.recv()).await {
        assert!(!matches!(ev, NodeEvent::Pairing(PairingEvent::SasCode { .. })), "the PC showed a code");
    }
    assert!(pc.node.paired_devices().unwrap().is_empty());

    pc.node.shutdown().await;
    squatter.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_profiles_on_one_phone_each_get_their_own_usb_port() {
    // Android profiles (personal, work, a cloned app) share one loopback: both apps ask
    // for the same port, and the second takes the next one rather than a random port the
    // PC never tries. Each port then reaches its own profile.
    // Other tests take ports all the time, so a range that looked free can be gone
    // by the time the devices start: then try another one.
    let (base, personal, work) = 'range: loop {
        let base = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        let Some(last) = base.checked_add(nectarlink_core::USB_PORT_COUNT) else { continue };
        if !(base..=last).all(|p| std::net::TcpListener::bind(("127.0.0.1", p)).is_ok()) {
            continue;
        }
        let personal = start_usb_device("Pixel", DeviceKind::Phone, Some(base), &[]).await;
        let work = start_usb_device("Pixel (Work)", DeviceKind::Phone, Some(base), &[]).await;
        if personal.node.usb_port().is_some() && work.node.usb_port().is_some() {
            break 'range (base, personal, work);
        }
        personal.node.shutdown().await;
        work.node.shutdown().await;
    };
    let pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[]).await;

    // Other tests run alongside and take ports too, so which ones are free can vary; what
    // matters is that both stay in the range the PC tries, and apart.
    let range = base..base + nectarlink_core::USB_PORT_COUNT;
    let personal_port = personal.node.usb_port().expect("personal profile listens");
    let work_port = work.node.usb_port().expect("work profile listens");
    assert!(
        range.contains(&personal_port) && range.contains(&work_port),
        "{personal_port}, {work_port} in {range:?}"
    );
    assert_ne!(personal_port, work_port);

    let at = |port: u16| -> SocketAddr { ("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), port).into() };
    let reached =
        pc.node.connect_usb_tunnel(at(personal_port), None).await.expect("tunnel to the personal profile");
    assert_eq!(reached, personal.node.device_id());
    let reached = pc.node.connect_usb_tunnel(at(work_port), None).await.expect("tunnel to the work profile");
    assert_eq!(reached, work.node.device_id());

    pc.node.shutdown().await;
    work.node.shutdown().await;
    personal.node.shutdown().await;
}

/// Opening the phone's app looks for its PCs, and doesn't ask the one on the cable to pair
/// again after a no. A pressed Refresh does.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn opening_the_app_doesnt_ask_a_pc_on_the_cable_to_pair() {
    let mut phone = start_usb_device("Pixel USB", DeviceKind::Phone, Some(0), &[]).await;
    let mut pc = start_usb_device("Desktop USB", DeviceKind::Desktop, None, &[]).await;
    usb_tunnel_from_adb(&pc, &phone).await;
    for dev in [&mut pc, &mut phone] {
        wait_for(dev, "a code", |e| {
            matches!(e, NodeEvent::Pairing(PairingEvent::SasCode { .. })).then_some(())
        })
        .await;
    }
    phone.node.pairing_confirm(false).unwrap();
    for dev in [&mut pc, &mut phone] {
        wait_for(dev, "the no", |e| matches!(e, NodeEvent::Pairing(PairingEvent::Failed(_))).then_some(()))
            .await;
    }

    phone.node.dial_now().await;
    for dev in [&mut pc, &mut phone] {
        while let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_secs(1), dev.events.recv()).await {
            assert!(!matches!(ev, NodeEvent::Pairing(_)), "{}: {ev:?}", dev.name);
        }
    }

    phone.node.refresh().await;
    wait_for(&mut phone, "pairing after Refresh", |e| matches!(e, NodeEvent::Pairing(_)).then_some(())).await;
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_auto_pair_requires_consent_on_both_sides_and_connects_over_usb() {
    use nectarlink_core::ConnectionPath;

    let mut phone = start_usb_device("Pixel USB", DeviceKind::Phone, Some(0), &[]).await;
    let mut pc = start_usb_device("Desktop USB", DeviceKind::Desktop, None, &[]).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    usb_tunnel_from_adb(&pc, &phone).await;

    // 1. Both PC and Phone emit NodeEvent::Discovered for each other.
    let mut pc_saw_discovered = false;
    let mut pc_code: Option<String> = None;
    while !pc_saw_discovered || pc_code.is_none() {
        let ev = wait_for(&mut pc, "pc discovered + sas code", |e| Some(e.clone())).await;
        match ev {
            NodeEvent::Discovered(d) if d.id == phone_id => pc_saw_discovered = true,
            NodeEvent::Pairing(PairingEvent::SasCode { peer, code, .. }) if peer == phone_id => {
                pc_code = Some(code);
            }
            _ => {}
        }
    }

    let mut phone_saw_discovered = false;
    let mut phone_code: Option<String> = None;
    while !phone_saw_discovered || phone_code.is_none() {
        let ev = wait_for(&mut phone, "phone discovered + sas code", |e| Some(e.clone())).await;
        match ev {
            NodeEvent::Discovered(d) if d.id == pc_id => phone_saw_discovered = true,
            NodeEvent::Pairing(PairingEvent::SasCode { peer, code, .. }) if peer == pc_id => {
                phone_code = Some(code);
            }
            _ => {}
        }
    }

    // 2. Both emitted matching 6-digit SAS codes without calling pairing_start_qr or pairing_start_nearby.
    let code_a = pc_code.unwrap();
    let code_b = phone_code.unwrap();
    assert_eq!(code_a.len(), 6);
    assert_eq!(code_a, code_b);

    // 3. Before user confirmation on both sides, neither device is paired.
    assert!(pc.node.paired_devices().unwrap().is_empty());
    assert!(phone.node.paired_devices().unwrap().is_empty());

    // 4. Declining on one side aborts pairing and keeps paired_devices() empty on both sides.
    phone.node.pairing_confirm(false).unwrap();
    let phone_fail = wait_for(&mut phone, "phone pairing declined", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(r)) => Some(r.clone()),
        _ => None,
    })
    .await;
    let pc_fail = wait_for(&mut pc, "pc pairing rejected", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(r)) => Some(r.clone()),
        _ => None,
    })
    .await;
    assert_eq!(phone_fail, PairingFailure::Declined);
    assert_eq!(pc_fail, PairingFailure::Rejected);
    assert!(pc.node.paired_devices().unwrap().is_empty());
    assert!(phone.node.paired_devices().unwrap().is_empty());

    // 5. Right after a decline, pairing over the cable needs the phone's pairing mode, so it
    //    can't bring up prompt after prompt: re-triggering (via refresh) is refused.
    pc.node.refresh().await;
    let refused = wait_for(&mut pc, "pc pairing refused after the decline", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(r)) => Some(r.clone()),
        NodeEvent::Pairing(PairingEvent::SasCode { .. }) => panic!("a second prompt right after a decline"),
        _ => None,
    })
    .await;
    assert_eq!(refused, PairingFailure::NotPairing);

    // 6. In pairing mode, re-triggering over USB starts a fresh SAS prompt; confirming on both
    //    sides pairs and connects with ConnectionPath::Usb.
    phone.node.pairing_start_qr().await.expect("phone pairing mode");
    pc.node.refresh().await;
    let code_pc_2 = wait_for(&mut pc, "pc second sas code", |e| match e {
        NodeEvent::Pairing(PairingEvent::SasCode { peer, code, .. }) if *peer == phone_id => {
            Some(code.clone())
        }
        _ => None,
    })
    .await;
    let code_phone_2 = wait_for(&mut phone, "phone second sas code", |e| match e {
        NodeEvent::Pairing(PairingEvent::SasCode { peer, code, .. }) if *peer == pc_id => Some(code.clone()),
        _ => None,
    })
    .await;
    assert_eq!(code_pc_2, code_phone_2);

    pc.node.pairing_confirm(true).unwrap();
    phone.node.pairing_confirm(true).unwrap();

    wait_for(&mut pc, "pc paired over usb", |e| match e {
        NodeEvent::Pairing(PairingEvent::Paired(d)) if d.id == phone_id => Some(()),
        _ => None,
    })
    .await;
    wait_for(&mut phone, "phone paired over usb", |e| match e {
        NodeEvent::Pairing(PairingEvent::Paired(d)) if d.id == pc_id => Some(()),
        _ => None,
    })
    .await;

    // Neither side keeps offering the other as a nearby device once paired (#514).
    wait_for(&mut pc, "pc nearby entry gone", |e| match e {
        NodeEvent::DiscoveryExpired(id) if *id == phone_id => Some(()),
        _ => None,
    })
    .await;
    wait_for(&mut phone, "phone nearby entry gone", |e| match e {
        NodeEvent::DiscoveryExpired(id) if *id == pc_id => Some(()),
        _ => None,
    })
    .await;

    wait_for(&mut pc, "pc online over usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == phone_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    wait_for(&mut phone, "phone online over usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == pc_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // 7. Plugged in, the link stays up: the phone lets the PC dial through the cable instead
    //    of racing it, so neither side sees its connection replaced and dropped.
    let settle = tokio::time::Instant::now() + std::time::Duration::from_secs(8);
    let mut drops = 0;
    while tokio::time::Instant::now() < settle {
        tokio::select! {
            ev = pc.events.recv() => if let Ok(NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } }) = ev
                && device == phone_id { drops += 1 },
            ev = phone.events.recv() => if let Ok(NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } }) = ev
                && device == pc_id { drops += 1 },
            () = tokio::time::sleep_until(settle) => {}
        }
    }
    assert_eq!(drops, 0, "the USB link must not drop while plugged in");
    let pc_paired = pc.node.paired_devices().unwrap();
    assert!(
        matches!(pc_paired[0].link, LinkState::Online { path: ConnectionPath::Usb, .. }),
        "still connected over USB after settling"
    );

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_transport_carries_features_when_wifi_unavailable() {
    use nectarlink_core::{ConnectionPath, MirrorSend, PacketKind};

    let mut phone = start_usb_device(
        "Pixel USB",
        DeviceKind::Phone,
        Some(0),
        &["clip.write", nectarlink_core::MIRROR_CAPTURE],
    )
    .await;
    let mut pc = start_usb_device(
        "Desktop USB",
        DeviceKind::Desktop,
        None,
        &["clip.write", nectarlink_core::MIRROR_VIEW],
    )
    .await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    usb_tunnel_from_adb(&pc, &phone).await;

    let code_pc = wait_for(&mut pc, "pc sas code", |e| match e {
        NodeEvent::Pairing(PairingEvent::SasCode { peer, code, .. }) if *peer == phone_id => {
            Some(code.clone())
        }
        _ => None,
    })
    .await;
    let code_phone = wait_for(&mut phone, "phone sas code", |e| match e {
        NodeEvent::Pairing(PairingEvent::SasCode { peer, code, .. }) if *peer == pc_id => Some(code.clone()),
        _ => None,
    })
    .await;
    assert_eq!(code_pc, code_phone);

    pc.node.pairing_confirm(true).unwrap();
    phone.node.pairing_confirm(true).unwrap();

    wait_for(&mut pc, "pc online over usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == phone_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    wait_for(&mut phone, "phone online over usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == pc_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // 4. paired_devices() reports LinkState::Online { path: ConnectionPath::Usb, .. }.
    let pc_paired = pc.node.paired_devices().unwrap();
    assert_eq!(pc_paired.len(), 1);
    assert!(matches!(pc_paired[0].link, LinkState::Online { path: ConnectionPath::Usb, .. }));

    // 1. Clipboard sync over USB tunnel.
    with_timeout("send clipboard over USB", pc.node.send_clipboard(phone_id, "Clipboard over USB!".into()))
        .await
        .unwrap();
    wait_for(&mut phone, "phone clipboard history changed", |e| match e {
        NodeEvent::ClipboardHistoryChanged => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(*phone.platform.clipboard.lock().unwrap(), ["Clipboard over USB!"]);

    // 2. File transfer over USB tunnel.
    let src = tempfile::tempdir().unwrap();
    let payload = b"USB cable file payload 1234567890".repeat(512);
    let transfer_id = with_timeout(
        "send file over USB",
        pc.node.send_files(phone_id, vec![outgoing(src.path(), "usb_file.bin", &payload)]),
    )
    .await
    .unwrap();
    let received_paths = wait_transfer(&mut phone, &transfer_id, "phone received usb_file.bin", saved).await;
    assert_eq!(std::fs::read(&received_paths[0]).unwrap(), payload);
    wait_transfer(&mut pc, &transfer_id, "pc sent usb_file.bin", saved).await;

    // 3. Screen mirroring over USB tunnel.
    let options = nectarlink_core::MirrorStart {
        max_size: 1280,
        fps: 60,
        bitrate: 6_000_000,
        audio: false,
        session: 0,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
        monitor: None,
        continue_open: false,
        run: None,
    };
    with_timeout("start mirror over USB", pc.node.mirror_start(phone_id, options)).await.unwrap();
    let stream = Arc::new(with_timeout("open mirror over USB", phone.node.mirror_open(pc_id)).await.unwrap());
    let mirror_cfg = nectarlink_core::MirrorConfig {
        codec: "h264".into(),
        width: 1080,
        height: 2400,
        session: 0,
        display: None,
    };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, mirror_cfg.to_cbor()),
            sender.send(PacketKind::Keyframe, 42, vec![7u8; 16_384]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");

    wait_for(&mut pc, "pc mirroring active over USB", |e| {
        matches!(e, NodeEvent::Mirroring { on: true, .. }).then_some(())
    })
    .await;

    let screen = pc.platform.screen.clone();
    eventually("the packets on screen", || screen.got.lock().unwrap().len() >= 2).await;
    assert_eq!(*screen.got.lock().unwrap(), ["config 1080x2400", "key 42 16384"]);

    pc.node.mirror_stop(phone_id, 0).await;
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test]
async fn usb_upgrade_reconnect_and_realtime_pcm_do_not_starve_control_rpcs() {
    use nectarlink_core::ConnectionPath;

    let mut phone = start_usb_device("Pixel", DeviceKind::Phone, Some(0), &["find.ring"]).await;
    let mut pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &["find.ring"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    assert!(matches!(
        pc.node.paired_devices().unwrap()[0].link,
        LinkState::Online { path: ConnectionPath::Lan, .. }
    ));

    // Attach USB tunnel while a LAN session is already live: both sides upgrade to ConnectionPath::Usb.
    let usb_port = phone.node.usb_port().expect("phone USB TCP listener");
    let tunnel_addr: SocketAddr = ("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), usb_port).into();
    // Paired already: its keys are checked, so the tunnel needs no nonce.
    pc.node.connect_usb_tunnel(tunnel_addr, None).await.expect("connect USB tunnel");

    wait_for(&mut pc, "pc upgrades to usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == phone_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    wait_for(&mut phone, "phone upgrades to usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == pc_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // Enqueue a burst of 512 >960-byte PCM frames (2x OUTBOX_CAPACITY, going through
    // try_send_realtime) before the writer task runs and verify that excess frames past
    // half outbox capacity are dropped while control RPCs (ring) still complete promptly.
    const BURST_FRAMES: usize = 512;
    let payload = vec![0u8; 1_000];
    for _ in 0..BURST_FRAMES {
        pc.node
            .send_pc_audio_pcm(&phone_id, 48_000, 2, payload.clone())
            .await
            .expect("realtime PCM enqueue returns Ok even when dropping frames");
    }
    with_timeout("ring during realtime pcm burst", pc.node.ring(phone_id, true))
        .await
        .expect("control RPC succeeds during realtime burst");
    assert_eq!(*phone.platform.rings.lock().unwrap(), [true]);

    let mut received_pcm = 0usize;
    while let Ok(ev) = phone.events.try_recv() {
        if matches!(ev, NodeEvent::PcAudioFrame { .. }) {
            received_pcm += 1;
        }
    }
    assert!(
        (1..=128).contains(&received_pcm),
        "expected excess realtime frames to be dropped past half outbox capacity (128), got {received_pcm}"
    );

    // Shut down the phone (which closes the USB TCP tunnel) and restart it over LAN.
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline before restart", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let TestDevice { node: old_phone, dir, .. } = phone;
    drop(old_phone);
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    wait_online_after_start(&mut phone, pc_id).await;
    wait_online(&mut pc, phone_id).await;
    // Two dials that crossed settle on one session first.
    with_timeout("ring after restart", async {
        while pc.node.ring(phone_id, false).await.is_err() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn elevated_over_usb_is_refused_without_a_usb_connection() {
    let mut pc = device("pc", DeviceKind::Desktop).await;
    let mut phone = device("phone", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let apk = "/data/app/~~a==/app.nectarlink-b==/base.apk".to_owned();
    let token = "0123456789abcdef0123456789abcdef".to_owned();

    // This PC doesn't watch adb, so it can't start anything over USB.
    let refused = phone.node.elevated_usb_start(pc_id, apk.clone(), token.clone(), Vec::new()).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    // A request for anything but the app's own helper never leaves the phone.
    let bad = phone.node.elevated_usb_start(pc_id, apk, token, vec!["reboot".into()]).await;
    assert!(matches!(bad, Err(Error::Protocol(_))), "{bad:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

struct MockAdbServer {
    addr: std::net::SocketAddr,
    commands: Arc<Mutex<Vec<String>>>,
    devices_tx: tokio::sync::watch::Sender<String>,
    helper_closed: Arc<tokio::sync::Notify>,
    task: tokio::task::JoinHandle<()>,
}

impl MockAdbServer {
    async fn start(initial_devices: &str, probe_phone: nectarlink_core::DeviceId) -> Self {
        Self::answering(initial_devices, move |_| Some(probe_phone.to_string())).await
    }

    /// An adb whose phone answers `content query` for a URI with what `probe` gives: its
    /// device ID, and what follows it.
    async fn answering(
        initial_devices: &str,
        probe: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        async fn read_frame(stream: &mut tokio::net::TcpStream) -> Option<String> {
            let mut len_hex = [0u8; 4];
            stream.read_exact(&mut len_hex).await.ok()?;
            let len = usize::from_str_radix(std::str::from_utf8(&len_hex).ok()?, 16).ok()?;
            let mut buf = vec![0u8; len];
            stream.read_exact(&mut buf).await.ok()?;
            String::from_utf8(buf).ok()
        }

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let commands = Arc::new(Mutex::new(Vec::<String>::new()));
        let commands_srv = commands.clone();
        let (devices_tx, devices_rx) = tokio::sync::watch::channel(initial_devices.to_owned());
        let helper_closed = Arc::new(tokio::sync::Notify::new());
        let helper_closed_srv = helper_closed.clone();
        let probe = Arc::new(probe);
        let connecting = devices_tx.clone();

        let task = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { break };
                let commands = commands_srv.clone();
                let mut rx = devices_rx.clone();
                let helper_closed = helper_closed_srv.clone();
                let probe = probe.clone();
                let connecting = connecting.clone();
                tokio::spawn(async move {
                    let Some(cmd) = read_frame(&mut socket).await else { return };
                    commands.lock().unwrap().push(cmd.clone());
                    if cmd == "host:track-devices" {
                        if socket.write_all(b"OKAY").await.is_err() {
                            return;
                        }
                        loop {
                            let body = rx.borrow_and_update().clone();
                            let frame = format!("{:04x}{body}", body.len());
                            if socket.write_all(frame.as_bytes()).await.is_err()
                                || socket.flush().await.is_err()
                            {
                                return;
                            }
                            if rx.changed().await.is_err() {
                                return;
                            }
                        }
                    } else if cmd == "host:devices-l" {
                        let body = rx.borrow().clone();
                        let frame = format!("OKAY{:04x}{body}", body.len());
                        let _ = socket.write_all(frame.as_bytes()).await;
                    } else if let Some(at) = cmd.strip_prefix("host:connect:") {
                        // Ports 5555 and 41009 answer, each time as a new connection.
                        let said = if at.ends_with(":5555") || at.ends_with(":41009") {
                            connecting.send_modify(|list| {
                                let number = 100 + list.len();
                                list.push_str(&format!("{at} device transport_id:{number}\n"));
                            });
                            format!("connected to {at}")
                        } else {
                            format!("failed to connect to {at}")
                        };
                        let frame = format!("OKAY{:04x}{said}", said.len());
                        let _ = socket.write_all(frame.as_bytes()).await;
                    } else if let Some(at) = cmd.strip_prefix("host:disconnect:") {
                        connecting.send_modify(|list| {
                            *list = list
                                .lines()
                                .filter(|l| !l.starts_with(at))
                                .map(|l| format!("{l}\n"))
                                .collect();
                        });
                        let _ = socket.write_all(b"OKAY0000").await;
                    } else if cmd.starts_with("host:transport") {
                        if socket.write_all(b"OKAY").await.is_err() {
                            return;
                        }
                        let Some(next) = read_frame(&mut socket).await else { return };
                        commands.lock().unwrap().push(next.clone());
                        if socket.write_all(b"OKAY").await.is_err() {
                            return;
                        }
                        if let Some(shell_cmd) = next.strip_prefix("shell:") {
                            if shell_cmd.starts_with("dumpsys package app.nectarlink") {
                                let out = "[app.nectarlink.adbprobe]:\n  Provider{abc app.nectarlink/.usb.AdbProbeProvider}\n";
                                let _ = socket.write_all(out.as_bytes()).await;
                            } else if shell_cmd.starts_with("content query ") {
                                let uri = shell_cmd.rsplit(' ').next().unwrap_or_default();
                                let out = match probe(uri) {
                                    Some(phone) => format!("Row: 0 phone={phone}\n"),
                                    None => "No result found.\n".to_owned(),
                                };
                                let _ = socket.write_all(out.as_bytes()).await;
                            } else if shell_cmd.contains("app_process /system/bin") {
                                let _ = socket.write_all(b"ready 41234\n").await;
                                let _ = socket.flush().await;
                                let mut buf = [0u8; 64];
                                while matches!(socket.read(&mut buf).await, Ok(n) if n > 0) {}
                                helper_closed.notify_waiters();
                                return;
                            }
                            let _ = socket.shutdown().await;
                        }
                    }
                });
            }
        });
        Self { addr, commands, devices_tx, helper_closed, task }
    }
}

impl Drop for MockAdbServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn start_pc_with_adb(adb_addr: std::net::SocketAddr) -> TestDevice {
    init_logging();
    let dir = tempfile::tempdir().unwrap();
    let mut config = NodeConfig::new(dir.path(), info("pc-adb", DeviceKind::Desktop), "0.0.1-test");
    config.private_clip_lifetime = Duration::from_millis(300);
    config.lan_discovery = false;
    config.away_mode = false;
    config.key_protector = Some(Arc::new(PlainKeyProtector));
    config.capabilities = vec!["media.control".into()];
    config.adb_server = Some(adb_addr);
    let platform = Arc::new(RecordingPlatform::default());
    let node = Node::start(config, platform.clone()).await.expect("node starts");
    let events = node.events();
    TestDevice { node, events, platform, dir, name: "pc-adb" }
}

#[tokio::test(flavor = "multi_thread")]
async fn elevated_starts_over_wireless_adb_without_opening_usb_tunnel() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    let adb = MockAdbServer::start("192.168.1.40:5555\tdevice\n", phone.node.device_id()).await;
    let mut pc = start_pc_with_adb(adb.addr).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let apk = "/data/app/~~a==/app.nectarlink-b==/base.apk".to_owned();
    let token = "0123456789abcdef0123456789abcdef".to_owned();
    let grants = vec!["pm grant app.nectarlink android.permission.WRITE_SECURE_SETTINGS".to_owned()];

    // Wait until the adb watcher has registered the wireless serial from track-devices.
    let deadline = tokio::time::Instant::now() + WAIT;
    let port = loop {
        match phone.node.elevated_usb_start(pc_id, apk.clone(), token.clone(), grants.clone()).await {
            Ok(port) => break port,
            Err(Error::Unsupported) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            other => panic!("unexpected result: {other:?}"),
        }
    };
    assert_eq!(port, 41234);

    let recorded = adb.commands.lock().unwrap().clone();
    assert!(recorded.iter().any(|c| c == "host:transport:192.168.1.40:5555"));
    assert!(recorded.iter().any(|c| c == &format!("shell:{}", grants[0])));
    assert!(recorded.iter().any(|c| c.contains("app_process /system/bin")));
    assert!(
        !recorded.iter().any(|c| c.contains(":forward:")),
        "wireless adb must not open USB forward: {recorded:?}"
    );

    // Removing the wireless adb device stops the held helper shell cleanly.
    let closed = adb.helper_closed.notified();
    adb.devices_tx.send(String::new()).unwrap();
    tokio::time::timeout(WAIT, closed).await.expect("helper shell closed after wireless adb disconnect");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn elevated_over_wireless_adb_is_refused_when_probe_names_another_device() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    let other = device("other-phone", DeviceKind::Phone).await;
    let adb = MockAdbServer::start("192.168.1.40:5555\tdevice\n", other.node.device_id()).await;
    let mut pc = start_pc_with_adb(adb.addr).await;
    pair_qr(&mut pc, &mut phone).await;

    let apk = "/data/app/~~a==/app.nectarlink-b==/base.apk";
    let token = "0123456789abcdef0123456789abcdef";
    let grants = vec!["pm grant app.nectarlink android.permission.WRITE_SECURE_SETTINGS".to_owned()];

    let deadline = tokio::time::Instant::now() + WAIT;
    let recorded = loop {
        let res = phone
            .node
            .elevated_usb_start(pc.node.device_id(), apk.into(), token.into(), grants.clone())
            .await;
        assert!(matches!(res, Err(Error::Unsupported)), "{res:?}");
        let recorded = adb.commands.lock().unwrap().clone();
        if recorded.iter().any(|c| c.starts_with("shell:content query ")) {
            break recorded;
        }
        assert!(tokio::time::Instant::now() < deadline, "wireless adb probe never ran: {recorded:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };

    assert!(!recorded.iter().any(|c| c.starts_with("shell:pm grant")), "{recorded:?}");
    assert!(!recorded.iter().any(|c| c.contains("app_process")), "{recorded:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
    other.node.shutdown().await;
}

/// What the phone's provider does with `content://app.nectarlink.adbprobe/usb/<pc>/<nonce>`
/// from its shell.
fn phones_provider(phone: &TestDevice) -> impl Fn(&str) -> Option<String> + Send + Sync + 'static + use<> {
    let node = phone.node.clone();
    move |uri: &str| {
        let mut parts = uri.strip_prefix("content://app.nectarlink.adbprobe/usb/")?.split('/');
        let answer = node.answer_adb_probe(parts.next()?, parts.next()?)?;
        Some(format!("{}, sig={}", answer.phone, answer.signature))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_whose_adb_reaches_the_phone_shows_it() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    // Another phone is in that adb too, and answers for itself.
    let adb =
        MockAdbServer::answering("OTHER1\tunauthorized\nPIXEL9\tdevice\n", phones_provider(&phone)).await;
    let mut pc = start_pc_with_adb(adb.addr).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    let shown = with_timeout("proof", phone.node.has_adb_access(pc_id, None)).await;
    assert!(matches!(shown, Ok(true)), "{shown:?}");
    let asked = |of: &str| {
        let recorded = adb.commands.lock().unwrap().clone();
        recorded.iter().filter(|c| c.starts_with(of)).cloned().collect::<Vec<_>>()
    };
    let first = asked("shell:content query ");
    assert!(first.iter().all(|c| c.contains(&pc_id.to_string())), "made out to that PC: {first:?}");
    assert!(asked("host:transport:OTHER1").is_empty(), "adb isn't allowed on that one");

    // A new code each time.
    assert!(matches!(phone.node.has_adb_access(pc_id, None).await, Ok(true)));
    let again = asked("shell:content query ");
    assert_eq!(again.len(), first.len() * 2);
    assert!(!first.contains(again.last().unwrap()));

    // Nothing is asked while no computer could be on this phone's adb.
    phone.platform.adb_off.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(matches!(phone.node.has_adb_access(pc_id, None).await, Ok(false)));
    assert_eq!(asked("shell:content query ").len(), again.len());

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_pc_says_about_its_adb_isnt_believed() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    let phone_id = phone.node.device_id();
    // Says it's the phone, as that PC would if it only pretended: the phone got no code.
    let adb = MockAdbServer::start("PIXEL9\tdevice\n", phone_id).await;
    let mut pc = start_pc_with_adb(adb.addr).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let shown = with_timeout("proof", phone.node.has_adb_access(pc_id, None)).await;
    assert!(matches!(shown, Ok(false)), "{shown:?}");

    // A code made out to another PC doesn't count for this one.
    let other = nectarlink_core::DeviceId([7; 32]).to_string();
    let node = phone.node.clone();
    let elsewhere = MockAdbServer::answering("PIXEL9\tdevice\n", move |uri| {
        node.allow_usb_pairing(&other, uri.rsplit('/').next()?)
    })
    .await;
    let mut second = start_pc_with_adb(elsewhere.addr).await;
    pair_qr(&mut second, &mut phone).await;
    let shown = with_timeout("proof", phone.node.has_adb_access(second.node.device_id(), None)).await;
    assert!(matches!(shown, Ok(false)), "{shown:?}");

    pc.node.shutdown().await;
    second.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_without_the_phone_in_its_adb_shows_nothing() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    let other = device("other-phone", DeviceKind::Phone).await;
    let adb = MockAdbServer::answering("PIXEL9\tdevice\n", phones_provider(&other)).await;
    let mut pc = start_pc_with_adb(adb.addr).await;
    pair_qr(&mut pc, &mut phone).await;
    let shown = with_timeout("proof", phone.node.has_adb_access(pc.node.device_id(), None)).await;
    assert!(matches!(shown, Ok(false)), "{shown:?}");

    // A PC that doesn't use adb, or is older, isn't even asked.
    let mut plain = device("pc", DeviceKind::Desktop).await;
    pair_qr(&mut plain, &mut phone).await;
    assert!(matches!(phone.node.has_adb_access(plain.node.device_id(), None).await, Ok(false)));

    pc.node.shutdown().await;
    plain.node.shutdown().await;
    phone.node.shutdown().await;
    other.node.shutdown().await;
}

/// #1857: adb on the PC lists the phone under a name with a space, or doesn't list it.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_whose_adb_lost_the_phone_connects_again_where_it_says() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    let adb = MockAdbServer::answering("", phones_provider(&phone)).await;
    let mut pc = start_pc_with_adb(adb.addr).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.add_known_addrs(phone_id, &["192.168.77.40:1".parse().unwrap()]);
    let connects = || adb.commands.lock().unwrap().iter().filter(|c| c.starts_with("host:connect:")).count();
    let shows = async |port: Option<u16>| {
        let shown = with_timeout("proof", phone.node.has_adb_access(pc_id, port)).await;
        shown.expect("the PC answers")
    };

    // Its adb never reached this phone: it doesn't start now because the phone says so.
    assert!(!shows(Some(41009)).await);
    assert_eq!(connects(), 0);

    // Wireless debugging was turned off and on: Android numbered its name.
    let named = "adb-X1-abc (2)._adb-tls-connect._tcp device product:p model:m device:d transport_id:7\n";
    adb.devices_tx.send(named.to_owned()).unwrap();
    assert!(shows(None).await);
    assert!(adb.commands.lock().unwrap().iter().any(|c| c == "host:transport-id:7"));
    assert_eq!(connects(), 0);

    // Gone from adb: without a port there's nowhere to look, and with it adb gets it back.
    adb.devices_tx.send(String::new()).unwrap();
    assert!(!shows(None).await);
    assert_eq!(connects(), 0);
    assert!(shows(Some(41009)).await);
    let after = connects();
    assert!(after > 0);
    // It's in the list now, and isn't connected to twice.
    assert!(shows(Some(41009)).await);
    assert_eq!(connects(), after);

    adb.devices_tx.send(String::new()).unwrap();
    assert!(!shows(Some(40000)).await, "nothing listens there");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Another device at the phone's address doesn't stay in everybody's adb list.
#[tokio::test(flavor = "multi_thread")]
async fn a_connection_that_isnt_the_phone_is_let_go_again() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    let right = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let (provider, is_right) = (phones_provider(&phone), right.clone());
    let adb = MockAdbServer::answering("PIXEL9 device transport_id:4\n", move |uri| {
        if is_right.load(std::sync::atomic::Ordering::SeqCst) {
            provider(uri)
        } else {
            Some(nectarlink_core::DeviceId([0x5a; 32]).to_string())
        }
    })
    .await;
    let mut pc = start_pc_with_adb(adb.addr).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    pc.node.add_known_addrs(phone.node.device_id(), &["192.168.77.40:1".parse().unwrap()]);
    assert!(matches!(phone.node.has_adb_access(pc_id, None).await, Ok(true)));

    right.store(false, std::sync::atomic::Ordering::SeqCst);
    adb.devices_tx.send(String::new()).unwrap();
    let shown = with_timeout("proof", phone.node.has_adb_access(pc_id, Some(41009))).await;
    assert!(matches!(shown, Ok(false)), "{shown:?}");
    assert!(adb.commands.lock().unwrap().iter().any(|c| c.starts_with("host:connect:")));
    assert_eq!(*adb.devices_tx.borrow(), "");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn spoofed_usb_hello_is_not_trusted_without_matching_quic_identity() {
    use nectarlink_core::{ConnectionPath, DeviceId};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn send_usb_hello(stream: &mut tokio::net::TcpStream, id: &DeviceId, name: &str) {
        let json = format!(r#"{{"v":1,"id":"{id}","name":"{name}"}}"#);
        let bytes = json.as_bytes();
        let mut header = [0u8; 6];
        header[..4].copy_from_slice(b"NLQU");
        header[4..6].copy_from_slice(&(bytes.len() as u16).to_be_bytes());
        stream.write_all(&header).await.unwrap();
        stream.write_all(bytes).await.unwrap();
        stream.flush().await.unwrap();
    }

    async fn read_usb_hello(stream: &mut tokio::net::TcpStream) {
        let mut header = [0u8; 6];
        stream.read_exact(&mut header).await.unwrap();
        assert_eq!(&header[..4], b"NLQU");
        let len = u16::from_be_bytes([header[4], header[5]]) as usize;
        let mut payload = vec![0u8; len];
        stream.read_exact(&mut payload).await.unwrap();
    }

    let mut phone = start_usb_device("Pixel", DeviceKind::Phone, Some(0), &[]).await;
    let mut pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    assert!(matches!(
        phone.node.paired_devices().unwrap()[0].link,
        LinkState::Online { path: ConnectionPath::Lan, .. }
    ));

    // 1. Phone side: a local TCP client sends a spoofed UsbHello claiming the paired PC's
    //    DeviceId (and another claiming an unpaired DeviceId) without completing QUIC TLS.
    let usb_port = phone.node.usb_port().expect("phone USB TCP listener");
    let mut spoof_pc = tokio::net::TcpStream::connect(("127.0.0.1", usb_port)).await.unwrap();
    send_usb_hello(&mut spoof_pc, &pc_id, "Spoofed PC").await;
    read_usb_hello(&mut spoof_pc).await;

    let fake_id = DeviceId([0x42; 32]);
    let mut spoof_unpaired = tokio::net::TcpStream::connect(("127.0.0.1", usb_port)).await.unwrap();
    send_usb_hello(&mut spoof_unpaired, &fake_id, "Spoofed Unpaired").await;
    read_usb_hello(&mut spoof_unpaired).await;

    // 2. PC side: a local TCP listener replies to connect_usb_tunnel with a spoofed UsbHello
    //    claiming the paired phone's DeviceId, without forwarding QUIC traffic to the phone.
    let fake_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let fake_addr = fake_listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        let (mut s, _) = fake_listener.accept().await.unwrap();
        read_usb_hello(&mut s).await;
        send_usb_hello(&mut s, &phone_id, "Spoofed Phone").await;
        // Holds the fake tunnel open while the PC looks at it.
        tokio::time::sleep(Duration::from_secs(2)).await;
    });
    let claimed = pc.node.connect_usb_tunnel(fake_addr, None).await.unwrap();
    assert_eq!(claimed, phone_id);

    // Nothing to wait on for a link that must not change: give it time to.
    tokio::time::sleep(Duration::from_millis(400)).await;

    // Neither side trusts the unauthenticated UsbHello: links stay on Lan and fake_id is not discovered.
    assert!(
        matches!(
            phone.node.paired_devices().unwrap()[0].link,
            LinkState::Online { path: ConnectionPath::Lan, .. }
        ),
        "phone session must remain on Lan when UsbHello is not backed by QUIC identity"
    );
    assert!(
        matches!(
            pc.node.paired_devices().unwrap()[0].link,
            LinkState::Online { path: ConnectionPath::Lan, .. }
        ),
        "pc session must remain on Lan when UsbHello is not backed by QUIC identity"
    );
    assert!(
        !phone.node.discovered_devices().iter().any(|d| d.id == fake_id),
        "unauthenticated UsbHello must not emit or record DiscoveredDevice"
    );

    server_task.abort();
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_phone_itself_is_found_in_adb_for_the_users_commands() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    let phone_id = phone.node.device_id();
    let one = "PIXEL9 device transport_id:4\n";
    let adb = MockAdbServer::answering(one, phones_provider(&phone)).await;
    let mut pc = start_pc_with_adb(adb.addr).await;
    assert_eq!(pc.node.adb_phone(phone_id, None, false).await, AdbPhone::Off, "not paired yet");
    pair_qr(&mut pc, &mut phone).await;
    let asked = || {
        let recorded = adb.commands.lock().unwrap().clone();
        recorded.iter().filter(|c| c.starts_with("shell:content query ")).count()
    };

    let before = asked();
    let AdbPhone::Ready(proved) = with_timeout("proof", pc.node.adb_phone(phone_id, None, false)).await
    else {
        panic!("the phone didn't prove itself")
    };
    assert_eq!((proved.serial.as_str(), proved.transport, proved.wireless), ("PIXEL9", 4, false));
    assert!(asked() > before);
    // Asked over that one connection, not over whatever has its serial.
    assert!(adb.commands.lock().unwrap().iter().any(|c| c == "host:transport-id:4"));

    // The same connection isn't asked twice, unless it's asked to be.
    let before = asked();
    assert_eq!(pc.node.adb_phone(phone_id, Some(&proved), false).await, AdbPhone::Ready(proved.clone()));
    assert_eq!(asked(), before);
    pc.node.adb_phone(phone_id, None, false).await;
    assert!(asked() > before);

    // Another connection under that serial counts for nothing until it's asked.
    adb.devices_tx.send("PIXEL9 device transport_id:5\n".to_owned()).unwrap();
    let before = asked();
    let again = pc.node.adb_phone(phone_id, Some(&proved), false).await;
    assert!(matches!(&again, AdbPhone::Ready(now) if *now != proved), "{again:?}");
    assert!(asked() > before);

    adb.devices_tx.send("PIXEL9 unauthorized transport_id:6\n".to_owned()).unwrap();
    assert_eq!(pc.node.adb_phone(phone_id, Some(&proved), false).await, AdbPhone::Unauthorized);
    // An adb that doesn't number its connections can't be kept to one phone.
    adb.devices_tx.send("PIXEL9 device\n".to_owned()).unwrap();
    let before = asked();
    assert_eq!(pc.node.adb_phone(phone_id, Some(&proved), false).await, AdbPhone::OldAdb);
    assert_eq!(asked(), before);
    adb.devices_tx.send(String::new()).unwrap();
    assert_eq!(pc.node.adb_phone(phone_id, Some(&proved), false).await, AdbPhone::NotThere);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Where the user says the phone is, and where it was before the connection dropped.
#[tokio::test(flavor = "multi_thread")]
async fn adb_connects_where_its_told_and_keeps_only_the_phone_itself() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    let phone_id = phone.node.device_id();
    let adb =
        MockAdbServer::answering("192.168.1.40:5555 offline transport_id:3\n", phones_provider(&phone)).await;
    let mut pc = start_pc_with_adb(adb.addr).await;
    pair_qr(&mut pc, &mut phone).await;
    let at = |addr: &str| AdbLook { addrs: vec![addr.parse().unwrap()], ..Default::default() };
    let asked = |what: &str| adb.commands.lock().unwrap().iter().any(|c| c == what);

    assert_eq!(pc.node.adb_phone_by(phone_id, at("192.168.1.40:4000")).await, AdbPhone::Offline);
    let found = with_timeout("proof", pc.node.adb_phone_by(phone_id, at("192.168.1.40:5555"))).await;
    let AdbPhone::Ready(proved) = found else { panic!("{found:?}") };
    assert!(proved.wireless && proved.transport != 3);
    // The dead one is let go first, or adb would say it's connected.
    assert!(asked("host:disconnect:192.168.1.40:5555"));

    // On a cable too: the one that's wanted is taken, and the other is known.
    adb.devices_tx.send_modify(|list| list.push_str("PIXEL9 device transport_id:7\n"));
    for wireless in [true, false] {
        let look = AdbLook { wireless: Some(wireless), ..Default::default() };
        let found = with_timeout("proof", pc.node.adb_phone_by(phone_id, look)).await;
        let AdbPhone::Ready(proved) = found else { panic!("{found:?}") };
        assert_eq!(proved.wireless, wireless);
        let other = with_timeout("proof", pc.node.adb_other_way(phone_id, &proved)).await;
        assert_eq!(other.map(|other| other.wireless), Some(!wireless));
    }
    adb.devices_tx.send("PIXEL9 device transport_id:7\n".to_owned()).unwrap();
    let AdbPhone::Ready(cable) = pc.node.adb_phone(phone_id, None, false).await else { panic!("the cable") };
    assert_eq!(pc.node.adb_other_way(phone_id, &cable).await, None);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_device_at_the_phones_address_isnt_kept() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    let adb = MockAdbServer::start("", nectarlink_core::DeviceId([0x5a; 32])).await;
    let mut pc = start_pc_with_adb(adb.addr).await;
    pair_qr(&mut pc, &mut phone).await;
    let look = AdbLook { addrs: vec!["192.168.1.40:5555".parse().unwrap()], ..Default::default() };
    let found = with_timeout("proof", pc.node.adb_phone_by(phone.node.device_id(), look)).await;
    assert_eq!(found, AdbPhone::NotThere);
    let asked = adb.commands.lock().unwrap().clone();
    assert!(asked.iter().any(|c| c == "host:disconnect:192.168.1.40:5555"), "{asked:?}");
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_that_says_it_is_another_is_never_taken_for_the_paired_one() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    let other = nectarlink_core::DeviceId([0x5a; 32]);
    let adb = MockAdbServer::start("PIXEL9 device model:Same_Model transport_id:4\n", other).await;
    let mut pc = start_pc_with_adb(adb.addr).await;
    pair_qr(&mut pc, &mut phone).await;
    let found = with_timeout("proof", pc.node.adb_phone(phone.node.device_id(), None, true)).await;
    assert_eq!(found, AdbPhone::NotThere);
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Another device in this PC's adb can print whatever it likes, the phone's ID too. What it
/// can't do is sign this PC's new code with the phone's key.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_only_says_it_is_the_phone_gets_no_commands() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    let liar = device("liar", DeviceKind::Phone).await;
    let phone_id = phone.node.device_id();
    let answers: Arc<Mutex<String>> = Arc::default();
    let said = answers.clone();
    let liars_key = liar.node.clone();
    let adb = MockAdbServer::answering("PIXEL9 device transport_id:4\n", move |uri| {
        let said = said.lock().unwrap().clone();
        if said != "own key" {
            return Some(said);
        }
        let mut parts = uri.rsplit('/');
        let nonce = parts.next()?;
        let answer = liars_key.answer_adb_probe(parts.next()?, nonce)?;
        Some(format!("{phone_id}, sig={}", answer.signature))
    })
    .await;
    let mut pc = start_pc_with_adb(adb.addr).await;
    pair_qr(&mut pc, &mut phone).await;

    // The phone's app from before it signed: the page says to update it.
    *answers.lock().unwrap() = phone_id.to_string();
    let found = with_timeout("proof", pc.node.adb_phone(phone_id, None, false)).await;
    assert_eq!(found, AdbPhone::OlderApp);

    // Signed with another key, and the phone's own answer to an earlier code.
    let earlier = phone.node.answer_adb_probe(&pc.node.device_id().to_string(), &usb_nonce()).unwrap();
    for lie in ["own key".to_owned(), format!("{phone_id}, sig={}", earlier.signature)] {
        *answers.lock().unwrap() = lie.clone();
        let found = with_timeout("proof", pc.node.adb_phone(phone_id, None, false)).await;
        assert_eq!(found, AdbPhone::NotThere, "{lie}");
    }

    pc.node.shutdown().await;
    phone.node.shutdown().await;
    liar.node.shutdown().await;
}
