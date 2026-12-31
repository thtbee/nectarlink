// SPDX-License-Identifier: MPL-2.0

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn timeline_records_files_clips_links_photos_recordings_and_sessions_without_duplicating_clips() {
    use nectarlink_core::{
        MIRROR_CAPTURE, MIRROR_VIEW, MirrorConfig, PHOTOS_READ, PHOTOS_SHOW, PacketKind, RECORDER,
        RecordingMarker, TimelineKind, TimelineQuery, WEBCAM_STREAM, WEBCAM_VIRTUAL, WebcamConfig,
    };

    let mut pc =
        device_with("Desktop", DeviceKind::Desktop, &[PHOTOS_SHOW, RECORDER, MIRROR_VIEW, WEBCAM_VIRTUAL])
            .await;
    let mut phone =
        device_with("Pixel", DeviceKind::Phone, &[PHOTOS_READ, MIRROR_CAPTURE, WEBCAM_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // 1. Outgoing & incoming file transfer.
    let file_path = phone.dir.path().join("report.pdf");
    std::fs::write(&file_path, b"quarterly report").unwrap();
    let tid = phone
        .node
        .send_files(
            pc_id,
            vec![OutgoingFile {
                name: "report.pdf".into(),
                folder: None,
                source: FileSource::Path(file_path),
            }],
        )
        .await
        .unwrap();
    let _ = wait_transfer(&mut pc, &tid, "report.pdf", saved).await;

    // 2. Text clip (stored by ref_id only, never duplicated in SQLite) + OTP clip (excluded).
    let secret_clip = "super-unique-clipboard-payload-998877";
    phone.node.send_clipboard(pc_id, secret_clip.into()).await.unwrap();
    wait_for(&mut pc, "clip received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    phone
        .node
        .send_clipboard(pc_id, "Your verification code is 482910. Do not share this OTP.".into())
        .await
        .unwrap();
    wait_for(&mut pc, "otp clip received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // 3. Web link and map handoff opened.
    phone.node.open_link(pc_id, "https://nectarlink.app/timeline".into()).await.unwrap();
    phone.node.open_link(pc_id, "geo:37.7749,-122.4194?q=San+Francisco".into()).await.unwrap();

    // 4. Photo saved from phone.
    let photo_path = phone.dir.path().join("IMG_100.jpg");
    std::fs::write(&photo_path, b"\xff\xd8\xff\xd9").unwrap();
    phone.platform.photos.lock().unwrap().insert("media:100".into(), photo_path);
    let ptid = pc.node.fetch_photo(phone_id, "media:100".into()).await.unwrap();
    let _ = wait_transfer(&mut pc, &ptid, "IMG_100.jpg", saved).await;

    // 5. Voice recording with markers.
    let rec_path = phone.dir.path().join("Voice_01.m4a");
    std::fs::write(&rec_path, b"fake-m4a-audio").unwrap();
    let rtid = phone
        .node
        .send_recording(
            pc_id,
            OutgoingFile { name: "Voice_01.m4a".into(), folder: None, source: FileSource::Path(rec_path) },
            vec![RecordingMarker { at_ms: 1000, label: Some("Intro".into()) }],
        )
        .await
        .unwrap();
    let _ = wait_transfer(&mut pc, &rtid, "Voice_01.m4a", saved).await;

    // 6. Screen mirroring session & webcam session (start/end recorded as one line with duration).
    let mstream = phone.node.mirror_open(pc_id).await.unwrap();
    let mcfg =
        MirrorConfig { codec: "h264".into(), width: 1080, height: 2400, session: 0, display: None }.to_cbor();
    let _ = tokio::task::block_in_place(|| mstream.send(PacketKind::Config, 0, mcfg));
    wait_for(&mut pc, "mirroring started", |e| match e {
        NodeEvent::Mirroring { device, on: true, .. } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    mstream.close();
    wait_for(&mut pc, "mirroring ended", |e| match e {
        NodeEvent::Mirroring { device, on: false, .. } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let wstream = phone.node.webcam_open(pc_id).await.unwrap();
    let wcfg = WebcamConfig {
        codec: "h264".into(),
        width: 1280,
        height: 720,
        camera: "back".into(),
        fps: 30,
        max_height: 1080,
        picture: None,
    }
    .to_cbor();
    let _ = tokio::task::block_in_place(|| wstream.send(PacketKind::Config, 0, wcfg));
    wait_for(&mut pc, "webcam started", |e| match e {
        NodeEvent::Webcam { device, on: true, .. } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    wstream.close();
    wait_for(&mut pc, "webcam ended", |e| match e {
        NodeEvent::Webcam { device, on: false, .. } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // Query the PC's timeline.
    let page = pc.node.timeline_page(&TimelineQuery::default()).unwrap();
    let kinds: Vec<TimelineKind> = page.entries.iter().map(|i| i.kind).collect();
    assert!(kinds.contains(&TimelineKind::File), "expected File in {kinds:?}");
    assert!(kinds.contains(&TimelineKind::Clip), "expected Clip in {kinds:?}");
    assert!(kinds.contains(&TimelineKind::Link), "expected Link in {kinds:?}");
    let geo_item = page
        .entries
        .iter()
        .find(|i| i.kind == TimelineKind::Link && i.detail == "geo:37.7749,-122.4194?q=San+Francisco")
        .expect("geo link recorded with raw URI in detail");
    assert_eq!(geo_item.title, "San Francisco on a map");
    assert!(kinds.contains(&TimelineKind::Photo), "expected Photo in {kinds:?}");
    assert!(kinds.contains(&TimelineKind::Recording), "expected Recording in {kinds:?}");
    assert!(
        kinds.iter().filter(|&&k| k == TimelineKind::Session).count() >= 2,
        "expected Mirror and Webcam sessions in {kinds:?}"
    );
    for session_item in page.entries.iter().filter(|i| i.kind == TimelineKind::Session) {
        assert!(session_item.duration_secs >= 1, "session must record duration >= 1s");
    }

    // Verify OTP was never recorded in the timeline.
    let otp_search = pc
        .node
        .timeline_page(&TimelineQuery { search: Some("482910".into()), ..TimelineQuery::default() })
        .unwrap();
    assert!(otp_search.entries.is_empty(), "OTP must never appear in timeline");

    // Verify clip content is resolved in memory for search and display, but NEVER stored in SQLite!
    let clip_search = pc
        .node
        .timeline_page(&TimelineQuery {
            search: Some("super-unique-clipboard".into()),
            ..TimelineQuery::default()
        })
        .unwrap();
    assert_eq!(clip_search.entries.len(), 1);
    assert_eq!(clip_search.entries[0].kind, TimelineKind::Clip);
    assert_eq!(clip_search.entries[0].title, secret_clip);
    let clip_ref = clip_search.entries[0].ref_id.clone().expect("clip has ref_id");

    let sqlite_bytes = std::fs::read(pc.dir.path().join("nectarlink.db")).unwrap();
    let wal_bytes = std::fs::read(pc.dir.path().join("nectarlink.db-wal")).unwrap_or_default();
    assert!(
        !sqlite_bytes.windows(secret_clip.len()).any(|w| w == secret_clip.as_bytes())
            && !wal_bytes.windows(secret_clip.len()).any(|w| w == secret_clip.as_bytes()),
        "SQLite database must never duplicate clip content"
    );

    // Deleting the clip from clipboard history also removes its timeline entry.
    pc.node.delete_clipboard_history(&clip_ref).unwrap();
    let after_del = pc
        .node
        .timeline_page(&TimelineQuery { kind: Some(TimelineKind::Clip), ..TimelineQuery::default() })
        .unwrap();
    assert!(after_del.entries.is_empty(), "deleting clip removes linked timeline entry");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn data_retention_counts_and_clear_all_local_data_preserves_pairing_and_settings() {
    use nectarlink_core::{
        Notification, NotificationAction, NotificationChatMessage, NotificationConversation,
    };

    let mut pc = device_with("pc", DeviceKind::Desktop, &["notify.show", "clip.write"]).await;
    let mut phone = device_with("phone", DeviceKind::Phone, &["notify.mirror", "notify.reply"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Configure non-default retention and a device toggle on PC.
    pc.node
        .set_timeline_retention(nectarlink_core::timeline::TimelineRetention {
            max_days: 30,
            max_entries: 5000,
        })
        .unwrap();
    pc.node.set_device_toggle(phone_id, "clipboard", true).unwrap();

    // Send a clipboard item from phone -> PC.
    with_timeout("send clip", phone.node.send_clipboard(pc_id, "Secret recipe notes".into())).await.unwrap();
    wait_for(&mut pc, "clip history changed", |e| match e {
        NodeEvent::ClipboardHistoryChanged => Some(()),
        _ => None,
    })
    .await;

    // Post a MessagingStyle chat notification from phone -> PC.
    let note = Notification {
        key: "sig|sam".into(),
        app: "org.thoughtcrime.securesms".into(),
        app_name: "Signal".into(),
        title: Some("Sam Rivera".into()),
        text: Some("Dinner at 7?".into()),
        sub: None,
        when: 1_760_000_000_000,
        actions: vec![NotificationAction { id: "reply".into(), title: "Reply".into(), reply: true }],
        silent: false,
        ongoing: false,
        sounded: false,
        lock_screen: Default::default(),
        icon: None,
        image: None,
        live: None,
        conversation: Some(NotificationConversation {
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
        }),
    };
    phone.node.notification_posted(note).await;
    wait_for(&mut pc, "chat sms changed", |e| match e {
        NodeEvent::SmsChanged { device, .. } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let counts = pc.node.data_retention_counts();
    assert!(counts.clipboard_items >= 1);
    assert!(counts.timeline_items >= 1);
    assert_eq!(counts.timeline_retention_days, 30);
    assert_eq!(counts.chat_threads, 1);
    assert_eq!(counts.chat_messages, 1);

    // Clear everything on PC: all history and caches become 0, while pairing and settings remain intact.
    pc.node.clear_all_local_data().unwrap();
    let after = pc.node.data_retention_counts();
    assert_eq!(after.clipboard_items, 0);
    assert_eq!(after.timeline_items, 0);
    assert_eq!(after.chat_threads, 0);
    assert_eq!(after.chat_messages, 0);
    assert_eq!(after.received_file_records, 0);
    assert_eq!(after.timeline_retention_days, 30, "timeline retention setting must be preserved");
    assert_eq!(pc.node.paired_devices().unwrap().len(), 1, "paired devices must never be deleted");
    assert!(
        pc.node.device_toggles(phone_id).unwrap().into_iter().any(|(k, v)| k == "clipboard" && v),
        "per-device toggles must be preserved"
    );

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// #1810: with everything chosen, a start leaves pins, what waits to be sent, devices and
/// settings, and the session that follows is kept until the next start.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_app_that_starts_empty_keeps_what_isnt_history() {
    use nectarlink_core::{StartEmpty, TimelineKind, TimelineQuery};

    let mut pc = device_with("pc", DeviceKind::Desktop, &["clip.write"]).await;
    let mut phone = device_with("phone", DeviceKind::Phone, &["clip.write"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "clipboard", true).unwrap();
    for text in ["pinned", "yesterday's"] {
        with_timeout("send clip", phone.node.send_clipboard(pc_id, text.into())).await.unwrap();
    }
    with_timeout("chat", phone.node.send_chat(pc_id, "a note".into())).await.unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    while (pc.node.clipboard_history(None).len() < 2 || !pc.node.has_chat_notes(phone_id).unwrap())
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let clips = pc.node.clipboard_history(None);
    assert_eq!(clips.len(), 2);
    let pin = clips.iter().find(|c| c.text == "pinned").unwrap().id.clone();
    assert!(pc.node.pin_clipboard_history(&pin, true));
    pc.node
        .record_timeline(
            TimelineKind::File,
            phone_id,
            true,
            "report.pdf".into(),
            String::new(),
            String::new(),
            1,
            0,
            None,
        )
        .unwrap();

    // The phone goes, and what's sent to it from now on waits.
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    let src = tempfile::tempdir().unwrap();
    pc.node.send_files(phone_id, vec![outgoing(src.path(), "waits.txt", b"waits")]).await.unwrap();
    pc.node.send_chat(phone_id, "unsent".into()).await.unwrap();
    let (dir, before) = (pc.dir, pc.node.data_retention_counts());
    assert!(before.received_file_records >= 1 && before.clipboard_items == 2);
    pc.node.shutdown().await;

    let everything = StartEmpty { clipboard: true, transfers: true, chats: true, timeline: true };
    let pc = start_in_emptied(dir, "pc", DeviceKind::Desktop, everything).await;
    assert!(!pc.node.take_start_empty_failed());
    let clips = pc.node.clipboard_history(None);
    assert_eq!(clips.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["pinned"]);
    let notes = || {
        let page = pc.node.timeline_page(&TimelineQuery::default()).unwrap();
        page.entries.into_iter().map(|e| e.detail).collect::<Vec<_>>()
    };
    assert_eq!(notes(), ["unsent"], "all that's left of the Timeline and the chats");
    assert_eq!(pc.node.send_queue(Some(phone_id)).unwrap().len(), 1, "the file still goes");
    assert_eq!(pc.node.paired_devices().unwrap().len(), 1);
    assert!(pc.node.device_toggles(phone_id).unwrap().into_iter().any(|(k, v)| k == "clipboard" && v));

    // It's one time at the start: a window opened later finds this session's.
    let add = |title: &str| {
        let title = title.to_owned();
        let none = String::new;
        pc.node.record_timeline(TimelineKind::Link, phone_id, true, title, "now".into(), none(), 0, 0, None)
    };
    add("this session").unwrap();
    assert_eq!(notes().len(), 2);
    assert_eq!(pc.node.clipboard_history(None).len(), 1);

    // Turned off again, a start leaves everything.
    let dir = pc.dir;
    pc.node.shutdown().await;
    let pc = start_in(dir, "pc", DeviceKind::Desktop).await;
    assert_eq!(pc.node.data_retention_counts().timeline_items, 2);
    pc.node.shutdown().await;
}
