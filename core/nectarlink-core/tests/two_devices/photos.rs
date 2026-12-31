// SPDX-License-Identifier: MPL-2.0

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn new_photos_reach_the_pc_and_come_when_asked() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::PHOTOS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::PHOTOS_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let shot = phone.dir.path().join("Screenshot_1.png");
    let pixels = data(300_000, 7);
    std::fs::write(&shot, &pixels).unwrap();
    phone.platform.photos.lock().unwrap().insert("media:1".into(), shot);
    let photo = nectarlink_core::Photo {
        id: "media:1".into(),
        name: "Screenshot_1.png".into(),
        size: pixels.len() as u64,
        taken: 1_790_000_000,
        screenshot: true,
        thumb: tiny_jpeg(b'1'),
    };

    phone.node.photo_taken(photo.clone()).await.unwrap();
    let got = wait_for(&mut pc, "the photo", |e| match e {
        NodeEvent::PhotoAdded { device, photo } if *device == phone_id => Some(photo.clone()),
        _ => None,
    })
    .await;
    assert_eq!(got, photo);

    // The PC asks for it: it comes as a transfer.
    let id = with_timeout("fetch", pc.node.fetch_photo(phone_id, "media:1".into())).await.unwrap();
    let saved = wait_transfer(&mut pc, &id, "the photo", saved).await;
    assert_eq!(std::fs::read(&saved[0]).unwrap(), pixels);

    // Asked only to show it, the PC says what it can show, and a format it
    // can't comes as a JPEG. Asked to keep it, the phone hears nothing of it.
    let heic = phone.dir.path().join("IMG_2.HEIC");
    std::fs::write(&heic, &pixels).unwrap();
    phone.platform.photos.lock().unwrap().insert("media:2".into(), heic);
    let shows = vec!["JPG".to_owned(), "png".to_owned(), "../bad".to_owned()];
    let id = with_timeout("to show", pc.node.fetch_photo_to_show(phone_id, "media:2".into(), shows))
        .await
        .unwrap();
    let shown = wait_transfer(&mut pc, &id, "the photo to show", crate::saved).await;
    assert_eq!(shown[0].file_name().unwrap(), "IMG_2.jpg");
    let id =
        with_timeout("to show", pc.node.fetch_photo_to_show(phone_id, "media:1".into(), vec!["png".into()]))
            .await
            .unwrap();
    let shown = wait_transfer(&mut pc, &id, "a photo it shows", crate::saved).await;
    assert_eq!(shown[0].extension().unwrap(), "png", "shown as it is");
    assert_eq!(
        *phone.platform.photo_shows.lock().unwrap(),
        [vec![], vec!["jpg".to_owned(), "png".to_owned()], vec!["png".to_owned()]]
    );
    phone.platform.photos.lock().unwrap().remove("media:2");

    // Only announced photos can be asked for.
    assert!(matches!(pc.node.fetch_photo(phone_id, "media:2".into()).await, Err(Error::NotFound)));
    // The phone's user turned photos off for this PC: nothing more comes.
    phone.node.set_device_toggle(pc_id, "photos", false).unwrap();
    assert!(matches!(pc.node.fetch_photo(phone_id, "media:1".into()).await, Err(Error::Denied)));
    // An oversized preview costs the preview, not the photo: it goes without one.
    let big = nectarlink_core::Photo {
        thumb: vec![0; nectarlink_core::PHOTO_MAX_THUMB_BYTES + 1],
        ..photo.clone()
    };
    assert!(phone.node.photo_taken(big).await.is_ok());
    // A photo whose name can't be valid still isn't.
    let bad = nectarlink_core::Photo { name: "../x.jpg".into(), ..photo };
    assert!(phone.node.photo_taken(bad).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn gallery_albums_paging_thumbs_download_and_toggles() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::PHOTOS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Without `photos.read` on the phone, gallery queries are unsupported.
    assert!(matches!(pc.node.photo_albums(phone_id).await, Err(Error::Unsupported)));
    assert!(matches!(pc.node.photo_list(phone_id, None, None, 10).await, Err(Error::Unsupported)));
    assert!(matches!(pc.node.photo_thumbs(phone_id, vec!["media:4".into()]).await, Err(Error::Unsupported)));

    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec!["media.control".into(), nectarlink_core::PHOTOS_READ.into()],
        )
        .await;
    wait_for(&mut pc, "photos.read unlocked", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == phone_id && m.state("files.recent_photos") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // Albums list.
    let albums = with_timeout("albums", pc.node.photo_albums(phone_id)).await.unwrap();
    assert_eq!(albums.len(), 2);
    assert_eq!((&*albums[0].id, &*albums[0].name, albums[0].count), ("cam", "Camera", 3));
    assert_eq!(albums[0].cover.as_deref(), Some("media:4"));
    assert_eq!((&*albums[1].id, &*albums[1].name, albums[1].count), ("shots", "Screenshots", 2));

    // Paging all items newest-first; an item sharing the last one's date
    // still comes on the next page.
    let page1 = with_timeout("list page 1", pc.node.photo_list(phone_id, None, None, 2)).await.unwrap();
    assert_eq!(page1.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["media:4", "media:3"]);
    let last = Some((page1[1].date, page1[1].id.clone()));
    let page2 = with_timeout("list page 2", pc.node.photo_list(phone_id, None, last, 2)).await.unwrap();
    assert_eq!(page2.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["media:2", "media:1"]);
    assert_eq!(page2[0].duration, Some(14));

    // Filtering by album.
    let shots = with_timeout("list album", pc.node.photo_list(phone_id, Some("shots".into()), None, 10))
        .await
        .unwrap();
    assert_eq!(shots.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["media:3", "media:0"]);

    // Deleting asks the phone and reports how many went; nonsense IDs never leave the PC.
    let ids = vec!["media:4".to_owned(), "gone".to_owned(), "../bad id".to_owned()];
    assert_eq!(pc.node.photos_delete(phone_id, ids).await.unwrap(), 1);
    // A larger selection is split into batches and their counts are added.
    let ids = (0..50).map(|i| format!("media:{i}")).collect();
    assert_eq!(pc.node.photos_delete(phone_id, ids).await.unwrap(), 50);
    // A peer cannot report more deleted items than were requested.
    let result = pc.node.photos_delete(phone_id, vec!["overcount".into()]).await;
    assert!(matches!(result, Err(Error::Protocol(msg)) if msg == "invalid photo delete count"));
    // Batch thumbnails (oversized or missing ones are skipped without failing the batch).
    let thumbs = with_timeout(
        "thumbs",
        pc.node.photo_thumbs(
            phone_id,
            vec!["media:4".into(), "oversized".into(), "gone".into(), "media:2".into()],
        ),
    )
    .await
    .unwrap();
    assert_eq!(thumbs.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["media:4", "media:2"]);
    assert_eq!(thumbs[0].data, tiny_jpeg(b'4'));
    assert_eq!(thumbs[1].data, tiny_jpeg(b'2'));

    // Multi-file download via `fetch_photos`.
    let img4 = phone.dir.path().join("IMG_4.jpg");
    let vid2 = phone.dir.path().join("VID_2.mp4");
    let bytes4 = data(50_000, 11);
    let bytes2 = data(120_000, 12);
    std::fs::write(&img4, &bytes4).unwrap();
    std::fs::write(&vid2, &bytes2).unwrap();
    {
        let mut map = phone.platform.photos.lock().unwrap();
        map.insert("media:4".into(), img4);
        map.insert("media:2".into(), vid2);
    }
    let tid = with_timeout(
        "fetch_photos",
        pc.node.fetch_photos(phone_id, vec!["media:4".into(), "media:2".into()]),
    )
    .await
    .unwrap();
    let files = wait_transfer(&mut pc, &tid, "gallery files", saved).await;
    assert_eq!(files.len(), 2);
    assert_eq!(std::fs::read(&files[0]).unwrap(), bytes4);
    assert_eq!(std::fs::read(&files[1]).unwrap(), bytes2);

    // A backup's download is saved the same way but leaves nothing in the Timeline.
    let quiet =
        with_timeout("fetch_photos_quietly", pc.node.fetch_photos_quietly(phone_id, vec!["media:4".into()]))
            .await
            .unwrap();
    let quiet_files = wait_transfer(&mut pc, &quiet, "backup file", saved).await;
    assert_eq!(std::fs::read(&quiet_files[0]).unwrap(), bytes4);
    let timeline =
        pc.node.timeline_page(&nectarlink_core::TimelineQuery { limit: 50, ..Default::default() }).unwrap();
    let refs: Vec<_> = timeline.entries.iter().filter_map(|e| e.ref_id.as_deref()).collect();
    assert!(refs.contains(&tid.as_str()), "the gallery download is in the Timeline");
    assert!(!refs.contains(&quiet.as_str()), "the backup download isn't");

    // `photos.changed` notification.
    phone.node.photos_changed().await;
    wait_for(&mut pc, "photos changed", |e| match e {
        NodeEvent::PhotosChanged { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // Turning `photos` toggle off on the phone blocks albums, list, thumbs, and download.
    phone.node.set_device_toggle(pc_id, "photos", false).unwrap();
    assert!(matches!(pc.node.photo_albums(phone_id).await, Err(Error::Denied)));
    assert!(matches!(pc.node.photo_list(phone_id, None, None, 10).await, Err(Error::Denied)));
    assert!(matches!(pc.node.photo_thumbs(phone_id, vec!["media:4".into()]).await, Err(Error::Denied)));
    assert!(matches!(pc.node.fetch_photos(phone_id, vec!["media:4".into()]).await, Err(Error::Denied)));
}

/// An iPhone shares the photos its user chose, answers slowly, and makes a
/// JPEG of a HEIC photo when the PC keeps it as one.
#[tokio::test(flavor = "multi_thread")]
async fn an_iphones_photos_say_theyre_chosen_and_come_as_jpeg_when_asked() {
    use std::sync::atomic::Ordering;

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::PHOTOS_SHOW]).await;
    let mut phone = device_with("iPhone", DeviceKind::Phone, &[nectarlink_core::PHOTOS_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let page = pc.node.photo_page(phone_id, None, None, 10).await.unwrap();
    assert!(!page.limited && page.items.len() == 5);

    // Slower than any other request may be.
    phone.platform.photos_limited.store(true, Ordering::SeqCst);
    phone.platform.photos_slow_ms.store(11_000, Ordering::SeqCst);
    let page = pc.node.photo_page(phone_id, None, None, 10).await.unwrap();
    assert!(page.limited && page.items.len() == 5);
    phone.platform.photos_slow_ms.store(0, Ordering::SeqCst);

    let pixels = data(200_000, 9);
    for (id, name) in [("media:1", "IMG_1.HEIC"), ("media:2", "VID_2.mp4"), ("media:3", "Shot_3.png")] {
        let path = phone.dir.path().join(name);
        std::fs::write(&path, &pixels).unwrap();
        phone.platform.photos.lock().unwrap().insert(id.into(), path);
    }
    let ids = vec!["media:1".to_owned(), "media:2".to_owned(), "media:3".to_owned()];
    let names = |files: &[std::path::PathBuf]| -> Vec<String> {
        files.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect()
    };
    let to = pc.dir.path().join("as-jpeg");
    let id = with_timeout("as JPEG", pc.node.fetch_photos_as_jpeg_to(phone_id, ids.clone(), to.clone()))
        .await
        .unwrap();
    let files = wait_transfer(&mut pc, &id, "the JPEGs", saved).await;
    assert_eq!(names(&files), ["IMG_1.jpg", "VID_2.mp4", "Shot_3.png"]);
    assert!(files.iter().all(|f| f.parent() == Some(to.as_path())), "{files:?}");

    let to = pc.dir.path().join("as-they-are");
    let id = with_timeout("as they are", pc.node.fetch_photos_to(phone_id, ids, to)).await.unwrap();
    let files = wait_transfer(&mut pc, &id, "the originals", saved).await;
    assert_eq!(names(&files), ["IMG_1.HEIC", "VID_2.mp4", "Shot_3.png"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn continuity_camera_photo_and_scan_flow() {
    use nectarlink_core::{CameraCaptureMode, CameraCaptureResultMeta};

    let mut pc = device_with("pc", DeviceKind::Desktop, &["camera.continuity"]).await;
    let mut phone = device_with("phone", DeviceKind::Phone, &["camera.capture"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    assert_eq!(
        pc.node.capabilities(phone_id).unwrap().state("camera.continuity"),
        Some(FeatureState::Available)
    );

    // 1. Request a photo capture from PC.
    with_timeout(
        "request photo capture",
        pc.node.request_camera_capture(phone_id, "req-photo-1".into(), CameraCaptureMode::Photo),
    )
    .await
    .unwrap();

    let (req_peer, req_id, req_mode) = wait_for(&mut phone, "photo capture requested", |e| match e {
        NodeEvent::CameraCaptureRequested { device, request_id, mode } => {
            Some((*device, request_id.clone(), *mode))
        }
        _ => None,
    })
    .await;
    assert_eq!(req_peer, pc_id);
    assert_eq!(req_id, "req-photo-1");
    assert_eq!(req_mode, CameraCaptureMode::Photo);

    let fake_jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3, 4, 0xFF, 0xD9];
    let photo_meta = CameraCaptureResultMeta {
        request_id: "req-photo-1".into(),
        mode: CameraCaptureMode::Photo,
        file_name: "IMG_20260409.jpg".into(),
        mime: "image/jpeg".into(),
        size: fake_jpeg.len() as u64,
        width: 1920,
        height: 1080,
    };
    with_timeout(
        "send photo capture result",
        phone.node.send_camera_capture_result(pc_id, photo_meta, fake_jpeg.clone()),
    )
    .await
    .unwrap();

    let (recv_peer, recv_id, recv_mode, recv_name, recv_mime, recv_w, recv_h, recv_data, saved_path) =
        wait_for(&mut pc, "photo capture received", |e| match e {
            NodeEvent::CameraCaptureReceived {
                device,
                request_id,
                mode,
                file_name,
                mime,
                width,
                height,
                data,
                saved_path,
            } => Some((
                *device,
                request_id.clone(),
                *mode,
                file_name.clone(),
                mime.clone(),
                *width,
                *height,
                data.clone(),
                saved_path.clone(),
            )),
            _ => None,
        })
        .await;
    assert_eq!(recv_peer, phone_id);
    assert_eq!(recv_id, "req-photo-1");
    assert_eq!(recv_mode, CameraCaptureMode::Photo);
    assert_eq!(recv_name, "IMG_20260409.jpg");
    assert_eq!(recv_mime, "image/jpeg");
    assert_eq!(recv_w, 1920);
    assert_eq!(recv_h, 1080);
    assert_eq!(recv_data, fake_jpeg);
    let path = saved_path.expect("saved to downloads_dir");
    assert_eq!(std::fs::read(&path).unwrap(), fake_jpeg);

    // 2. Request a document scan from PC.
    with_timeout(
        "request scan capture",
        pc.node.request_camera_capture(phone_id, "req-scan-2".into(), CameraCaptureMode::Scan),
    )
    .await
    .unwrap();

    let (_, scan_id, scan_mode) = wait_for(&mut phone, "scan capture requested", |e| match e {
        NodeEvent::CameraCaptureRequested { device, request_id, mode } => {
            Some((*device, request_id.clone(), *mode))
        }
        _ => None,
    })
    .await;
    assert_eq!(scan_id, "req-scan-2");
    assert_eq!(scan_mode, CameraCaptureMode::Scan);

    let fake_scan = vec![0xFF, 0xD8, 0xFF, 0xDB, 9, 8, 7, 6, 5, 0xFF, 0xD9];
    let scan_meta = CameraCaptureResultMeta {
        request_id: "req-scan-2".into(),
        mode: CameraCaptureMode::Scan,
        // A drive-prefixed name must still land in the downloads folder.
        file_name: "C:Scan_20260409.jpg".into(),
        mime: "image/jpeg".into(),
        size: fake_scan.len() as u64,
        width: 1654,
        height: 2339,
    };
    with_timeout(
        "send scan capture result",
        phone.node.send_camera_capture_result(pc_id, scan_meta, fake_scan.clone()),
    )
    .await
    .unwrap();

    let (_, got_scan_id, got_scan_mode, got_scan_name, _, got_w, got_h, got_scan_data, got_scan_path) =
        wait_for(&mut pc, "scan capture received", |e| match e {
            NodeEvent::CameraCaptureReceived {
                device,
                request_id,
                mode,
                file_name,
                mime,
                width,
                height,
                data,
                saved_path,
            } => Some((
                *device,
                request_id.clone(),
                *mode,
                file_name.clone(),
                mime.clone(),
                *width,
                *height,
                data.clone(),
                saved_path.clone(),
            )),
            _ => None,
        })
        .await;
    assert_eq!(got_scan_id, "req-scan-2");
    assert_eq!(got_scan_mode, CameraCaptureMode::Scan);
    assert_eq!(got_scan_name, "C_Scan_20260409.jpg");
    assert_eq!(got_w, 1654);
    assert_eq!(got_h, 2339);
    assert_eq!(got_scan_data, fake_scan);
    let got_scan_path = got_scan_path.unwrap();
    assert!(got_scan_path.exists());
    assert_eq!(got_scan_path.parent(), path.parent());
    assert_eq!(got_scan_path.file_name().unwrap(), "C_Scan_20260409.jpg");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn continuity_camera_cancel_propagates() {
    use nectarlink_core::CameraCaptureMode;

    let mut pc = device_with("pc", DeviceKind::Desktop, &["camera.continuity"]).await;
    let mut phone = device_with("phone", DeviceKind::Phone, &["camera.capture"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Phone cancels an active request -> PC receives CameraCaptureCancelled.
    with_timeout(
        "request capture 1",
        pc.node.request_camera_capture(phone_id, "req-cancel-1".into(), CameraCaptureMode::Photo),
    )
    .await
    .unwrap();
    wait_for(&mut phone, "capture 1 requested", |e| match e {
        NodeEvent::CameraCaptureRequested { request_id, .. } if request_id == "req-cancel-1" => Some(()),
        _ => None,
    })
    .await;

    with_timeout(
        "phone cancels capture 1",
        phone.node.cancel_camera_capture(pc_id, "req-cancel-1".into(), Some("user dismissed".into())),
    )
    .await
    .unwrap();

    let (from, id, reason) = wait_for(&mut pc, "pc sees cancel 1", |e| match e {
        NodeEvent::CameraCaptureCancelled { device, request_id, reason } => {
            Some((*device, request_id.clone(), reason.clone()))
        }
        _ => None,
    })
    .await;
    assert_eq!(from, phone_id);
    assert_eq!(id, "req-cancel-1");
    assert_eq!(reason.as_deref(), Some("user dismissed"));

    // PC cancels an active request -> Phone receives CameraCaptureCancelled.
    with_timeout(
        "request capture 2",
        pc.node.request_camera_capture(phone_id, "req-cancel-2".into(), CameraCaptureMode::Scan),
    )
    .await
    .unwrap();
    wait_for(&mut phone, "capture 2 requested", |e| match e {
        NodeEvent::CameraCaptureRequested { request_id, .. } if request_id == "req-cancel-2" => Some(()),
        _ => None,
    })
    .await;

    with_timeout(
        "pc cancels capture 2",
        pc.node.cancel_camera_capture(phone_id, "req-cancel-2".into(), Some("cancelled on PC".into())),
    )
    .await
    .unwrap();

    let (from2, id2, reason2) = wait_for(&mut phone, "phone sees cancel 2", |e| match e {
        NodeEvent::CameraCaptureCancelled { device, request_id, reason } => {
            Some((*device, request_id.clone(), reason.clone()))
        }
        _ => None,
    })
    .await;
    assert_eq!(from2, pc_id);
    assert_eq!(id2, "req-cancel-2");
    assert_eq!(reason2.as_deref(), Some("cancelled on PC"));

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn continuity_camera_respects_photos_toggle() {
    use nectarlink_core::CameraCaptureMode;

    let mut pc = device_with("pc", DeviceKind::Desktop, &["camera.continuity"]).await;
    let mut phone = device_with("phone", DeviceKind::Phone, &["camera.capture"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (_pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Turning off photos toggle on PC blocks outgoing request_camera_capture with Error::Denied.
    pc.node.set_device_toggle(phone_id, "photos", false).unwrap();
    let res =
        pc.node.request_camera_capture(phone_id, "req-denied-pc".into(), CameraCaptureMode::Photo).await;
    assert!(matches!(res, Err(Error::Denied)));

    // Re-enable on PC, but disable photos toggle on phone -> phone replies with cancel.
    pc.node.set_device_toggle(phone_id, "photos", true).unwrap();
    phone.node.set_device_toggle(pc.node.device_id(), "photos", false).unwrap();
    with_timeout(
        "request with phone photos toggle off",
        pc.node.request_camera_capture(phone_id, "req-denied-phone".into(), CameraCaptureMode::Photo),
    )
    .await
    .unwrap();

    let (from, id, reason) = wait_for(&mut pc, "phone cancels because photos off", |e| match e {
        NodeEvent::CameraCaptureCancelled { device, request_id, reason } => {
            Some((*device, request_id.clone(), reason.clone()))
        }
        _ => None,
    })
    .await;
    assert_eq!(from, phone_id);
    assert_eq!(id, "req-denied-phone");
    assert!(reason.unwrap_or_default().contains("photos"));

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phones_wallpaper_comes_when_asked_again_on_change_and_respects_both_photos_toggles() {
    use nectarlink_core::{Wallpaper, wallpaper};
    use std::sync::atomic::Ordering;

    fn jpeg(fill: u8) -> Vec<u8> {
        let mut bytes =
            vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 8, 0x03, 0x0C, 0x01, 0x68, 1, 1, 0x11, 0, 0xFF, 0xD9];
        bytes.resize(30_000, fill);
        bytes
    }
    async fn next_wallpaper(pc: &mut TestDevice, phone: nectarlink_core::DeviceId, what: &str) -> Wallpaper {
        wait_for(pc, what, |e| match e {
            NodeEvent::Wallpaper { device, wallpaper } if *device == phone => Some(wallpaper.clone()),
            _ => None,
        })
        .await
    }

    let mut pc = device("PC", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[wallpaper::SEND]).await;
    *phone.platform.wallpaper.lock().unwrap() = Some(Wallpaper::picture(jpeg(1)));
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    assert_eq!(phone.platform.wallpaper_reads.load(Ordering::SeqCst), 0, "not read before a PC asks");

    // Asked: it comes right away.
    with_timeout("watch the wallpaper", pc.node.watch_wallpaper(phone_id, true)).await.unwrap();
    assert_eq!(next_wallpaper(&mut pc, phone_id, "the wallpaper").await, Wallpaper::picture(jpeg(1)));

    // Changed on the phone: read once and sent again.
    *phone.platform.wallpaper.lock().unwrap() = Some(Wallpaper::picture(jpeg(2)));
    phone.node.wallpaper_changed().await;
    assert_eq!(next_wallpaper(&mut pc, phone_id, "the new wallpaper").await, Wallpaper::picture(jpeg(2)));
    assert_eq!(phone.platform.wallpaper_reads.load(Ordering::SeqCst), 2);

    // Told of a change that changed nothing (Android does on colour changes):
    // read again, and the same picture isn't sent again. Were it sent, it
    // would come before the next event below.
    phone.node.wallpaper_changed().await;
    assert_eq!(phone.platform.wallpaper_reads.load(Ordering::SeqCst), 3);

    // Photos off for this PC on the phone: no picture, and it says why.
    phone.node.set_device_toggle(pc_id, "photos", false).unwrap();
    assert_eq!(next_wallpaper(&mut pc, phone_id, "photos off").await, Wallpaper::without(wallpaper::OFF));
    phone.node.set_device_toggle(pc_id, "photos", true).unwrap();
    assert_eq!(next_wallpaper(&mut pc, phone_id, "photos on again").await, Wallpaper::picture(jpeg(2)));
    assert_eq!(phone.platform.wallpaper_reads.load(Ordering::SeqCst), 3, "the picture read last is kept");

    // A live wallpaper: no picture, and why.
    *phone.platform.wallpaper.lock().unwrap() = Some(Wallpaper::without(wallpaper::LIVE));
    phone.node.wallpaper_changed().await;
    assert_eq!(
        next_wallpaper(&mut pc, phone_id, "a live wallpaper").await,
        Wallpaper::without(wallpaper::LIVE)
    );

    // A picture the phone's app made too big never goes out.
    *phone.platform.wallpaper.lock().unwrap() =
        Some(Wallpaper::picture(vec![0xFF; wallpaper::MAX_BYTES + 10]));
    phone.node.wallpaper_changed().await;
    assert_eq!(
        next_wallpaper(&mut pc, phone_id, "a picture too big").await,
        Wallpaper::without(wallpaper::NONE)
    );

    // Stopped: a change isn't even read.
    with_timeout("stop watching", pc.node.watch_wallpaper(phone_id, false)).await.unwrap();
    let reads = phone.platform.wallpaper_reads.load(Ordering::SeqCst);
    *phone.platform.wallpaper.lock().unwrap() = Some(Wallpaper::picture(jpeg(3)));
    phone.node.wallpaper_changed().await;
    assert_eq!(phone.platform.wallpaper_reads.load(Ordering::SeqCst), reads, "nobody watches");

    // Changed while nobody watched and the phone's app wasn't listening: the
    // next PC to ask gets the new one, not the one kept from before.
    with_timeout("watch again", pc.node.watch_wallpaper(phone_id, true)).await.unwrap();
    assert_eq!(next_wallpaper(&mut pc, phone_id, "watched again").await, Wallpaper::picture(jpeg(3)));
    with_timeout("stop again", pc.node.watch_wallpaper(phone_id, false)).await.unwrap();
    *phone.platform.wallpaper.lock().unwrap() = Some(Wallpaper::picture(jpeg(4)));
    with_timeout("watch once more", pc.node.watch_wallpaper(phone_id, true)).await.unwrap();
    assert_eq!(
        next_wallpaper(&mut pc, phone_id, "the one changed unseen").await,
        Wallpaper::picture(jpeg(4))
    );
    with_timeout("stop once more", pc.node.watch_wallpaper(phone_id, false)).await.unwrap();

    // Photos off for the phone on this PC: it doesn't ask.
    pc.node.set_device_toggle(phone_id, "photos", false).unwrap();
    assert!(matches!(pc.node.watch_wallpaper(phone_id, true).await, Err(Error::Denied)));

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_slow_wallpaper_read_holds_up_nothing_else_from_that_pc() {
    use nectarlink_core::{Wallpaper, wallpaper};
    use std::sync::atomic::Ordering;

    let mut pc = device("PC", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[wallpaper::SEND]).await;
    *phone.platform.wallpaper.lock().unwrap() = Some(Wallpaper::without(wallpaper::LIVE));
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let (entered, reading) = tokio::sync::oneshot::channel();
    let (release, resume) = std::sync::mpsc::channel();
    *phone.platform.wallpaper_pause.lock().unwrap() = Some((entered, resume));
    with_timeout("watch the wallpaper", pc.node.watch_wallpaper(phone_id, true)).await.unwrap();
    with_timeout("the phone starts reading it", reading).await.unwrap();

    // While that read takes its time, the PC asking again and anything else
    // it sends are answered at once.
    let quick = Duration::from_secs(3);
    tokio::time::timeout(quick, pc.node.watch_wallpaper(phone_id, true))
        .await
        .expect("asking again isn't held up by the read")
        .unwrap();
    tokio::time::timeout(quick, pc.node.ring(phone_id, true))
        .await
        .expect("a ring isn't held up by the read")
        .unwrap();

    release.send(()).unwrap();
    let got = wait_for(&mut pc, "the wallpaper", |e| match e {
        NodeEvent::Wallpaper { device, wallpaper } if *device == phone_id => Some(wallpaper.clone()),
        _ => None,
    })
    .await;
    assert_eq!(got, Wallpaper::without(wallpaper::LIVE));
    assert_eq!(phone.platform.wallpaper_reads.load(Ordering::SeqCst), 1, "read once for both asks");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_from_before_wallpapers_isnt_asked() {
    // A 0.1.6 phone doesn't offer `wallpaper.send`: the PC doesn't send it
    // a message it would only refuse, and keeps its own look.
    let mut pc = device("PC", DeviceKind::Desktop).await;
    let mut phone = device("Older phone", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    assert!(!pc.node.peer_offers(phone_id, nectarlink_core::wallpaper::SEND));
    assert!(matches!(pc.node.watch_wallpaper(phone_id, true).await, Err(Error::Unsupported)));
    assert_eq!(phone.platform.wallpaper_reads.load(std::sync::atomic::Ordering::SeqCst), 0);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_capture_the_pc_never_asked_for_isnt_saved() {
    use nectarlink_core::{CameraCaptureMode, CameraCaptureResultMeta};

    let mut pc = device_with("pc", DeviceKind::Desktop, &["camera.continuity"]).await;
    let mut phone = device_with("phone", DeviceKind::Phone, &["camera.capture"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    let picture = vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3, 4, 0xFF, 0xD9];
    let meta = CameraCaptureResultMeta {
        request_id: "never-asked".into(),
        mode: CameraCaptureMode::Photo,
        file_name: "unasked.jpg".into(),
        mime: "image/jpeg".into(),
        size: picture.len() as u64,
        width: 1,
        height: 1,
    };
    let sent =
        with_timeout("send an unasked capture", phone.node.send_camera_capture_result(pc_id, meta, picture))
            .await;
    assert!(sent.is_err(), "the PC turns it away");
    assert!(!pc.dir.path().join("received").join("unasked.jpg").exists());

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_phone_hears_when_the_pc_cant_save_its_picture() {
    use nectarlink_core::{CameraCaptureMode, CameraCaptureResultMeta};

    let mut pc = device_with("pc", DeviceKind::Desktop, &["camera.continuity"]).await;
    let mut phone = device_with("phone", DeviceKind::Phone, &["camera.capture"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    // A file where the folder for received files should be.
    let received = pc.dir.path().join("received");
    let _ = std::fs::remove_dir_all(&received);
    std::fs::write(&received, b"in the way").unwrap();

    pc.node.request_camera_capture(phone_id, "req-no-room".into(), CameraCaptureMode::Photo).await.unwrap();
    let picture = vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3, 4, 0xFF, 0xD9];
    let meta = CameraCaptureResultMeta {
        request_id: "req-no-room".into(),
        mode: CameraCaptureMode::Photo,
        file_name: "photo.jpg".into(),
        mime: "image/jpeg".into(),
        size: picture.len() as u64,
        width: 1,
        height: 1,
    };
    let sent =
        with_timeout("send a capture", phone.node.send_camera_capture_result(pc_id, meta, picture)).await;
    assert!(sent.is_err(), "so the phone keeps it");
    let saved = wait_for(&mut pc, "the picture, for the clipboard", |e| match e {
        NodeEvent::CameraCaptureReceived { saved_path, .. } => Some(saved_path.clone()),
        _ => None,
    })
    .await;
    assert_eq!(saved, None);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// The phone answers before it reads the files, which takes minutes for many videos:
/// a PC that gave up waiting got them later, in the wrong folder.
#[tokio::test(flavor = "multi_thread")]
async fn asked_for_photos_are_read_after_the_answer_and_go_to_the_chosen_folder() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::PHOTOS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::PHOTOS_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let (first, second) = (phone.dir.path().join("VID_1.mp4"), phone.dir.path().join("VID_2.mp4"));
    let bytes = data(70_000, 21);
    std::fs::write(&first, &bytes).unwrap();
    std::fs::write(&second, &bytes).unwrap();
    {
        let mut map = phone.platform.photos.lock().unwrap();
        map.insert("media:1".into(), first.clone());
        map.insert("media:2".into(), second.clone());
    }
    let folder = pc.dir.path().join("Chosen");
    let ask = |ids: &[&str]| {
        let ids = ids.iter().map(|id| (*id).to_owned()).collect();
        pc.node.fetch_photos_to(phone_id, ids, folder.clone())
    };

    let mut hold = phone.node.hold_at("photos.read");
    let id = with_timeout("answer", ask(&["media:1", "media:2", "media:gone"])).await.expect("answered");
    with_timeout("about to read", hold.reached()).await;
    // Gone between the answer and the reading: the other one still comes.
    std::fs::remove_file(&second).unwrap();
    hold.release();
    let files = wait_transfer(&mut pc, &id, "the one that's left", saved).await;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].parent(), Some(folder.as_path()));
    assert_eq!(std::fs::read(&files[0]).unwrap(), bytes);

    // Nothing left to send: the PC hears so instead of waiting for it.
    let mut hold = phone.node.hold_at("photos.read");
    let id =
        with_timeout("answer", pc.node.fetch_photos_to(phone_id, vec!["media:1".into()], folder.clone()))
            .await
            .expect("answered");
    with_timeout("about to read", hold.reached()).await;
    std::fs::remove_file(&first).unwrap();
    hold.release();
    wait_transfer(&mut pc, &id, "ended", |t| (t.state == TransferState::Cancelled).then_some(())).await;
}

async fn back_up(
    pc: &TestDevice,
    phone: nectarlink_core::DeviceId,
    id: &str,
    to: &std::path::Path,
) -> nectarlink_core::Result<String> {
    pc.node.fetch_photo_for_backup(phone, id.to_owned(), true, to.to_owned()).await
}

/// What a photo backup and the phone it's of tell each other: the phone asks, the PC
/// says how it goes, and what's on its way isn't among the phone's transfers.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_that_shows_its_backup_hears_how_it_goes() {
    use nectarlink_core::{PhotoBackupState, PhotoBackupStep, TimelineKind, TimelineQuery};
    use std::sync::atomic::Ordering;

    const BACKUP: &str = "photos.backup";
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::PHOTOS_SHOW, BACKUP]).await;
    let mut phone = device_with("iPhone", DeviceKind::Phone, &[nectarlink_core::PHOTOS_READ, BACKUP]).await;
    phone.platform.photos_open_slowly.store(true, Ordering::SeqCst);
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    with_timeout("ask", phone.node.photo_backup_now(pc_id)).await.unwrap();
    wait_for(&mut pc, "the phone's wish", |e| match e {
        NodeEvent::PhotoBackupWanted { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    let state = PhotoBackupState {
        step: PhotoBackupStep::Copying,
        videos: true,
        left: 3,
        copied: 7,
        held: 1,
        finished: Some(1_790_000_000),
    };
    with_timeout("tell", pc.node.tell_photo_backup(phone_id, state.clone())).await.unwrap();
    let told = wait_for(&mut phone, "how it goes", |e| match e {
        NodeEvent::PhotoBackup { device, state } if *device == pc_id => Some(state.clone()),
        _ => None,
    })
    .await;
    assert_eq!(told, state);

    // One photo comes, though opening it takes longer than an answer may.
    let path = phone.dir.path().join("IMG_1.HEIC");
    let pixels = data(300_000, 5);
    std::fs::write(&path, &pixels).unwrap();
    phone.platform.photos.lock().unwrap().insert("media:1".into(), path.clone());
    let barrier = Arc::new(std::sync::Barrier::new(2));
    *phone.platform.photo_barrier.lock().unwrap() = Some(barrier.clone());
    let to = pc.dir.path().join("Backup");
    let id =
        with_timeout("the answer, while it's opened", back_up(&pc, phone_id, "media:1", &to)).await.unwrap();
    let opening = barrier.clone();
    tokio::task::spawn_blocking(move || {
        opening.wait();
        opening.wait();
    })
    .await
    .unwrap();
    *phone.platform.photo_barrier.lock().unwrap() = None;
    let files = wait_transfer(&mut pc, &id, "the photo", saved).await;
    assert_eq!(std::fs::read(&files[0]).unwrap(), pixels);
    let mut as_transfer = false;
    let total = wait_for(&mut phone, "it's sent", |e| match e {
        NodeEvent::PhotoBackupSending { device, sent, total, over: true } if *device == pc_id => {
            assert_eq!(sent, total);
            Some(*total)
        }
        NodeEvent::Transfer(_) => {
            as_transfer = true;
            None
        }
        _ => None,
    })
    .await;
    assert_eq!(total, pixels.len() as u64);
    assert!(!as_transfer, "not one of the phone's transfers");
    assert_eq!(*phone.platform.photo_files_done.lock().unwrap(), [path], "its copy can go");
    let entries = phone.node.timeline_page(&TimelineQuery::default()).unwrap().entries;
    assert!(entries.iter().all(|e| e.kind != TimelineKind::Photo), "nothing in the Timeline");

    // A Live Photo brings its video, right after the photo.
    let video = phone.dir.path().join("IMG_1.MOV");
    std::fs::write(&video, data(5_000, 6)).unwrap();
    phone.platform.live_videos.lock().unwrap().insert("media:1".into(), video);
    let id = with_timeout("a Live Photo", back_up(&pc, phone_id, "media:1", &to)).await.unwrap();
    let files = wait_transfer(&mut pc, &id, "both files", saved).await;
    let sizes: Vec<u64> = files.iter().map(|f| std::fs::metadata(f).unwrap().len()).collect();
    assert_eq!(sizes, [300_000, 5_000]);

    // Gone meanwhile: the PC was told it comes, and hears that it doesn't.
    let id = with_timeout("answer", back_up(&pc, phone_id, "media:gone", &to)).await.unwrap();
    wait_transfer(&mut pc, &id, "ended", |t| (t.state == TransferState::Cancelled).then_some(())).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_that_doesnt_show_its_backup_isnt_told() {
    use nectarlink_core::PhotoBackupState;

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::PHOTOS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::PHOTOS_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.tell_photo_backup(phone_id, PhotoBackupState::default()).await.unwrap();
    assert!(matches!(phone.node.photo_backup_now(pc_id).await, Err(Error::Unsupported)));

    // Its backup's photos are in its transfers, as they were.
    let path = phone.dir.path().join("IMG_1.jpg");
    std::fs::write(&path, data(1_000, 1)).unwrap();
    phone.platform.photos.lock().unwrap().insert("media:1".into(), path);
    let id = pc.node.fetch_photos_quietly(phone_id, vec!["media:1".into()]).await.unwrap();
    wait_transfer(&mut phone, &id, "sent", |t| matches!(t.state, TransferState::Done { .. }).then_some(()))
        .await;
}

/// A PC reads a video in parts: only what the phone has, within bounds, and
/// checked again for every read.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_reads_a_video_in_parts() {
    use nectarlink_core::{PHOTO_MAX_READ, PHOTOS_READ, PHOTOS_SHOW, PHOTOS_STREAM};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PHOTOS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[PHOTOS_READ, PHOTOS_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let video = phone.dir.path().join("VID_1.mp4");
    let bytes = data(PHOTO_MAX_READ as usize + 300_000, 3);
    std::fs::write(&video, &bytes).unwrap();
    phone.platform.photos.lock().unwrap().insert("video:1".into(), video.clone());
    let size = bytes.len() as u64;

    let head = with_timeout("the start", pc.node.photo_read(phone_id, "video:1", 0, 1000)).await.unwrap();
    assert_eq!((head.size, &head.data[..]), (size, &bytes[..1000]));
    assert!(head.modified > 0);
    let most = with_timeout("a lot", pc.node.photo_read(phone_id, "video:1", 10, u64::MAX)).await.unwrap();
    assert_eq!(&most.data[..], &bytes[10..10 + PHOTO_MAX_READ as usize], "one read's worth");
    assert_eq!(most.modified, head.modified);
    let tail = with_timeout("the end", pc.node.photo_read(phone_id, "video:1", size - 100, 4096)).await;
    assert_eq!(&tail.unwrap().data[..], &bytes[size as usize - 100..]);
    for past in [size, size + 5, u64::MAX] {
        let past = with_timeout("past it", pc.node.photo_read(phone_id, "video:1", past, 10)).await.unwrap();
        assert!(past.data.is_empty() && past.size == size);
    }

    // Many at once take turns, and all come.
    let many = (0..12u64).map(|i| {
        let node = pc.node.clone();
        tokio::spawn(async move { node.photo_read(phone_id, "video:1", i * 1000, 1000).await })
    });
    for (i, read) in many.collect::<Vec<_>>().into_iter().enumerate() {
        let read = with_timeout("one of many", read).await.unwrap().unwrap();
        assert_eq!(&read.data[..], &bytes[i * 1000..(i + 1) * 1000]);
    }

    // Only what the phone has.
    let gone = pc.node.photo_read(phone_id, "video:2", 0, 10).await;
    assert!(matches!(gone, Err(Error::NotFound)), "{gone:?}");
    let bad = pc.node.photo_read(phone_id, "../VID_1.mp4", 0, 10).await;
    assert!(matches!(bad, Err(Error::Protocol(_))), "{bad:?}");

    // Another file in its place shows by its size or date.
    std::fs::write(&video, &bytes[..5000]).unwrap();
    let other = with_timeout("changed", pc.node.photo_read(phone_id, "video:1", 0, 10)).await.unwrap();
    assert_eq!(other.size, 5000);

    // Each switch `photos.get` goes by stops the next read, and back on it goes on.
    for toggle in ["photos", "files"] {
        phone.node.set_device_toggle(pc_id, toggle, false).unwrap();
        let denied = with_timeout("denied", pc.node.photo_read(phone_id, "video:1", 0, 10)).await;
        assert!(matches!(denied, Err(Error::Denied)), "{toggle}: {denied:?}");
        phone.node.set_device_toggle(pc_id, toggle, true).unwrap();
        with_timeout("again", pc.node.photo_read(phone_id, "video:1", 0, 10)).await.unwrap();
    }
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// The phone hears of the end of every read it opened a video for, at once when the PC
/// doesn't wait any more, though it's still opening it. And a video that's there but can't
/// be read isn't called gone.
#[tokio::test(flavor = "multi_thread")]
async fn the_phone_hears_when_a_read_is_over() {
    use nectarlink_core::{PHOTOS_READ, PHOTOS_SHOW, PHOTOS_STREAM};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PHOTOS_SHOW]).await;
    let mut phone = device_with("iPhone", DeviceKind::Phone, &[PHOTOS_READ, PHOTOS_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let video = phone.dir.path().join("IMG_1.MOV");
    std::fs::write(&video, data(5_000, 3)).unwrap();
    // An iPhone's IDs name no kind.
    let id = "9F983DBA-EC35-42B8-8773-B597CF782EDD:L0:001";
    phone.platform.photos.lock().unwrap().insert(id.into(), video);
    let platform = phone.platform.clone();
    let counts = move || {
        let reads = platform.photo_reads.lock().unwrap();
        (reads.0.len(), reads.1.len())
    };
    let until = |what: &'static str, want: (usize, usize)| {
        let counts = counts.clone();
        with_timeout(what, async move {
            while counts() != want {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
    };

    with_timeout("a part", pc.node.photo_read(phone_id, id, 0, 100)).await.unwrap();
    until("its end", (1, 1)).await;
    let gone = with_timeout("gone", pc.node.photo_read(phone_id, "none", 0, 100)).await;
    assert!(matches!(gone, Err(Error::NotFound)), "{gone:?}");
    until("the end of one that's gone", (2, 2)).await;

    // It takes long, as from the cloud: the PC gives up meanwhile.
    let barrier = Arc::new(std::sync::Barrier::new(2));
    *phone.platform.photo_barrier.lock().unwrap() = Some(barrier.clone());
    let node = pc.node.clone();
    let waiting = tokio::spawn(async move { node.photo_read(phone_id, id, 0, 100).await });
    let opening = barrier.clone();
    tokio::task::spawn_blocking(move || opening.wait()).await.unwrap();
    assert_eq!(counts(), (3, 2));
    waiting.abort();
    until("the PC gave up", (3, 3)).await;
    *phone.platform.photo_barrier.lock().unwrap() = None;
    tokio::task::spawn_blocking(move || barrier.wait()).await.unwrap();
    with_timeout("the next", pc.node.photo_read(phone_id, id, 0, 100)).await.unwrap();
    until("the next one's end", (4, 4)).await;

    *phone.platform.photo_unreadable.lock().unwrap() = Some("the cloud can't be reached".into());
    let unread = with_timeout("unreadable", pc.node.photo_read(phone_id, id, 0, 100)).await;
    assert!(matches!(unread, Err(Error::Protocol(_))), "{unread:?}");
    until("the end of the one that failed", (5, 5)).await;
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A phone reads so many parts for one PC at once, and one more is told that it's busy, not
/// that it isn't allowed. The others come once the phone gets on.
#[tokio::test(flavor = "multi_thread")]
async fn one_read_too_many_hears_that_the_phone_is_busy() {
    use nectarlink_core::{PHOTOS_READ, PHOTOS_SHOW, PHOTOS_STREAM};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PHOTOS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[PHOTOS_READ, PHOTOS_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let video = phone.dir.path().join("VID_1.mp4");
    std::fs::write(&video, data(5000, 3)).unwrap();
    phone.platform.photos.lock().unwrap().insert("video:1".into(), video);
    // The four that have their turn stop as they open the file, and twelve wait behind them.
    let barrier = Arc::new(std::sync::Barrier::new(5));
    *phone.platform.photo_barrier.lock().unwrap() = Some(barrier.clone());
    let mut reads = tokio::task::JoinSet::new();
    for _ in 0..17 {
        let node = pc.node.clone();
        reads.spawn(async move { node.photo_read(phone_id, "video:1", 0, 1000).await });
    }
    let first = with_timeout("one too many", reads.join_next()).await.unwrap().unwrap();
    assert!(matches!(first, Err(Error::Busy)), "{first:?}");

    let meet = || {
        let barrier = barrier.clone();
        tokio::task::spawn_blocking(move || barrier.wait())
    };
    with_timeout("four at the file", meet()).await.unwrap();
    *phone.platform.photo_barrier.lock().unwrap() = None;
    with_timeout("they go on", meet()).await.unwrap();
    let mut came = 0;
    while let Some(read) = with_timeout("the others", reads.join_next()).await {
        assert_eq!(read.unwrap().unwrap().data.len(), 1000);
        came += 1;
    }
    assert_eq!(came, 16);
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A phone from before `photos.stream` is never asked.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_phone_isnt_asked_for_parts() {
    use nectarlink_core::{PHOTOS_READ, PHOTOS_SHOW};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PHOTOS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[PHOTOS_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let part = pc.node.photo_read(phone.node.device_id(), "video:1", 0, 10).await;
    assert!(matches!(part, Err(Error::Unsupported)), "{part:?}");
    assert!(phone.platform.photo_shows.lock().unwrap().is_empty());
}

/// Moving photos to the trash can take a phone a while: everything else goes on meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_delete_of_photos_holds_nothing_up() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::PHOTOS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::PHOTOS_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (node, phone_id) = (pc.node.clone(), phone.node.device_id());
    let ask = async move { node.photos_delete(phone_id, vec!["media:1".into()]).await };
    let (answers, deleted) =
        with_timeout("the delete", answers_during(&pc, &phone, "photo_delete", ask)).await;
    assert!(answers, "the phone answered nothing while it deleted a photo");
    assert_eq!(deleted.unwrap(), 1);
}
