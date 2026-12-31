// SPDX-License-Identifier: MPL-2.0

use super::*;

const PHONE: DeviceId = DeviceId([7; 32]);

/// The files in `dir` whose name goes on after the database's, by that part.
fn beside_the_database(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .filter_map(|name| Some(name.strip_prefix("nectarlink.db.")?.to_owned()))
        .collect();
    names.sort();
    names
}

/// The database 0.1.7 leaves: schema 12, with a phone, a switch turned off for it, a
/// Timeline entry and a chat in plain text.
fn from_0_1_7(dir: &Path) {
    let conn = Connection::open(dir.join(FILE_NAME)).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    register_functions(&conn).unwrap();
    for sql in &MIGRATIONS[..12] {
        conn.execute_batch(sql).unwrap();
    }
    conn.pragma_update(None, "user_version", 12).unwrap();
    conn.execute(
        "INSERT INTO peers (id, name, kind, os, os_ver, paired_at) VALUES (?1, 'Pixel', 'phone', 'android', '16', 5)",
        [PHONE.as_bytes().as_slice()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO peer_toggles (peer, toggle, enabled) VALUES (?1, 'clipboard', 0), (?1, 'unlock', 1)",
        [PHONE.as_bytes().as_slice()],
    )
    .unwrap();
    add_history(&conn);
}

fn add_history(conn: &Connection) {
    conn.execute(
        "INSERT INTO timeline (kind, device_id, device_name, incoming, timestamp, title)
         VALUES ('file', ?1, 'Pixel', 1, 9, 'photo.jpg')",
        [PHONE.as_bytes().as_slice()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO chat_messages (peer, thread_id, sender, text, time_ms) VALUES (?1, 't', 'Sam', 'see you at nine', 9)",
        [PHONE.to_string()],
    )
    .unwrap();
}

/// A database of this version, closed.
fn current(dir: &Path) {
    let store = Store::open(dir).unwrap();
    store.upsert_peer(&PHONE, &info("Pixel"), 5).unwrap();
    store.set_toggle(&PHONE, "clipboard", false).unwrap();
    store.set_toggle(&PHONE, "unlock", true).unwrap();
    store
        .with(|c| {
            add_history(c);
            Ok(())
        })
        .unwrap();
}

/// Overwrites the first page of `table`, as a disk that lost it would.
fn damage(dir: &Path, table: &str) {
    use std::io::{Seek, SeekFrom, Write};
    let path = dir.join(FILE_NAME);
    let (page, size): (u64, u64) = {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
        let page: i64 = conn
            .query_row("SELECT rootpage FROM sqlite_master WHERE name = ?1", [table], |r| r.get(0))
            .unwrap();
        let size: i64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap();
        (page as u64, size as u64)
    };
    let mut file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    file.seek(SeekFrom::Start((page - 1) * size)).unwrap();
    file.write_all(&vec![0xFF; size as usize]).unwrap();
}

fn timeline_len(store: &Store) -> u32 {
    store.timeline_total_count().unwrap()
}

#[test]
fn an_upgrade_leaves_a_copy_an_older_version_can_open() {
    let dir = tempfile::tempdir().unwrap();
    from_0_1_7(dir.path());
    // From an upgrade before that one.
    std::fs::write(dir.path().join("nectarlink.db.v9"), b"older").unwrap();
    let store = Store::open(dir.path()).unwrap();
    assert!(store.is_paired(&PHONE).unwrap());
    assert_eq!(store.chat_cache_counts().unwrap().1, 1);
    assert_eq!(store.take_restored(), None);
    drop(store);
    assert_eq!(beside_the_database(dir.path()), ["v12"], "one is kept");

    let copy = dir.path().join("nectarlink.db.v12");
    {
        let conn = Connection::open(&copy).unwrap();
        let count = |table: &str| -> i64 {
            conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap()
        };
        assert_eq!(schema_of(&conn).unwrap(), 12);
        assert_eq!((count("peers"), count("peer_toggles"), count("timeline")), (1, 2, 1));
        assert_eq!(count("chat_messages"), 0);
    }
    let bytes = std::fs::read(&copy).unwrap();
    assert!(!bytes.windows(15).any(|w| w == b"see you at nine"), "no chat in it, not even in a free page");

    // Nothing to upgrade: the copy stays as it is, until it's told to go.
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(std::fs::read(&copy).unwrap(), bytes);
    store.drop_copies().unwrap();
    assert!(beside_the_database(dir.path()).is_empty());
}

#[test]
fn an_upgrade_goes_on_without_room_for_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    from_0_1_7(dir.path());
    // A folder in its place can't be written, as a full disk can't.
    std::fs::create_dir(dir.path().join("nectarlink.db.copying")).unwrap();
    // One from an earlier upgrade would take more back than the user is told.
    for older in ["v11", "v12"] {
        std::fs::write(dir.path().join(format!("nectarlink.db.{older}")), b"older").unwrap();
    }
    let store = Store::open(dir.path()).unwrap();
    assert!(store.is_paired(&PHONE).unwrap());
    assert_eq!(beside_the_database(dir.path()), ["copying"]);
}

#[test]
fn a_new_database_has_nothing_to_copy() {
    let dir = tempfile::tempdir().unwrap();
    Store::open(dir.path()).unwrap();
    assert!(beside_the_database(dir.path()).is_empty());
}

#[test]
fn an_upgrade_that_fails_leaves_the_database_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    from_0_1_7(dir.path());
    // The last upgrade's column is there already: that one fails, after all the others.
    Connection::open(dir.path().join(FILE_NAME))
        .unwrap()
        .execute_batch("ALTER TABLE chat_threads ADD COLUMN sealed_id BLOB;")
        .unwrap();
    assert!(Store::open(dir.path()).is_err());
    let conn = Connection::open(dir.path().join(FILE_NAME)).unwrap();
    assert_eq!(schema_of(&conn).unwrap(), 12);
    assert_eq!(beside_the_database(dir.path()), ["v12"], "and isn't taken for a damaged one");
}

#[test]
fn a_damaged_database_keeps_its_devices() {
    let dir = tempfile::tempdir().unwrap();
    current(dir.path());
    damage(dir.path(), "chat_pictures");
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(store.get_peer(&PHONE).unwrap().unwrap().info.name, "Pixel");
    assert_eq!(store.toggle(&PHONE, "clipboard").unwrap(), Some(false), "what was off stays off");
    assert_eq!(store.toggle(&PHONE, "unlock").unwrap(), None, "set up again by hand");
    assert_eq!(timeline_len(&store), 1);
    assert_eq!(store.take_restored(), Some(RestoredStorage::Pairings));
    assert_eq!(store.take_restored(), None, "said once");
    drop(store);
    let kept = beside_the_database(dir.path());
    assert!(kept.iter().any(|name| name.starts_with("damaged-")), "{kept:?}");
    assert!(!kept.iter().any(|name| name.starts_with("restor")), "{kept:?}");

    // It's a database like any other from here.
    let store = Store::open(dir.path()).unwrap();
    assert!(store.is_paired(&PHONE).unwrap());
    store.drop_copies().unwrap();
    assert!(beside_the_database(dir.path()).is_empty());
}

#[test]
fn a_damaged_timeline_doesnt_cost_the_devices() {
    let dir = tempfile::tempdir().unwrap();
    current(dir.path());
    damage(dir.path(), "timeline");
    damage(dir.path(), "chat_pictures");
    let store = Store::open(dir.path()).unwrap();
    assert!(store.is_paired(&PHONE).unwrap());
    assert_eq!(timeline_len(&store), 0);
}

#[test]
fn what_waits_to_be_sent_and_the_devices_outlast_damage_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    current(dir.path());
    let text = QueuePayload::Link { url: "https://example.org".into(), title: None };
    Store::open(dir.path()).unwrap().enqueue_send_item("q1", &PHONE, &text, None, 9).unwrap();
    damage(dir.path(), "meta");
    let store = Store::open(dir.path()).unwrap();
    assert!(store.is_paired(&PHONE).unwrap());
    assert_eq!(store.toggle(&PHONE, "clipboard").unwrap(), Some(false));
    assert!(store.has_queue_item("q1"));
    assert_eq!(store.take_restored(), Some(RestoredStorage::Pairings));
}

#[test]
fn what_is_kept_about_the_devices_comes_from_the_copy_when_its_damaged() {
    let dir = tempfile::tempdir().unwrap();
    from_0_1_7(dir.path());
    Connection::open(dir.path().join(FILE_NAME))
        .unwrap()
        .execute("INSERT INTO meta (key, value) VALUES ('hidden', 'an app')", [])
        .unwrap();
    let later = DeviceId([8; 32]);
    Store::open(dir.path()).unwrap().upsert_peer(&later, &info("Tablet"), 6).unwrap();
    damage(dir.path(), "meta");
    let store = Store::open(dir.path()).unwrap();
    assert!(store.is_paired(&PHONE).unwrap() && store.is_paired(&later).unwrap());
    let hidden: String =
        store.with(|c| c.query_row("SELECT value FROM meta WHERE key = 'hidden'", [], |r| r.get(0))).unwrap();
    assert_eq!(hidden, "an app");
}

// Damaged where the switches are: devices without them would get everything again.
#[test]
fn devices_without_their_switches_come_from_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    from_0_1_7(dir.path());
    let later = DeviceId([8; 32]);
    Store::open(dir.path()).unwrap().upsert_peer(&later, &info("Tablet"), 6).unwrap();
    damage(dir.path(), "peer_toggles");
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(store.toggle(&PHONE, "clipboard").unwrap(), Some(false));
    assert_eq!(store.toggle(&PHONE, "unlock").unwrap(), None);
    assert!(!store.is_paired(&later).unwrap(), "paired after the copy was made");
    assert_eq!(store.take_restored(), Some(RestoredStorage::Copy));
}

#[test]
fn an_unreadable_database_without_a_copy_starts_over() {
    // What a power cut can leave: zeros, or something else altogether.
    for bytes in [vec![0u8; 8192], b"not a database at all, ".repeat(400)] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE_NAME), &bytes).unwrap();
        let store = Store::open(dir.path()).unwrap();
        assert!(store.list_peers().unwrap().is_empty());
        assert_eq!(store.take_restored(), Some(RestoredStorage::Nothing));
        let kept = beside_the_database(dir.path());
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!(std::fs::read(dir.path().join(format!("nectarlink.db.{}", kept[0]))).unwrap(), bytes);
    }
}

#[test]
fn putting_a_new_database_in_place_can_be_cut_off() {
    let dir = tempfile::tempdir().unwrap();
    current(dir.path());
    let path = dir.path().join(FILE_NAME);
    let restored = dir.path().join("nectarlink.db.restored");
    // Before the damaged one was moved: it's still what counts.
    std::fs::copy(&path, &restored).unwrap();
    assert!(Store::open(dir.path()).unwrap().is_paired(&PHONE).unwrap());
    assert!(!restored.exists());

    // After that, with its log still there.
    std::fs::rename(&path, &restored).unwrap();
    let log = dir.path().join("nectarlink.db-wal");
    std::fs::write(&log, b"the damaged one's").unwrap();
    let store = Store::open(dir.path()).unwrap();
    assert!(store.is_paired(&PHONE).unwrap());
    assert!(!restored.exists());
    assert_ne!(std::fs::read(&log).unwrap_or_default(), b"the damaged one's");
}

#[test]
fn copies_go_by_themselves_after_a_month() {
    let dir = tempfile::tempdir().unwrap();
    let day = std::time::Duration::from_secs(86_400);
    let now = std::time::SystemTime::now();
    let secs = |at: std::time::SystemTime| at.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let (old, new) = (secs(now - 31 * day), secs(now - 29 * day));
    for name in [
        "nectarlink.db.v12".to_owned(),
        "nectarlink.db.v13".to_owned(),
        format!("nectarlink.db.damaged-{old}"),
        format!("nectarlink.db.damaged-{old}-wal"),
        format!("nectarlink.db.damaged-{new}"),
        format!("nectarlink.db.newer-{old}"),
        format!("nectarlink.db.newer-{new}"),
    ] {
        std::fs::write(dir.path().join(name), b"x").unwrap();
    }
    let copy = std::fs::OpenOptions::new().write(true).open(dir.path().join("nectarlink.db.v12")).unwrap();
    copy.set_modified(now - 31 * day).unwrap();
    drop(copy);
    Store::open(dir.path()).unwrap();
    assert_eq!(
        beside_the_database(dir.path()),
        [format!("damaged-{new}"), format!("newer-{new}"), "v13".to_owned()]
    );
}

/// What a version after this one does to the database: it only adds something, or it changes
/// what's there, with the copy from before beside it. Runs `more` in it too.
fn a_newer_version(dir: &Path, only_adds: bool, more: &str) {
    let conn = Connection::open(dir.join(FILE_NAME)).unwrap();
    let schema = schema_of(&conn).unwrap();
    if !only_adds {
        write_copy(&conn, schema, &dir.join(format!("nectarlink.db.v{schema}"))).unwrap();
        conn.execute_batch("ALTER TABLE peers RENAME COLUMN name TO called;").unwrap();
        conn.execute("UPDATE meta SET value = ?1 WHERE key = 'readable_from'", [(schema + 1).to_string()])
            .unwrap();
    }
    conn.execute_batch(
        "CREATE TABLE moons (id INTEGER PRIMARY KEY);
         ALTER TABLE timeline ADD COLUMN moon TEXT NOT NULL DEFAULT '';",
    )
    .unwrap();
    conn.execute_batch(more).unwrap();
    conn.pragma_update(None, "user_version", (schema + 1) as i64).unwrap();
}

fn version_in(path: &Path) -> usize {
    schema_of(&Connection::open(path).unwrap()).unwrap()
}

#[test]
fn a_database_says_which_versions_can_read_it() {
    assert_eq!(readable_from(12), 12);
    assert_eq!(readable_from(13), 12, "v13 only adds");
    assert_eq!(readable_from(16), 14, "v14 changes what's there, v15 and v16 add");
    assert_eq!(readable_from(18), 18);
    let dir = tempfile::tempdir().unwrap();
    from_0_1_7(dir.path());
    Store::open(dir.path()).unwrap();
    let conn = Connection::open(dir.path().join(FILE_NAME)).unwrap();
    let from: String =
        conn.query_row("SELECT value FROM meta WHERE key = 'readable_from'", [], |r| r.get(0)).unwrap();
    assert_eq!(from, readable_from(MIGRATIONS.len()).to_string());
}

#[test]
fn up_down_and_up_loses_nothing_when_the_newer_version_only_added() {
    let dir = tempfile::tempdir().unwrap();
    current(dir.path());
    a_newer_version(dir.path(), true, "INSERT INTO moons (id) VALUES (1);");
    let newer = MIGRATIONS.len() + 1;
    assert_eq!(data_fit(dir.path()).unwrap(), DataFit::AsItIs);

    // Back: the same database, with what the newer version did.
    let store = Store::open(dir.path()).unwrap();
    assert!(store.is_paired(&PHONE).unwrap());
    assert_eq!(timeline_len(&store), 1);
    assert_eq!(store.take_restored(), None);
    let later = DeviceId([8; 32]);
    store.upsert_peer(&later, &info("Tablet"), 6).unwrap();
    store
        .with(|c| {
            add_history(c);
            Ok(())
        })
        .unwrap();
    drop(store);
    assert!(beside_the_database(dir.path()).is_empty(), "nothing set aside");

    // And up again: its own schema and rows, and what the older one wrote meanwhile.
    let path = dir.path().join(FILE_NAME);
    assert_eq!(version_in(&path), newer);
    let conn = Connection::open(path).unwrap();
    let count = |table: &str| -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap()
    };
    assert_eq!((count("moons"), count("peers"), count("timeline")), (1, 2, 2));
}

#[test]
fn up_down_and_up_goes_through_the_copy_when_the_newer_version_changed_it() {
    let dir = tempfile::tempdir().unwrap();
    current(dir.path());
    a_newer_version(dir.path(), false, "DELETE FROM timeline;");
    let newer = MIGRATIONS.len() + 1;
    assert_eq!(data_fit(dir.path()).unwrap(), DataFit::FromCopy);
    assert_eq!(version_in(&dir.path().join(FILE_NAME)), newer, "asking changes nothing");

    let store = Store::open(dir.path()).unwrap();
    assert_eq!(store.get_peer(&PHONE).unwrap().unwrap().info.name, "Pixel");
    assert_eq!(timeline_len(&store), 1);
    assert_eq!(store.take_restored(), Some(RestoredStorage::BeforeUpdate));
    assert_eq!(store.take_restored(), None, "said once");
    drop(store);
    let kept = beside_the_database(dir.path());
    let aside = kept.iter().find(|name| name.starts_with("newer-")).expect("the newer one is kept");
    assert_eq!(version_in(&dir.path().join(format!("nectarlink.db.{aside}"))), newer);
    assert!(!kept.iter().any(|name| name.starts_with("restor")), "{kept:?}");

    // The next start finds nothing to do, and the newer version can upgrade it once more.
    assert_eq!(Store::open(dir.path()).unwrap().take_restored(), None);
    a_newer_version(dir.path(), false, "");
    assert_eq!(version_in(&dir.path().join(FILE_NAME)), newer);
    Store::open(dir.path()).unwrap().drop_copies().unwrap();
    assert!(beside_the_database(dir.path()).is_empty(), "Clear everything takes it too");
}

#[test]
fn without_a_copy_the_newer_database_stays_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    current(dir.path());
    a_newer_version(dir.path(), false, "");
    std::fs::remove_file(dir.path().join(format!("nectarlink.db.v{}", MIGRATIONS.len()))).unwrap();
    assert_eq!(data_fit(dir.path()).unwrap(), DataFit::No);
    assert!(matches!(Store::open(dir.path()), Err(Error::Storage(_))));
    assert_eq!(version_in(&dir.path().join(FILE_NAME)), MIGRATIONS.len() + 1);
    assert!(beside_the_database(dir.path()).is_empty());
    // One from 0.1.7 or older doesn't say who can read it: nobody older, then.
    let conn = Connection::open(dir.path().join(FILE_NAME)).unwrap();
    conn.execute("DELETE FROM meta WHERE key = 'readable_from'", []).unwrap();
    assert_eq!(data_fit(dir.path()).unwrap(), DataFit::No);
    assert_eq!(data_fit(tempfile::tempdir().unwrap().path()).unwrap(), DataFit::AsItIs, "no data yet");
}

#[test]
fn going_back_undoes_no_permission_and_sends_nothing_twice() {
    let dir = tempfile::tempdir().unwrap();
    let unpaired = DeviceId([9; 32]);
    let link = |n: u8| QueuePayload::Link { url: format!("https://example.org/{n}"), title: None };
    {
        let store = Store::open(dir.path()).unwrap();
        for (device, name) in [(PHONE, "Pixel"), (unpaired, "Tablet")] {
            store.upsert_peer(&device, &info(name), 5).unwrap();
        }
        store.set_toggle(&PHONE, "clipboard", true).unwrap();
        store.set_toggle(&PHONE, "files", false).unwrap();
        store.set_toggle(&PHONE, "unlock", true).unwrap();
        for n in [1, 2] {
            store.enqueue_send_item(&format!("q{n}"), &PHONE, &link(n), None, 9).unwrap();
            store
                .with(|c| {
                    c.execute(
                        "INSERT INTO timeline (kind, device_id, device_name, incoming, timestamp, target, ref_id)
                         VALUES ('message', ?1, 'Pixel', 0, 9, 'waiting', ?2)",
                        params![PHONE.as_bytes().as_slice(), format!("chat:n{n}")],
                    )
                })
                .unwrap();
        }
    }
    let hex = |id: &DeviceId| id.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>();
    let since = format!(
        "DELETE FROM peers WHERE id = x'{gone}';
         UPDATE peer_toggles SET enabled = 0 WHERE toggle = 'clipboard';
         UPDATE peer_toggles SET enabled = 1 WHERE toggle = 'files';
         INSERT INTO peer_toggles (peer, toggle, enabled) VALUES (x'{phone}', 'photos', 0);
         DELETE FROM send_queue WHERE id = 'q1';
         UPDATE timeline SET target = '' WHERE ref_id = 'chat:n1';
         INSERT INTO finished_transfers (peer_id, transfer_id, finished_at) VALUES ('{phone_id}', 't1', 5);",
        gone = hex(&unpaired),
        phone = hex(&PHONE),
        phone_id = PHONE,
    );
    a_newer_version(dir.path(), false, &since);
    let store = Store::open(dir.path()).unwrap();
    assert!(store.is_paired(&PHONE).unwrap());
    assert!(!store.is_paired(&unpaired).unwrap(), "unpaired since");
    assert_eq!(store.toggle(&PHONE, "clipboard").unwrap(), Some(false), "turned off since");
    assert_eq!(store.toggle(&PHONE, "files").unwrap(), Some(false), "off before, on since: the stricter");
    assert_eq!(store.toggle(&PHONE, "photos").unwrap(), Some(false));
    assert_eq!(store.toggle(&PHONE, "unlock").unwrap(), Some(true), "nothing took it away");
    assert!(store.is_transfer_finished(&PHONE, "t1").unwrap());
    // One went out since. The other is paused until the user says so.
    assert!(!store.has_queue_item("q1"));
    assert!(store.lanes_with_waiting_items(10, &std::collections::HashSet::new()).unwrap().is_empty());
    let items = store.list_send_queue(Some(&PHONE)).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "q2");
    assert_eq!(items[0].status, QueueStatus::Failed { why: NotSent::PausedOlder });
    let note = |id: &str| -> String {
        let of =
            |c: &Connection| c.query_row("SELECT target FROM timeline WHERE ref_id = ?1", [id], |r| r.get(0));
        store.with(of).unwrap()
    };
    assert_eq!((note("chat:n1").as_str(), note("chat:n2").as_str()), ("", "failed"));
    assert!(store.retry_queue_item("q2", 20).unwrap());
}

/// The other device was told to drop what it had of the send under its earlier IDs.
#[test]
fn a_send_that_began_anew_since_keeps_the_id_the_other_device_knows() {
    let dir = tempfile::tempdir().unwrap();
    current(dir.path());
    let file = QueuedFileSpec {
        path: dir.path().join("film.mkv"),
        uri: None,
        name: "film.mkv".into(),
        size: 5,
        folder: None,
        mtime_ms: 1,
        staged: false,
        resolved: false,
        blake3: None,
    };
    let payload = QueuePayload::Files { files: vec![file], share_on_arrival: false };
    let store = Store::open(dir.path()).unwrap();
    for id in ["anew", "same"] {
        store.enqueue_send_item(id, &PHONE, &payload, None, 9).unwrap();
        assert!(store.mark_files_sending(id, 1).unwrap());
        assert!(store.note_changed_files(id, &payload, true).unwrap());
    }
    drop(store);
    let since = "UPDATE send_queue SET payload_blob = x'0103' WHERE id = 'anew';
                 UPDATE send_queue SET payload_blob = NULL WHERE id = 'same';";
    a_newer_version(dir.path(), false, since);
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(store.begun_anew("anew").unwrap(), 3);
    assert_eq!(store.begun_anew("same").unwrap(), 1, "nothing newer is known of it");
}

#[test]
fn when_the_newer_database_cant_be_read_a_device_may_do_nothing() {
    let dir = tempfile::tempdir().unwrap();
    current(dir.path());
    Store::open(dir.path()).unwrap().set_toggle(&PHONE, "files", true).unwrap();
    // It keeps the switches somewhere else.
    a_newer_version(dir.path(), false, "ALTER TABLE peer_toggles RENAME TO switches;");
    let store = Store::open(dir.path()).unwrap();
    assert!(store.is_paired(&PHONE).unwrap());
    for (toggle, _) in crate::features::DEVICE_TOGGLES {
        let off = (*toggle != "unlock").then_some(false);
        assert_eq!(store.toggle(&PHONE, toggle).unwrap(), off, "{toggle}");
    }
}

#[test]
fn a_trials_copy_goes_with_the_others() {
    let dir = tempfile::tempdir().unwrap();
    current(dir.path());
    let trial = dir.path().join(TRIAL_FOLDER);
    std::fs::create_dir(&trial).unwrap();
    copy_database(dir.path(), &trial).unwrap();
    let store = Store::open(dir.path()).unwrap();
    store.drop_copies().unwrap();
    assert!(!trial.exists());
    assert!(store.is_paired(&PHONE).unwrap());
    store.drop_copies().unwrap();
}

#[test]
fn going_back_can_be_cut_off() {
    let dir = tempfile::tempdir().unwrap();
    current(dir.path());
    a_newer_version(dir.path(), false, "");
    let path = dir.path().join(FILE_NAME);
    let [restoring, restored, aside] = ["restoring", "restored", "newer-9999999999"]
        .map(|name| dir.path().join(format!("nectarlink.db.{name}")));
    // While the copy is made, or before the newer one is moved: it starts over.
    std::fs::write(&restoring, b"half").unwrap();
    std::fs::write(&restored, b"whole, but not in place").unwrap();
    assert_eq!(Store::open(dir.path()).unwrap().take_restored(), Some(RestoredStorage::BeforeUpdate));
    assert!(!restored.exists() && !restoring.exists());
    // With the newer one moved and nothing in its place yet.
    std::fs::rename(&path, &restored).unwrap();
    std::fs::write(&aside, b"the newer one").unwrap();
    assert!(Store::open(dir.path()).unwrap().is_paired(&PHONE).unwrap());
    assert!(path.exists() && !restored.exists() && aside.exists());
}

#[test]
fn a_newer_version_can_try_itself_on_a_copy_of_a_database_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let trial = tempfile::tempdir().unwrap();
    copy_database(dir.path(), trial.path()).unwrap();
    assert!(!trial.path().join(FILE_NAME).exists(), "no data yet, nothing to copy");
    from_0_1_7(dir.path());
    let used = Connection::open(dir.path().join(FILE_NAME)).unwrap();
    used.execute("UPDATE peers SET name = 'Still in the log'", []).unwrap();
    copy_database(dir.path(), trial.path()).unwrap();
    crate::upgrade_copy(trial.path()).unwrap();
    assert_eq!(version_in(&trial.path().join(FILE_NAME)), MIGRATIONS.len());
    let name = Store::open(trial.path()).unwrap().get_peer(&PHONE).unwrap().unwrap().info.name;
    assert_eq!(name, "Still in the log");
    assert_eq!(schema_of(&used).unwrap(), 12, "the one in use isn't touched");
}
