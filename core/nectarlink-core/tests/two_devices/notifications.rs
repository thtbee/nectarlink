// SPDX-License-Identifier: MPL-2.0

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn notifications_mirror_to_the_pc_and_actions_reach_the_phone() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;

    // The listener connects: everything showing goes over as a snapshot,
    // with each app's icon once.
    phone
        .node
        .notifications_reset(vec![note("a", "com.chat", "Sam", true), note("b", "com.chat", "Alex", true)])
        .await;
    let items = wait_for(&mut pc, "snapshot", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id => Some(items.clone()),
        _ => None,
    })
    .await;
    assert_eq!(items.len(), 2);
    assert_eq!(items.iter().filter(|n| n.icon.is_some()).count(), 1, "one icon per app and session");

    // A new one: the PC already has this app's icon.
    phone.node.notification_posted(note("c", "com.chat", "Kim", true)).await;
    let posted = wait_for(&mut pc, "posted", |e| match e {
        NodeEvent::NotificationPosted { device, notification } if *device == phone_id => {
            Some(notification.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(posted.key, "c");
    assert_eq!(posted.title.as_deref(), Some("Kim"));
    assert_eq!(posted.icon, None);

    phone.node.notification_removed("a".into()).await;
    let removed = wait_for(&mut pc, "removed", |e| match e {
        NodeEvent::NotificationRemoved { device, key } if *device == phone_id => Some(key.clone()),
        _ => None,
    })
    .await;
    assert_eq!(removed, "a");

    // The PC dismisses one and replies to another.
    with_timeout("dismiss", pc.node.dismiss_notification(phone_id, "b".into())).await.expect("dismissed");
    with_timeout(
        "reply",
        pc.node.run_notification_action(phone_id, "c".into(), "0".into(), Some("Yes!".into())),
    )
    .await
    .expect("replied");
    assert_eq!(*phone.platform.dismissed.lock().unwrap(), vec!["b".to_owned()]);
    assert_eq!(*phone.platform.actions.lock().unwrap(), vec![("c".into(), "0".into(), Some("Yes!".into()))]);

    let gone =
        with_timeout("gone", pc.node.run_notification_action(phone_id, "gone".into(), "1".into(), None))
            .await;
    assert!(matches!(gone, Err(Error::NotFound)), "{gone:?}");
}

/// A PC acts on the notifications the phone sent it, not on others in the
/// phone's shade.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_acts_only_on_notifications_it_was_sent() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;
    pc.node.set_hidden_notification_apps(["com.hidden".to_owned()].into()).await;
    phone
        .node
        .notifications_reset(vec![note("a", "com.chat", "Sam", true), note("h", "com.hidden", "Al", true)])
        .await;
    wait_for(&mut pc, "the list without the hidden app", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 1 => {
            Some(())
        }
        _ => None,
    })
    .await;

    for key in ["never-sent", "h"] {
        let action = pc.node.run_notification_action(phone_id, key.into(), "0".into(), None);
        let action = with_timeout("action", action).await;
        assert!(matches!(action, Err(Error::NotFound)), "{key}: {action:?}");
        with_timeout("dismiss", pc.node.dismiss_notification(phone_id, key.into())).await.expect("taken");
    }
    assert!(phone.platform.actions.lock().unwrap().is_empty(), "never reached the phone's shade");
    assert!(phone.platform.dismissed.lock().unwrap().is_empty());
}

/// A progress notification posted again and again with the same picture: the
/// phone sends the picture once, and the PC still shows it with every update.
#[tokio::test(flavor = "multi_thread")]
async fn updates_with_the_same_picture_keep_it_on_the_pc() {
    // A 256 x 256 JPEG as far as the size check reads it.
    fn jpeg(fill: u8) -> Vec<u8> {
        let mut bytes =
            vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 8, 0x01, 0x00, 0x01, 0x00, 1, 1, 0x11, 0, 0xFF, 0xD9];
        bytes.resize(20_000, fill);
        bytes
    }
    async fn next_post(pc: &mut TestDevice, phone: nectarlink_core::DeviceId, text: &str) -> Notification {
        wait_for(pc, text, |e| match e {
            NodeEvent::NotificationPosted { device, notification }
                if *device == phone && notification.text.as_deref() == Some(text) =>
            {
                Some(notification.clone())
            }
            _ => None,
        })
        .await
    }

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    grant_notification_access(&phone).await;
    eventually("the phone knows the PC keeps pictures", || {
        phone.node.peer_offers(pc_id, nectarlink_core::NOTIFY_SAME_PICTURES)
    })
    .await;

    let mut upload = note("up", "com.cloud", "Uploading", false);
    upload.silent = true;
    upload.image = Some(jpeg(1));
    for text in ["10%", "50%", "90%"] {
        upload.text = Some(text.into());
        phone.node.notification_posted(upload.clone()).await;
        let posted = next_post(&mut pc, phone_id, text).await;
        assert!(posted.image == upload.image, "{text}: the PC still has the picture");
    }

    // A new picture comes in full.
    upload.image = Some(jpeg(2));
    upload.text = Some("Done".into());
    phone.node.notification_posted(upload.clone()).await;
    assert!(next_post(&mut pc, phone_id, "Done").await.image == upload.image);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn clearing_a_long_list_at_once_dismisses_every_notification_on_the_phone() {
    // #1209: Clear all sent one request per notification, all at once, and
    // the phone turned most of them away as too many at once.
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;
    // Slow enough that requests sent together would all be running together.
    phone.platform.dismiss_ms.store(20, std::sync::atomic::Ordering::SeqCst);
    let showing = (0..100).map(|i| note(&format!("n{i}"), "com.chat", "Sam", false)).collect();
    phone.node.notifications_reset(showing).await;

    let mut all = tokio::task::JoinSet::new();
    for i in 0..100 {
        let node = pc.node.clone();
        all.spawn(async move { node.dismiss_notification(phone_id, format!("n{i}")).await });
    }
    with_timeout("clear all", async {
        while let Some(done) = all.join_next().await {
            done.expect("task").expect("every dismissal is taken");
        }
    })
    .await;
    let mut dismissed = phone.platform.dismissed.lock().unwrap().clone();
    dismissed.sort();
    let mut wanted: Vec<String> = (0..100).map(|i| format!("n{i}")).collect();
    wanted.sort();
    assert_eq!(dismissed, wanted);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_pc_gets_no_notifications_and_catches_up_afterwards() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;
    phone.node.notifications_reset(vec![note("a", "com.chat", "Sam", false)]).await;
    wait_for(&mut pc, "first snapshot", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 1 => {
            Some(())
        }
        _ => None,
    })
    .await;

    pc.node.hold_notifications(true).await;
    // A round trip after the hold, so the phone has it before posting.
    with_timeout("ping", pc.node.run_notification_action(phone_id, "a".into(), "1".into(), None)).await.ok();
    phone.node.notification_posted(note("b", "com.chat", "Alex", false)).await;
    phone
        .node
        .notifications_reset(vec![note("a", "com.chat", "Sam", false), note("b", "com.chat", "Alex", false)])
        .await;

    pc.node.hold_notifications(false).await;
    // Lists from before the hold may still be waiting here (they repeat), so wait for
    // the one with both. Nothing posted while held got through ahead of it.
    wait_for(&mut pc, "catch-up", |e| match e {
        NodeEvent::NotificationPosted { device, .. } if *device == phone_id => {
            panic!("a notification came through while held")
        }
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 2 => {
            Some(())
        }
        _ => None,
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_clears_a_notification_the_pc_forwarded() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    // The phone shows the PC's notifications.
    phone.node.update_power(PowerLevel::Basic, vec!["notify.show".into()]).await;
    eventually("phone shows notifications", || pc.node.peer_offers(phone_id, "notify.show")).await;
    // The PC forwards its own notification; it offers no notification actions.
    pc.node.notification_posted(note("pc:win:1:1", "pc.windows", "Rule ran", false)).await;
    wait_for(&mut phone, "the PC's notification", |e| match e {
        NodeEvent::NotificationPosted { device, notification } if *device == pc_id => {
            (notification.key == "pc:win:1:1").then_some(())
        }
        NodeEvent::NotificationsReset { device, items } if *device == pc_id => {
            items.iter().any(|n| n.key == "pc:win:1:1").then_some(())
        }
        _ => None,
    })
    .await;
    // Cleared on the phone: the PC hears of it, so it can take it out of its list.
    with_timeout("dismiss", phone.node.dismiss_notification(pc_id, "pc:win:1:1".into()))
        .await
        .expect("a dismiss needs no notify.reply");
    assert_eq!(*pc.platform.dismissed.lock().unwrap(), vec!["pc:win:1:1".to_owned()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn apps_hidden_on_the_pc_keep_their_notifications_on_the_phone() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;
    phone
        .node
        .notifications_reset(vec![note("a", "com.chat", "Sam", false), note("b", "com.secret", "Pin", false)])
        .await;
    wait_for(&mut pc, "both", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 2 => {
            Some(())
        }
        _ => None,
    })
    .await;

    // Hidden on the PC: the phone sends that app's notifications no more, and
    // the PC's list loses the one it had.
    pc.node.set_hidden_notification_apps(vec!["com.secret".into()]).await;
    wait_for(&mut pc, "without the hidden app", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 1 => {
            assert_eq!(items[0].app, "com.chat");
            Some(())
        }
        _ => None,
    })
    .await;
    phone.node.notification_posted(note("c", "com.secret", "Code", false)).await;
    phone.node.notification_removed("b".into()).await;
    phone.node.notification_posted(note("d", "com.chat", "Alex", false)).await;
    wait_for(&mut pc, "the shown app's post", |e| match e {
        NodeEvent::NotificationPosted { device, notification } if *device == phone_id => {
            assert_ne!(notification.app, "com.secret", "a hidden app's notification left the phone");
            (notification.key == "d").then_some(())
        }
        // A key names its app: a hidden app's removal stays on the phone too.
        NodeEvent::NotificationRemoved { device, key } if *device == phone_id => {
            assert_ne!(key, "b", "a hidden app's removal left the phone");
            None
        }
        _ => None,
    })
    .await;

    // Kept by the phone across a restart: nothing of the hidden app goes over
    // when it reconnects and sends what it shows.
    phone.node.shutdown().await;
    let TestDevice { node: old_node, dir, .. } = phone;
    drop(old_node);
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    grant_notification_access(&phone).await;
    wait_online_after_start(&mut phone, pc.node.device_id()).await;
    phone
        .node
        .notifications_reset(vec![
            note("e", "com.secret", "Code", false),
            note("f", "com.chat", "Kim", false),
        ])
        .await;
    wait_for(&mut pc, "after the restart", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id => {
            assert!(
                items.iter().all(|n| n.app != "com.secret"),
                "a hidden app's notification left the phone"
            );
            items.iter().any(|n| n.key == "f").then_some(())
        }
        NodeEvent::NotificationPosted { device, notification } if *device == phone_id => {
            assert_ne!(notification.app, "com.secret", "a hidden app's notification left the phone");
            None
        }
        _ => None,
    })
    .await;

    // Shown again: its notifications come back.
    pc.node.set_hidden_notification_apps(Vec::new()).await;
    wait_for(&mut pc, "the app shown again", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id => {
            items.iter().any(|n| n.key == "e").then_some(())
        }
        _ => None,
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notification_toggles_are_honored_on_both_devices() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    grant_notification_access(&phone).await;
    phone.node.notifications_reset(vec![note("a", "com.chat", "Sam", false)]).await;
    // Snapshots are idempotent and may repeat (one on connect, one when
    // the phone's list is reset), so wait for the one with the expected size.
    let snapshot = |expected: usize| {
        move |e: &NodeEvent| match e {
            NodeEvent::NotificationsReset { device, items }
                if *device == phone_id && items.len() == expected =>
            {
                Some(())
            }
            _ => None,
        }
    };
    wait_for(&mut pc, "first snapshot", snapshot(1)).await;

    // The phone stops sharing with this PC: the PC is cleared, and actions
    // from it are refused.
    phone.node.set_device_toggle(pc_id, "notifications", false).unwrap();
    wait_for(&mut pc, "cleared by the phone", snapshot(0)).await;
    let denied = with_timeout("denied", pc.node.dismiss_notification(phone_id, "a".into())).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");
    phone.node.set_device_toggle(pc_id, "notifications", true).unwrap();
    wait_for(&mut pc, "shared again", snapshot(1)).await;

    // The PC hides this phone's notifications, then shows them again: it
    // asks the phone for what's showing.
    pc.node.set_device_toggle(phone_id, "notifications", false).unwrap();
    wait_for(&mut pc, "hidden on the PC", snapshot(0)).await;
    pc.node.set_device_toggle(phone_id, "notifications", true).unwrap();
    wait_for(&mut pc, "synced again", snapshot(1)).await;
}

/// A server without a screen (#731) gets no phone's notifications: a phone
/// sends them only to its PC, and what a phone too old to know a server (it
/// takes one for a PC) sends anyway is dropped there, chats never stored.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_gets_and_keeps_no_phone_notifications() {
    use nectarlink_core::{NotificationChatMessage, NotificationConversation};
    use nectarlink_protocol::{
        Envelope,
        messages::{NotifyKey, NotifySnapshot, types},
    };

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut server = device("Server", DeviceKind::Server).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    pair_qr(&mut server, &mut phone).await;
    let (server_id, phone_id) = (server.node.device_id(), phone.node.device_id());
    grant_notification_access(&phone).await;

    let mut chat = note("sig|sam", "org.thoughtcrime.securesms", "Sam Rivera", false);
    chat.conversation = Some(NotificationConversation {
        v: 1,
        id: None,
        unnamed: false,
        title: "Sam Rivera".into(),
        group: false,
        avatar: None,
        messages: vec![NotificationChatMessage {
            sender: Some("Sam Rivera".into()),
            text: "Dinner at 7?".into(),
            time: 1_760_000_000_000,
            self_sent: false,
            avatar: None,
        }],
    });

    // The PC gets the chat; the server, nothing.
    phone.node.notifications_reset(vec![note("a", "com.chat", "Alex", false)]).await;
    phone.node.notification_posted(chat.clone()).await;
    wait_for(&mut pc, "posted on the PC", |e| match e {
        NodeEvent::NotificationPosted { device, notification } if *device == phone_id => {
            (notification.key == "sig|sam").then_some(())
        }
        _ => None,
    })
    .await;

    // What an older phone sends a server it takes for a PC.
    let sent = [
        Envelope::new(types::NOTIFY_SNAPSHOT, &NotifySnapshot { items: vec![chat.clone()] }).unwrap(),
        Envelope::new(types::NOTIFY_POSTED, &chat).unwrap(),
        Envelope::new(types::NOTIFY_POSTED_SAME_PICTURES, &chat).unwrap(),
        Envelope::new(types::NOTIFY_REMOVED, &NotifyKey { key: "sig|sam".into() }).unwrap(),
    ];
    for env in sent {
        with_timeout("raw send", phone.node.send_raw(&server_id, env)).await.expect("sent");
    }
    // A round trip after them on the same session: the server has read them.
    with_timeout("ring", phone.node.ring(server_id, true)).await.expect("ring succeeds");

    while let Ok(event) = server.events.try_recv() {
        assert!(
            !matches!(
                event,
                NodeEvent::NotificationsReset { .. }
                    | NodeEvent::NotificationPosted { .. }
                    | NodeEvent::NotificationRemoved { .. }
                    | NodeEvent::SmsChanged { .. }
            ),
            "the server took a notification: {event:?}"
        );
    }
    assert!(server.node.chat_threads(phone_id).is_empty(), "no chat kept on the server");
    assert_eq!(server.node.data_retention_counts().chat_messages, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn live_notifications_and_task_notify_flow_end_to_end() {
    use nectarlink_core::{LivePoint, LiveSegment, NotificationLive, TaskNotify};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;

    // Post a regular notification and an older live notification: snapshot puts live first.
    let mut regular = note("n-regular", "com.chat", "Sam", false);
    regular.when = 2_000_000_000_000;
    let mut live_note = note("n-live", "com.rides", "Driver arriving", false);
    live_note.when = 1_500_000_000_000;
    live_note.live = Some(NotificationLive {
        v: 1,
        progress: Some(40),
        max: Some(100),
        indeterminate: false,
        chip: Some("4 min".into()),
        segments: vec![
            LiveSegment { length: 50, color: Some(0xFF4C_AF50) },
            LiveSegment { length: 50, color: None },
        ],
        points: vec![LivePoint { position: 50, color: Some(0xFFFF_C107) }],
        chronometer: false,
        countdown: false,
    });
    phone.node.notifications_reset(vec![regular, live_note.clone()]).await;

    let items = wait_for(&mut pc, "snapshot with live first", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 2 => {
            Some(items.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(items[0].key, "n-live");
    assert_eq!(items[0].live.as_ref().and_then(|l| l.chip.as_deref()), Some("4 min"));
    assert_eq!(items[1].key, "n-regular");

    // Updating the live notification in place delivers the updated progress and chip.
    live_note.live.as_mut().unwrap().progress = Some(85);
    live_note.live.as_mut().unwrap().chip = Some("1 min".into());
    phone.node.notification_posted(live_note).await;
    let updated = wait_for(&mut pc, "live update posted", |e| match e {
        NodeEvent::NotificationPosted { device, notification }
            if *device == phone_id && notification.key == "n-live" =>
        {
            Some(notification.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(updated.live.as_ref().and_then(|l| l.progress), Some(85));
    assert_eq!(updated.live.as_ref().and_then(|l| l.chip.as_deref()), Some("1 min"));

    // PC sends an active task notification and then a completion task notification to the phone.
    let running = TaskNotify {
        id: "task-build-1".into(),
        title: "cargo build --release".into(),
        active: true,
        elapsed_ms: 1_500,
        exit_code: None,
    };
    with_timeout("task_notify running", pc.node.task_notify(Some(phone_id), running.clone()))
        .await
        .expect("task_notify running succeeds");

    let done = TaskNotify {
        id: "task-build-1".into(),
        title: "cargo build --release".into(),
        active: false,
        elapsed_ms: 42_000,
        exit_code: Some(0),
    };
    with_timeout("task_notify done", pc.node.task_notify(None, done.clone()))
        .await
        .expect("task_notify done succeeds");

    // A new session or a refresh re-sends the running task with its elapsed time moved on, so
    // the phone may see it more than once before the completion.
    let recorded = phone.platform.tasks.lock().unwrap().clone();
    let (last, updates) = recorded.split_last().expect("task updates recorded");
    assert_eq!(last, &done);
    assert_eq!(updates.first(), Some(&running));
    for update in updates {
        assert_eq!(update.id, running.id);
        assert!(update.active && update.exit_code.is_none());
        assert!(update.elapsed_ms >= running.elapsed_ms);
    }

    // With the PC's notifications off on the phone, a task's end only takes
    // down what was shown: no "finished" notification.
    phone.node.set_device_toggle(pc.node.device_id(), "notifications", false).unwrap();
    let failed = TaskNotify { id: "task-build-2".into(), exit_code: Some(1), ..done.clone() };
    with_timeout("task_notify done while off", pc.node.task_notify(Some(phone_id), failed.clone()))
        .await
        .expect("a task's end still goes through");
    let last = phone.platform.tasks.lock().unwrap().last().cloned().expect("recorded");
    assert_eq!(last, TaskNotify { exit_code: None, ..failed });
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phones_notifications_show_on_a_paired_tablet_that_shows_them() {
    let mut tablet = device_with("Tab", DeviceKind::Tablet, &[nectarlink_core::NOTIFY_SHOW]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut tablet, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;

    phone.node.notifications_reset(vec![note("a", "com.chat", "Sam", true)]).await;
    let items = wait_for(&mut tablet, "snapshot", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id => Some(items.clone()),
        _ => None,
    })
    .await;
    assert_eq!(items.len(), 1);

    phone.node.notification_posted(note("b", "com.chat", "Kim", true)).await;
    let posted = wait_for(&mut tablet, "posted", |e| match e {
        NodeEvent::NotificationPosted { device, notification } if *device == phone_id => {
            Some(notification.key.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(posted, "b");

    // Dismissed on the tablet: gone on the phone too.
    with_timeout("dismiss", tablet.node.dismiss_notification(phone_id, "b".into())).await.unwrap();

    tablet.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_keeps_its_notifications_from_a_phone_that_doesnt_show_them() {
    let mut other = device("Other phone", DeviceKind::Phone).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut other, &mut phone).await;
    grant_notification_access(&phone).await;
    phone.node.notification_posted(note("a", "com.chat", "Sam", true)).await;
    let got = tokio::time::timeout(Duration::from_millis(800), async {
        loop {
            match other.events.recv().await {
                Ok(NodeEvent::NotificationPosted { .. } | NodeEvent::NotificationsReset { .. }) => {
                    return true;
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => return false,
            }
        }
    })
    .await;
    assert!(!matches!(got, Ok(true)), "notifications went to a phone that doesn't show them");
    other.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notification_history_keeps_the_newest_thousand() {
    let phone = device("phone", DeviceKind::Phone).await;
    for i in 0..1005i64 {
        phone
            .node
            .notification_posted(Notification {
                key: format!("app|{i:04}"),
                app: "org.example.chat".into(),
                app_name: "Chat".into(),
                title: Some(format!("Message {i}")),
                text: None,
                sub: None,
                when: 1_760_000_000_000 + i * 1000,
                silent: false,
                ongoing: false,
                sounded: false,
                actions: Vec::new(),
                icon: None,
                image: None,
                live: None,
                conversation: None,
            })
            .await;
    }
    let history = phone.node.notification_history(None, 5000);
    assert_eq!(history.len(), 1000);
    assert!(history.iter().all(|n| n.key.as_str() >= "app|0005"), "the oldest five are gone");
    phone.node.shutdown().await;
}

/// `pc_active` quiets the phone's own notification sounds because the PC
/// shows them: where either side has notifications off, it doesn't (#384).
#[tokio::test]
async fn pc_active_needs_notifications_on_both_sides() {
    use nectarlink_core::{PhoneToggleValue, TOGGLES_READ, toggle_ids};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[TOGGLES_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let node = pc.node.clone();
    let send = || node.set_phone_toggle(phone_id, toggle_ids::PC_ACTIVE.into(), PhoneToggleValue::Bool(true));

    with_timeout("pc active", send()).await.unwrap();
    pc.node.set_device_toggle(phone_id, "notifications", false).unwrap();
    with_timeout("pc active, its notifications off", send()).await.unwrap();
    pc.node.set_device_toggle(phone_id, "notifications", true).unwrap();
    phone.node.set_device_toggle(pc_id, "notifications", false).unwrap();
    with_timeout("pc active, the phone's notifications off", send()).await.unwrap();

    let recorded = phone.platform.phone_toggles.lock().unwrap().clone();
    let pc_active = toggle_ids::PC_ACTIVE.to_owned();
    assert_eq!(
        recorded,
        vec![
            (pc_active.clone(), PhoneToggleValue::Bool(true)),
            (pc_active.clone(), PhoneToggleValue::Bool(false)),
            (pc_active, PhoneToggleValue::Bool(false)),
        ]
    );
}

/// An app with one notification for its latest message: a reply written for the chat
/// it showed on the PC doesn't go to the one it shows on the phone by now.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_for_another_chat_than_the_notification_shows_is_refused() {
    use nectarlink_core::{NotificationChatMessage, NotificationConversation};
    use nectarlink_protocol::{
        Envelope,
        messages::{NotifyAction, NotifyActionChat, types},
    };

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;
    let chat = |title: &str, id: &str| {
        let mut n = note("k", "com.chat", title, false);
        n.conversation = Some(NotificationConversation {
            v: 1,
            id: Some(id.into()),
            unnamed: false,
            title: title.into(),
            group: false,
            avatar: None,
            messages: vec![NotificationChatMessage {
                sender: Some(title.into()),
                text: format!("from {id}"),
                time: 1_760_000_000_000,
                self_sent: false,
                avatar: None,
            }],
        });
        n
    };
    phone.node.notification_posted(chat("Alex", "0|b")).await;
    wait_for(&mut pc, "posted", |e| match e {
        NodeEvent::NotificationPosted { device, notification } if *device == phone_id => {
            assert_eq!(notification.conversation.as_ref().unwrap().id.as_deref(), Some("0|b"));
            Some(())
        }
        _ => None,
    })
    .await;

    let ask = |id: &str, action: &str, reply: Option<&str>, label: Option<&str>| {
        let body = NotifyAction {
            key: "k".into(),
            action: action.into(),
            reply: reply.map(str::to_owned),
            chat: Some(NotifyActionChat { id: Some(id.into()), title: "Alex".into(), group: false }),
            label: label.map(str::to_owned),
        };
        Envelope::new(types::NOTIFY_ACTION, &body).unwrap()
    };
    let asked = [
        // Written while the PC still showed the other Alex.
        ask("0|a", "0", Some("Hi"), None),
        // The button in that place does something else now.
        ask("0|b", "1", None, Some("Archive")),
        ask("0|b", "0", Some("Hi"), None),
    ];
    for env in asked {
        with_timeout("raw send", pc.node.send_raw(&phone_id, env)).await.expect("sent");
    }
    // The PC's own way there: it says which chat it showed.
    let reply = pc.node.run_notification_action(phone_id, "k".into(), "0".into(), Some("Hello".into()));
    with_timeout("reply", reply).await.expect("the right chat");
    let ran = phone.platform.actions.lock().unwrap().clone();
    assert_eq!(
        ran,
        vec![("k".into(), "0".into(), Some("Hi".into())), ("k".into(), "0".into(), Some("Hello".into()))]
    );
}
