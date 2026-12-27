// SPDX-License-Identifier: MPL-2.0

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn clipboard_text_goes_both_ways_with_consent() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    with_timeout("pc to phone", pc.node.send_clipboard(phone_id, "from the PC".into())).await.expect("sent");
    assert_eq!(*phone.platform.clipboard.lock().unwrap(), ["from the PC"]);
    wait_for(&mut phone, "clipboard received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;

    with_timeout("phone to pc", phone.node.send_clipboard(pc_id, "from the phone ✓".into()))
        .await
        .expect("sent");
    assert_eq!(*pc.platform.clipboard.lock().unwrap(), ["from the phone ✓"]);

    // Rich text (HTML + RTF) accompanies plain text both ways.
    with_timeout(
        "rich pc to phone",
        pc.node.send_clipboard_rich(
            phone_id,
            "Hello world".into(),
            Some("<b>Hello</b> world".into()),
            Some("{\\rtf1\\ansi\\b Hello\\b0  world}".into()),
        ),
    )
    .await
    .expect("rich sent");
    assert_eq!(
        phone.platform.clipboard_rich.lock().unwrap().last(),
        Some(&(
            "Hello world".to_owned(),
            Some("<b>Hello</b> world".to_owned()),
            Some("{\\rtf1\\ansi\\b Hello\\b0  world}".to_owned()),
        )),
    );

    // Oversized rich text markup is dropped so the plain text still arrives.
    let big_rtf = "r".repeat(nectarlink_core::CLIP_MAX_BYTES);
    with_timeout(
        "oversized rtf dropped",
        pc.node.send_clipboard_rich(
            phone_id,
            "Plain survives".into(),
            Some("<i>Plain</i> survives".into()),
            Some(big_rtf),
        ),
    )
    .await
    .expect("plain + html sent");
    assert_eq!(
        phone.platform.clipboard_rich.lock().unwrap().last(),
        Some(&("Plain survives".to_owned(), Some("<i>Plain</i> survives".to_owned()), None)),
    );

    // The phone stops taking the PC's clipboard but still shares its own (#453).
    phone.node.set_device_toggle(pc_id, "clipboard_receive", false).unwrap();
    let refused = with_timeout("not accepted", pc.node.send_clipboard(phone_id, "not taken".into())).await;
    assert!(matches!(refused, Err(Error::Denied)), "{refused:?}");
    assert_eq!(phone.platform.clipboard.lock().unwrap().len(), 3, "nothing new on the phone");
    with_timeout("still shares", phone.node.send_clipboard(pc_id, "still goes".into())).await.expect("sent");
    assert_eq!(pc.platform.clipboard.lock().unwrap().last().map(String::as_str), Some("still goes"));
    phone.node.set_device_toggle(pc_id, "clipboard_receive", true).unwrap();

    // The receiver turned the clipboard off for the sender.
    phone.node.set_device_toggle(pc_id, "clipboard", false).unwrap();
    let denied = with_timeout("denied", pc.node.send_clipboard(phone_id, "nope".into())).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");
    // The sender turned it off: nothing leaves.
    let not_sent = with_timeout("not sent", phone.node.send_clipboard(pc_id, "nope".into())).await;
    assert!(matches!(not_sent, Err(Error::Denied)), "{not_sent:?}");
    assert_eq!(phone.platform.clipboard.lock().unwrap().len(), 3);

    let huge = "x".repeat(nectarlink_core::CLIP_MAX_BYTES + 1);
    assert!(matches!(pc.node.send_clipboard(phone_id, huge).await, Err(Error::TooLarge)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_password_arrives_marked_private_and_leaves_no_record() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    phone.node.set_device_toggle(pc_id, "clipboard", true).unwrap();
    pc.node.set_device_toggle(phone_id, "clipboard", true).unwrap();
    with_timeout("send", phone.node.send_clipboard_private(pc_id, "hunter2".into())).await.expect("sent");

    assert_eq!(pc.platform.clipboard_private.lock().unwrap().as_slice(), ["hunter2"]);
    assert!(pc.platform.clipboard.lock().unwrap().is_empty(), "not the normal clipboard call");
    assert!(pc.node.clipboard_history(None).is_empty(), "nothing in the PC's history");
    assert!(phone.node.clipboard_history(None).is_empty(), "nothing in the phone's history");

    // It doesn't stay: the receiver is told to take it off the clipboard.
    let cleared = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if !pc.platform.clipboard_cleared.lock().unwrap().is_empty() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(cleared.is_ok(), "the password was left on the clipboard");
    assert_eq!(pc.platform.clipboard_cleared.lock().unwrap().as_slice(), ["hunter2"]);
    assert!(phone.platform.clipboard_cleared.lock().unwrap().is_empty(), "only the receiver clears");

    // Never queued for later.
    let stranger = pc.node.device_id();
    pc.node.shutdown().await;
    let later = with_timeout("offline", phone.node.send_clipboard_private(stranger, "hunter2".into())).await;
    assert!(later.is_err(), "{later:?}");
    assert!(phone.node.send_queue(None).unwrap().is_empty(), "nothing left in the queue");
}

#[tokio::test(flavor = "multi_thread")]
async fn history_excluded_text_requires_receiver_support() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut receiver = device_with("Receiver", DeviceKind::Server, &["clip.write"]).await;
    pair_qr(&mut pc, &mut receiver).await;
    let peer = receiver.node.device_id();
    assert!(!pc.node.peer_offers(peer, "clip.no_history"));
    let result = pc.node.send_clipboard_rich_with_options(peer, "live".into(), None, None, false, true).await;
    assert!(matches!(result, Err(nectarlink_core::Error::Unsupported)));
    assert!(pc.node.send_queue(Some(peer)).unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn history_excluded_clip_syncs_latest_without_recording_history() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Text clip sent with no_history lands on the receiver's normal clipboard,
    // is not marked private or auto-cleared, and stays out of both histories.
    with_timeout(
        "send no_history text",
        pc.node.send_clipboard_rich_with_options(
            phone_id,
            "latest clip from notes".into(),
            Some("<b>latest clip</b>".into()),
            None,
            false,
            true,
        ),
    )
    .await
    .expect("sent");
    wait_for(&mut phone, "clipboard received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;

    assert_eq!(phone.platform.clipboard.lock().unwrap().as_slice(), ["latest clip from notes"]);
    assert!(phone.platform.clipboard_private.lock().unwrap().is_empty());
    assert!(phone.platform.clipboard_cleared.lock().unwrap().is_empty());
    assert!(pc.node.clipboard_history(None).is_empty(), "sender kept no history");
    assert!(phone.node.clipboard_history(None).is_empty(), "receiver kept no history");

    // Image clip sent with no_history also syncs without recording history on either side.
    let img = vec![0x89, b'P', b'N', b'G', 9, 8, 7, 6];
    with_timeout(
        "send no_history image",
        pc.node.send_clipboard_image_with_options(phone_id, "image/png".into(), img.clone(), false, true),
    )
    .await
    .expect("sent");
    wait_for(&mut phone, "image received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;

    assert_eq!(*phone.platform.images.lock().unwrap(), [("image/png".to_owned(), img)]);
    assert!(pc.node.clipboard_history(None).is_empty(), "sender kept no image history");
    assert!(phone.node.clipboard_history(None).is_empty(), "receiver kept no image history");
}

#[tokio::test(flavor = "multi_thread")]
async fn clipboard_images_go_both_ways_with_consent() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // A large screenshot, and a small photo the other way.
    let screenshot = data(9 * 1024 * 1024 + 17, 3);
    with_timeout(
        "pc to phone",
        pc.node.send_clipboard_image(phone_id, "image/png".into(), screenshot.clone()),
    )
    .await
    .expect("sent");
    assert_eq!(*phone.platform.images.lock().unwrap(), [("image/png".to_owned(), screenshot)]);
    wait_for(&mut phone, "clipboard received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    let photo = data(40_000, 4);
    with_timeout(
        "phone to pc",
        phone.node.send_clipboard_image_live(pc_id, "image/jpeg".into(), photo.clone()),
    )
    .await
    .expect("sent");
    assert_eq!(*pc.platform.images.lock().unwrap(), [("image/jpeg".to_owned(), photo)]);

    // Only PNG and JPEG, and not too large.
    let gif = pc.node.send_clipboard_image(phone_id, "image/gif".into(), vec![1; 10]).await;
    assert!(matches!(gif, Err(Error::Internal(_))), "{gif:?}");
    let max = usize::try_from(nectarlink_core::CLIP_MAX_IMAGE_BYTES).unwrap();
    let huge = pc.node.send_clipboard_image(phone_id, "image/png".into(), vec![0; max + 1]).await;
    assert!(matches!(huge, Err(Error::TooLarge)), "{huge:?}");

    // The receiver turned the clipboard off for the sender; the sender's
    // stream is refused and nothing lands.
    phone.node.set_device_toggle(pc_id, "clipboard", false).unwrap();
    let denied = with_timeout(
        "denied",
        pc.node.send_clipboard_image(phone_id, "image/png".into(), data(2_000_000, 5)),
    )
    .await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");
    assert_eq!(phone.platform.images.lock().unwrap().len(), 1);
    // And the connection still works.
    with_timeout("still connected", pc.node.send_clipboard(phone_id, "x".into()))
        .await
        .expect_err("still off");

    pc.node.shutdown().await;
    wait_for(&mut phone, "PC offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    assert!(phone.node.send_clipboard_image_live(pc_id, "image/png".into(), data(100, 3)).await.is_err());
    assert!(phone.node.send_queue(Some(pc_id)).unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn clipboard_history_tracks_text_and_images_and_excludes_otps() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Text clip sent PC -> phone is recorded on both sides (outgoing on PC, incoming on phone).
    with_timeout("pc to phone text", pc.node.send_clipboard(phone_id, "https://nectarlink.dev/docs".into()))
        .await
        .expect("sent");
    wait_for(&mut phone, "clipboard received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;

    // OTP clip is never recorded in clipboard history on either side.
    with_timeout("otp clip", phone.node.send_clipboard(pc_id, "482913".into())).await.expect("sent");
    wait_for(&mut pc, "otp received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // Image clip sent phone -> PC is recorded on both sides.
    let img = vec![0x89, b'P', b'N', b'G', 1, 2, 3, 4];
    with_timeout(
        "phone to pc image",
        phone.node.send_clipboard_image(pc_id, "image/png".into(), img.clone()),
    )
    .await
    .expect("sent");
    wait_for(&mut pc, "image received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let pc_hist = pc.node.clipboard_history(None);
    assert_eq!(pc_hist.len(), 2, "OTP clip was excluded from PC history");
    assert_eq!(pc_hist[0].kind, nectarlink_core::ClipboardItemKind::Image);
    assert!(pc_hist[0].incoming);
    assert_eq!(pc_hist[0].device_name, "Pixel");
    assert_eq!(pc.node.clipboard_history_image(&pc_hist[0].id), Some(("image/png".to_owned(), img.clone())));
    assert_eq!(pc_hist[1].kind, nectarlink_core::ClipboardItemKind::Text);
    assert_eq!(pc_hist[1].text, "https://nectarlink.dev/docs");
    assert!(!pc_hist[1].incoming);

    let phone_hist = phone.node.clipboard_history(None);
    assert_eq!(phone_hist.len(), 2, "OTP clip was excluded from phone history");
    assert!(!phone_hist[0].incoming);
    assert!(phone_hist[1].incoming);

    // Search, pin, copy again, delete, and clear all.
    assert_eq!(pc.node.clipboard_history(Some("nectarlink")).len(), 1);
    let text_id = pc_hist[1].id.clone();
    let img_id = pc_hist[0].id.clone();
    assert!(pc.node.pin_clipboard_history(&text_id, true));
    assert_eq!(pc.node.clipboard_history(None)[0].id, text_id);

    pc.node.copy_clipboard_history(&text_id).unwrap();
    assert_eq!(
        pc.platform.clipboard.lock().unwrap().last().map(String::as_str),
        Some("https://nectarlink.dev/docs")
    );

    assert!(pc.node.delete_clipboard_history(&img_id));
    assert_eq!(pc.node.clipboard_history_image(&img_id), None);
    pc.node.clear_clipboard_history().unwrap();
    assert!(pc.node.clipboard_history(None).is_empty());
}

/// One picture as three clipboards hold it: the file that was copied, the JPEG another
/// app made of it, and that JPEG as a PNG. No two have the same bytes.
const COPIED: &[u8] = include_bytes!("../fixtures/pictures/copied.png");
const AS_JPEG: &[u8] = include_bytes!("../fixtures/pictures/copied.jpg");
const JPEG_AS_PNG: &[u8] = include_bytes!("../fixtures/pictures/copied-jpg.png");
/// It made smaller, as Phone Link does with a large one.
const SMALLER: &[u8] = include_bytes!("../fixtures/pictures/copied-smaller.png");
/// Another picture, that differs in one digit.
const A_MINUTE_LATER: &[u8] = include_bytes!("../fixtures/pictures/a-minute-later.png");

fn pictures(device: &TestDevice) -> Vec<(String, Vec<u8>)> {
    device.platform.images.lock().unwrap().clone()
}

/// What a PC's clipboard watcher does with a new copy: it goes to every other device.
async fn copied(from: &TestDevice, file: &[u8], to: [&TestDevice; 2]) {
    for device in to {
        let (id, file) = (device.node.device_id(), file.to_vec());
        with_timeout("copied image", from.node.send_copied_image(id, "image/png".into(), file, false, false))
            .await
            .expect("sent, or left out");
    }
}

/// A Windows PC, a Mac and a phone, each paired with the other two (#1765).
async fn three_devices() -> (TestDevice, TestDevice, TestDevice) {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut mac = device("MacBook", DeviceKind::Desktop).await;
    let mut phone = device("Galaxy", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    pair_qr(&mut mac, &mut phone).await;
    pair_qr(&mut pc, &mut mac).await;
    (pc, mac, phone)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picture_copied_again_by_other_apps_doesnt_go_round() {
    let (pc, mac, phone) = three_devices().await;
    copied(&pc, COPIED, [&phone, &mac]).await;
    let arrived = [("image/png".to_owned(), COPIED.to_vec())];
    assert_eq!(pictures(&phone), arrived);
    assert_eq!(pictures(&mac), arrived);

    // On each device another app puts it on the clipboard again, in another file.
    for _ in 0..3 {
        for to in [&pc, &mac] {
            let send = phone.node.send_clipboard_image_live(
                to.node.device_id(),
                "image/jpeg".into(),
                AS_JPEG.to_vec(),
            );
            with_timeout("phone's copy", send).await.expect("left out");
        }
        copied(&mac, JPEG_AS_PNG, [&pc, &phone]).await;
        copied(&pc, JPEG_AS_PNG, [&phone, &mac]).await;
        copied(&pc, SMALLER, [&phone, &mac]).await;
    }
    assert!(pictures(&pc).is_empty(), "nothing came back");
    assert_eq!(pictures(&phone).len(), 1, "sent once");
    assert_eq!(pictures(&mac).len(), 1, "sent once");

    // Another picture goes, however alike, and what the user sends always does.
    copied(&mac, A_MINUTE_LATER, [&pc, &phone]).await;
    assert_eq!(pictures(&pc), [("image/png".to_owned(), A_MINUTE_LATER.to_vec())]);
    assert_eq!(pictures(&phone).len(), 2);
    let asked = pc.node.send_clipboard_image(phone.node.device_id(), "image/png".into(), COPIED.to_vec());
    with_timeout("sent by the user", asked).await.expect("sent");
    assert_eq!(pictures(&phone).len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_device_that_sends_pictures_back_doesnt_keep_them_going() {
    let (pc, mac, phone) = three_devices().await;
    copied(&pc, COPIED, [&phone, &mac]).await;
    for round in 1..=3 {
        // 0.1.7 sends whatever it finds on its clipboard.
        let back =
            phone.node.send_clipboard_image(pc.node.device_id(), "image/jpeg".into(), AS_JPEG.to_vec());
        with_timeout("back to the PC", back).await.expect("sent");
        assert_eq!(pictures(&pc).len(), round, "the PC takes it");
        // And an app on the PC copies that again.
        copied(&pc, JPEG_AS_PNG, [&phone, &mac]).await;
    }
    assert_eq!(pictures(&phone).len(), 1, "the PC passes nothing on");
    assert_eq!(pictures(&mac).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picture_goes_again_to_a_device_that_copied_something_else() {
    let (pc, mac, phone) = three_devices().await;
    copied(&pc, COPIED, [&phone, &mac]).await;
    // Text is copied on the phone, and another picture on the Mac.
    let text = phone.node.send_clipboard(pc.node.device_id(), "from the phone".into());
    with_timeout("phone's text", text).await.expect("sent");
    let picture =
        mac.node.send_clipboard_image(pc.node.device_id(), "image/png".into(), A_MINUTE_LATER.to_vec());
    with_timeout("Mac's picture", picture).await.expect("sent");
    // Within 5 s it would pass for another app's copy.
    tokio::time::sleep(Duration::from_millis(5500)).await;
    copied(&pc, COPIED, [&phone, &mac]).await;
    assert_eq!((pictures(&phone).len(), pictures(&mac).len()), (2, 2), "the user copied it again");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copied_picture_waits_for_a_device_only_once() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    let waiting = || -> Vec<String> {
        pc.node.send_queue(Some(phone_id)).unwrap().into_iter().map(|item| item.id).collect()
    };
    let copy = |file: &[u8]| {
        with_timeout(
            "queued",
            pc.node.send_copied_image(phone_id, "image/png".into(), file.to_vec(), false, false),
        )
    };
    copy(COPIED).await.expect("queued");
    let first = waiting();
    assert_eq!(first.len(), 1);
    // By its ID: a newer clip can also take the older one's place in the queue.
    copy(JPEG_AS_PNG).await.expect("left out");
    assert_eq!(waiting(), first, "the same one still waits");
}
