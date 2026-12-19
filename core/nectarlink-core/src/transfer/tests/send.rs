// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn queueing_files_reads_paths_and_stages_open_files_in_one_go() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let on_disk = dir.path().join("report.pdf");
    std::fs::write(&on_disk, b"twelve bytes").unwrap();
    let shared_item = dir.path().join("shared");
    let mut handle = std::fs::File::options()
        .create(true)
        .truncate(true)
        .read(true)
        .write(true)
        .open(&shared_item)
        .unwrap();
    handle.write_all(b"from a content uri").unwrap();
    let stage = dir.path().join("stage");
    let files = vec![
        OutgoingFile {
            name: "report.pdf".into(),
            folder: None,
            source: FileSource::Path(on_disk.clone()),
        },
        OutgoingFile {
            name: "photo.jpg".into(),
            folder: Some("Trip".into()),
            source: FileSource::File(handle),
        },
    ];

    let (specs, entries) = prepare_outgoing(files, &stage, &crate::NoopPlatform, None).unwrap();

    assert_eq!(specs.len(), 2);
    assert_eq!((specs[0].path.as_path(), specs[0].size, specs[0].staged), (on_disk.as_path(), 12, false));
    assert!(specs[0].blake3.is_none());
    // The open file was copied (from the start, though it was written to the end) and hashed.
    assert!(specs[1].staged);
    assert!(specs[1].path.starts_with(&stage));
    assert_eq!(std::fs::read(&specs[1].path).unwrap(), b"from a content uri");
    let digest = blake3::hash(b"from a content uri").to_hex().to_string();
    assert_eq!(specs[1].blake3.as_deref(), Some(digest.as_str()));
    assert_eq!(specs[1].folder.as_deref(), Some("Trip"));
    let names: Vec<(&str, u64)> = entries.iter().map(|e| (e.name.as_str(), e.size)).collect();
    assert_eq!(names, [("report.pdf", 12), ("photo.jpg", 18)]);
}

#[test]
fn queueing_a_missing_file_fails_and_leaves_what_was_staged_for_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let shared_item = dir.path().join("shared");
    std::fs::write(&shared_item, b"x").unwrap();
    let stage = dir.path().join("stage");
    let files = vec![
        OutgoingFile {
            name: "a".into(),
            folder: None,
            source: FileSource::File(std::fs::File::open(&shared_item).unwrap()),
        },
        OutgoingFile {
            name: "b".into(),
            folder: None,
            source: FileSource::Path(dir.path().join("gone")),
        },
    ];
    let err = prepare_outgoing(files, &stage, &crate::NoopPlatform, None).unwrap_err();
    assert!(matches!(err, Error::Io(ref e) if e.kind() == std::io::ErrorKind::NotFound));
    assert!(stage.exists(), "the caller removes the staging folder");
}

#[test]
fn prepare_outgoing_queues_uri_by_reference_and_enforces_copy_budget() {
    struct MapPlatform(std::collections::HashMap<String, PathBuf>);
    impl crate::Platform for MapPlatform {
        fn open_uri(&self, uri: &str) -> std::result::Result<std::fs::File, String> {
            let p = self.0.get(uri).ok_or_else(|| "missing".to_owned())?;
            std::fs::File::open(p).map_err(|e| e.to_string())
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("clip.mp4");
    std::fs::write(&video, b"0123456789abcdef").unwrap();
    let uri = "content://com.android.providers.media.documents/document/video%3A42".to_owned();
    let mut map = std::collections::HashMap::new();
    map.insert(uri.clone(), video.clone());
    let platform = Arc::new(MapPlatform(map));

    let stage = dir.path().join("stage");
    let files = vec![OutgoingFile {
        name: "clip.mp4".into(),
        folder: None,
        source: FileSource::Uri(uri.clone()),
    }];
    // Even with a 0-byte staging budget, a by-reference URI queues without copying.
    let (specs, entries) = prepare_outgoing(files, &stage, platform.as_ref(), Some(0)).unwrap();
    assert_eq!(specs.len(), 1);
    assert!(!specs[0].staged);
    assert_eq!(specs[0].uri.as_deref(), Some(uri.as_str()));
    assert_eq!(specs[0].size, 16);
    assert!(!stage.exists(), "by-reference URI must not create queue_staging files");
    assert_eq!(entries[0].size, 16);

    // Integrity verification, hashing, and resumed `read_ahead` all read via `open_uri`.
    assert!(specs[0].verify_integrity_with(platform.as_ref()).is_ok());
    let hashed = hash_queued(&specs, platform.as_ref()).unwrap();
    assert_eq!(hashed[0], (16, blake3::hash(b"0123456789abcdef").to_hex().to_string()));

    let plan = vec![(ReadSource::Uri(uri.clone(), platform.clone()), 6, 10)];
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    read_ahead(plan, &tx);
    drop(tx);
    let mut resumed = Vec::new();
    while let Some(block) = rx.blocking_recv() {
        resumed.extend_from_slice(&block.unwrap());
    }
    assert_eq!(resumed, b"6789abcdef");

    // An ephemeral FileSource::File exceeding the remaining staging budget fails with QueueFull.
    let copy_src = dir.path().join("share.bin");
    std::fs::write(&copy_src, vec![9u8; 64]).unwrap();
    let copy_files = vec![OutgoingFile {
        name: "share.bin".into(),
        folder: None,
        source: FileSource::File(std::fs::File::open(&copy_src).unwrap()),
    }];
    let err = prepare_outgoing(copy_files, &stage, platform.as_ref(), Some(32)).unwrap_err();
    match err {
        Error::QueueFull(q) => {
            assert_eq!(q.kind, crate::QueueFullKind::BytesLimit);
            assert_eq!(q.limit, crate::MAX_QUEUE_ACTIVE_BYTES);
            assert!(q.requested > 32);
        }
        other => panic!("expected QueueFull(BytesLimit), got {other:?}"),
    }
}
