// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::identity::PlainKeyProtector;

/// A test key protector that XORs with a non-zero key so we can verify
/// plaintext never appears on disk.
struct XorKeyProtector;

impl KeyProtector for XorKeyProtector {
    fn id(&self) -> u8 {
        99
    }
    fn protect(&self, plaintext: &[u8]) -> std::io::Result<Vec<u8>> {
        Ok(plaintext.iter().map(|b| b ^ 0xA5).collect())
    }
    fn unprotect(&self, sealed: &[u8]) -> std::io::Result<Vec<u8>> {
        Ok(sealed.iter().map(|b| b ^ 0xA5).collect())
    }
}

fn sent(device_name: &str, timestamp: i64) -> ClipboardHistoryEntry {
    ClipboardHistoryEntry {
        id: "clip_00000001".into(),
        kind: ClipboardItemKind::Text,
        text: "hello".into(),
        mime: None,
        device_name: device_name.into(),
        device_id: None,
        incoming: false,
        timestamp,
        pinned: false,
    }
}

#[test]
fn one_copy_sent_to_several_devices_names_them_all() {
    let pixel = sent("Pixel", 1_000);
    assert_eq!(merged_device_name(&pixel, "Galaxy Tab", false, 1_001), "Pixel, Galaxy Tab");
    let both = sent("Pixel, Galaxy Tab", 1_001);
    assert_eq!(merged_device_name(&both, "Pixel", false, 1_002), "Pixel, Galaxy Tab", "each once");
    assert_eq!(merged_device_name(&both, "Desk PC", false, 1_003), "Pixel, Galaxy Tab, Desk PC");
    // A queued send that goes once the device is back, within two minutes.
    assert_eq!(merged_device_name(&pixel, "Galaxy Tab", false, 1_000 + SAME_SEND_SECS), "Pixel, Galaxy Tab");
}

#[test]
fn otherwise_a_clip_names_the_device_it_went_to_or_came_from_this_time() {
    let pixel = sent("Pixel", 1_000);
    assert_eq!(
        merged_device_name(&pixel, "Galaxy Tab", false, 1_001 + SAME_SEND_SECS),
        "Galaxy Tab",
        "copied again later"
    );
    assert_eq!(merged_device_name(&pixel, "Galaxy Tab", true, 1_001), "Galaxy Tab", "received");
    let received = ClipboardHistoryEntry { incoming: true, ..sent("Pixel", 1_000) };
    assert_eq!(merged_device_name(&received, "Galaxy Tab", false, 1_001), "Galaxy Tab", "copied here after");
    assert_eq!(merged_device_name(&sent("", 1_000), "Pixel", false, 1_001), "Pixel");
    assert_eq!(merged_device_name(&pixel, "Galaxy Tab", false, 999), "Galaxy Tab", "the clock went back");
}

#[test]
fn a_copy_sent_to_two_devices_is_kept_once_naming_both() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
    assert!(store.record_text("copied on this PC", "Pixel", false));
    assert!(store.record_text("copied on this PC", "Galaxy Tab", false));
    let png = [0x89, b'P', b'N', b'G', 1, 2, 3];
    assert!(store.record_image("image/png", &png, "Pixel", false));
    assert!(store.record_image("image/png", &png, "Galaxy Tab", false));
    let list = store.list(None);
    assert_eq!(list.len(), 2);
    assert!(list.iter().all(|entry| entry.device_name == "Pixel, Galaxy Tab" && !entry.incoming), "{list:?}");

    // The same text coming back from a phone says where it came from.
    assert!(store.record_text("copied on this PC", "Pixel", true));
    let text = store.list(None).into_iter().find(|entry| entry.kind == ClipboardItemKind::Text).unwrap();
    assert_eq!((text.device_name.as_str(), text.incoming), ("Pixel", true));
}

#[test]
fn a_received_clip_remembers_its_device() {
    let dir = tempfile::tempdir().unwrap();
    let pixel = DeviceId([7; 32]);
    let tab = DeviceId([8; 32]);
    {
        let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
        assert!(store.record_text("copied on this PC", "Pixel", false));
        assert!(store.record_received_text("from the phone", "Pixel", pixel).is_some());
        assert!(store.record_received_image("image/png", b"photo", "Pixel", pixel).is_some());
        // Sending it on from here still says where it came from.
        assert!(store.record_text("from the phone", "Galaxy Tab", false));
        // Received again from another device, it is that device's now.
        assert!(store.record_received_image("image/png", b"photo", "Galaxy Tab", tab).is_some());
    }
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
    let device = |text: &str, kind: ClipboardItemKind| {
        store.list(None).into_iter().find(|e| e.text == text && e.kind == kind).unwrap().device_id
    };
    assert_eq!(device("copied on this PC", ClipboardItemKind::Text), None);
    assert_eq!(device("from the phone", ClipboardItemKind::Text), Some(pixel));
    assert_eq!(device("", ClipboardItemKind::Image), Some(tab));
}

#[test]
fn clips_stored_before_devices_were_kept_still_load() {
    let plain = br#"{"items":[{"id":"clip_00000001","text":"old note","device_name":"Pixel","incoming":true,"timestamp":1}]}"#;
    let state = parse_stored_state(plain).unwrap();
    assert_eq!(state.items.len(), 1);
    assert_eq!(state.items[0].entry.device_id, None);
    assert_eq!(state.items[0].entry.device_name, "Pixel");
}

#[test]
fn an_unreadable_index_waits_before_retrying_and_preserves_pins() {
    let dir = tempfile::tempdir().unwrap();
    let open = || ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    let store = open();
    let (id, _) = store.record_text_with_id("keep this", "PC", false).unwrap();
    assert!(store.set_pinned(&id, true));
    drop(store);
    let path = dir.path().join(INDEX_FILE);
    let original = fs::read(&path).unwrap();
    fs::write(&path, b"unreadable").unwrap();
    let store = open();
    assert!(store.set_enabled(true).is_err());
    assert!(!store.record_image("image/png", b"image", "PC", false));
    assert_eq!(fs::read(&path).unwrap(), b"unreadable");
    fs::write(&path, original).unwrap();
    assert!(!store.enabled());
    store.state.lock().unwrap().index_read = IndexRead::Failed(
        Instant::now().checked_sub(READ_RETRY).expect("the clock has run longer than the retry wait"),
    );
    assert!(store.record_text("new clip", "PC", false));
    assert!(open().entry(&id).unwrap().pinned);
}

#[test]
fn clearing_an_unreadable_history_deletes_it_and_starts_fresh() {
    let dir = tempfile::tempdir().unwrap();
    let open = || ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    assert!(open().record_text("old clip", "PC", false));
    fs::write(dir.path().join(INDEX_FILE), b"unreadable").unwrap();
    let store = open();
    store.clear().unwrap();
    let mut left: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().map(|file| file.file_name()).collect();
    left.retain(|name| *name != CHOICES_FILE && *name != KEY_FILE);
    assert!(left.is_empty(), "nothing is kept aside: {left:?}");
    assert!(store.record_text("new clip", "PC", false), "it was on before");
    assert_eq!(store.list(None).len(), 1);
}

/// Seals like [`XorKeyProtector`], but opens nothing: a key store that lost its key.
struct LostKeyProtector;

impl KeyProtector for LostKeyProtector {
    fn id(&self) -> u8 {
        99
    }
    fn protect(&self, plaintext: &[u8]) -> std::io::Result<Vec<u8>> {
        Ok([b"new:".as_slice(), plaintext].concat())
    }
    fn unprotect(&self, sealed: &[u8]) -> std::io::Result<Vec<u8>> {
        sealed.strip_prefix(b"new:").map(<[u8]>::to_vec).ok_or_else(|| std::io::Error::other("another key"))
    }
}

#[test]
fn with_a_new_device_key_a_history_that_cant_be_opened_makes_way_for_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    let (id, _) = store.record_text_with_id("keep this", "PC", false).unwrap();
    assert!(store.record_image("image/png", b"picture", "PC", false));
    drop(store);

    // The key store still opens it: nothing changes.
    set_aside_unreadable(dir.path(), Arc::new(XorKeyProtector));
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    assert_eq!(store.entry(&id).unwrap().text, "keep this");
    drop(store);

    let open = || ClipboardHistoryStore::open(dir.path(), Arc::new(LostKeyProtector));
    assert!(!open().record_text("lost", "PC", false), "it can't be opened, so nothing is recorded");
    set_aside_unreadable(dir.path(), Arc::new(LostKeyProtector));
    assert!(open().record_text("new clip", "PC", false));
    let store = open();
    assert_eq!(store.list(None).len(), 1, "it's kept over a restart");
    let bad = |name: &str| dir.path().join(format!("{name}.bad"));
    assert!(bad(INDEX_FILE).exists() && bad(KEY_FILE).exists());
    assert!(!dir.path().join(IMAGES_DIR).exists());

    store.clear().unwrap();
    assert!(!bad(INDEX_FILE).exists() && !bad(KEY_FILE).exists(), "clearing leaves no old clips");
}

#[test]
fn a_new_device_key_replaces_a_lost_history_key_without_a_history() {
    let dir = tempfile::tempdir().unwrap();
    set_aside_unreadable(dir.path(), Arc::new(LostKeyProtector));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0, "a new device has nothing to move");
    fs::write(dir.path().join(KEY_FILE), b"sealed before").unwrap();
    set_aside_unreadable(dir.path(), Arc::new(LostKeyProtector));
    let open = || ClipboardHistoryStore::open(dir.path(), Arc::new(LostKeyProtector));
    assert!(open().record_text("new clip", "PC", false));
    assert_eq!(open().list(None).len(), 1);
}

#[test]
fn clearing_an_unreadable_history_keeps_what_the_user_chose() {
    let dir = tempfile::tempdir().unwrap();
    let open = || ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    let store = open();
    store.set_policy(true, 25, 3600).unwrap();
    store.set_move_to_top(false).unwrap();
    store.set_enabled(false).unwrap();
    drop(store);
    fs::write(dir.path().join(INDEX_FILE), b"unreadable").unwrap();
    let store = open();
    store.clear().unwrap();
    for store in [store, open()] {
        assert!(!store.enabled() && !store.move_to_top());
        assert_eq!(store.policy(), (true, 25, 3600));
        assert!(!store.record_text("new clip", "PC", false));
    }
}

#[test]
fn clearing_an_unreadable_history_of_an_older_version_leaves_it_off() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(INDEX_FILE), b"unreadable").unwrap();
    let open = || ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    let store = open();
    store.clear().unwrap();
    assert!(!store.enabled() && !open().enabled(), "it may have been off");
    store.set_enabled(true).unwrap();
    assert!(store.record_text("new clip", "PC", false) && open().enabled());
}

#[test]
fn a_history_that_takes_the_place_of_one_set_aside_starts_off_unless_the_choices_are_known() {
    let dir = tempfile::tempdir().unwrap();
    let open = || ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    let index = dir.path().join(INDEX_FILE);
    fs::write(&index, b"sealed with another key").unwrap();
    state_file::set_aside(&index);
    assert!(!open().enabled() && !open().record_text("new clip", "PC", false), "it may have been off");
    let store = open();
    store.set_enabled(true).unwrap();
    assert!(store.record_text("new clip", "PC", false) && open().enabled());

    // Known: it was on, with a limit of its own.
    store.set_policy(false, 25, 3600).unwrap();
    drop(store);
    state_file::set_aside(&index);
    assert!(open().list(None).is_empty() && open().enabled());
    assert_eq!(open().policy(), (false, 25, 3600));
}

#[test]
fn a_clip_that_was_on_its_way_while_clips_were_cleared_isnt_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    for clear in [
        |s: &ClipboardHistoryStore| s.clear().unwrap(),
        |s: &ClipboardHistoryStore| {
            s.clear_recent(None).unwrap();
        },
    ] {
        let began = store.began();
        clear(&store);
        assert!(store.record_text_from("text", "PC", false, None, began).is_none());
        assert!(store.record_image_from("image/png", b"picture", ("PC", None), false, began).is_none());
        assert!(store.record_text("later", "PC", false));
    }
}

#[test]
fn a_picture_that_took_a_while_is_listed_by_when_it_was_copied() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    let mut began = store.began();
    began.at -= 30;
    assert!(store.record_text("copied after it", "PC", false));
    store.record_image_from("image/png", b"picture", ("PC", None), false, began).unwrap();
    let kinds: Vec<_> = store.list(None).into_iter().map(|clip| clip.kind).collect();
    assert_eq!(kinds, [ClipboardItemKind::Text, ClipboardItemKind::Image]);
}

#[test]
fn leftovers_go_when_the_history_opens() {
    let dir = tempfile::tempdir().unwrap();
    let open = || ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    let (kept, _) = open().record_image_with_id("image/png", b"kept", "Pixel", true).unwrap();
    // Cleared while it couldn't be read, by an earlier version.
    let aside = dir.path().join("clipboard_history.unreadable-1760000000000000000");
    fs::write(&aside, b"old clips").unwrap();
    let stray = dir.path().join(IMAGES_DIR).join("clip_00000099.enc");
    fs::write(&stray, b"never noted").unwrap();
    let store = open();
    assert!(!aside.exists() && !stray.exists());
    assert_eq!(store.image_bytes(&kept).unwrap().1, b"kept");

    // While the history itself can't be read, nobody knows which pictures are strays.
    let index = fs::read(dir.path().join(INDEX_FILE)).unwrap();
    fs::write(dir.path().join(INDEX_FILE), b"unreadable").unwrap();
    drop(open());
    fs::write(dir.path().join(INDEX_FILE), index).unwrap();
    assert_eq!(open().image_bytes(&kept).unwrap().1, b"kept");
}

#[test]
fn stores_encrypted_at_rest_and_excludes_otps() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));

    // OTPs (both full messages and bare codes) are never stored.
    assert!(!store.record_text("Your verification code is 482913", "Pixel", true));
    assert!(!store.record_text("482913", "Pixel", true));
    assert!(!store.record_text("G-482913", "Pixel", true));
    assert!(store.list(None).is_empty());

    // Normal text and images are stored encrypted.
    assert!(store.record_text("secret meeting notes", "Pixel", true));
    let png = b"\x89PNG\r\n\x1a\nfake-image-payload";
    assert!(store.record_image("image/png", png, "Desktop", false));

    // Verify disk files do not contain plaintext.
    let raw_index = fs::read(dir.path().join(INDEX_FILE)).unwrap();
    assert!(
        !String::from_utf8_lossy(&raw_index).contains("secret meeting notes"),
        "index must be encrypted on disk"
    );
    let items = store.list(None);
    assert_eq!(items.len(), 2);
    let img_item = items.iter().find(|i| i.kind == ClipboardItemKind::Image).unwrap();
    let raw_img = fs::read(store.image_path(&img_item.id)).unwrap();
    assert_ne!(raw_img, png, "image must be encrypted on disk");

    // Re-opening decrypts both text and image.
    let reopened = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    assert_eq!(reopened.list(None).len(), 2);
    let (mime, decrypted) = reopened.image_bytes(&img_item.id).unwrap();
    assert_eq!(mime, "image/png");
    assert_eq!(decrypted, png);
}

#[test]
fn manual_pin_order_survives_new_clips_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    let (first, _) = store.record_text_with_id("first note", "PC", false).unwrap();
    let (second, _) = store.record_text_with_id("second note", "PC", false).unwrap();
    assert!(store.set_pinned(&first, true));
    assert!(store.set_pinned(&second, true));
    drop(store);

    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    assert_eq!(store.list(None)[0].id, second);
    assert!(store.move_pinned(&first, Some(&second)).is_ok());
    assert!(store.record_text("second note", "Phone", true));
    let (recent, _) = store.record_text_with_id("recent note", "PC", false).unwrap();
    assert!(matches!(store.move_pinned(&first, Some(&recent)), Err(Error::NotFound)));
    drop(store);

    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    let ids: Vec<_> = store.list(None).into_iter().map(|clip| clip.id).collect();
    assert_eq!(ids, vec![first.clone(), second.clone(), recent]);
    store.move_pinned(&first, None).unwrap();
    assert_eq!(store.list(None)[0].id, second);
}

#[test]
fn edit_and_clear_recent_preserve_saved_pins() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    let (text, _) = store.record_text_with_id("original note", "PC", false).unwrap();
    let (pinned_image, _) = store.record_image_with_id("image/png", b"pinned image", "PC", false).unwrap();
    let (recent_image, _) = store.record_image_with_id("image/png", b"recent image", "PC", false).unwrap();
    assert!(store.set_pinned(&text, true));
    assert!(store.set_pinned(&pinned_image, true));
    let oversized = "a".repeat(nectarlink_protocol::messages::CLIP_MAX_BYTES + 1);
    assert!(matches!(store.edit_text(&text, &oversized), Err(Error::TooLarge)));
    assert!(matches!(store.edit_text(&text, "482913"), Err(Error::Denied)));
    assert!(matches!(store.edit_text(&pinned_image, "note"), Err(Error::Denied)));
    assert!(store.edit_text(&text, "updated note").unwrap().is_empty());
    assert_eq!(store.clear_recent(None).unwrap(), vec![recent_image.clone()]);
    assert!(!store.image_path(&recent_image).exists());
    drop(store);

    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    assert_eq!(store.list(None).len(), 2);
    let edited = store.entry(&text).unwrap();
    assert_eq!(edited.text, "updated note");
    assert!(edited.pinned);
    assert_eq!(store.image_bytes(&pinned_image).unwrap().1.as_slice(), b"pinned image");

    let (recorded_again, _) = store.record_image_with_id("image/png", b"recent image", "PC", false).unwrap();
    assert_ne!(recorded_again, recent_image);
    assert!(store.image_bytes(&recorded_again).is_some());
}

#[test]
fn queued_clips_remember_whether_to_skip_history() {
    use crate::QueuePayload;

    let old = r#"{"type":"clipboard","text":"queued clip"}"#;
    let payload = serde_json::from_str::<QueuePayload>(old).unwrap();
    assert!(matches!(payload, QueuePayload::Clipboard { skip_history: false, no_history: false, .. }));

    let payload = QueuePayload::ClipboardImage {
        mime: "image/png".into(),
        width: 30,
        height: 30,
        skip_history: true,
        no_history: true,
        asked: false,
    };
    let saved = serde_json::to_vec(&payload).unwrap();
    assert_eq!(serde_json::from_slice::<QueuePayload>(&saved).unwrap(), payload);
}

#[test]
fn policy_persists_and_never_evicts_pins() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
    let (first, _) = store.record_text_with_id("first pin", "PC", false).unwrap();
    let (second, _) = store.record_text_with_id("second pin", "PC", false).unwrap();
    assert!(store.set_pinned(&first, true));
    assert!(store.set_pinned(&second, true));
    let (older, _) = store.record_text_with_id("older clip", "PC", false).unwrap();
    let (recent, _) = store.record_text_with_id("recent clip", "PC", false).unwrap();
    assert_eq!(store.removed_by_policy(1, 0), 1, "counted before it's applied");
    assert_eq!(store.list(None).len(), 4);
    assert_eq!(store.set_policy(true, 1, 0).unwrap(), vec![older]);
    assert!(!store.record_text("private note", "PC", false));
    assert!(!store.record_image("image/png", b"private image", "PC", true));
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
    assert_eq!(store.policy(), (true, 1, 0));
    let kept: Vec<_> = store.list(None).into_iter().map(|clip| clip.id).collect();
    assert_eq!(kept.len(), 3, "both pins and the newest clip: pins don't use up the limit");
    assert!(kept.contains(&recent));
    store.set_policy(false, 4, 3600).unwrap();
    assert!(store.record_text("normal note", "PC", false));
    store.clear().unwrap();
    let reopened = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
    assert_eq!(reopened.policy(), (false, 4, 3600));
}

#[test]
fn range_clear_and_shorter_retention_keep_pins() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
    let (old, _) = store.record_text_with_id("old clip", "PC", false).unwrap();
    let (pin, _) = store.record_text_with_id("pin clip", "PC", false).unwrap();
    let (recent, _) = store.record_text_with_id("recent clip", "PC", false).unwrap();
    assert!(store.set_pinned(&pin, true));
    let old_at = now_unix() - 7200;
    {
        let mut state = store.state.lock().unwrap();
        state.items.iter_mut().find(|i| i.entry.id == old).unwrap().entry.timestamp = old_at;
    }
    assert_eq!(store.next_expiry(), Some(old_at + MAX_CLIPBOARD_AGE_SECS + 1));
    assert_eq!(store.clear_recent(Some(now_unix() - 900)).unwrap(), vec![recent]);
    assert_eq!(store.removed_by_policy(50, 3600), 1);
    assert_eq!(store.set_policy(false, 50, 3600).unwrap(), vec![old]);
    assert_eq!(store.list(None)[0].id, pin);
    assert_eq!(store.next_expiry(), None, "only a pin is left");
    store.set_policy(false, 50, 0).unwrap();
    store.record_text("kept forever", "PC", false);
    assert_eq!(store.next_expiry(), None, "forever never expires");
}

#[test]
fn failed_recent_clear_preserves_the_live_and_saved_entries() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    let (image, _) = store.record_image_with_id("image/png", b"image", "PC", false).unwrap();
    fs::create_dir(dir.path().join(INDEX_FILE).with_extension("enc.tmp")).unwrap();
    assert!(store.clear_recent(None).is_err());
    assert!(store.image_bytes(&image).is_some());
    assert!(store.delete(&image).is_err());
    assert!(store.entry(&image).is_some() && store.image_bytes(&image).is_some(), "shown as it is on disk");
    drop(store);

    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    assert!(store.image_bytes(&image).is_some());
}

#[test]
fn caps_at_50_keeps_pinned_and_clears_disk() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));

    for i in 0..55 {
        assert!(store.record_text(&format!("clip number {i}"), "Pixel", true));
        if i == 0 {
            let first_id = store.list(None).first().unwrap().id.clone();
            assert!(store.set_pinned(&first_id, true));
        }
    }

    let all = store.list(None);
    assert_eq!(all.len(), MAX_CLIPBOARD_HISTORY + 1, "the pin doesn't count toward the limit");
    assert_eq!(all[0].text, "clip number 0", "pinned clip stays at top and is not evicted");
    assert!(all[0].pinned);

    // Search filters by text or device name.
    let filtered = store.list(Some("number 54"));
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].text, "clip number 54");

    // Delete removes one item.
    store.delete(&filtered[0].id).unwrap();
    assert_eq!(store.list(None).len(), MAX_CLIPBOARD_HISTORY);

    // Clear really deletes from disk.
    store.clear().unwrap();
    assert!(store.list(None).is_empty());
    assert!(!dir.path().join(INDEX_FILE).exists());
    assert!(!dir.path().join(IMAGES_DIR).exists());

    // Images too large to keep are skipped; many large ones keep only
    // the newest that fit.
    assert!(!store.record_image("image/png", &vec![1u8; MAX_IMAGE_BYTES + 1], "Pixel", true));
    let big = MAX_IMAGE_BYTES;
    for i in 0..10u8 {
        let mut image = vec![i; big];
        image[0] = i;
        assert!(store.record_image("image/png", &image, "Pixel", true));
    }
    let kept = store.list(None);
    assert_eq!(kept.len() as u64, MAX_IMAGES_TOTAL / big as u64);
    assert_eq!(fs::read_dir(dir.path().join(IMAGES_DIR)).unwrap().count(), kept.len());
    store.clear().unwrap();

    // Turning off stops recording.
    store.set_enabled(false).unwrap();
    assert!(!store.enabled());
    assert!(!store.record_text("should not record", "Pixel", false));
    assert!(store.list(None).is_empty());
}

#[test]
fn evicts_unpinned_entries_older_than_7_days_and_keeps_pinned() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));

    let (old_text_id, _) = store.record_text_with_id("old unpinned text", "Pixel", true).unwrap();
    let (pinned_old_id, _) = store.record_text_with_id("old pinned text", "Pixel", true).unwrap();
    assert!(store.set_pinned(&pinned_old_id, true));
    let png = b"\x89PNG\r\n\x1a\nold-image";
    let (old_img_id, _) = store.record_image_with_id("image/png", png, "Pixel", true).unwrap();

    // Backdate all three entries to 8 days ago and save to disk.
    let eight_days_ago = now_unix() - MAX_CLIPBOARD_AGE_SECS - 86_400;
    {
        let mut s = store.state.lock().unwrap();
        for item in &mut s.items {
            item.entry.timestamp = eight_days_ago;
        }
        store.save_locked(&s).unwrap();
    }
    assert!(store.image_path(&old_img_id).exists());

    // Re-opening purges the expired unpinned text and image, keeping the pinned entry.
    let reopened = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
    let remaining = reopened.list(None);
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, pinned_old_id);
    assert!(remaining[0].pinned);
    assert!(reopened.entry(&old_text_id).is_none());
    assert!(reopened.entry(&old_img_id).is_none());
    assert!(!reopened.image_path(&old_img_id).exists());

    let (count, bytes) = reopened.count_and_bytes();
    assert_eq!(count, 1);
    assert_eq!(bytes, "old pinned text".len() as u64);
}

#[test]
fn migrates_v0_1_clipboard_history_entry_without_kind_html_rtf_fields() {
    let dir = tempfile::tempdir().unwrap();
    let protector = Arc::new(PlainKeyProtector);
    let now = now_unix();

    // 1. StoredState JSON with v0.1 entries missing `kind`, `mime`, `pinned`, `html`, and `rtf`,
    //    plus an image entry inferred from `mime` when `kind` is absent.
    let v0_1_state_json = format!(
        r#"{{
                "enabled": true,
                "next_id": 3,
                "items": [
                    {{
                        "id": "clip_00000002",
                        "text": "legacy plain text without kind/html/rtf",
                        "device_name": "Pixel 8",
                        "incoming": true,
                        "timestamp": {now}
                    }},
                    {{
                        "id": "clip_00000001",
                        "mime": "image/png",
                        "device_name": "Desktop",
                        "incoming": false,
                        "timestamp": {},
                        "size": 64
                    }}
                ]
            }}"#,
        now - 10
    );
    let sealed = protector.protect(v0_1_state_json.as_bytes()).unwrap();
    fs::write(dir.path().join(INDEX_FILE), sealed).unwrap();

    let store = ClipboardHistoryStore::open(dir.path(), protector.clone());
    let list = store.list(None);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, "clip_00000002");
    assert_eq!(list[0].kind, ClipboardItemKind::Text);
    assert_eq!(list[0].text, "legacy plain text without kind/html/rtf");
    assert_eq!(list[0].device_name, "Pixel 8");
    assert!(list[0].incoming);
    assert!(!list[0].pinned);

    assert_eq!(list[1].id, "clip_00000001");
    assert_eq!(list[1].kind, ClipboardItemKind::Image);
    assert_eq!(list[1].mime.as_deref(), Some("image/png"));

    // 2. Also verify migration from a top-level v0.1 JSON array (`direction`, `peer_name`, `content.text`).
    let dir2 = tempfile::tempdir().unwrap();
    let v0_1_array_json = format!(
        r#"[
                {{
                    "id": 1,
                    "direction": "received",
                    "peer_name": "Pixel 7",
                    "timestamp": {now},
                    "content": {{ "type": "text", "text": "v0.1 array clip" }},
                    "pinned": true
                }}
            ]"#
    );
    let sealed2 = protector.protect(v0_1_array_json.as_bytes()).unwrap();
    fs::write(dir2.path().join(INDEX_FILE), sealed2).unwrap();

    let store2 = ClipboardHistoryStore::open(dir2.path(), protector);
    let list2 = store2.list(None);
    assert_eq!(list2.len(), 1);
    assert_eq!(list2[0].id, "clip_00000001");
    assert_eq!(list2[0].kind, ClipboardItemKind::Text);
    assert_eq!(list2[0].text, "v0.1 array clip");
    assert_eq!(list2[0].device_name, "Pixel 7");
    assert!(list2[0].incoming);
    assert!(list2[0].pinned);
}

#[test]
fn move_to_top_reorders_recopied_unpinned_items_without_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
    assert!(store.move_to_top(), "on by default");

    let (first, _) = store.record_text_with_id("first clip", "Pixel", true).unwrap();
    let (second, _) = store.record_text_with_id("second clip", "Pixel", true).unwrap();
    let (img_id, _) = store.record_image_with_id("image/png", b"img-a", "Pixel", true).unwrap();
    let (pin_a, _) = store.record_text_with_id("pin A", "Pixel", true).unwrap();
    let (pin_b, _) = store.record_text_with_id("pin B", "Pixel", true).unwrap();
    assert!(store.set_pinned(&pin_a, true));
    assert!(store.set_pinned(&pin_b, true));

    // Backdate `first` so its timestamp visibly updates when moved to top.
    let earlier = now_unix() - 300;
    {
        let mut s = store.state.lock().unwrap();
        s.items.iter_mut().find(|i| i.entry.id == first).unwrap().entry.timestamp = earlier;
        sort_items(&mut s.items);
    }

    // Re-copying `first` moves it to the top of unpinned items (even within the same second)
    // with an updated timestamp and no duplicate.
    let (same_id, _) = store.record_text_with_id("first clip", "Pixel", true).unwrap();
    assert_eq!(same_id, first);
    let list = store.list(None);
    assert_eq!(list.len(), 5);
    assert_eq!(list[0].id, pin_b);
    assert_eq!(list[1].id, pin_a);
    assert_eq!(list[2].id, first);
    assert!(list[2].timestamp > earlier);

    // Copying from history via touch_copied also moves unpinned items to the top.
    assert!(store.touch_copied(&second));
    assert_eq!(store.list(None)[2].id, second);

    // Re-copying an image moves it to the top with no duplicate.
    let (same_img, _) = store.record_image_with_id("image/png", b"img-a", "Pixel", true).unwrap();
    assert_eq!(same_img, img_id);
    assert_eq!(store.list(None).len(), 5);
    assert_eq!(store.list(None)[2].id, img_id);

    // Re-copying a pinned clip keeps its pinned position untouched even without pin_order.
    let (same_pin, _) = store.record_text_with_id("pin A", "Pixel", true).unwrap();
    assert_eq!(same_pin, pin_a);
    assert!(!store.touch_copied(&pin_a));
    let ids: Vec<_> = store.list(None).into_iter().map(|e| e.id).collect();
    assert_eq!(&ids[..2], &[pin_b.clone(), pin_a.clone()]);
}

#[test]
fn move_to_top_off_keeps_position_and_persists_across_reopen_and_clear() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
    store.set_move_to_top(false).unwrap();
    assert!(!store.move_to_top());

    let (first, _) = store.record_text_with_id("first clip", "Pixel", true).unwrap();
    let (second, _) = store.record_text_with_id("second clip", "Pixel", true).unwrap();
    let earlier = now_unix() - 300;
    {
        let mut s = store.state.lock().unwrap();
        s.items.iter_mut().find(|i| i.entry.id == first).unwrap().entry.timestamp = earlier;
        sort_items(&mut s.items);
    }

    // Re-copying `first` creates no duplicate and keeps it in place with its original timestamp.
    let (same_id, _) = store.record_text_with_id("first clip", "Pixel", true).unwrap();
    assert_eq!(same_id, first);
    assert!(!store.touch_copied(&first));
    let list = store.list(None);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, second);
    assert_eq!(list[1].id, first);
    assert_eq!(list[1].timestamp, earlier);

    // Preference survives clear() and reopen.
    store.clear().unwrap();
    drop(store);
    let reopened = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
    assert!(!reopened.move_to_top());
}

#[test]
fn deduplicates_line_endings_legacy_images_and_edits() {
    let dir = tempfile::tempdir().unwrap();
    let protector = Arc::new(PlainKeyProtector);
    let store = ClipboardHistoryStore::open(dir.path(), protector.clone());

    // Windows CRLF and Android/Linux LF of the same multi-line text stay one entry.
    let (id_crlf, _) = store.record_text_with_id("line one\r\nline two", "PC", false).unwrap();
    let (id_lf, _) = store.record_text_with_id("line one\nline two", "Pixel", true).unwrap();
    assert_eq!(id_crlf, id_lf);
    assert_eq!(store.list(None).len(), 1);

    // Editing a clip so it matches another removes the duplicate and returns its ID.
    let (other_id, _) = store.record_text_with_id("different text", "Pixel", true).unwrap();
    assert_eq!(store.list(None).len(), 2);
    let removed = store.edit_text(&other_id, "line one\nline two").unwrap();
    assert_eq!(removed, vec![id_crlf]);
    assert_eq!(store.list(None).len(), 1);
    assert_eq!(store.list(None)[0].id, other_id);
    drop(store);

    // Existing CRLF/LF duplicates and legacy images missing image_hash are cleaned up on open.
    let now = now_unix();
    let png = b"\x89PNG\r\n\x1a\ndup-image";
    let dir2 = tempfile::tempdir().unwrap();
    let images_dir = dir2.path().join(IMAGES_DIR);
    fs::create_dir_all(&images_dir).unwrap();
    fs::write(images_dir.join("clip_00000003.enc"), protector.protect(png).unwrap()).unwrap();
    let json = format!(
        r#"{{
                "enabled": true,
                "next_id": 4,
                "items": [
                    {{ "id": "clip_00000001", "kind": "text", "text": "a\r\nb", "timestamp": {} }},
                    {{ "id": "clip_00000002", "kind": "text", "text": "a\nb", "timestamp": {now} }},
                    {{ "id": "clip_00000003", "kind": "image", "mime": "image/png", "timestamp": {now} }}
                ]
            }}"#,
        now - 10
    );
    fs::write(dir2.path().join(INDEX_FILE), protector.protect(json.as_bytes()).unwrap()).unwrap();

    let (reopened, pruned) = ClipboardHistoryStore::open_with_pruned(dir2.path(), protector);
    assert_eq!(pruned, vec!["clip_00000001"]);
    assert_eq!(reopened.list(None).len(), 2);

    // Re-recording the legacy image now matches its backfilled hash with no duplicate.
    let (same_img, _) = reopened.record_image_with_id("image/png", png, "Pixel", true).unwrap();
    assert_eq!(same_img, "clip_00000003");
    assert_eq!(reopened.list(None).len(), 2);
}

#[test]
fn a_renamed_device_shows_its_current_name() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
    let desk = DeviceId([1; 32]);
    let laptop = DeviceId([2; 32]);
    store.record_received_text("from the desk", "Desktop", desk).unwrap();
    store.record_received_text("from the laptop", "Laptop", laptop).unwrap();
    store.record_text("to both", "Desktop", false);
    store.record_text("to both", "Laptop", false);
    let name_of = |store: &ClipboardHistoryStore, text: &str| store.list(Some(text))[0].device_name.clone();

    assert!(!store.rename_device(&desk, Some("Desktop"), "Desktop"), "the same name");
    assert!(store.rename_device(&desk, Some("Desktop"), "Studio"));
    assert_eq!(name_of(&store, "from the desk"), "Studio");
    assert_eq!(name_of(&store, "from the laptop"), "Laptop");
    assert_eq!(name_of(&store, "to both"), "Studio, Laptop");

    // Another device has the old name too: only what this one sent is surely its own.
    assert!(store.rename_device(&desk, None, "Tower"));
    assert_eq!(name_of(&store, "from the desk"), "Tower");
    assert_eq!(name_of(&store, "to both"), "Studio, Laptop");

    drop(store);
    let reopened = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
    assert_eq!(name_of(&reopened, "from the desk"), "Tower");
}

#[test]
fn a_clip_stays_while_its_deletion_cant_be_saved() {
    let dir = tempfile::tempdir().unwrap();
    let store = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
    let (id, _) = store.record_text_with_id("an address", "Pixel", false).unwrap();
    // A folder where the new file goes: the write fails, as on a full disk.
    let blocked = dir.path().join("clipboard_history.enc.tmp");
    fs::create_dir(&blocked).unwrap();
    assert!(!matches!(store.delete(&id), Ok(()) | Err(Error::NotFound)));
    assert!(store.entry(&id).is_some());

    fs::remove_dir(&blocked).unwrap();
    store.delete(&id).unwrap();
    assert!(matches!(store.delete(&id), Err(Error::NotFound)));
    let reopened = ClipboardHistoryStore::open(dir.path(), Arc::new(PlainKeyProtector));
    assert!(reopened.list(None).is_empty());
}

#[test]
fn starting_empty_keeps_pinned_clips_and_choices() {
    let dir = tempfile::tempdir().unwrap();
    let open = || ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    let store = open();
    let (pin, _) = store.record_text_with_id("keep this", "PC", false).unwrap();
    assert!(store.set_pinned(&pin, true));
    let (text, _) = store.record_text_with_id("yesterday", "PC", false).unwrap();
    let (image, _) = store.record_image_with_id("image/png", b"image", "PC", false).unwrap();
    store.set_move_to_top(false).unwrap();
    drop(store);

    let store = open();
    let mut removed = store.start_empty().unwrap();
    removed.sort();
    assert_eq!(removed, [text, image.clone()]);
    assert_eq!(store.list(None).iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), [pin.as_str()]);
    assert!(!store.image_path(&image).exists());
    // It goes on as usual from there, and nothing comes back.
    assert!(store.record_text("today", "PC", false));
    drop(store);
    let store = open();
    assert_eq!(store.list(None).len(), 2);
    assert!(!store.move_to_top());
}

#[test]
fn a_history_locked_at_the_start_is_emptied_once_it_opens() {
    let dir = tempfile::tempdir().unwrap();
    let open = || ClipboardHistoryStore::open(dir.path(), Arc::new(XorKeyProtector));
    let store = open();
    let (pin, _) = store.record_text_with_id("keep this", "PC", false).unwrap();
    assert!(store.set_pinned(&pin, true));
    assert!(store.record_text("yesterday", "PC", false));
    drop(store);
    let path = dir.path().join(INDEX_FILE);
    let original = fs::read(&path).unwrap();
    fs::write(&path, b"unreadable").unwrap();

    let store = open();
    assert!(store.start_empty().unwrap().is_empty());
    assert_eq!(fs::read(&path).unwrap(), b"unreadable", "left alone: the pins are in it");
    fs::write(&path, original).unwrap();
    let retry_now = || {
        store.state.lock().unwrap().index_read = IndexRead::Failed(
            Instant::now().checked_sub(READ_RETRY).expect("the clock has run longer than the retry wait"),
        );
    };
    retry_now();
    assert_eq!(store.list(None).iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), [pin.as_str()]);
    assert_eq!(open().list(None).len(), 1, "on the disk too");

    // Once only: a later hiccup doesn't take what was copied since.
    assert!(store.record_text("today", "PC", false));
    retry_now();
    assert_eq!(store.list(None).len(), 2);
}
