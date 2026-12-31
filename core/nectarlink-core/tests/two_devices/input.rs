// SPDX-License-Identifier: MPL-2.0

use super::*;

/// One PC's mouse and keyboard on another (D432): the other PC takes them
/// only with remote input on for it, asking once while it's off.
#[tokio::test(flavor = "multi_thread")]
async fn a_pcs_mouse_goes_over_to_another_pc_with_remote_input_on() {
    use nectarlink_core::{PointerEdge, PointerMove};
    let mut left = device_with("Laptop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut right = device_with(
        "Desktop",
        DeviceKind::Desktop,
        &[nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_POINTER, nectarlink_core::INPUT_INJECT],
    )
    .await;
    pair_qr(&mut left, &mut right).await;
    let (left_id, right_id) = (left.node.device_id(), right.node.device_id());

    // Remote input is off for the laptop: refused, and the desktop asks once.
    assert!(matches!(left.node.pointer_enter(right_id, PointerEdge::Left, 0.5).await, Err(Error::Denied)));
    wait_for(&mut right, "the remote input prompt", |e| match e {
        NodeEvent::RemoteInputRequested { device } if *device == left_id => Some(()),
        _ => None,
    })
    .await;
    // A move sent anyway lands while it's still off, and goes nowhere.
    let _ = left.node.pointer_move(right_id, PointerMove { dx: 5, dy: 0, buttons: 0, wheel: 0 }).await;
    // Nothing to wait on for a move that goes nowhere: give it time to land.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(right.platform.mirror_asks.lock().unwrap().is_empty());

    right.node.set_device_toggle(left_id, "remote_input", true).unwrap();
    let screen = left.node.pointer_enter(right_id, PointerEdge::Left, 0.25).await.unwrap();
    assert_eq!((screen.width, screen.height), (1080, 2400));
    left.node.pointer_move(right_id, PointerMove { dx: 7, dy: 3, buttons: 1, wheel: 0 }).await.unwrap();
    let at = left.node.pointer_where(right_id).await.unwrap();
    assert_eq!((at.x, at.y), (0.0, 600.0));
    left.node.pointer_leave(right_id).await.unwrap();

    let deadline = tokio::time::Instant::now() + WAIT;
    let asks = loop {
        let asks = right.platform.mirror_asks.lock().unwrap().clone();
        if asks.iter().any(|a| a == "pointer out") || tokio::time::Instant::now() >= deadline {
            break asks;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };
    assert_eq!(asks, ["pointer in Left 0.25", "pointer 7,3 b1 w0", "pointer out"]);
}

/// To a device that offers it the moves go as datagrams (#432): however many
/// are lost or late, it's all there before a click, a key and the answer to
/// where the pointer is, and once the mouse stands still.
#[tokio::test(flavor = "multi_thread")]
async fn moves_as_datagrams_keep_their_place_among_clicks_and_keys() {
    use nectarlink_core::{MIRROR_POINTER, MIRROR_POINTER_MOTION, MIRROR_VIEW, PointerEdge, PointerMove};
    let mut left = device_with("Windows", DeviceKind::Desktop, &[MIRROR_VIEW]).await;
    let mut right = device_with(
        "Mac",
        DeviceKind::Laptop,
        &[MIRROR_VIEW, MIRROR_POINTER, MIRROR_POINTER_MOTION, nectarlink_core::INPUT_INJECT],
    )
    .await;
    pair_qr(&mut left, &mut right).await;
    let (left_id, right_id) = (left.node.device_id(), right.node.device_id());
    right.node.set_device_toggle(left_id, "remote_input", true).unwrap();

    // What was done there since the last call: how far it moved between clicks.
    let done = |right: &TestDevice| -> Vec<String> {
        let asks = std::mem::take(&mut *right.platform.mirror_asks.lock().unwrap());
        let mut out: Vec<String> = Vec::new();
        let (mut x, mut y) = (0, 0);
        for ask in asks {
            let plain =
                ask.strip_prefix("pointer ").and_then(|a| a.split_once(' ')).and_then(|(to, rest)| {
                    let (dx, dy) = to.split_once(',')?;
                    Some((dx.parse::<i32>().ok()?, dy.parse::<i32>().ok()?, rest.to_owned()))
                });
            match plain {
                Some((dx, dy, _)) if (dx, dy) != (0, 0) => (x, y) = (x + dx, y + dy),
                _ => {
                    if (x, y) != (0, 0) {
                        out.push(format!("to {x},{y}"));
                        (x, y) = (0, 0);
                    }
                    out.push(ask);
                }
            }
        }
        if (x, y) != (0, 0) {
            out.push(format!("to {x},{y}"));
        }
        out
    };
    let go = |dx, dy, buttons, wheel| PointerMove { dx, dy, buttons, wheel };

    left.node.pointer_enter(right_id, PointerEdge::Left, 0.25).await.unwrap();
    for _ in 0..40 {
        left.node.pointer_move(right_id, go(3, 1, 0, 0)).await.unwrap();
    }
    left.node.pointer_move(right_id, go(0, 0, 1, 0)).await.unwrap();
    for _ in 0..40 {
        left.node.pointer_move(right_id, go(0, 2, 1, 0)).await.unwrap();
    }
    left.node.pointer_move(right_id, go(0, 0, 0, 0)).await.unwrap();
    left.node.pointer_move(right_id, go(-5, 0, 0, 0)).await.unwrap();
    left.node.pointer_move(right_id, go(0, 0, 0, -1)).await.unwrap();
    left.node.pointer_move(right_id, go(7, 0, 0, 0)).await.unwrap();
    left.node.pointer_where(right_id).await.unwrap();
    assert_eq!(
        done(&right),
        [
            "pointer in Left 0.25",
            "to 120,40",
            "pointer 0,0 b1 w0",
            "to 0,80",
            "pointer 0,0 b0 w0",
            "to -5,0",
            "pointer 0,0 b0 w-1",
            "to 7,0"
        ]
    );

    // A key: the moves before it are done once it's answered.
    left.node.pointer_move(right_id, go(11, 0, 0, 0)).await.unwrap();
    let key =
        nectarlink_core::RemoteInput::Key { key: nectarlink_core::remote_keys::ENTER.into(), mods: vec![] };
    left.node.remote_input(right_id, key).await.unwrap();
    assert_eq!(done(&right), ["to 11,0"]);

    // The next visit counts from nothing again.
    left.node.pointer_move(right_id, go(1, 1, 0, 0)).await.unwrap();
    left.node.pointer_leave(right_id).await.unwrap();
    left.node.pointer_enter(right_id, PointerEdge::Left, 0.5).await.unwrap();
    done(&right);
    left.node.pointer_move(right_id, go(2, 0, 0, 0)).await.unwrap();
    left.node.pointer_where(right_id).await.unwrap();
    assert_eq!(done(&right), ["to 2,0"]);

    // Turned off meanwhile: those moves are gone, and don't come later.
    right.node.set_device_toggle(left_id, "remote_input", false).unwrap();
    left.node.pointer_move(right_id, go(500, 0, 0, 0)).await.unwrap();
    // Longer than it takes to be sent once more.
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    right.node.set_device_toggle(left_id, "remote_input", true).unwrap();
    left.node.pointer_move(right_id, go(4, 0, 0, 0)).await.unwrap();
    left.node.pointer_where(right_id).await.unwrap();
    assert_eq!(done(&right), ["to 4,0"]);
}

/// A Mac (or PC before `remote_input` is enabled for any device) advertises
/// `mirror.pointer` without `input.inject`: it still refuses `pointer.enter`
/// with `Denied` and prompts once, and once allowed, refuses with a clear
/// Accessibility reason until Accessibility trust is granted.
#[tokio::test(flavor = "multi_thread")]
async fn pointer_enter_prompts_without_input_inject_and_reports_accessibility_refusal() {
    use nectarlink_core::{ACCESSIBILITY_REQUIRED, ERR_ACCESSIBILITY_REQUIRED, PointerEdge};
    let mut sender = device_with("Windows", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut mac = device_with(
        "Mac",
        DeviceKind::Laptop,
        &[nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_POINTER],
    )
    .await;
    pair_qr(&mut sender, &mut mac).await;
    let (sender_id, mac_id) = (sender.node.device_id(), mac.node.device_id());

    // Even before `input.inject` is advertised, `remote_input` off denies and prompts once.
    assert!(matches!(sender.node.pointer_enter(mac_id, PointerEdge::Left, 0.5).await, Err(Error::Denied)));
    wait_for(&mut mac, "the remote input prompt", |e| match e {
        NodeEvent::RemoteInputRequested { device } if *device == sender_id => Some(()),
        _ => None,
    })
    .await;

    // User turns on remote_input, but macOS Accessibility is not granted yet.
    mac.node.set_device_toggle(sender_id, "remote_input", true).unwrap();
    *mac.platform.pointer_enter_error.lock().unwrap() = Some(ACCESSIBILITY_REQUIRED.into());
    match sender.node.pointer_enter(mac_id, PointerEdge::Left, 0.5).await {
        Err(Error::Protocol(msg)) => {
            assert!(msg.contains(ERR_ACCESSIBILITY_REQUIRED), "missing error code in {msg:?}");
            assert!(msg.contains(ACCESSIBILITY_REQUIRED), "missing reason in {msg:?}");
        }
        other => panic!("expected accessibility refusal, got {other:?}"),
    }

    // Once Accessibility is granted, pointer.enter succeeds.
    *mac.platform.pointer_enter_error.lock().unwrap() = None;
    let screen = sender.node.pointer_enter(mac_id, PointerEdge::Left, 0.5).await.unwrap();
    assert_eq!((screen.width, screen.height), (1080, 2400));
}

/// A desktop advertising `mirror.pointer` only takes another PC's mouse, never
/// a phone's via the default-on `mirroring` toggle.
#[tokio::test(flavor = "multi_thread")]
async fn phone_cannot_use_pointer_control_on_desktop() {
    use nectarlink_core::{PointerEdge, PointerMove};
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    let mut mac = device_with(
        "Mac",
        DeviceKind::Laptop,
        &[nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_POINTER],
    )
    .await;
    pair_qr(&mut phone, &mut mac).await;
    let (phone_id, mac_id) = (phone.node.device_id(), mac.node.device_id());

    assert!(matches!(phone.node.pointer_enter(mac_id, PointerEdge::Left, 0.5).await, Err(Error::Denied)));
    assert!(matches!(phone.node.pointer_where(mac_id).await, Err(Error::Denied)));
    phone.node.pointer_move(mac_id, PointerMove { dx: 10, dy: 5, buttons: 1, wheel: 0 }).await.unwrap();
    // Synchronize on a request/response round trip so any accepted move would have landed.
    assert!(matches!(phone.node.pointer_where(mac_id).await, Err(Error::Denied)));
    assert!(mac.platform.mirror_asks.lock().unwrap().is_empty());

    // Even when remote_input is enabled for the phone's touchpad, desktop pointer.* stays desktop-only.
    mac.node.set_device_toggle(phone_id, "remote_input", true).unwrap();
    assert!(matches!(phone.node.pointer_enter(mac_id, PointerEdge::Left, 0.5).await, Err(Error::Denied)));
    assert!(mac.platform.mirror_asks.lock().unwrap().is_empty());
}

/// `pointer.leave` is awaited on the receiver so a slow leave cannot clear a
/// subsequent `pointer.enter` session.
#[tokio::test(flavor = "multi_thread")]
async fn pointer_leave_completes_before_following_pointer_enter() {
    use nectarlink_core::PointerEdge;
    let mut sender = device_with("Windows", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut mac = device_with(
        "Mac",
        DeviceKind::Laptop,
        &[nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_POINTER],
    )
    .await;
    pair_qr(&mut sender, &mut mac).await;
    let (sender_id, mac_id) = (sender.node.device_id(), mac.node.device_id());
    mac.node.set_device_toggle(sender_id, "remote_input", true).unwrap();

    mac.platform.pointer_leave_delay_ms.store(60, std::sync::atomic::Ordering::Relaxed);
    sender.node.pointer_enter(mac_id, PointerEdge::Left, 0.5).await.unwrap();
    sender.node.pointer_leave(mac_id).await.unwrap();
    sender.node.pointer_enter(mac_id, PointerEdge::Left, 0.25).await.unwrap();

    assert_eq!(
        *mac.platform.mirror_asks.lock().unwrap(),
        vec!["pointer in Left 0.5", "pointer out", "pointer in Left 0.25"]
    );
}

/// A PC whose app restarts dials again before the other one sees its old session go. Its
/// mouse, which was over there, has left: it doesn't keep others out, and one that comes in
/// over the new session comes after it.
#[tokio::test(flavor = "multi_thread")]
async fn a_replaced_session_takes_its_mouse_along() {
    use nectarlink_core::PointerEdge;
    // Only a dial from the lower ID replaces a session whichever side dialed it.
    let (mut sender, mut mac) = loop {
        let sender = device_with("Windows", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
        let mac = device_with(
            "Mac",
            DeviceKind::Laptop,
            &[nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_POINTER],
        )
        .await;
        if sender.node.device_id() < mac.node.device_id() {
            break (sender, mac);
        }
        sender.node.shutdown().await;
        mac.node.shutdown().await;
    };
    pair_qr(&mut sender, &mut mac).await;
    let (sender_id, mac_id) = (sender.node.device_id(), mac.node.device_id());
    mac.node.set_device_toggle(sender_id, "remote_input", true).unwrap();
    sender.node.pointer_enter(mac_id, PointerEdge::Left, 0.5).await.unwrap();
    let first = mac.node.session_epoch(&sender_id).expect("connected");
    mac.platform.pointer_leave_delay_ms.store(300, std::sync::atomic::Ordering::Relaxed);

    // The old app is gone without a word, and never dials again.
    let old_gone = sender.node.hold_at("supervisor.session_ended");
    let TestDevice { node: old_sender, dir, .. } = sender;
    let sender = start_in(dir, "Windows", DeviceKind::Desktop).await;
    eventually("the new session replaced the old one", || {
        mac.node.session_epoch(&sender_id).is_some_and(|now| now != first)
    })
    .await;
    let deadline = tokio::time::Instant::now() + WAIT;
    while let Err(e) = sender.node.pointer_enter(mac_id, PointerEdge::Left, 0.25).await {
        assert!(tokio::time::Instant::now() < deadline, "the mouse didn't go over: {e}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(
        *mac.platform.mirror_asks.lock().unwrap(),
        vec!["pointer in Left 0.5", "pointer out", "pointer in Left 0.25"]
    );

    old_sender.shutdown().await;
    old_gone.release();
    sender.node.shutdown().await;
    mac.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn slow_pointer_where_does_not_block_pointer_moves() {
    use nectarlink_core::{PointerEdge, PointerMove};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![
                nectarlink_core::MIRROR_CAPTURE.into(),
                nectarlink_core::MIRROR_POINTER.into(),
                nectarlink_core::INPUT_INJECT.into(),
            ],
        )
        .await;
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        match pc.node.pointer_enter(phone_id, PointerEdge::Left, 0.25).await {
            Ok(_) => break,
            Err(_) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await
            }
            Err(e) => panic!("the mouse didn't go over: {e}"),
        }
    }

    let barrier = Arc::new(std::sync::Barrier::new(2));
    *phone.platform.pointer_where_barrier.lock().unwrap() = Some(barrier.clone());

    let pc_node = pc.node.clone();
    let where_task = tokio::spawn(async move { pc_node.pointer_where(phone_id).await });

    // Wait until the phone is blocked inside `pointer_where`.
    tokio::task::spawn_blocking({
        let barrier = barrier.clone();
        move || barrier.wait()
    })
    .await
    .unwrap();

    // A `pointer.move` sent while `pointer.where` is blocked still arrives.
    pc.node.pointer_move(phone_id, PointerMove { dx: 12, dy: -5, buttons: 0, wheel: 0 }).await.unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    let moved_arrived = loop {
        if phone.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "pointer 12,-5 b0 w0") {
            break true;
        }
        if tokio::time::Instant::now() >= deadline {
            break false;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };

    // Release `pointer_where` before asserting so its worker thread never hangs.
    tokio::task::spawn_blocking(move || barrier.wait()).await.unwrap();
    assert!(moved_arrived, "pointer.move must not stall behind pointer.where");
    let at = with_timeout("pointer.where finishes", where_task).await.unwrap().expect("pointer position");
    assert_eq!((at.x, at.y), (0.0, 600.0));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pcs_mouse_goes_over_to_a_phone_that_takes_it() {
    use nectarlink_core::{PointerEdge, PointerMove};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    // A phone that doesn't offer it (no Elevated) is never asked.
    assert!(matches!(pc.node.pointer_enter(phone_id, PointerEdge::Left, 0.5).await, Err(Error::Unsupported)));
    // With Elevated a phone also takes another phone's touchpad (#651): that
    // must not make it treat the PC's mouse as one PC driving another (#895).
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![
                nectarlink_core::MIRROR_CAPTURE.into(),
                nectarlink_core::MIRROR_POINTER.into(),
                nectarlink_core::INPUT_INJECT.into(),
            ],
        )
        .await;
    let deadline = tokio::time::Instant::now() + WAIT;
    let screen = loop {
        match pc.node.pointer_enter(phone_id, PointerEdge::Left, 0.25).await {
            Ok(screen) => break screen,
            Err(_) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await
            }
            Err(e) => panic!("the mouse didn't go over: {e}"),
        }
    };
    assert_eq!((screen.width, screen.height, screen.scale), (1080, 2400, 2.0));
    // A phone that asks before it shares its screen says so.
    *phone.platform.pointer_enter_error.lock().unwrap() = Some(nectarlink_core::ASKS_FIRST.into());
    assert!(matches!(pc.node.pointer_enter(phone_id, PointerEdge::Left, 0.5).await, Err(Error::AsksFirst)));
    *phone.platform.pointer_enter_error.lock().unwrap() = Some("no Elevated".into());
    assert!(matches!(pc.node.pointer_enter(phone_id, PointerEdge::Left, 0.5).await, Err(Error::Unsupported)));
    *phone.platform.pointer_enter_error.lock().unwrap() = None;
    assert!(matches!(pc.node.pointer_enter(phone_id, PointerEdge::Left, 2.0).await, Err(Error::Protocol(_))));
    // It couldn't read an edge from after its time, so it isn't sent one.
    for edge in [PointerEdge::Top, PointerEdge::Bottom] {
        assert!(matches!(pc.node.pointer_enter(phone_id, edge, 0.5).await, Err(Error::Unsupported)));
    }

    pc.node.pointer_move(phone_id, PointerMove { dx: 10, dy: -4, buttons: 0, wheel: 0 }).await.unwrap();
    pc.node.pointer_move(phone_id, PointerMove { dx: 0, dy: 0, buttons: 1, wheel: 0 }).await.unwrap();
    pc.node.pointer_move(phone_id, PointerMove { dx: 0, dy: 0, buttons: 0, wheel: -1 }).await.unwrap();
    assert!(matches!(
        pc.node.pointer_move(phone_id, PointerMove { dx: 0, dy: 0, buttons: 9, wheel: 0 }).await,
        Err(Error::Protocol(_))
    ));
    let at = pc.node.pointer_where(phone_id).await.unwrap();
    assert_eq!((at.x, at.y), (0.0, 600.0));
    pc.node.pointer_leave(phone_id).await.unwrap();

    let wanted = [
        "pointer in Left 0.25",
        "pointer 10,-4 b0 w0",
        "pointer 0,0 b1 w0",
        "pointer 0,0 b0 w-1",
        "pointer out",
    ];
    let deadline = tokio::time::Instant::now() + WAIT;
    let asks = loop {
        let asks: Vec<String> = phone
            .platform
            .mirror_asks
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a.starts_with("pointer"))
            .cloned()
            .collect();
        if asks.len() >= wanted.len() || tokio::time::Instant::now() >= deadline {
            break asks;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };
    assert_eq!(asks, wanted, "in order, and nothing invalid got through");

    // Mirroring turned off for this PC on the phone: the mouse can't come over.
    phone.node.set_device_toggle(pc.node.device_id(), "mirroring", false).unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        match pc.node.pointer_enter(phone_id, PointerEdge::Right, 0.5).await {
            Err(Error::Denied) => break,
            other if tokio::time::Instant::now() >= deadline => panic!("still let in: {other:?}"),
            _ => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn remote_input_needs_toggle_and_delivers_motion_keys_and_slides() {
    use nectarlink_core::{
        ButtonAction, INPUT_INJECT, KeyMod, MouseButton, RemoteInput, SlideAction, remote_keys,
    };

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Without `input.inject` on the PC, remote input is unsupported.
    assert!(matches!(phone.node.remote_check(pc_id).await, Err(Error::Unsupported)));
    assert!(matches!(
        phone
            .node
            .remote_input(
                pc_id,
                RemoteInput::Button { button: MouseButton::Left, action: ButtonAction::Click }
            )
            .await,
        Err(Error::Unsupported)
    ));

    // The PC announces `input.inject`.
    pc.node.update_power(PowerLevel::NotApplicable, vec!["media.control".into(), INPUT_INJECT.into()]).await;
    wait_for(&mut phone, "input.remote available on phone", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == pc_id && m.state("input.remote") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // On the PC, `remote_input` is off by default: the first ask is refused and
    // triggers the one-time prompt event on the PC.
    let toggles = pc.node.device_toggles(phone_id).unwrap();
    assert!(toggles.contains(&("remote_input", false)));
    assert!(matches!(phone.node.remote_check(pc_id).await, Err(Error::Denied)));
    wait_for(&mut pc, "remote input prompt", |e| match e {
        NodeEvent::RemoteInputRequested { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    // The PC couldn't show it: the phone's next ask brings it again.
    pc.node.remote_input_unanswered(&phone_id, false);
    assert!(matches!(phone.node.remote_check(pc_id).await, Err(Error::Denied)));
    wait_for(&mut pc, "the remote input prompt again", |e| match e {
        NodeEvent::RemoteInputRequested { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // While the toggle is off, discrete and datagram inputs are both refused.
    assert!(matches!(
        phone
            .node
            .remote_input(
                pc_id,
                RemoteInput::Button { button: MouseButton::Left, action: ButtonAction::Click }
            )
            .await,
        Err(Error::Denied)
    ));
    assert!(matches!(
        phone.node.remote_input(pc_id, RemoteInput::Move { dx: 10.0, dy: 20.0 }).await,
        Err(Error::Denied)
    ));
    phone.node.remote_move(pc_id, 10.0, 20.0).await.unwrap();
    // Nothing to wait on for input that is dropped: give it time to land.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(pc.platform.remote_inputs.lock().unwrap().is_empty(), "nothing injected while toggle is off");

    // The PC user enables `remote_input` for this phone.
    pc.node.set_device_toggle(phone_id, "remote_input", true).unwrap();
    with_timeout("remote_check allowed", phone.node.remote_check(pc_id)).await.unwrap();

    // Pointer motion (datagram), buttons, drag, scroll, text, keys, slides, and laser.
    phone.node.remote_move(pc_id, 18.5, -12.0).await.unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        if pc.platform.remote_inputs.lock().unwrap().contains(&RemoteInput::Move { dx: 18.5, dy: -12.0 }) {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for move datagram");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let events = vec![
        RemoteInput::Button { button: MouseButton::Left, action: ButtonAction::Click },
        RemoteInput::Button { button: MouseButton::Right, action: ButtonAction::Click },
        RemoteInput::Button { button: MouseButton::Left, action: ButtonAction::Down },
        RemoteInput::Button { button: MouseButton::Left, action: ButtonAction::Up },
        RemoteInput::Scroll { dx: 0.0, dy: -3.0 },
        RemoteInput::Text { text: "Hello NectarLink 🐝".into() },
        RemoteInput::Key { key: remote_keys::ENTER.into(), mods: vec![] },
        RemoteInput::Key { key: "c".into(), mods: vec![KeyMod::Ctrl] },
        RemoteInput::Key { key: remote_keys::COPY.into(), mods: vec![] },
        RemoteInput::Slide { action: SlideAction::Next },
        RemoteInput::Slide { action: SlideAction::Previous },
        RemoteInput::Slide { action: SlideAction::Black },
    ];
    for ev in &events {
        with_timeout("remote_input", phone.node.remote_input(pc_id, ev.clone())).await.unwrap();
    }
    with_timeout("laser off", phone.node.remote_laser(pc_id, false, 0.0, 0.0)).await.unwrap();

    let recorded = pc.platform.remote_inputs.lock().unwrap().clone();
    for ev in &events {
        assert!(recorded.contains(ev), "missing {ev:?} in {recorded:?}");
    }
    assert!(recorded.contains(&RemoteInput::Laser { on: false, x: 0.0, y: 0.0 }));

    // Voice typing rewrites what it typed: the phone sends a backspace for each
    // character it replaces, then the new text, each as soon as the last is
    // answered. None of it may be refused (GitHub #52).
    pc.platform.remote_inputs.lock().unwrap().clear();
    let backspace = RemoteInput::Key { key: remote_keys::BACKSPACE.into(), mods: vec![] };
    let rewrite = RemoteInput::Text { text: "नमस्ते, how are you doing today".into() };
    for _ in 0..80 {
        with_timeout("backspace", phone.node.remote_input(pc_id, backspace.clone())).await.unwrap();
    }
    with_timeout("rewritten text", phone.node.remote_input(pc_id, rewrite.clone())).await.unwrap();
    let recorded = pc.platform.remote_inputs.lock().unwrap().clone();
    let mut expected = vec![backspace; 80];
    expected.push(rewrite);
    assert_eq!(recorded, expected, "every backspace and the text arrive, in order");

    // Invalid inputs are rejected.
    assert!(
        phone
            .node
            .remote_input(pc_id, RemoteInput::Key { key: "unknown_key".into(), mods: vec![] })
            .await
            .is_err()
    );
    assert!(phone.node.remote_move(pc_id, 99999.0, 0.0).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn gamepad_goes_to_pcs_that_offer_it_reliably_or_by_datagram() {
    use std::sync::atomic::Ordering;

    use nectarlink_core::{INPUT_GAMEPAD, INPUT_INJECT, PadState, RemoteInput};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "remote_input", true).unwrap();
    let pad = PadState {
        buttons: PadState::A | PadState::RB,
        lt: 200,
        lx: -20000,
        ry: 12000,
        ..PadState::default()
    };

    // A PC with the mouse and keyboard but no controller (an older one, or a Mac).
    pc.node.update_power(PowerLevel::NotApplicable, vec![INPUT_INJECT.into()]).await;
    wait_for(&mut phone, "input.remote available on phone", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == pc_id && m.state("input.remote") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    assert!(matches!(phone.node.remote_pad(pc_id, pad).await, Err(Error::Unsupported)));
    assert!(matches!(
        phone.node.remote_input(pc_id, RemoteInput::Pad { pad }).await,
        Err(Error::Unsupported)
    ));

    pc.node.update_power(PowerLevel::NotApplicable, vec![INPUT_INJECT.into(), INPUT_GAMEPAD.into()]).await;
    wait_for(&mut phone, "input.gamepad available on phone", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == pc_id && m.state("input.gamepad") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // Reliable: the PC waits for the controller and says how it went.
    with_timeout("reliable pad", phone.node.remote_input(pc_id, RemoteInput::Pad { pad })).await.unwrap();
    assert_eq!(pc.platform.remote_pads.lock().unwrap().as_slice(), &[(Some(pad), true)]);

    // By datagram: never waits.
    let moved = PadState { lx: 32767, ..pad };
    phone.node.remote_pad(pc_id, moved).await.unwrap();
    eventually("the pad datagram", || {
        pc.platform.remote_pads.lock().unwrap().contains(&(Some(moved), false))
    })
    .await;
    // None of it went in as mouse or keyboard input.
    assert!(pc.platform.remote_inputs.lock().unwrap().is_empty());

    // Unplugging is reliable.
    with_timeout("pad off", phone.node.remote_input(pc_id, RemoteInput::PadOff)).await.unwrap();
    assert_eq!(pc.platform.remote_pads.lock().unwrap().last(), Some(&(None, true)));

    // No driver on the PC: the phone hears it's unsupported, to say what to install.
    pc.platform.pad_driver_missing.store(true, Ordering::SeqCst);
    assert!(matches!(
        with_timeout("pad without driver", phone.node.remote_input(pc_id, RemoteInput::Pad { pad })).await,
        Err(Error::Unsupported)
    ));
    pc.platform.pad_driver_missing.store(false, Ordering::SeqCst);

    // Remote input turned off for this phone: refused like the rest.
    pc.node.set_device_toggle(phone_id, "remote_input", false).unwrap();
    assert!(matches!(
        with_timeout("pad while off", phone.node.remote_input(pc_id, RemoteInput::Pad { pad })).await,
        Err(Error::Denied)
    ));
    // A button the Xbox layout doesn't have never leaves the phone.
    let bad = PadState { buttons: 0x0800, ..PadState::default() };
    assert!(phone.node.remote_pad(pc_id, bad).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_games_rumble_reaches_a_phone_that_takes_it() {
    use nectarlink_core::{INPUT_RUMBLE, PadRumble};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let rumble = PadRumble { strong: 200, weak: 30 };

    // A phone from before it is never sent one.
    assert!(matches!(pc.node.remote_rumble(phone_id, rumble), Err(Error::Unsupported)));

    phone.node.update_power(PowerLevel::Basic, vec![INPUT_RUMBLE.into()]).await;
    eventually("the PC knows that the phone vibrates", || pc.node.remote_rumble(phone_id, rumble).is_ok())
        .await;
    let felt = |e: &NodeEvent| match e {
        NodeEvent::PadRumble { device, strong, weak } if *device == pc_id => Some((*strong, *weak)),
        _ => None,
    };
    assert_eq!(wait_for(&mut phone, "the rumble", felt).await, (200, 30));
    pc.node.remote_rumble(phone_id, PadRumble::default()).unwrap();
    wait_for(&mut phone, "its end", |e| felt(e).filter(|motors| *motors == (0, 0))).await;

    // It goes from a PC to a phone only.
    assert!(matches!(phone.node.remote_rumble(pc_id, rumble), Err(Error::Unsupported)));
}

#[tokio::test(flavor = "multi_thread")]
async fn phone_stylus_reaches_a_pc_that_takes_its_pen() {
    use nectarlink_core::{MIRROR_CAPTURE, MIRROR_PEN, PC_MIRROR_TOGGLE, PenContact, PenSample, PenTool};
    use std::sync::atomic::Ordering;

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_PEN]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();

    let pen_at = |x: f32, contact: PenContact| PenSample {
        x,
        y: 0.25,
        contact,
        tool: PenTool::Pen,
        pressure: if contact == PenContact::Touch { 0.5 } else { 0.0 },
        tilt_x: 20.0,
        tilt_y: -10.0,
        buttons: 0,
        time_us: (x * 1_000_000.0) as u64,
    };

    // A PC that takes no pen is never sent one.
    assert!(matches!(
        pc.node.mirror_pen(phone_id, &[pen_at(0.1, PenContact::Hover)]),
        Err(Error::Unsupported)
    ));

    // A phone with a stylus says so with a pen away: that asks nothing.
    phone.node.mirror_pen(pc_id, &[pen_at(0.05, PenContact::Away)]).unwrap();
    // Nothing to wait on for a prompt that must not come: give it time to.
    tokio::time::sleep(Duration::from_millis(300)).await;
    while let Ok(event) = pc.events.try_recv() {
        assert!(
            !matches!(event, NodeEvent::RemoteInputRequested { .. }),
            "a pen that only went away asks for nothing"
        );
    }

    // `remote_input` is the PC's to decide: while it's off there, the pen is
    // refused and the PC asks.
    phone.node.mirror_pen(pc_id, &[pen_at(0.1, PenContact::Hover)]).unwrap();
    wait_for(&mut pc, "pc remote input prompt event", |e| match e {
        NodeEvent::RemoteInputRequested { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert!(pc.platform.pen.lock().unwrap().is_empty());

    // Once it's on, every sample arrives once and in order, and none it
    // refused before, though the first report it takes repeats them.
    pc.node.set_device_toggle(phone_id, "remote_input", true).unwrap();
    let stroke = [
        pen_at(0.2, PenContact::Hover),
        pen_at(0.3, PenContact::Touch),
        pen_at(0.4, PenContact::Touch),
        pen_at(0.5, PenContact::Hover),
        pen_at(0.5, PenContact::Away),
    ];
    for sample in stroke {
        phone.node.mirror_pen(pc_id, &[sample]).unwrap();
    }
    let expected: Vec<PenSample> = stroke.to_vec();
    eventually("every pen sample", || pc.platform.pen.lock().unwrap().len() >= expected.len()).await;
    assert_eq!(*pc.platform.pen.lock().unwrap(), expected);

    // The phone repeats the pen going away, for a PC that might have missed it.
    eventually("the pen's repeat", || pc.platform.pen_repeats.load(Ordering::SeqCst) > 0).await;
    assert_eq!(pc.platform.pen.lock().unwrap().len(), expected.len(), "a repeat brings nothing new");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_takes_no_pen_from_a_phone_it_doesnt_share_its_screen_with() {
    use nectarlink_core::{MIRROR_CAPTURE, MIRROR_PEN, PenContact, PenSample, PenTool};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_PEN]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    // Input is allowed, but the PC shares no screen with this phone.
    pc.node.set_device_toggle(phone_id, "remote_input", true).unwrap();

    let touching = PenSample {
        x: 0.5,
        y: 0.5,
        contact: PenContact::Touch,
        tool: PenTool::Pen,
        pressure: 0.8,
        tilt_x: 0.0,
        tilt_y: 0.0,
        buttons: 0,
        time_us: 1_000,
    };
    phone.node.mirror_pen(pc_id, &[touching]).unwrap();
    phone
        .node
        .mirror_pen(
            pc_id,
            &[PenSample { contact: PenContact::Away, pressure: 0.0, time_us: 2_000, ..touching }],
        )
        .unwrap();
    // Nothing to wait on for a pen that must not draw: give it time to.
    tokio::time::sleep(Duration::from_millis(400)).await;

    assert!(pc.platform.pen.lock().unwrap().is_empty(), "nothing drawn");
    while let Ok(event) = pc.events.try_recv() {
        assert!(
            !matches!(event, NodeEvent::RemoteInputRequested { .. }),
            "and nothing asked: the pen isn't this phone's to use here"
        );
    }

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// The PC's screen magnifier from the phone: only to a PC that offers it,
/// under the same remote input toggle, and a PC that can't zoom right now
/// says so (unsupported) rather than doing nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_magnifier_steps_reach_a_pc_that_offers_it_and_one_that_cannot_says_so() {
    use nectarlink_core::{INPUT_INJECT, INPUT_MAGNIFIER, MagnifyAction, RemoteInput};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[INPUT_INJECT]).await;
    let mut phone = device("Galaxy", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "remote_input", true).unwrap();
    let zoom_in = RemoteInput::Magnify { action: MagnifyAction::In };

    // A PC from before it (input, but no magnifier): the phone doesn't send it.
    assert!(matches!(phone.node.remote_input(pc_id, zoom_in.clone()).await, Err(Error::Unsupported)));
    assert_ne!(
        phone.node.capabilities(pc_id).unwrap().state("input.magnifier"),
        Some(FeatureState::Available)
    );

    pc.node
        .update_power(
            PowerLevel::NotApplicable,
            vec!["media.control".into(), INPUT_INJECT.into(), INPUT_MAGNIFIER.into()],
        )
        .await;
    wait_for(&mut phone, "the magnifier offered", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == pc_id && m.state("input.magnifier") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    for action in [MagnifyAction::In, MagnifyAction::Out, MagnifyAction::Off] {
        with_timeout("magnify", phone.node.remote_input(pc_id, RemoteInput::Magnify { action }))
            .await
            .unwrap();
    }
    assert_eq!(
        *pc.platform.remote_inputs.lock().unwrap(),
        [MagnifyAction::In, MagnifyAction::Out, MagnifyAction::Off]
            .map(|action| RemoteInput::Magnify { action })
    );

    // Can't zoom right now: unsupported, not silence.
    pc.platform.magnifier_unavailable.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(matches!(phone.node.remote_input(pc_id, zoom_in.clone()).await, Err(Error::Unsupported)));

    // Remote input turned off for the phone: refused like any other input.
    pc.platform.magnifier_unavailable.store(false, std::sync::atomic::Ordering::SeqCst);
    pc.node.set_device_toggle(phone_id, "remote_input", false).unwrap();
    assert!(matches!(phone.node.remote_input(pc_id, zoom_in).await, Err(Error::Denied)));
    assert_eq!(pc.platform.remote_inputs.lock().unwrap().len(), 3);
}

/// A PC with its phone above it: the mouse comes in at the phone's bottom edge.
#[tokio::test(flavor = "multi_thread")]
async fn the_mouse_goes_over_at_a_level_edge_to_a_device_that_takes_it_there() {
    use nectarlink_core::{MIRROR_POINTER, MIRROR_POINTER_EDGES, MIRROR_VIEW, PointerEdge};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_VIEW]).await;
    let mut above =
        device_with("Laptop", DeviceKind::Laptop, &[MIRROR_VIEW, MIRROR_POINTER, MIRROR_POINTER_EDGES]).await;
    pair_qr(&mut pc, &mut above).await;
    let above_id = above.node.device_id();
    above.node.set_device_toggle(pc.node.device_id(), "remote_input", true).unwrap();
    for edge in [PointerEdge::Bottom, PointerEdge::Top] {
        pc.node.pointer_enter(above_id, edge, 0.25).await.unwrap();
    }
    assert_eq!(
        *above.platform.mirror_asks.lock().unwrap(),
        ["pointer in Bottom 0.25", "pointer in Top 0.25"]
    );
}

/// While the phone takes the code for administrator prompts, a PC's mouse on it does nothing
/// but let go. Clicks made meanwhile are gone, and it goes on as soon as the box is closed.
#[tokio::test(flavor = "multi_thread")]
async fn a_mouse_on_the_phone_goes_on_after_the_administrator_code() {
    use nectarlink_core::{
        INPUT_SECURE_DESKTOP, MIRROR_POINTER, MIRROR_POINTER_MOTION, MIRROR_VIEW, PointerEdge, PointerMove,
        SdEnrollStart,
    };
    use nectarlink_protocol::{Envelope, messages::types};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_VIEW]).await;
    let caps = [MIRROR_POINTER, MIRROR_POINTER_MOTION, INPUT_SECURE_DESKTOP];
    let mut phone = device_with("Pixel", DeviceKind::Phone, &caps).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let go = |dx, buttons, wheel| PointerMove { dx, dy: 0, buttons, wheel };
    let done = || std::mem::take(&mut *phone.platform.mirror_asks.lock().unwrap());

    pc.node.pointer_enter(phone_id, PointerEdge::Left, 0.25).await.unwrap();
    pc.node.pointer_move(phone_id, go(0, 1, 0)).await.unwrap();
    pc.node.pointer_where(phone_id).await.unwrap();
    assert_eq!(done(), ["pointer in Left 0.25", "pointer 0,0 b1 w0"]);

    let start = SdEnrollStart { session: [1; 16], host_key: *pc_id.as_bytes() };
    let start = Envelope::new(types::SD_ENROLL_START, &start).unwrap();
    pc.node.relay_secure_desktop(phone_id, start).await.unwrap();
    wait_for(&mut phone, "the PC's ask", |e| match e {
        NodeEvent::SecureDesktopEnrollAsk { device, .. } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    phone.node.open_secure_desktop_code(pc_id).await.unwrap();
    let done = || std::mem::take(&mut *phone.platform.mirror_asks.lock().unwrap());
    for moved in [go(0, 0, 0), go(40, 0, 0), go(0, 1, 0), go(0, 0, 0), go(0, 0, 1)] {
        pc.node.pointer_move(phone_id, moved).await.unwrap();
    }
    pc.node.pointer_where(phone_id).await.unwrap();
    assert_eq!(done(), ["pointer 0,0 b0 w0"], "the button that was down is up, and nothing else");

    phone.node.cancel_secure_desktop_enroll(pc_id).await.unwrap();
    pc.node.pointer_move(phone_id, go(7, 0, 0)).await.unwrap();
    pc.node.pointer_where(phone_id).await.unwrap();
    assert_eq!(done(), ["pointer 7,0 b0 w0"]);
}

/// With a mouse here already another PC's is refused, and says why, rather than
/// take over from the first without a word. Once the first is gone, on its own
/// or with its connection, the next one gets in.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_pcs_mouse_is_refused_while_the_first_is_here() {
    use nectarlink_core::{MIRROR_POINTER, MIRROR_VIEW, PointerEdge, PointerMove};
    let mut shared = device_with("Shared", DeviceKind::Desktop, &[MIRROR_VIEW, MIRROR_POINTER]).await;
    let mut first = device_with("First", DeviceKind::Desktop, &[MIRROR_VIEW]).await;
    let mut second = device_with("Second", DeviceKind::Desktop, &[MIRROR_VIEW]).await;
    pair_qr(&mut first, &mut shared).await;
    pair_qr(&mut second, &mut shared).await;
    let id = shared.node.device_id();
    for pc in [&first, &second] {
        shared.node.set_device_toggle(pc.node.device_id(), "remote_input", true).unwrap();
    }
    first.node.pointer_enter(id, PointerEdge::Left, 0.25).await.unwrap();
    for _ in 0..2 {
        let refused = second.node.pointer_enter(id, PointerEdge::Right, 0.5).await;
        assert!(matches!(refused, Err(Error::PointerBusy)), "{refused:?}");
    }
    // A leave of one that isn't in changes nothing, and the first goes on.
    second.node.pointer_leave(id).await.unwrap();
    assert!(matches!(second.node.pointer_enter(id, PointerEdge::Right, 0.5).await, Err(Error::PointerBusy)));
    first.node.pointer_move(id, PointerMove { dx: 7, dy: 3, buttons: 0, wheel: 0 }).await.unwrap();
    first.node.pointer_where(id).await.unwrap();
    first.node.pointer_enter(id, PointerEdge::Left, 0.75).await.unwrap();

    first.node.pointer_leave(id).await.unwrap();
    first.node.pointer_where(id).await.ok();
    second.node.pointer_enter(id, PointerEdge::Right, 0.5).await.unwrap();
    assert!(matches!(first.node.pointer_enter(id, PointerEdge::Left, 0.5).await, Err(Error::PointerBusy)));

    // One that couldn't come in for another reason doesn't keep the others out.
    second.node.pointer_leave(id).await.unwrap();
    second.node.pointer_where(id).await.ok();
    *shared.platform.pointer_enter_error.lock().unwrap() = Some(nectarlink_core::POINTER_BUSY.into());
    assert!(matches!(first.node.pointer_enter(id, PointerEdge::Left, 0.5).await, Err(Error::PointerBusy)));
    *shared.platform.pointer_enter_error.lock().unwrap() = None;
    second.node.pointer_enter(id, PointerEdge::Right, 0.5).await.unwrap();

    // Its connection went without a word.
    second.node.shutdown().await;
    let deadline = tokio::time::Instant::now() + WAIT;
    while let Err(e) = first.node.pointer_enter(id, PointerEdge::Left, 0.5).await {
        assert!(matches!(e, Error::PointerBusy), "{e:?}");
        assert!(tokio::time::Instant::now() < deadline, "the first gets in once the second is gone");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// Keys by position (#1450) reach a PC that offers it, and one from before it
/// isn't sent any: typing there goes as text.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_goes_by_its_position_only_to_a_pc_that_offers_it() {
    use nectarlink_core::{INPUT_INJECT, INPUT_POSITIONS, KeyMod, RemoteInput};
    let press = RemoteInput::Press { at: 0x1E, mods: vec![KeyMod::Shift], altgr: false, caps: true };
    for offers in [false, true] {
        let mut pc = device_with("Laptop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
        let caps: &[&str] = if offers { &[INPUT_INJECT, INPUT_POSITIONS] } else { &[INPUT_INJECT] };
        let mut other = device_with("Desktop", DeviceKind::Desktop, caps).await;
        pair_qr(&mut pc, &mut other).await;
        let other_id = other.node.device_id();
        other.node.set_device_toggle(pc.node.device_id(), "remote_input", true).unwrap();
        assert_eq!(pc.node.peer_offers(other_id, INPUT_POSITIONS), offers);
        let sent = with_timeout("press", pc.node.remote_input(other_id, press.clone())).await;
        if offers {
            sent.unwrap();
            assert_eq!(*other.platform.remote_inputs.lock().unwrap(), std::slice::from_ref(&press));
        } else {
            assert!(matches!(sent, Err(Error::Unsupported)));
            assert!(other.platform.remote_inputs.lock().unwrap().is_empty());
        }
    }
}

/// What was pressed too long ago is answered but not typed, and the next key is. Without its
/// time, as from a phone's remote, it's typed however long it took.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_that_comes_too_late_isnt_typed_and_the_next_one_is() {
    use nectarlink_core::{INPUT_INJECT, RemoteInput, TYPED_TOO_LATE};
    let mut pc = device_with("Laptop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut other = device_with("Desktop", DeviceKind::Desktop, &[INPUT_INJECT]).await;
    pair_qr(&mut pc, &mut other).await;
    let other_id = other.node.device_id();
    other.node.set_device_toggle(pc.node.device_id(), "remote_input", true).unwrap();
    let text = |text: &str| RemoteInput::Text { text: text.into() };
    let started = std::time::Instant::now();
    with_timeout("in time", pc.node.remote_typed(other_id, text("a"), std::time::Instant::now()))
        .await
        .unwrap();
    // Pressed as the first was, and held up on the way since.
    tokio::time::sleep(TYPED_TOO_LATE + Duration::from_millis(300)).await;
    with_timeout("too late", pc.node.remote_typed(other_id, text("b"), started)).await.unwrap();
    with_timeout("in time again", pc.node.remote_typed(other_id, text("c"), std::time::Instant::now()))
        .await
        .unwrap();
    with_timeout("no time", pc.node.remote_input(other_id, text("d"))).await.unwrap();
    assert_eq!(*other.platform.remote_inputs.lock().unwrap(), [text("a"), text("c"), text("d")]);
}

/// What a phone holds (`input.hold`) reaches a PC that offers it, whole, numbered
/// and in order, and the keys that came with it go nowhere else.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_phone_holds_goes_only_to_a_pc_that_offers_it() {
    use nectarlink_core::{INPUT_HOLD, INPUT_INJECT, MouseButton, RemoteInput};
    let keys = |names: &[&str]| names.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>();
    let insert = RemoteInput::Key { key: "insert".into(), mods: vec![] };
    let letter = RemoteInput::Key { key: "j".into(), mods: vec![] };
    for offers in [false, true] {
        let caps: &[&str] = if offers { &[INPUT_INJECT, INPUT_HOLD] } else { &[INPUT_INJECT] };
        let mut pc = device_with("Desktop", DeviceKind::Desktop, caps).await;
        let mut phone = device("Pixel", DeviceKind::Phone).await;
        pair_qr(&mut pc, &mut phone).await;
        let pc_id = pc.node.device_id();
        pc.node.set_device_toggle(phone.node.device_id(), "remote_input", true).unwrap();
        // What the phone's screens go by.
        let state = phone.node.capabilities(pc_id).ok().and_then(|m| m.state("input.hold"));
        assert_eq!(state == Some(FeatureState::Available), offers, "{state:?}");
        let held = || pc.platform.remote_holds.lock().unwrap().clone();
        if !offers {
            assert!(matches!(
                phone.node.remote_hold(pc_id, keys(&["w"]), vec![]).await,
                Err(Error::Unsupported)
            ));
            assert!(matches!(phone.node.remote_input(pc_id, insert.clone()).await, Err(Error::Unsupported)));
            assert!(matches!(phone.node.remote_input(pc_id, letter.clone()).await, Err(Error::Unsupported)));
            // Neither left the phone: an older PC calls such a message broken.
            let sent = phone.node.link_traffic(&pc_id);
            assert!(!sent.iter().any(|kind| kind.kind == "remote.input"), "{sent:?}");
            // What it took before, it still takes.
            let enter = RemoteInput::Key { key: "enter".into(), mods: vec![] };
            with_timeout("enter", phone.node.remote_input(pc_id, enter)).await.unwrap();
            assert!(held().is_empty());
            continue;
        }
        // A name this PC doesn't know is left out, the rest counts.
        phone.node.remote_hold(pc_id, keys(&["shift", "hyper", "w"]), vec![MouseButton::Left]).await.unwrap();
        phone.node.remote_hold(pc_id, vec![], vec![]).await.unwrap();
        eventually("both holds", || held().len() == 2).await;
        let holds = held();
        assert_eq!(holds[0].keys, ["shift", "w"]);
        assert_eq!(holds[0].buttons, [MouseButton::Left]);
        assert!(holds[1].keys.is_empty() && holds[1].buttons.is_empty());
        assert_eq!((holds[0].n, holds[1].n), (1, 2));
        assert_eq!(holds[0].session, holds[1].session);
        // More than eight never leaves the phone.
        assert!(phone.node.remote_hold(pc_id, vec!["w".to_owned(); 9], vec![]).await.is_err());
        // The keys that came with it.
        with_timeout("insert", phone.node.remote_input(pc_id, insert.clone())).await.unwrap();
        with_timeout("a letter", phone.node.remote_input(pc_id, letter.clone())).await.unwrap();
        assert_eq!(*pc.platform.remote_inputs.lock().unwrap(), [insert.clone(), letter.clone()]);
        assert_eq!(held().len(), 2, "nothing else was held");
    }
}

/// With remote input off, nothing is held, and the phone hears so from the
/// answer to an earlier call.
#[tokio::test(flavor = "multi_thread")]
async fn a_hold_is_refused_while_remote_input_is_off() {
    use nectarlink_core::{INPUT_HOLD, INPUT_INJECT};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[INPUT_INJECT, INPUT_HOLD]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let mut refused = false;
    for _ in 0..100 {
        match phone.node.remote_hold(pc_id, vec!["w".to_owned()], vec![]).await {
            Ok(()) => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
            Err(Error::Denied) => {
                refused = true;
                break;
            }
            Err(other) => panic!("{other}"),
        }
    }
    assert!(refused, "the phone never heard of it");
    assert!(pc.platform.remote_holds.lock().unwrap().is_empty());
}
