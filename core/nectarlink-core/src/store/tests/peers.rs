// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn what_a_device_says_again_isnt_written_again() {
    let store = Store::in_memory().unwrap();
    let phone = DeviceId([0x31; 32]);
    let says = DeviceInfo { model: Some("Pixel 9".into()), accent: Some(0xff00_66cc), ..info("Pixel") };
    let caps: BTreeSet<String> = ["pointer".to_owned()].into();
    store.upsert_peer(&phone, &info("Pixel"), 100).unwrap();
    let writes = |says: &DeviceInfo, power| {
        let count = || store.with(|c| Ok(c.total_changes())).unwrap();
        let before = count();
        store.update_info(&phone, says).unwrap();
        store.update_capabilities(&phone, Some(&caps), Some(power)).unwrap();
        count() - before
    };
    assert_eq!(writes(&says, PowerLevel::Basic), 2);
    assert_eq!(writes(&says, PowerLevel::Basic), 0);
    let wake = PcWakeInfo { macs: vec!["aa:bb:cc:dd:ee:ff".into()], broadcasts: vec![] };
    for changes in [1, 0] {
        let before = store.with(|c| Ok(c.total_changes())).unwrap();
        store.update_wake_info(&phone, Some(&wake)).unwrap();
        assert_eq!(store.with(|c| Ok(c.total_changes())).unwrap() - before, changes);
    }
    // Left out isn't changed.
    assert_eq!(writes(&DeviceInfo { accent: None, ..says.clone() }, PowerLevel::Basic), 0);
    assert_eq!(writes(&DeviceInfo { name: "Pixel 9".into(), ..says.clone() }, PowerLevel::Elevated), 2);
    let stored = store.get_peer(&phone).unwrap().unwrap();
    assert_eq!((stored.info.name.as_str(), stored.info.accent), ("Pixel 9", says.accent));
    assert_eq!(stored.power, PowerLevel::Elevated);
}

#[test]
fn cached_peers_follow_every_write() {
    let store = Store::in_memory().unwrap();
    let (phone, pc) = (DeviceId([0x31; 32]), DeviceId([0x32; 32]));
    // Loaded before the first device exists: absence isn't cached for good.
    assert!(!store.is_paired(&phone).unwrap());
    store.upsert_peer(&phone, &info("Pixel"), 100).unwrap();
    assert_cache_matches(&store, &[phone, pc]);
    store.upsert_peer(&pc, &DeviceInfo { kind: DeviceKind::Desktop, ..info("Desk") }, 110).unwrap();
    assert_cache_matches(&store, &[phone, pc]);

    store.update_info(&phone, &DeviceInfo { model: Some("Pixel 9".into()), ..info("Renamed") }).unwrap();
    assert_eq!(store.get_peer(&phone).unwrap().unwrap().info.name, "Renamed");
    assert_cache_matches(&store, &[phone, pc]);

    let caps: BTreeSet<String> = ["pointer".to_owned(), "input.inject".to_owned()].into();
    store.update_capabilities(&phone, Some(&caps), Some(PowerLevel::Assist)).unwrap();
    assert!(store.peer_has_cap(&phone, "pointer").unwrap());
    assert!(!store.peer_has_cap(&phone, "input.gamepad").unwrap());
    assert!(!store.peer_has_cap(&DeviceId([0x99; 32]), "pointer").unwrap());
    assert_cache_matches(&store, &[phone, pc]);

    store.record_seen(&phone, 500, &["192.168.1.20:42718".parse().unwrap()]).unwrap();
    assert_eq!(store.get_peer(&phone).unwrap().unwrap().last_seen, Some(500));
    assert_cache_matches(&store, &[phone, pc]);

    let wake = PcWakeInfo { macs: vec!["aa:bb:cc:dd:ee:ff".into()], broadcasts: vec![] };
    store.update_wake_info(&pc, Some(&wake)).unwrap();
    assert_eq!(store.get_peer(&pc).unwrap().unwrap().wake_info, Some(wake));
    assert_cache_matches(&store, &[phone, pc]);

    // Pairing again replaces the record.
    store.upsert_peer(&phone, &info("Paired again"), 900).unwrap();
    assert_eq!(store.get_peer(&phone).unwrap().unwrap().paired_at, 900);
    assert_cache_matches(&store, &[phone, pc]);
}

#[test]
fn a_re_paired_device_s_old_identity_is_not_paired_at_once() {
    let store = Store::in_memory().unwrap();
    let (old, new, other) = (DeviceId([0x41; 32]), DeviceId([0x42; 32]), DeviceId([0x43; 32]));
    let install = |id: &str| DeviceInfo { install_id: Some(id.into()), ..info("Phone") };
    let reinstalled = "0123456789abcdef0123456789abcdef";
    store.upsert_peer(&old, &install(reinstalled), 100).unwrap();
    store.upsert_peer(&other, &install("fedcba9876543210fedcba9876543210"), 110).unwrap();
    assert!(store.is_paired(&old).unwrap(), "loads the cache with the old identity in it");

    store.upsert_peer(&new, &install(reinstalled), 200).unwrap();
    assert!(stored_peer(&store, &old).is_none(), "the upsert merged the old identity away");
    assert!(!store.is_paired(&old).unwrap());
    assert!(store.peer(&old).unwrap().is_none());
    assert!(store.is_paired(&new).unwrap());
    assert!(store.is_paired(&other).unwrap());
    assert_cache_matches(&store, &[old, new, other]);
}

#[test]
fn an_unpaired_device_is_not_paired_at_once() {
    let store = Store::in_memory().unwrap();
    let (a, b) = (DeviceId([0x51; 32]), DeviceId([0x52; 32]));
    store.upsert_peer(&a, &info("A"), 100).unwrap();
    store.upsert_peer(&b, &info("B"), 110).unwrap();
    assert!(store.is_paired(&a).unwrap() && store.is_paired(&b).unwrap());

    assert!(store.remove_peer_with_queue(&a).unwrap().0);
    assert!(!store.is_paired(&a).unwrap());
    assert!(store.remove_peer(&b).unwrap());
    assert!(!store.is_paired(&b).unwrap());
    assert_cache_matches(&store, &[a, b]);

    // And pairing it again brings it back.
    store.upsert_peer(&a, &info("A"), 300).unwrap();
    assert!(store.is_paired(&a).unwrap());
}

#[test]
fn a_failed_write_leaves_the_cached_peer_alone() {
    let store = Store::in_memory().unwrap();
    let id = DeviceId([0x61; 32]);
    store.upsert_peer(&id, &info("Pixel"), 100).unwrap();
    let wake = PcWakeInfo { macs: vec!["aa:bb:cc:dd:ee:ff".into()], broadcasts: vec![] };
    store.update_wake_info(&id, Some(&wake)).unwrap();
    let before = store.get_peer(&id).unwrap().unwrap();
    store
        .with(|c| {
            c.execute_batch(
                "CREATE TRIGGER no_update BEFORE UPDATE ON peers BEGIN SELECT RAISE(ABORT, 'no'); END;
                     CREATE TRIGGER no_delete BEFORE DELETE ON peers BEGIN SELECT RAISE(ABORT, 'no'); END;",
            )
        })
        .unwrap();

    assert!(store.update_info(&id, &info("Renamed")).is_err());
    assert!(store.update_capabilities(&id, Some(&["pointer".to_owned()].into()), None).is_err());
    assert!(store.record_seen(&id, 500, &[]).is_err());
    assert!(store.update_wake_info(&id, None).is_err());
    assert!(store.remove_peer_with_queue(&id).is_err(), "the transaction rolls back");
    assert_eq!(store.get_peer(&id).unwrap().unwrap(), before);
    assert!(store.is_paired(&id).unwrap());
    assert_cache_matches(&store, &[id]);
}

#[test]
fn another_store_on_the_same_file_reads_it_afresh() {
    let dir = tempfile::tempdir().unwrap();
    let id = DeviceId([0x71; 32]);
    let first = Store::open(dir.path()).unwrap();
    assert!(!first.is_paired(&id).unwrap());
    first.upsert_peer(&id, &info("Pixel"), 100).unwrap();
    first.update_info(&id, &info("Renamed")).unwrap();
    assert_eq!(first.get_peer(&id).unwrap().unwrap().info.name, "Renamed");

    let second = Store::open(dir.path()).unwrap();
    assert_eq!(second.get_peer(&id).unwrap().unwrap().info.name, "Renamed");
    assert_cache_matches(&second, &[id]);
}

#[test]
fn peer_lifecycle() {
    let store = Store::in_memory().unwrap();
    let id = DeviceId([1; 32]);
    assert!(!store.is_paired(&id).unwrap());

    store.upsert_peer(&id, &info("Pixel"), 100).unwrap();
    let peer = store.get_peer(&id).unwrap().unwrap();
    assert_eq!(peer.info, info("Pixel"));
    assert_eq!(peer.paired_at, 100);
    assert_eq!(peer.last_seen, None);
    assert!(peer.last_addrs.is_empty());

    let addrs: Vec<SocketAddr> = vec!["10.0.0.2:41641".parse().unwrap(), "[fe80::2]:41641".parse().unwrap()];
    store.record_seen(&id, 200, &addrs).unwrap();
    let mut without_accent = info("Pixel 9");
    without_accent.accent = None;
    store.update_info(&id, &without_accent).unwrap();
    let peer = store.get_peer(&id).unwrap().unwrap();
    assert_eq!(peer.last_seen, Some(200));
    assert_eq!(peer.last_addrs, addrs);
    assert_eq!(peer.info.name, "Pixel 9");
    // Stored accent is preserved when a later update omits it.
    assert_eq!(peer.info.accent, Some(0xFF8A5100));
    assert_eq!(peer.info.screen, info("Pixel 9").screen);

    assert!(store.remove_peer(&id).unwrap());
    assert!(!store.remove_peer(&id).unwrap());
    assert!(store.list_peers().unwrap().is_empty());
}

#[test]
fn the_apps_a_pc_hides_are_kept_until_shown_or_unpaired() {
    let store = Store::in_memory().unwrap();
    let pc = DeviceId([4; 32]);
    store.upsert_peer(&pc, &info("Desk"), 1).unwrap();
    assert!(store.notify_hidden(&pc).unwrap().is_empty());
    let hidden: BTreeSet<String> = ["com.secret".to_owned(), "com.bank".to_owned()].into();
    store.set_notify_hidden(&pc, &hidden).unwrap();
    assert_eq!(store.notify_hidden(&pc).unwrap(), hidden);
    assert!(store.notify_hidden(&DeviceId([5; 32])).unwrap().is_empty(), "another PC hides nothing");
    store.set_notify_hidden(&pc, &BTreeSet::new()).unwrap();
    assert!(store.notify_hidden(&pc).unwrap().is_empty());
    store.set_notify_hidden(&pc, &hidden).unwrap();
    store.remove_peer_with_queue(&pc).unwrap();
    assert!(store.notify_hidden(&pc).unwrap().is_empty(), "unpairing forgets them");
}

#[test]
fn proximity_settings_are_kept_per_pc_until_unpaired() {
    use crate::proximity::{Level, Settings};
    let store = Store::in_memory().unwrap();
    let (pc, other) = (DeviceId([4; 32]), DeviceId([5; 32]));
    store.upsert_peer(&pc, &info("Desk"), 1).unwrap();
    store.upsert_peer(&other, &info("Laptop"), 1).unwrap();
    assert_eq!(store.proximity_settings(&pc).unwrap(), Settings::default(), "all off at first");
    let on = Settings { notify: true, control: true, level: Level::Network, ..Settings::default() };
    store.set_proximity_settings(&pc, &on).unwrap();
    assert_eq!(store.proximity_settings(&pc).unwrap(), on);
    assert_eq!(store.proximity_settings(&other).unwrap(), Settings::default(), "per PC");
    store.set_proximity_settings(&other, &on).unwrap();
    store.remove_peer(&other).unwrap();
    assert_eq!(store.proximity_settings(&other).unwrap(), Settings::default());
    store.remove_peer_with_queue(&pc).unwrap();
    assert_eq!(store.proximity_settings(&pc).unwrap(), Settings::default(), "unpairing forgets them");
}

#[test]
fn capabilities_and_toggles() {
    let store = Store::in_memory().unwrap();
    let id = DeviceId([3; 32]);
    store.upsert_peer(&id, &info("Pixel"), 1).unwrap();
    let peer = store.get_peer(&id).unwrap().unwrap();
    assert!(peer.caps.is_empty());
    assert_eq!(peer.power, PowerLevel::Basic);

    let caps: BTreeSet<String> = ["clip.write".to_owned(), "device.ring".to_owned()].into();
    store.update_capabilities(&id, Some(&caps), Some(PowerLevel::Elevated)).unwrap();
    // None keeps what's stored.
    store.update_capabilities(&id, None, None).unwrap();
    let peer = store.get_peer(&id).unwrap().unwrap();
    assert_eq!(peer.caps, caps);
    assert_eq!(peer.power, PowerLevel::Elevated);
    store.update_capabilities(&id, Some(&BTreeSet::new()), None).unwrap();
    assert!(store.get_peer(&id).unwrap().unwrap().caps.is_empty());

    assert!(store.toggles(&id).unwrap().is_empty());
    store.set_toggle(&id, "clipboard", false).unwrap();
    store.set_toggle(&id, "clipboard", true).unwrap();
    store.set_toggle(&id, "photos", false).unwrap();
    let toggles = store.toggles(&id).unwrap();
    assert_eq!(toggles.len(), 2);
    assert_eq!(toggles.get("clipboard"), Some(&true));
    assert_eq!(toggles.get("photos"), Some(&false));
    assert_eq!(store.toggle(&id, "photos").unwrap(), Some(false));
    assert_eq!(store.toggle(&id, "sms").unwrap(), None);
    // Read back from memory now, so a change must show at once.
    store.set_toggle(&id, "photos", true).unwrap();
    assert_eq!(store.toggle(&id, "photos").unwrap(), Some(true));

    // Unpairing forgets the device's settings too.
    store.remove_peer(&id).unwrap();
    assert!(store.toggles(&id).unwrap().is_empty());
    assert_eq!(store.toggle(&id, "photos").unwrap(), None);
    // Paired again, it starts from the defaults.
    store.upsert_peer(&id, &info("Pixel"), 2).unwrap();
    assert_eq!(store.toggle(&id, "clipboard").unwrap(), None);
}

#[test]
fn lists_in_pairing_order_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = Store::open(dir.path()).unwrap();
        store.upsert_peer(&DeviceId([2; 32]), &info("second"), 20).unwrap();
        store.upsert_peer(&DeviceId([1; 32]), &info("first"), 10).unwrap();
    }
    let store = Store::open(dir.path()).unwrap();
    let names: Vec<_> = store.list_peers().unwrap().into_iter().map(|p| p.info.name).collect();
    assert_eq!(names, ["first", "second"]);
}

#[test]
fn wake_info_persists_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let id = DeviceId([7; 32]);
    let wake =
        PcWakeInfo { macs: vec!["00:00:5e:00:53:01".into()], broadcasts: vec!["192.168.1.255".into()] };
    {
        let store = Store::open(dir.path()).unwrap();
        store.upsert_peer(&id, &info("Studio"), 42).unwrap();
        assert_eq!(store.get_peer(&id).unwrap().unwrap().wake_info, None);
        store.update_wake_info(&id, Some(&wake)).unwrap();
    }
    {
        let store = Store::open(dir.path()).unwrap();
        assert_eq!(store.get_peer(&id).unwrap().unwrap().wake_info, Some(wake));
        store.update_wake_info(&id, None).unwrap();
        assert_eq!(store.get_peer(&id).unwrap().unwrap().wake_info, None);
    }
}

#[test]
fn re_pairing_with_an_install_id_replaces_the_old_entry() {
    let store = Store::in_memory().unwrap();
    let (old, new) = (DeviceId([0x01; 32]), DeviceId([0x02; 32]));
    let mut phone = info("Test Phone");
    phone.install_id = Some("0123456789abcdef0123456789abcdef".into());
    store.upsert_peer(&old, &phone, 100).unwrap();
    store.set_toggle(&old, "clipboard", false).unwrap();
    store.set_toggle(&old, "remote_input", true).unwrap();
    store.set_toggle(&old, "unlock", true).unwrap();
    let limits = crate::proximity::Settings { notify: true, control: true, ..Default::default() };
    store.set_proximity_settings(&old, &limits).unwrap();
    store.upsert_peer(&new, &phone, 200).unwrap();
    assert_eq!(store.proximity_settings(&new).unwrap(), limits, "the limits come along with the switches");
    assert_eq!(store.proximity_settings(&old).unwrap(), Default::default());
    let ids: Vec<DeviceId> = store.list_peers().unwrap().into_iter().map(|p| p.id).collect();
    assert_eq!(ids, vec![new], "the new pairing wins");
    assert_eq!(
        store.toggle(&new, "clipboard").unwrap(),
        Some(false),
        "disabled privacy toggle is preserved across re-pairing"
    );
    assert_eq!(
        store.toggle(&new, "remote_input").unwrap(),
        Some(true),
        "enabled toggle is preserved across re-pairing"
    );
    assert_eq!(store.toggle(&new, "unlock").unwrap(), None, "unlocking is turned on again by hand");
    assert_eq!(store.replaced_devices().unwrap(), [(old, new)], "the app can move what it keeps");

    // An online peer in skip_ids is not deleted when another peer claims the same install_id.
    let online_new = DeviceId([0x05; 32]);
    store.upsert_peer_skipping(&online_new, &phone, &Place::default(), 250, &[new]).unwrap();
    let mut both: Vec<DeviceId> = store.list_peers().unwrap().into_iter().map(|p| p.id).collect();
    both.sort_by_key(|id| id.0);
    assert_eq!(both, vec![new, online_new], "skipped online peer is preserved");
    store.remove_peer(&online_new).unwrap();

    // Malformed IDs are never stored, so they can't merge anything.
    let mut bad = info("Other Phone");
    bad.install_id = Some("not-hex".into());
    store.upsert_peer(&DeviceId([0x03; 32]), &bad, 300).unwrap();
    store.upsert_peer(&DeviceId([0x04; 32]), &bad, 400).unwrap();
    assert_eq!(store.list_peers().unwrap().len(), 3);
}

/// Where a PC's app says it runs.
fn place(account: Option<&str>, computer: Option<&str>) -> Place {
    Place { account: account.map(Into::into), computer: computer.map(Into::into) }
}

/// The phone's side of every mix of PC versions: which of two pairings with one PC's
/// install ID are left once the second is made, and after the phone's app restarts.
#[test]
fn two_accounts_on_one_pc_both_stay_and_a_reinstalled_one_is_replaced() {
    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let (old, new) = (DeviceId([0x01; 32]), DeviceId([0x02; 32]));
    let pc = DeviceInfo {
        kind: DeviceKind::Laptop,
        os: "windows".into(),
        install_id: Some("0123456789abcdef0123456789abcdef".into()),
        ..info("PC")
    };
    // (what, the first pairing's account, learned after an update, the second's,
    //  the first is connected while the second is paired) -> (after pairing, after a restart)
    type Case =
        (&'static str, Option<&'static str>, Option<&'static str>, Option<&'static str>, bool, usize, usize);
    let cases: &[Case] = &[
        ("both new, reinstalled", Some(A), None, Some(A), false, 1, 1),
        ("both new, reinstalled, the old one still shown as connected", Some(A), None, Some(A), true, 2, 1),
        ("both new, two accounts", Some(A), None, Some(B), false, 2, 2),
        ("both new, two accounts, both connected", Some(A), None, Some(B), true, 2, 2),
        ("updated and connected since, reinstalled", None, Some(A), Some(A), false, 1, 1),
        ("updated and connected since, two accounts", None, Some(A), Some(B), false, 2, 2),
        ("reinstalled with the update, never connected in between", None, None, Some(A), false, 1, 1),
        ("both old, reinstalled", None, None, None, false, 1, 1),
        ("both old, two accounts, both connected", None, None, None, true, 2, 2),
        ("the first old, two accounts, both connected", None, None, Some(B), true, 2, 2),
        ("rolled back to an old version and reinstalled", Some(A), None, None, false, 1, 1),
    ];
    for &(what, first, learned, second, connected, paired, restarted) in cases {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        store.upsert_peer_skipping(&old, &pc, &place(first, None), 100, &[]).unwrap();
        if let Some(account) = learned {
            store.learn_place(&old, &place(Some(account), None)).unwrap();
        }
        let online: &[DeviceId] = if connected { &[old] } else { &[] };
        let replaced = store.upsert_peer_skipping(&new, &pc, &place(second, None), 200, online).unwrap();
        let left = |store: &Store| store.list_peers().unwrap().len();
        assert_eq!(left(&store), paired, "{what}: paired");
        assert_eq!(replaced, if paired == 1 { vec![old] } else { vec![] }, "{what}");
        assert!(store.is_paired(&new).unwrap(), "{what}: the one just paired stays");
        drop(store);
        for _ in 0..2 {
            assert_eq!(left(&Store::open(dir.path()).unwrap()), restarted, "{what}: restarted");
        }
    }
}

/// Two laptops with a copy of one Windows have one install ID and one account. What their
/// hardware says tells them apart, once both said it; a reinstall on one still replaces.
#[test]
fn two_pcs_with_a_copy_of_one_windows_both_stay_and_a_reinstalled_one_is_replaced() {
    const ACCOUNT: Option<&str> = Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    const ONE: Option<&str> = Some("11111111111111111111111111111111");
    const TWO: Option<&str> = Some("22222222222222222222222222222222");
    let (old, new) = (DeviceId([0x01; 32]), DeviceId([0x02; 32]));
    let pc = DeviceInfo {
        kind: DeviceKind::Laptop,
        os: "windows".into(),
        install_id: Some("0123456789abcdef0123456789abcdef".into()),
        ..info("PC")
    };
    // (what, the first pairing's computer, learned after an update, the second's,
    //  the first is connected while the second is paired) -> (after pairing, after a restart)
    type Case =
        (&'static str, Option<&'static str>, Option<&'static str>, Option<&'static str>, bool, usize, usize);
    let cases: &[Case] = &[
        ("reinstalled", ONE, None, ONE, false, 1, 1),
        ("reinstalled, the old one still shown as connected", ONE, None, ONE, true, 2, 1),
        ("two PCs", ONE, None, TWO, false, 2, 2),
        ("two PCs, both connected", ONE, None, TWO, true, 2, 2),
        ("updated and connected since, reinstalled", None, ONE, ONE, false, 1, 1),
        ("updated and connected since, two PCs", None, ONE, TWO, false, 2, 2),
        ("reinstalled with the update, never connected in between", None, None, ONE, false, 1, 1),
        ("the first on 0.1.8, both connected", None, None, TWO, true, 2, 2),
        ("rolled back to 0.1.8 and reinstalled", ONE, None, None, false, 1, 1),
    ];
    for &(what, first, learned, second, connected, paired, restarted) in cases {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        store.upsert_peer_skipping(&old, &pc, &place(ACCOUNT, first), 100, &[]).unwrap();
        store.learn_place(&old, &place(ACCOUNT, learned)).unwrap();
        let online: &[DeviceId] = if connected { &[old] } else { &[] };
        let replaced = store.upsert_peer_skipping(&new, &pc, &place(ACCOUNT, second), 200, online).unwrap();
        let left = |store: &Store| store.list_peers().unwrap().len();
        assert_eq!(left(&store), paired, "{what}: paired");
        assert_eq!(replaced, if paired == 1 { vec![old] } else { vec![] }, "{what}");
        assert!(store.is_paired(&new).unwrap(), "{what}: the one just paired stays");
        drop(store);
        for _ in 0..2 {
            assert_eq!(left(&Store::open(dir.path()).unwrap()), restarted, "{what}: restarted");
        }
    }
}

/// One that didn't say which PC it is must not bring two together that did.
#[test]
fn a_pairing_that_cant_say_which_pc_it_is_joins_no_others() {
    let dir = tempfile::tempdir().unwrap();
    let pc = DeviceInfo {
        kind: DeviceKind::Laptop,
        os: "windows".into(),
        install_id: Some("0123456789abcdef0123456789abcdef".into()),
        ..info("PC")
    };
    let account = Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let ids = [DeviceId([0x01; 32]), DeviceId([0x02; 32]), DeviceId([0x03; 32])];
    {
        let store = Store::open(dir.path()).unwrap();
        for (at, (id, computer)) in
            (100i64..).zip(ids.iter().zip([None, Some("1".repeat(32)), Some("2".repeat(32))]))
        {
            store.upsert_peer_skipping(id, &pc, &place(account, computer.as_deref()), at, &ids).unwrap();
        }
    }
    assert_eq!(Store::open(dir.path()).unwrap().list_peers().unwrap().len(), 3);
}

#[test]
fn a_paired_pc_says_its_place_once_and_unpairing_forgets_it() {
    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let store = Store::in_memory().unwrap();
    let id = DeviceId([0x01; 32]);
    let kept = || -> Place {
        let read = |key: String| -> Option<String> {
            store
                .with(|c| {
                    c.query_row("SELECT value FROM meta WHERE key = ?1", [&key], |r| r.get(0)).optional()
                })
                .unwrap()
        };
        Place { account: read(account_key(&id)), computer: read(computer_key(&id)) }
    };
    let (a, b) = (place(Some(A), Some(B)), place(Some(B), Some(A)));
    store.learn_place(&id, &a).unwrap();
    assert_eq!(kept(), Place::default(), "not paired");
    store.upsert_peer(&id, &info("PC"), 100).unwrap();
    store.learn_place(&id, &a).unwrap();
    store.learn_place(&id, &b).unwrap();
    assert_eq!(kept(), a, "it can't become another one later");
    store.upsert_peer(&id, &info("PC"), 200).unwrap();
    assert_eq!(kept(), a, "paired again with a version that doesn't say");
    store.upsert_peer_skipping(&id, &info("PC"), &b, 300, &[]).unwrap();
    assert_eq!(kept(), b, "paired again");
    store.remove_peer_with_queue(&id).unwrap();
    assert_eq!(kept(), Place::default());
}

#[test]
fn a_device_reinstalled_twice_leads_from_each_identity_to_the_last() {
    let store = Store::in_memory().unwrap();
    let [first, second, third] = [0x01, 0x02, 0x03].map(|n| DeviceId([n; 32]));
    let mut phone = info("Test Phone");
    phone.install_id = Some("0123456789abcdef0123456789abcdef".into());
    for (id, at) in [(&first, 100), (&second, 200), (&third, 300)] {
        store.upsert_peer(id, &phone, at).unwrap();
    }
    let mut replaced = store.replaced_devices().unwrap();
    replaced.sort_by_key(|(old, _)| old.0);
    assert_eq!(replaced, [(first, third), (second, third)]);

    // Unpairing isn't replacing.
    store.remove_peer(&third).unwrap();
    store.upsert_peer(&DeviceId([0x09; 32]), &info("Another"), 400).unwrap();
    assert_eq!(store.replaced_devices().unwrap().len(), 2);
}

#[test]
fn a_device_stays_the_phone_or_pc_it_was_paired_as() {
    let store = Store::in_memory().unwrap();
    let (phone, pc) = (DeviceId([0x21; 32]), DeviceId([0x22; 32]));
    store.upsert_peer(&phone, &info("Pixel"), 100).unwrap();
    // Paired by an app from before servers: known by its system only.
    let server = DeviceInfo { kind: DeviceKind::Unknown, os: "linux".into(), ..info("Box") };
    store.upsert_peer(&pc, &server, 100).unwrap();
    let kind = |id: &DeviceId| {
        let info = store.get_peer(id).unwrap().unwrap().info;
        (info.kind, info.os, info.name)
    };

    let says_pc = DeviceInfo { kind: DeviceKind::Desktop, os: "windows".into(), ..info("Pixel 2") };
    store.update_info(&phone, &says_pc).unwrap();
    assert_eq!(kind(&phone), (DeviceKind::Phone, "android".into(), "Pixel 2".into()));
    store.update_info(&phone, &DeviceInfo { kind: DeviceKind::Tablet, ..info("Fold") }).unwrap();
    assert_eq!(kind(&phone).0, DeviceKind::Tablet, "a phone may turn out a tablet");

    store.update_info(&pc, &info("Box")).unwrap();
    assert_eq!(kind(&pc).0, DeviceKind::Unknown, "a PC doesn't become a phone");
    store.update_info(&pc, &DeviceInfo { kind: DeviceKind::Server, ..server.clone() }).unwrap();
    assert_eq!(kind(&pc).0, DeviceKind::Server);
}

#[test]
fn a_device_paired_as_neither_a_phone_nor_a_pc_stays_that_until_paired_again() {
    use crate::features::{Role, role_of};
    let store = Store::in_memory().unwrap();
    let id = DeviceId([0x23; 32]);
    let paired_as = DeviceInfo { kind: DeviceKind::Unknown, os: "newos".into(), ..info("Thing") };
    store.upsert_peer(&id, &paired_as, 100).unwrap();
    let stored = || store.get_peer(&id).unwrap().unwrap().info;

    for (kind, os) in [
        (DeviceKind::Desktop, "windows"),
        (DeviceKind::Server, "newos"),
        (DeviceKind::Phone, "android"),
        // A kind this version doesn't know counts by its system.
        (DeviceKind::Unknown, "linux"),
        (DeviceKind::Unknown, "android"),
        (DeviceKind::Unknown, "otheros"),
    ] {
        let says = DeviceInfo { kind, os: os.into(), ..info("Renamed") };
        store.update_info(&id, &says).unwrap();
        let now = stored();
        assert_eq!((now.kind, now.os.as_str()), (DeviceKind::Unknown, "newos"), "{kind:?} on {os}");
        assert_eq!(role_of(&now), None, "{kind:?} on {os}");
        assert_eq!(now.name, "Renamed", "the rest still follows what it says");
    }

    // An update of its own system is no change of kind.
    store.update_info(&id, &DeviceInfo { os_ver: "17".into(), ..paired_as }).unwrap();
    assert_eq!(stored().os_ver, "17");

    // Paired again, it's what it says it is now.
    let pc = DeviceInfo { kind: DeviceKind::Desktop, os: "windows".into(), ..info("Thing") };
    store.upsert_peer(&id, &pc, 200).unwrap();
    assert_eq!(role_of(&stored()), Some(Role::Desktop));
}

#[test]
fn a_paired_device_cannot_claim_another_ones_install_id_later() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let (phone, other) = (DeviceId([0x01; 32]), DeviceId([0x02; 32]));
    let mut mine = info("My Phone");
    mine.install_id = Some("0123456789abcdef0123456789abcdef".into());
    let mut theirs = info("Their Phone");
    theirs.install_id = Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into());
    store.upsert_peer(&phone, &mine, 100).unwrap();
    store.upsert_peer(&other, &theirs, 200).unwrap();

    // On a later connection the other device reports this phone's install ID.
    let mut claimed = theirs.clone();
    claimed.install_id = mine.install_id.clone();
    store.update_info(&other, &claimed).unwrap();
    // Nor at the next start, when duplicates are merged.
    drop(store);
    let store = Store::open(dir.path()).unwrap();

    let mut peers = store.list_peers().unwrap();
    peers.sort_by_key(|p| p.id.0);
    assert_eq!(peers.iter().map(|p| p.id).collect::<Vec<_>>(), vec![phone, other], "both stay paired");
    assert_eq!(peers[1].info.install_id, theirs.install_id, "its own install ID is kept");
}

#[test]
fn listed_devices_come_from_the_cache_in_pairing_order_and_follow_every_change() {
    let store = Store::in_memory().unwrap();
    let (a, b, c) = (DeviceId([0x11; 32]), DeviceId([0x22; 32]), DeviceId([0x33; 32]));
    assert!(store.list_peers().unwrap().is_empty());
    store.upsert_peer(&b, &info("Second"), 200).unwrap();
    store.upsert_peer(&c, &info("Same time"), 200).unwrap();
    store.upsert_peer(&a, &info("First"), 100).unwrap();
    let names = |store: &Store| -> Vec<String> {
        store.list_peers().unwrap().into_iter().map(|p| p.info.name).collect()
    };
    // Oldest first; the same pairing time in ID order.
    assert_eq!(names(&store), ["First", "Second", "Same time"]);
    store.update_info(&a, &info("First, renamed")).unwrap();
    assert_eq!(names(&store), ["First, renamed", "Second", "Same time"]);
    store.remove_peer(&b).unwrap();
    assert_eq!(names(&store), ["First, renamed", "Same time"]);
    // Read back from the database, it's the same list.
    *store.peer_cache() = None;
    assert_eq!(names(&store), ["First, renamed", "Same time"]);
}

#[test]
fn a_device_saying_the_same_name_again_leaves_its_timeline_rows_alone() {
    let store = Store::in_memory().unwrap();
    let device = DeviceId([0x13; 32]);
    store.upsert_peer(&device, &info("Pixel"), 100).unwrap();
    for at in 1..=3 {
        store
            .insert_timeline(
                &NewTimelineEntry {
                    kind: TimelineKind::Link,
                    device_id: device,
                    device_name: "Pixel".into(),
                    incoming: true,
                    timestamp: at,
                    title: String::new(),
                    detail: String::new(),
                    target: String::new(),
                    size_bytes: 0,
                    duration_secs: 0,
                    ref_id: None,
                },
                10,
            )
            .unwrap();
    }
    let changes = |store: &Store| store.with(|c| Ok(c.total_changes())).unwrap();
    let before = changes(&store);
    store.update_info(&device, &info("Pixel")).unwrap();
    assert_eq!(changes(&store) - before, 0, "nothing changed, so nothing is written");

    let before = changes(&store);
    store.update_info(&device, &info("Pixel 9")).unwrap();
    assert_eq!(changes(&store) - before, 4, "the device and its three timeline rows");
    let entries = store.query_timeline(&TimelineQuery::default(), &[]).unwrap().entries;
    assert!(entries.iter().all(|e| e.device_name == "Pixel 9"));
}

#[test]
fn that_adb_reached_a_phone_goes_with_its_pairing() {
    let store = Store::in_memory().unwrap();
    let phone = DeviceId([0x31; 32]);
    store.note_adb_reached(&phone).unwrap();
    assert!(!store.adb_reached(&phone).unwrap(), "not paired");
    store.upsert_peer(&phone, &info("Pixel"), 100).unwrap();
    assert!(!store.adb_reached(&phone).unwrap());
    store.note_adb_reached(&phone).unwrap();
    assert!(store.adb_reached(&phone).unwrap());
    store.remove_peer_with_queue(&phone).unwrap();
    store.upsert_peer(&phone, &info("Pixel"), 200).unwrap();
    assert!(!store.adb_reached(&phone).unwrap());
}
