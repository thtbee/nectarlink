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
        // From 0.1.8-nightly.10.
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

/// 0.1.8-nightly.10 has this schema, and kept more in it and beside it.
#[test]
fn the_data_of_0_1_8_nightly_10_is_used_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    current(dir.path());
    let conn = Connection::open(dir.path().join(FILE_NAME)).unwrap();
    conn.execute_batch(
        "INSERT INTO meta (key, value) VALUES ('readable_from', '14'), ('restored', 'before_update');",
    )
    .unwrap();
    drop(conn);
    let newer = dir.path().join("nectarlink.db.newer-9999999999");
    std::fs::write(&newer, b"x").unwrap();

    let store = Store::open(dir.path()).unwrap();
    assert!(store.is_paired(&PHONE).unwrap());
    assert_eq!(timeline_len(&store), 1);
    assert_eq!(store.take_restored(), None, "nothing was damaged");
    assert_eq!(NotSent::from("Paused after going back to an older version"), NotSent::Failed);

    drop_all(dir.path()).unwrap();
    assert!(!newer.exists(), "Clear everything means that one too");
}

/// A later schema mustn't look like one that 0.1.8-nightly.10 can read.
#[test]
fn an_upgrade_forgets_which_versions_could_read_the_schema_before() {
    let dir = tempfile::tempdir().unwrap();
    from_0_1_7(dir.path());
    let conn = Connection::open(dir.path().join(FILE_NAME)).unwrap();
    conn.execute("INSERT INTO meta (key, value) VALUES ('readable_from', '12')", []).unwrap();
    drop(conn);
    let store = Store::open(dir.path()).unwrap();
    let left: i64 = store
        .with(|c| c.query_row("SELECT COUNT(*) FROM meta WHERE key = 'readable_from'", [], |r| r.get(0)))
        .unwrap();
    assert_eq!(left, 0);
}
