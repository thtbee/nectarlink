// SPDX-License-Identifier: MPL-2.0

use super::*;
use nectarlink_protocol::messages::{ScreenCorners, ScreenRect};

#[cfg(unix)]
#[test]
fn the_data_folder_and_database_are_private_whatever_the_umask() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("nectarlink");
    std::fs::create_dir(&data).unwrap();
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o755)).unwrap();
    // An older version left the database readable by everyone.
    std::fs::write(data.join(FILE_NAME), b"").unwrap();
    std::fs::set_permissions(data.join(FILE_NAME), std::fs::Permissions::from_mode(0o644)).unwrap();

    keep_private(&data);
    let store = Store::open(&data).unwrap();
    store.upsert_peer(&DeviceId([7; 32]), &info("Pixel"), 1).unwrap();

    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&data), 0o700);
    assert_eq!(mode(&data.join(FILE_NAME)), 0o600);
    let wal = data.join(format!("{FILE_NAME}-wal"));
    if wal.exists() {
        assert_eq!(mode(&wal), 0o600, "SQLite gives the WAL the database's mode");
    }
}

fn info(name: &str) -> DeviceInfo {
    DeviceInfo {
        name: name.into(),
        kind: DeviceKind::Phone,
        os: "android".into(),
        os_ver: "16".into(),
        model: None,
        accent: Some(0xFF8A5100),
        screen: Some(ScreenShape {
            v: 1,
            aspect: 0.45,
            corners: Some(ScreenCorners { tl: 0.085, tr: 0.085, br: 0.085, bl: 0.085 }),
            cutouts: vec![ScreenRect { x: 0.46, y: 0.018, w: 0.08, h: 0.036 }],
            cutout_path: Some("M 0.5 0.018 L 0.54 0.036 L 0.5 0.054 L 0.46 0.036 Z".into()),
        }),
        install_id: None,
        app: None,
    }
}

/// The device as the database has it, bypassing the cache.
fn stored_peer(store: &Store, id: &DeviceId) -> Option<PeerRecord> {
    store
        .with(|c| {
            c.query_row(&format!("{SELECT} WHERE id = ?1"), [id.as_bytes().as_slice()], row_to_peer)
                .optional()
        })
        .unwrap()
}

fn assert_cache_matches(store: &Store, ids: &[DeviceId]) {
    for id in ids {
        assert_eq!(store.get_peer(id).unwrap(), stored_peer(store, id), "cached copy of {id}");
        assert_eq!(store.is_paired(id).unwrap(), stored_peer(store, id).is_some());
    }
}

mod chat;
mod chat_notes;
mod chat_seal;
mod copies;
mod peers;
mod queue;
mod schema;
mod timeline;
mod unlock;

#[cfg(feature = "perf-tests")]
#[test]
fn lock_timing_counts_the_wait_and_the_hold_apart() {
    let store = Store::in_memory().unwrap();
    let before = lock_timing::snapshot();
    let (held, wait_for_it) = std::sync::mpsc::channel();
    std::thread::scope(|s| {
        s.spawn(|| {
            store
                .with(|_| {
                    held.send(()).unwrap();
                    std::thread::sleep(std::time::Duration::from_millis(60));
                    Ok(())
                })
                .unwrap();
        });
        wait_for_it.recv().unwrap();
        store.with(|_| Ok(())).unwrap();
    });
    let after = lock_timing::snapshot();
    // Other tests may use a store at the same time: only lower bounds hold.
    assert!(after.taken >= before.taken + 2, "{after:?}");
    assert!(after.released >= before.released + 2, "{after:?}");
    assert!(after.hold_max >= std::time::Duration::from_millis(50), "{after:?}");
    assert!(after.wait_max >= std::time::Duration::from_millis(30), "{after:?}");
    assert!(after.wait_total >= after.wait_max && after.hold_total >= after.hold_max, "{after:?}");
}
