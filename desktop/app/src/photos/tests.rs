// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn a_jpeg_made_to_show_a_photo_is_kept_apart_from_the_photo() {
    let windows: Vec<String> = ["bmp", "gif", "jpeg", "jpg", "png", "svg", "webp"].map(String::from).to_vec();
    let got = |name: &str| PathBuf::from(format!("C:/Users/me/Downloads/{name}"));
    // A HEIC the phone made a JPEG of: for the viewer only.
    assert_eq!(viewed_as(Some("IMG_1.HEIC"), &got("IMG_1.jpg"), &windows), ViewedAs::Shown);
    // From a phone app before 0.1.6, as it is.
    assert_eq!(viewed_as(Some("IMG_1.HEIC"), &got("IMG_1.HEIC"), &windows), ViewedAs::FullUnshown);
    // A JPEG is the photo itself, under a free name too.
    assert_eq!(viewed_as(Some("IMG_2.jpg"), &got("IMG_2 (1).JPG"), &windows), ViewedAs::Full);
    // A PC that reads HEIC (a Mac) keeps it as the photo.
    let mac: Vec<String> = windows.iter().cloned().chain(["heic".to_owned()]).collect();
    assert_eq!(viewed_as(Some("IMG_1.HEIC"), &got("IMG_1.HEIC"), &mac), ViewedAs::Full);
    // Formats not read yet: as before 0.1.6.
    assert_eq!(viewed_as(Some("IMG_1.heic"), &got("IMG_1.heic"), &[]), ViewedAs::Full);
    // No longer listed: never taken for the photo.
    assert_eq!(viewed_as(None, &got("IMG_1.jpg"), &windows), ViewedAs::Shown);
    assert!(can_show("Camera/b.JPG", &windows));
    assert!(
        !can_show("IMG.heic", &windows) && !can_show("no extension", &windows) && !can_show(".jpg", &windows)
    );

    // The viewer shows the JPEG; the photo stays what's opened or dragged out.
    let dir = tempfile::tempdir().unwrap();
    let (photo, shown) = (dir.path().join("full-1.heic"), dir.path().join("shown-1.jpg"));
    std::fs::write(&photo, b"\0\0\0\x18ftypheic").unwrap();
    let mut s = GalleryState::default();
    s.full_files.insert("media:1".into(), photo.clone());
    assert_eq!(full_url_of(&s, "media:1"), crate::icons::file_url(&photo));
    std::fs::write(&shown, b"\xff\xd8\xff\xc0\0\x11\x08\0\x08\0\x08").unwrap();
    s.shown_files.insert("media:1".into(), shown.clone());
    assert_eq!(full_url_of(&s, "media:1"), crate::icons::file_url(&shown));
    assert_eq!(s.full_files["media:1"], photo);
}

#[test]
fn gallery_download_batches_all_items_without_truncation() {
    let mut job = GalleryDownload {
        phone: DeviceId([0; 32]),
        ids: (0..350).map(|index| format!("photo:{index}")).collect(),
        completed: 0,
        processed: 0,
        folder: None,
        moving: false,
        saved_paths: Vec::new(),
        rotation_quarter_turns: 0,
        as_jpeg: false,
    };
    assert_eq!(job.next_batch(), &job.ids[..200]);
    // A failed placement does not change the next request's starting point.
    job.completed = 199;
    job.processed = 200;
    assert_eq!(job.next_batch(), &job.ids[200..]);
    assert_eq!(job.progress("")["completed"], 199);
    job.completed = 349;
    job.processed = 350;
    assert!(job.next_batch().is_empty());
}

#[test]
fn interrupted_copy_leaves_no_partial_photo() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("photo.jpg");
    for existing in [false, true] {
        if existing {
            std::fs::write(&target, b"original").unwrap();
        }
        assert!(
            copy_into_place(&target, |part| {
                std::fs::write(part, b"partial")?;
                Err(std::io::Error::other("copy stopped"))
            })
            .is_err()
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), usize::from(existing));
        if existing {
            assert_eq!(std::fs::read(&target).unwrap(), b"original");
        }
    }
}

#[test]
fn move_save_preserves_source_and_existing_destination_on_failure() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.jpg");
    let target = dir.path().join("target.jpg");
    std::fs::write(&source, b"photo").unwrap();
    std::fs::write(&target, b"existing").unwrap();

    assert!(save_for_move(&source, &target).is_err());
    assert_eq!(std::fs::read(&source).unwrap(), b"photo");
    assert_eq!(std::fs::read(&target).unwrap(), b"existing");

    let target = dir.path().join("target (2).jpg");
    assert!(save_for_move(&dir.path().join("missing.jpg"), &target).is_err());
    assert!(!target.exists());
    save_for_move(&source, &target).unwrap();
    assert_eq!(std::fs::read(target).unwrap(), b"photo");
    assert!(!source.exists());
}

fn all_rows(v: &View) -> &[ItemRow] {
    match &v.rows {
        Rows::All(rows) => rows,
        Rows::Patch { .. } => panic!("expected every row"),
    }
}

fn photo(i: usize) -> PhotoItem {
    PhotoItem {
        id: format!("media:{i}"),
        name: format!("IMG_{i:05}.jpg"),
        date: 1_728_000_000_000 - i as i64 * 60_000,
        size: 1_000,
        width: 4000,
        height: 3000,
        duration: None,
        album: None,
        edited: None,
        live: false,
    }
}

#[test]
fn an_iphones_video_is_known_by_its_length() {
    let iphone = |duration| PhotoItem {
        id: "9F983DBA-EC35-42B8-8773-B597CF782EDD:L0:001".into(),
        duration,
        ..photo(1)
    };
    assert!(is_video(&iphone(Some(4_200))) && !is_video(&iphone(None)));
    // An Android phone may not know how long one is.
    assert!(is_video(&PhotoItem { id: "video:12".into(), ..photo(1) }) && !is_video(&photo(1)));
    assert!(gallery_has_video("video:12") && !gallery_has_video("media:none"));
}

/// A photo at `minute` past local noon on `day` days before a fixed day.
fn photo_on(i: usize, day: i64, minute: i64) -> PhotoItem {
    let noon_utc = (20_000 - day) * DAY_MS + 12 * 3_600_000;
    let date = noon_utc - crate::platform::local_offset_ms(noon_utc) + minute * 60_000;
    PhotoItem { date, ..photo(i) }
}

fn kinds(rows: &[ItemRow]) -> String {
    rows.iter()
        .map(|r| match r.kind {
            CellKind::Photo => 'p',
            CellKind::Gap => '.',
        })
        .collect()
}

#[test]
fn each_day_starts_a_row_of_its_own() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let day_a = (0..5).map(|i| photo_on(i, 0, 10 - i as i64));
    let day_b = (5..7).map(|i| photo_on(i, 2, 10 - i as i64));
    gallery_state(|s| {
        *s = GalleryState {
            status: Status::Ready,
            columns: 4,
            items: day_a.chain(day_b).collect(),
            ..Default::default()
        }
    });
    let shown = all_rows(&view()).to_vec();
    assert_eq!(kinds(&shown), "ppppp...pp");
    assert_eq!(view().photo_count, 7);

    // More of the same day only adds at the end.
    gallery_state(|s| s.items.extend((7..9).map(|i| photo_on(i, 2, 1 - i as i64))));
    let Rows::Patch { keep, changed, appended } = view_since(&shown).rows else { panic!("expected a patch") };
    assert_eq!((keep, changed.len(), kinds(&appended).as_str()), (shown.len(), 0, "pp"));

    // Day B fills its row exactly: a new day needs no gap.
    let shown = all_rows(&view()).to_vec();
    gallery_state(|s| s.items.push(photo_on(9, 5, 0)));
    let Rows::Patch { keep, appended, .. } = view_since(&shown).rows else { panic!("expected a patch") };
    assert_eq!((keep, kinds(&appended).as_str()), (shown.len(), "p"));

    // Without columns, just the photos.
    gallery_state(|s| s.columns = 0);
    assert_eq!(kinds(all_rows(&view())), "pppppppppp");
    gallery_state(|s| *s = GalleryState::default());
}

#[test]
fn a_new_thumbnail_rebuilds_only_its_row() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gallery_state(|s| {
        *s = GalleryState {
            status: Status::Ready,
            items: (0..5_000).map(photo).collect(),
            ..Default::default()
        }
    });
    let shown = all_rows(&view()).to_vec();

    assert_eq!(
        view_since(&shown).rows,
        Rows::Patch { keep: 5_000, changed: Vec::new(), appended: Vec::new() }
    );

    gallery_state(|s| {
        s.thumbs.insert("media:42".into(), PathBuf::from("C:/cache/thumb-42.jpg"));
        s.items.extend((5_000..5_080).map(photo));
    });
    let Rows::Patch { keep, changed, appended } = view_since(&shown).rows else { panic!("expected a patch") };
    assert_eq!(keep, 5_000);
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].0, 42);
    assert!(changed[0].1.thumb.ends_with("thumb-42.jpg"));
    assert_eq!(appended.len(), 80);
    assert_eq!(appended[0].id, "media:5000");
    assert_eq!(appended[0].prev_date, shown[4_999].date);

    // A list that changed order or lost rows is sent whole.
    gallery_state(|s| {
        s.items.remove(0);
    });
    assert!(matches!(view_since(&shown).rows, Rows::All(ref rows) if rows.len() == 5_079));
    gallery_state(|s| *s = GalleryState::default());
}

static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn gallery_view_formats_rows_and_prev_dates() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gallery_state(|s| {
        *s = GalleryState {
            status: Status::Ready,
            album: "bucket:1".into(),
            albums: vec![PhotoAlbum {
                id: "bucket:1".into(),
                name: "Camera".into(),
                count: 2,
                cover: Some("media:2".into()),
            }],
            items: vec![
                PhotoItem {
                    id: "media:2".into(),
                    name: "IMG_0002.jpg".into(),
                    date: 1_710_000_000_000,
                    size: 120_000,
                    width: 1920,
                    height: 1080,
                    duration: None,
                    album: Some("bucket:1".into()),
                    edited: None,
                    live: false,
                },
                PhotoItem {
                    id: "video:1".into(),
                    name: "VID_0001.mp4".into(),
                    date: 1_709_900_000_000,
                    size: 4_500_000,
                    width: 1280,
                    height: 720,
                    duration: Some(14_500),
                    album: Some("bucket:1".into()),
                    edited: None,
                    live: false,
                },
            ],
            more: true,
            ..GalleryState::default()
        };
    });

    let v = view();
    assert_eq!(v.status, Status::Ready);
    assert_eq!(v.album, "bucket:1");
    assert!(v.more);
    assert_eq!(all_rows(&v).len(), 2);
    assert_eq!(all_rows(&v)[0].id, "media:2");
    assert_eq!(all_rows(&v)[0].prev_date, 0);
    assert!(!all_rows(&v)[0].is_video);
    assert_eq!(all_rows(&v)[1].id, "video:1");
    assert_eq!(all_rows(&v)[1].prev_date, 1_710_000_000_000);
    assert!(all_rows(&v)[1].is_video);
    assert_eq!(all_rows(&v)[1].duration, 14_500);
    gallery_state(|s| *s = GalleryState::default());
}

#[test]
fn sharing_leaves_only_the_new_files_with_their_real_names() {
    let root = std::env::temp_dir().join(format!("nl-share-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("share");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("old.jpg"), b"old").unwrap();
    let cached = root.join("full-1234.jpg");
    std::fs::write(&cached, b"new").unwrap();
    let moved = root.join("moved.jpg");
    std::fs::write(&moved, b"two").unwrap();
    let missing = root.join("gone.jpg");

    let copied = stage_for_share(
        &dir,
        vec![(cached.clone(), "IMG_1.jpg".into()), (missing, "IMG_2.jpg".into())],
        true,
    );
    assert_eq!(copied, vec![dir.join("IMG_1.jpg")]);
    assert!(!dir.join("old.jpg").exists());
    assert!(cached.exists(), "the viewer's cached copy stays");

    let staged = stage_for_share(&dir, vec![(moved.clone(), "IMG_3.jpg".into())], false);
    assert_eq!(staged, vec![dir.join("IMG_3.jpg")]);
    assert_eq!(std::fs::read(&staged[0]).unwrap(), b"two");
    assert!(!moved.exists(), "a download isn't left behind in Downloads");
    assert!(!dir.join("IMG_1.jpg").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn free_path_picks_unused_numbered_name() {
    let dir = tempfile::tempdir().unwrap();
    let first = free_path(dir.path(), "IMG_1.jpg");
    assert_eq!(first, dir.path().join("IMG_1.jpg"));
    std::fs::write(&first, b"a").unwrap();

    let second = free_path(dir.path(), "IMG_1.jpg");
    assert_eq!(second, dir.path().join("IMG_1 (2).jpg"));
}

#[test]
fn already_in_folder_recognises_direct_and_canonical_matches() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    let file = dir.path().join("video.mp4");
    std::fs::write(&file, b"v").unwrap();
    let canonical = dir.path().canonicalize().ok();
    assert!(already_in_folder(&file, dir.path(), canonical.as_deref()));
    assert!(already_in_folder(&file, dir.path(), None));

    // Lexically different parent (`dir/sub/..`) forces the canonical path branch.
    let via_parent = sub.join("..").join("video.mp4");
    assert!(!already_in_folder(&via_parent, dir.path(), None));
    assert!(already_in_folder(&via_parent, dir.path(), canonical.as_deref()));

    let other = tempfile::tempdir().unwrap();
    let other_canonical = other.path().canonicalize().ok();
    assert!(!already_in_folder(&file, other.path(), other_canonical.as_deref()));
}

#[test]
fn drag_staging_uses_real_sanitized_filename() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(sanitize_drag_filename("IMG_20261009.jpg", "jpg"), "IMG_20261009.jpg");
    assert_eq!(sanitize_drag_filename("DCIM/Camera/shot:1?.png", "jpg"), "shot_1_.png");
    assert_eq!(sanitize_drag_filename("CON", "jpg"), "_CON.jpg");
    assert_eq!(sanitize_drag_filename("   ", "png"), "photo.png");

    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("full-deadbeef.jpg");
    std::fs::write(&src, b"full-res-bytes").unwrap();
    let thumb = dir.path().join("thumb-deadbeef.jpg");
    std::fs::write(&thumb, b"thumb-bytes").unwrap();

    gallery_state(|s| {
        *s = GalleryState {
            items: vec![
                PhotoItem {
                    id: "media:10".into(),
                    name: "IMG_20261009_1422.jpg".into(),
                    date: 1_710_000_000_000,
                    size: 14,
                    width: 4000,
                    height: 3000,
                    duration: None,
                    album: None,
                    edited: None,
                    live: false,
                },
                PhotoItem {
                    id: "media:11".into(),
                    name: "IMG_20261009_1423.jpg".into(),
                    date: 1_710_000_000_000,
                    size: 11,
                    width: 4000,
                    height: 3000,
                    duration: None,
                    album: None,
                    edited: None,
                    live: false,
                },
            ],
            ..GalleryState::default()
        };
        s.full_files.insert("media:10".into(), src.clone());
        s.thumbs.insert("media:11".into(), thumb.clone());
    });

    let (full, name) = gallery_state(|s| drag_source(s, "media:10")).expect("it's here");
    assert_eq!((full, name.as_str()), (src, "IMG_20261009_1422.jpg"));
    // Only its thumbnail is here: nothing to drag, rather than a small picture
    // that looks like the photo.
    assert_eq!(gallery_state(|s| drag_source(s, "media:11")), None);
    gallery_state(|s| s.drag_wanted = Some("media:11".into()));
    assert_eq!(view().drag_ready, "");
    gallery_state(|s| s.drag_wanted = Some("media:10".into()));
    assert_eq!(view().drag_ready, "media:10");

    gallery_state(|s| *s = GalleryState::default());
}

#[test]
fn grid_thumbs_drain_ahead_of_album_covers_and_pipeline_slots_scale() {
    let mut s = GalleryState { device: Some(DeviceId([1u8; 32])), generation: 7, ..GalleryState::default() };
    s.wanted_album_thumbs.push_back("album:1".into());
    s.wanted_album_thumbs.push_back("album:2".into());
    for i in 0..30 {
        s.wanted_thumbs.push_back(format!("media:{i}"));
    }

    // Total 32 items -> ceil(32/24) = 2 pipeline slots.
    assert_eq!(take_thumb_worker_slot(&mut s), Some((s.device.unwrap(), 7)));
    assert_eq!(take_thumb_worker_slot(&mut s), Some((s.device.unwrap(), 7)));
    assert_eq!(take_thumb_worker_slot(&mut s), None);

    // First batch of 24 comes strictly from visible grid tiles.
    let batch1 = drain_thumb_batch(&mut s, THUMB_BATCH);
    assert_eq!(batch1.len(), THUMB_BATCH);
    assert!(batch1.iter().all(|id| id.starts_with("media:")));

    // Next batch drains the remaining 6 grid tiles first, then the 2 album covers.
    let batch2 = drain_thumb_batch(&mut s, THUMB_BATCH);
    assert_eq!(batch2.len(), 8);
    assert!(batch2[..6].iter().all(|id| id.starts_with("media:")));
    assert_eq!(&batch2[6..], ["album:1", "album:2"]);
}

#[test]
fn open_device_skips_reload_only_when_loaded_or_loading_for_same_device() {
    let dev = DeviceId([2u8; 32]);
    let other = DeviceId([3u8; 32]);

    let ready_with_items = GalleryState {
        device: Some(dev),
        status: Status::Ready,
        items: vec![photo(0)],
        ..Default::default()
    };
    assert!(should_skip_reload(&ready_with_items, dev));
    assert!(!should_skip_reload(&ready_with_items, other));

    let loading = GalleryState { device: Some(dev), status: Status::Loading, ..Default::default() };
    assert!(should_skip_reload(&loading, dev));

    let failed = GalleryState {
        device: Some(dev),
        status: Status::Failed,
        items: vec![photo(0)],
        ..Default::default()
    };
    assert!(!should_skip_reload(&failed, dev));

    let offline = GalleryState {
        device: Some(dev),
        status: Status::Offline,
        items: vec![photo(0)],
        ..Default::default()
    };
    assert!(!should_skip_reload(&offline, dev));

    let empty_ready = GalleryState { device: Some(dev), status: Status::Ready, ..Default::default() };
    assert!(!should_skip_reload(&empty_ready, dev));
}

#[test]
fn open_item_deduplicates_in_flight_requests_and_reuses_cached_file() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dev = DeviceId([4u8; 32]);
    let dir = tempfile::tempdir().unwrap();
    let cached = dir.path().join("VID_0001.mp4");
    std::fs::write(&cached, b"video-bytes").unwrap();

    state(|s| *s = State::default());
    gallery_state(|s| {
        *s = GalleryState::default();
    });

    // No device selected: must not stick in `saving`.
    assert_eq!(prepare_open("video:1"), OpenAction::Busy);
    assert!(gallery_state(|s| !s.saving && s.busy_item.is_none()));

    gallery_state(|s| s.device = Some(dev));
    assert_eq!(prepare_open("video:1"), OpenAction::Fetch(dev));
    assert!(gallery_state(|s| s.saving && s.busy_item.as_deref() == Some("video:1")));

    // Repeated clicks while downloading are ignored.
    assert_eq!(prepare_open("video:1"), OpenAction::Busy);

    // Even if `saving` cleared (e.g. after switching devices), a still-pending
    // open transfer for the same item prevents starting a duplicate fetch.
    clear_open_busy("video:1");
    assert!(gallery_state(|s| !s.saving && s.busy_item.is_none()));
    state(|s| {
        s.pending.insert("tx-1".into(), Intent::Open { item_id: Some("video:1".into()) });
    });
    assert_eq!(prepare_open("video:1"), OpenAction::Busy);

    // Once the file is present locally, opening reuses it without fetching.
    state(|s| *s = State::default());
    gallery_state(|s| {
        s.full_files.insert("video:1".into(), cached.clone());
    });
    assert_eq!(prepare_open("video:1"), OpenAction::Cached(cached));

    state(|s| *s = State::default());
    gallery_state(|s| *s = GalleryState::default());
}

#[test]
fn clear_device_cache_removes_only_target_device_and_resets_gallery() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dev_a = DeviceId([7u8; 32]);
    let dev_b = DeviceId([8u8; 32]);

    let tmp = tempfile::tempdir().unwrap();
    let cache_root = tmp.path().join("photos-thumbs");
    let images_dir = tmp.path().join("images");
    std::fs::create_dir_all(cache_root.join(dev_a.to_string())).unwrap();
    std::fs::create_dir_all(cache_root.join(dev_b.to_string())).unwrap();
    std::fs::create_dir_all(&images_dir).unwrap();

    std::fs::write(cache_root.join(dev_a.to_string()).join("thumb-1.jpg"), b"a").unwrap();
    std::fs::write(cache_root.join(dev_b.to_string()).join("thumb-2.jpg"), b"b").unwrap();
    let preview_a = images_dir.join(format!("photo-{dev_a}-0001.jpg"));
    let preview_b = images_dir.join(format!("photo-{dev_b}-0002.jpg"));
    std::fs::write(&preview_a, b"pa").unwrap();
    std::fs::write(&preview_b, b"pb").unwrap();

    gallery_state(|s| {
        *s = GalleryState {
            device: Some(dev_a),
            status: Status::Ready,
            items: vec![photo(1)],
            albums: vec![PhotoAlbum { id: "cam".into(), name: "Camera".into(), count: 1, cover: None }],
            thumbs: HashMap::from([("media:1".into(), PathBuf::from("thumb-1.jpg"))]),
            more: true,
            generation: 4,
            ..GalleryState::default()
        };
    });

    assert!(gallery_state(|s| reset_gallery_for_offline(s, dev_a)));
    assert!(gallery_state(|s| !reset_gallery_for_offline(s, dev_b)));
    gallery_state(|s| {
        assert_eq!(s.device, Some(dev_a));
        assert_eq!(s.status, Status::Offline);
        assert!(s.items.is_empty());
        assert!(s.albums.is_empty());
        assert!(s.thumbs.is_empty());
        assert!(!s.more);
        assert_eq!(s.generation, 5);
    });

    clear_device_disk_cache_at(&cache_root, &images_dir, dev_a);
    assert!(!cache_root.join(dev_a.to_string()).exists());
    assert!(cache_root.join(dev_b.to_string()).join("thumb-2.jpg").exists());
    assert!(!preview_a.exists());
    assert!(preview_b.exists());

    // Generation changes alone must keep writing thumbnails to disk unless
    // clear-on-disconnect is on AND the device is offline.
    assert!(!should_skip_disk_thumb_write(false, false));
    assert!(!should_skip_disk_thumb_write(false, true));
    assert!(!should_skip_disk_thumb_write(true, false));
    assert!(should_skip_disk_thumb_write(true, true));

    // Startup cleanup clears leftover caches under data_dir before core_host starts.
    let startup_data = tmp.path().join("startup");
    std::fs::create_dir_all(startup_data.join("cache").join("photos-thumbs").join(dev_a.to_string()))
        .unwrap();
    std::fs::create_dir_all(startup_data.join("cache").join("photos").join("drag")).unwrap();
    std::fs::create_dir_all(startup_data.join("cache").join("images")).unwrap();
    std::fs::write(
        startup_data.join("cache").join("photos-thumbs").join(dev_a.to_string()).join("thumb-9.jpg"),
        b"t",
    )
    .unwrap();
    std::fs::write(startup_data.join("cache").join("photos").join("drag").join("x.jpg"), b"d").unwrap();
    std::fs::write(startup_data.join("cache").join("images").join("photo-stale.jpg"), b"p").unwrap();
    std::fs::write(startup_data.join("cache").join("images").join("app-icon.png"), b"a").unwrap();
    clear_cache_at(&startup_data);
    assert!(!startup_data.join("cache").join("photos-thumbs").exists());
    assert!(!startup_data.join("cache").join("photos").join("drag").exists());
    assert!(!startup_data.join("cache").join("images").join("photo-stale.jpg").exists());
    assert!(startup_data.join("cache").join("images").join("app-icon.png").exists());

    gallery_state(|s| *s = GalleryState::default());
}

#[test]
fn finished_download_stays_visible_until_dismissed_and_never_blocks_new_work() {
    let phone = DeviceId([7; 32]);
    let dir = PathBuf::from("/tmp/nectarlink-photos-test");
    let saved = vec![dir.join("IMG_1.jpg"), dir.join("IMG_2.jpg")];
    let job = GalleryDownload {
        phone,
        ids: vec!["media:1".into(), "media:2".into()],
        completed: 2,
        processed: 2,
        folder: Some(dir.clone()),
        moving: false,
        saved_paths: saved.clone(),
        rotation_quarter_turns: 0,
        as_jpeg: false,
    };

    // While running, the download is active and cannot be dismissed.
    let mut state = GalleryState { download: Some(job.progress("tx-1")), ..GalleryState::default() };
    assert!(state.has_active_download());
    assert_eq!(state.download.as_ref().unwrap()["done"], false);
    assert!(!dismiss_finished_download(&mut state));
    assert!(state.download.is_some());

    // When finished, the card payload remains populated with done=true and
    // canShowFiles=true, while has_active_download() becomes false so new
    // saves/copies aren't blocked.
    state.download = Some(job.finished(false, None));
    state.finished_download = Some((dir, saved));
    assert!(!state.has_active_download());
    let done = state.download.as_ref().unwrap();
    assert_eq!(done["done"], true);
    assert_eq!(done["stopped"], false);
    assert_eq!(done["completed"], 2);
    assert_eq!(done["total"], 2);
    assert_eq!(done["canShowFiles"], true);
    assert_eq!(done["statusText"], "");

    // Dismissing clears both the card payload and saved file paths.
    assert!(dismiss_finished_download(&mut state));
    assert!(state.download.is_none());
    assert!(state.finished_download.is_none());
    assert!(!dismiss_finished_download(&mut state));
}

/// An iPhone sleeps the moment its app is left: what it was sending waits.
#[test]
fn a_save_waits_for_a_phone_that_fell_asleep() {
    let phone = DeviceId([9; 32]);
    let job = GalleryDownload {
        phone,
        ids: (0..300).map(|n| format!("media:{n}")).collect(),
        completed: 200,
        processed: 200,
        folder: None,
        moving: false,
        saved_paths: Vec::new(),
        rotation_quarter_turns: 0,
        as_jpeg: true,
    };
    let mut s = GalleryState { download: Some(job.progress("tx-1")), ..GalleryState::default() };
    assert_eq!(s.download.as_ref().unwrap()["waiting"], false);
    put_aside(&mut s, job.clone());
    let shown = s.download.as_ref().unwrap();
    assert_eq!(
        (&shown["waiting"], &shown["done"], &shown["completed"]),
        (&json!(true), &json!(false), &json!(200))
    );
    assert!(s.has_active_download(), "nothing else is saved meanwhile");
    assert!(!dismiss_finished_download(&mut s));
    // It goes on with what's left, for the phone it was for.
    assert!(s.held.take_if(|held| held.phone == DeviceId([1; 32])).is_none());
    let held = s.held.take_if(|held| held.phone == phone).unwrap();
    assert_eq!(held.next_batch(), &job.ids[200..]);
}

#[test]
fn thumbnails_cut_off_by_sleep_are_wanted_again() {
    let ids = |list: &[&str]| list.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
    let mut s = GalleryState { wanted_thumbs: ids(&["c", "d"]).into(), ..GalleryState::default() };
    give_back_thumbs(&mut s, ids(&["a", "b", "c"]), true);
    assert_eq!(s.wanted_thumbs, ids(&["a", "b", "c", "d"]));
    assert!(s.failed_thumbs.is_empty());
    // A phone that answered it can't isn't asked for the same ones again.
    give_back_thumbs(&mut s, ids(&["x"]), false);
    assert!(s.failed_thumbs.contains("x") && !s.wanted_thumbs.contains(&"x".to_owned()));
}

#[test]
fn a_sleeping_phones_photos_stay_listed() {
    let dir = tempfile::tempdir().unwrap();
    assert!(Seen::read(dir.path()).is_none());
    let mut shown = GalleryState {
        status: Status::Ready,
        limited: true,
        items: (0..500)
            .map(|i| PhotoItem { album: (i % 2 == 0).then(|| "cam".into()), ..photo(i) })
            .collect(),
        albums: vec![PhotoAlbum { id: "cam".into(), name: "Camera".into(), count: 250, cover: None }],
        ..GalleryState::default()
    };
    Seen::of(&shown).unwrap().write(dir.path()).unwrap();

    // The app starts again while the phone is asleep.
    let mut s = GalleryState { status: Status::Offline, ..GalleryState::default() };
    Seen::read(dir.path()).unwrap().show(&mut s);
    assert_eq!((s.items.len(), s.albums.len(), s.limited, s.more), (400, 1, true, false));
    assert_eq!(s.items[0], photo_in("cam", 0));
    let mut s = GalleryState { status: Status::Offline, album: "cam".into(), ..GalleryState::default() };
    Seen::read(dir.path()).unwrap().show(&mut s);
    assert_eq!(s.items.len(), 200);

    // One album, or a list that isn't the phone's, doesn't take the place of all photos.
    shown.album = "cam".into();
    assert!(Seen::of(&shown).is_none());
    (shown.album, shown.status) = (String::new(), Status::Offline);
    assert!(Seen::of(&shown).is_none());
    std::fs::write(dir.path().join("seen.json"), b"{").unwrap();
    assert!(Seen::read(dir.path()).is_none());
}

fn photo_in(album: &str, i: usize) -> PhotoItem {
    PhotoItem { album: Some(album.into()), ..photo(i) }
}

#[cfg(windows)]
#[test]
fn rotated_clipboard_staging_leaves_source_intact_and_rotates_bitmap() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("wide.png");
    let wide = crate::platform::image::Bitmap { width: 4, height: 2, bgra: [255, 0, 0, 255].repeat(8) };
    let png = crate::platform::image::encode_png(&wide).unwrap();
    std::fs::write(&src, &png).unwrap();

    let (_tmp, paths, dib) = stage_clipboard_files(std::slice::from_ref(&src), 1).expect("staged");
    assert_eq!(paths.len(), 1);
    // Non-JPEG file bytes stay untouched.
    assert_eq!(std::fs::read(&paths[0]).unwrap(), png);
    assert_eq!(std::fs::read(&src).unwrap(), png);
    // Clipboard DIBv5 bitmap is rotated 90° CW: 4x2 -> 2x4.
    let dib = dib.expect("dibv5");
    let decoded =
        crate::platform::image::decode(&crate::platform::image::bmp_from_dib(&dib).unwrap()).unwrap();
    assert_eq!((decoded.width, decoded.height), (2, 4));
}

#[cfg(windows)]
#[test]
fn rotated_clipboard_staging_patches_jpeg_exif_without_touching_source() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("photo.jpg");
    // Minimal JPEG (SOI + SOS + dummy scan + EOI); WIC won't decode pixels,
    // but file staging still copies (not hard-links) and patches EXIF cleanly.
    let bare_jpeg =
        [0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0xAA, 0xBB, 0xFF, 0xD9];
    std::fs::write(&src, bare_jpeg).unwrap();

    let (_tmp, paths, _dib) = stage_clipboard_files(std::slice::from_ref(&src), 1).expect("staged");
    assert_eq!(paths.len(), 1);
    assert_eq!(std::fs::read(&src).unwrap(), bare_jpeg, "source file must remain untouched");
    assert_eq!(crate::photo_exif::read_jpeg_orientation(&std::fs::read(&paths[0]).unwrap()), Some(6));
}

#[cfg(windows)]
#[test]
fn a_turned_photo_keeps_the_mark_of_a_received_file() {
    let dir = tempfile::tempdir().unwrap();
    let photo = dir.path().join("IMG_1.jpg");
    // The smallest JPEG the rotation takes: start, a scan, end.
    std::fs::write(
        &photo,
        [0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0xAA, 0xBB, 0xFF, 0xD9],
    )
    .unwrap();
    nectarlink_core::mark_from_elsewhere(&photo);
    let zone = |path: &Path| {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        std::fs::read_to_string(stream).ok()
    };
    let Some(mark) = zone(&photo) else {
        return; // A volume without alternate data streams takes no mark.
    };
    rotate_received(&photo, 1);
    assert_eq!(crate::photo_exif::read_jpeg_orientation(&std::fs::read(&photo).unwrap()), Some(6));
    assert_eq!(zone(&photo), Some(mark));
}

#[test]
fn a_photo_edited_on_the_phone_leaves_nothing_of_the_old_version() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let phone = DeviceId([0x77; 32]);
    let dir = tempfile::tempdir().unwrap();
    let id = "media:cropped";
    let shot = PhotoItem { id: id.into(), size: 900, ..photo(1) };
    let unlisted = cache_key(phone, id);
    note_items(phone, std::slice::from_ref(&shot));
    let before = cache_key(phone, id);
    assert_ne!(before, unlisted, "named after the version once it's known");
    note_items(phone, std::slice::from_ref(&shot));
    assert_eq!(cache_key(phone, id), before, "listed again as it was");

    let other = cache_key(phone, "media:other");
    let names = [
        format!("thumb-{before}.jpg"),
        format!("full-{before}.jpg"),
        // As versions before 0.1.8 named it.
        format!("full-{:016x}.jpg", fingerprint(id)),
        format!("thumb-{other}.jpg"),
    ];
    for name in &names {
        std::fs::write(dir.path().join(name), b"x").unwrap();
    }
    gallery_state(|s| {
        *s = GalleryState { device: Some(phone), items: vec![shot.clone()], ..GalleryState::default() };
        s.thumbs.insert(id.into(), dir.path().join(&names[0]));
        s.full_files.insert(id.into(), dir.path().join(&names[1]));
    });

    // Cropped on the phone: the same ID, another size.
    note_items_in(|| dir.path().to_path_buf(), phone, &[PhotoItem { size: 400, ..shot }]);
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, [std::ffi::OsString::from(&names[3])], "what was cropped away is gone");
    assert_ne!(cache_key(phone, id), before);
    gallery_state(|s| {
        assert!(s.thumbs.is_empty() && s.full_files.is_empty(), "Share and Open ask the phone again");
        *s = GalleryState::default();
    });
}

#[test]
fn thumbnails_dont_push_each_other_out_with_full_photos() {
    let names = ["thumb-1.jpg", "full-1.jpg", "thumb-2.jpg", "thumb-3.jpg", "full-2.jpg", "shown-3.jpg"];
    let newest_first: Vec<PathBuf> = names.iter().map(PathBuf::from).collect();
    let over = over_the_limit(&newest_first, 2, 1);
    assert_eq!(over, ["thumb-3.jpg", "full-2.jpg", "shown-3.jpg"].map(PathBuf::from));
}

#[test]
fn move_is_refused_before_copying_unless_the_phone_sends_whole_photos() {
    let why = |caps: &[&str]| super::actions::why_not_move(|cap| caps.contains(&cap));
    let all_files = why(&["photos.trash-check", "photos.place"]).expect("nothing can be trashed");
    // 0.1.7 and a phone that can't read the place: with or without a way to the trash.
    let place = why(&["photos.trash-check", "photos.trash"]).expect("the place would be lost");
    assert_ne!(place, all_files);
    assert_eq!(why(&["photos.trash-check", "photos.delete.ask"]).as_ref(), Some(&place));
    assert_eq!(why(&["photos.trash-check"]).as_ref(), Some(&place));
    // Older than that.
    let old = why(&[]).expect("too old to say");
    assert!(old != place && old != all_files);
    assert_eq!(why(&["photos.trash-check", "photos.place", "photos.trash"]), None);
    assert_eq!(why(&["photos.trash-check", "photos.place", "photos.delete.ask"]), None);
}
