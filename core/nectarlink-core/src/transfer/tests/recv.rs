// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn reading_ahead_ignores_where_another_handle_moved_the_file() {
    use std::io::{Seek, SeekFrom, Write};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f");
    let data: Vec<u8> = (0..BLOCK * 3).map(|i| (i % 251) as u8).collect();
    std::fs::File::create(&path).unwrap().write_all(&data).unwrap();
    let mut other = std::fs::File::open(&path).unwrap();
    let clone = other.try_clone().unwrap();
    let start = 100u64;
    let want = data.len() as u64 - start;

    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let reader = std::thread::spawn(move || read_ahead(vec![(ReadSource::File(clone), start, want)], &tx));
    let mut got = Vec::new();
    while let Some(block) = rx.blocking_recv() {
        got.extend_from_slice(&block.expect("reads to the end"));
        // The reader of an attempt that just ended, sharing this position.
        other.seek(SeekFrom::End(0)).unwrap();
    }
    reader.join().unwrap();
    assert!(got == data[100..], "the bytes came from where they should");
}

#[test]
fn files_hashed_in_parts_have_the_digest_of_one_go() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let data: Vec<u8> = (0..(PARALLEL_HASH_MIN as usize) * 3 + 12_345)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect();
    let chunk = blake3::CHUNK_LEN as u64;
    let min = PARALLEL_HASH_MIN;
    for len in [0, 1, chunk, min - 1, min, min + 1, min + chunk, 2 * min - 1, 2 * min + 7, 3 * min + 12_345] {
        let path = dir.path().join("f");
        std::fs::write(&path, &data[..len as usize]).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let want = blake3::hash(&data[..len as usize]).to_hex().to_string();
        for threads in [1, 2, 3, 4, 8] {
            assert_eq!(
                hash_file(&file, None, threads).unwrap(),
                (len, want.clone()),
                "{len} bytes, {threads} threads"
            );
            assert_eq!(
                hash_path(&path, threads).unwrap(),
                (len, want.clone()),
                "{len} bytes, {threads} threads"
            );
        }
    }
}

#[test]
fn queued_files_are_hashed_in_order_and_a_missing_one_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let spec = |name: &str, staged: bool, blake3: Option<String>| crate::QueuedFileSpec {
        path: dir.path().join(name),
        uri: None,
        name: name.into(),
        folder: None,
        size: 3,
        mtime_ms: 0,
        staged,
        resolved: false,
        blake3,
    };
    let mut specs = Vec::new();
    for i in 0..9 {
        let name = format!("{i}.txt");
        std::fs::write(dir.path().join(&name), format!("{i}{i}{i}")).unwrap();
        specs.push(spec(&name, false, None));
    }
    // A staged copy's digest is the one taken while copying.
    specs.push(spec("staged", true, Some("ab".repeat(32))));
    let hashed = hash_queued(&specs, &crate::NoopPlatform).unwrap();
    for (i, (size, digest)) in hashed.iter().take(9).enumerate() {
        assert_eq!(*size, 3);
        assert_eq!(*digest, blake3::hash(format!("{i}{i}{i}").as_bytes()).to_hex().to_string());
    }
    assert_eq!(hashed[9], (3, "ab".repeat(32)));

    specs.insert(4, spec("gone.txt", false, None));
    specs.insert(7, spec("also gone.txt", false, None));
    assert_eq!(
        hash_queued(&specs, &crate::NoopPlatform),
        Err("File was deleted before sending: gone.txt".to_owned())
    );
}

#[test]
fn read_ahead_opens_paths_on_demand() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.bin");
    let b = dir.path().join("b.bin");
    std::fs::write(&a, b"hello ").unwrap();
    std::fs::write(&b, b"world").unwrap();
    let plan = vec![(ReadSource::Path(a), 0, 6), (ReadSource::Path(b), 0, 5)];
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    read_ahead(plan, &tx);
    drop(tx);
    let mut out = Vec::new();
    while let Some(block) = rx.blocking_recv() {
        out.extend_from_slice(&block.unwrap());
    }
    assert_eq!(out, b"hello world");
}

#[test]
fn hash_queued_cancellable_stops_immediately_when_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let file_path = dir.path().join("big.mkv");
    let bytes = vec![0x5Au8; 64 * 1024];
    std::fs::write(&file_path, &bytes).unwrap();
    let spec = crate::QueuedFileSpec {
        path: file_path,
        uri: None,
        name: "big.mkv".into(),
        folder: None,
        size: bytes.len() as u64,
        mtime_ms: 0,
        staged: false,
        resolved: false,
        blake3: None,
    };

    let cancel = CancellationToken::new();
    let shutdown = CancellationToken::new();
    let stop = HashStop { cancel: cancel.clone(), shutdown: shutdown.clone(), read: Arc::default() };
    let ok =
        hash_queued_cancellable(std::slice::from_ref(&spec), &[], &crate::NoopPlatform, Some(&stop)).unwrap();
    assert_eq!(ok, vec![(bytes.len() as u64, blake3::hash(&bytes).to_hex().to_string())]);

    let read = stop.read.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(read, bytes.len() as u64, "what the sender shows while it reads");

    cancel.cancel();
    let err = hash_queued_cancellable(std::slice::from_ref(&spec), &[], &crate::NoopPlatform, Some(&stop));
    assert!(err.is_err(), "pre-cancelled hash must stop immediately");

    let stop_shutdown =
        HashStop { cancel: CancellationToken::new(), shutdown: shutdown.clone(), read: Arc::default() };
    shutdown.cancel();
    let err_shutdown =
        hash_queued_cancellable(std::slice::from_ref(&spec), &[], &crate::NoopPlatform, Some(&stop_shutdown));
    assert!(err_shutdown.is_err(), "shutdown token must also stop hashing immediately");
}

#[test]
fn a_queued_file_with_a_known_digest_is_not_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.bin");
    std::fs::write(&path, b"content").unwrap();
    let meta = std::fs::metadata(&path).unwrap();
    let spec = crate::QueuedFileSpec {
        path,
        uri: None,
        name: "a.bin".into(),
        folder: None,
        size: meta.len(),
        mtime_ms: crate::file_mtime_ms(&meta),
        staged: false,
        resolved: false,
        blake3: None,
    };
    let mut payload = crate::QueuePayload::Files { files: vec![spec.clone()], share_on_arrival: false };
    let first = hash_queued(&payload.files_vec(), &crate::NoopPlatform).unwrap();
    assert_eq!(first, [(7, blake3::hash(b"content").to_hex().to_string())]);
    assert!(payload.note_digests(&first));

    // The next try takes what's noted; `verify_integrity` has seen that the file is the same.
    std::fs::remove_file(&spec.path).unwrap();
    assert_eq!(hash_queued(&payload.files_vec(), &crate::NoopPlatform).unwrap(), first);
    // Without a time to check, it could be another file: read again.
    let mut undated = payload.files_vec();
    undated[0].mtime_ms = 0;
    assert!(hash_queued(&undated, &crate::NoopPlatform).is_err());
    // It grew while it was read: not the queued file's digest.
    assert!(!payload.note_digests(&[(8, "x".into())]));
}
