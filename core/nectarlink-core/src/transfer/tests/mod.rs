// SPDX-License-Identifier: MPL-2.0

use super::*;

mod recv;
mod send;
mod staging;

#[test]
fn names_are_made_safe() {
    assert_eq!(safe_file_name("photo.jpg"), "photo.jpg");
    assert_eq!(safe_file_name(r"C:\Users\x\report.pdf"), "report.pdf");
    assert_eq!(safe_file_name("../../etc/passwd"), "passwd");
    assert_eq!(safe_file_name("a\nb"), "a_b");
    // Marks that reverse text would hide the ending; joiners are part of some scripts.
    assert_eq!(safe_file_name("photo\u{202E}gnp.exe"), "photo_gnp.exe");
    assert_eq!(storable_name("a\u{200F}b\u{2067}.txt"), "a_b_.txt");
    assert_eq!(safe_file_name("می\u{200C}خواهم.pdf"), "می\u{200C}خواهم.pdf");
    assert_eq!(shown_name("invoice\u{202E}fdp.exe"), "invoice_fdp.exe");
    assert_eq!(safe_file_name(".."), "file");
    assert_eq!(safe_file_name(""), "file");
    assert!(safe_file_name(&"é".repeat(300)).len() <= files::MAX_NAME_BYTES);
}

#[test]
fn taken_names_get_a_number() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(unique_path(dir.path(), "a.txt"), dir.path().join("a.txt"));
    std::fs::write(dir.path().join("a.txt"), "x").unwrap();
    std::fs::write(dir.path().join("a (2).txt"), "x").unwrap();
    assert_eq!(unique_path(dir.path(), "a.txt"), dir.path().join("a (3).txt"));
    std::fs::write(dir.path().join("README"), "x").unwrap();
    assert_eq!(unique_path(dir.path(), "README"), dir.path().join("README (2)"));
    std::fs::write(dir.path().join(".env"), "x").unwrap();
    assert_eq!(unique_path(dir.path(), ".env"), dir.path().join(".env (2)"));
}

#[test]
fn names_windows_can_store() {
    assert_eq!(storable_name("photo.jpg"), "photo.jpg");
    assert_eq!(storable_name("CON"), "_CON");
    assert_eq!(storable_name("nul.txt"), "_nul.txt");
    assert_eq!(storable_name("com1"), "_com1");
    assert_eq!(storable_name("COMPUTER"), "COMPUTER");
    assert_eq!(storable_name("what?: \"x\"."), "what__ _x_");
    assert_eq!(storable_name(". "), "file");
}

#[test]
fn items_are_files_and_folders() {
    let entry = |name: &str, folder: Option<&str>| FileEntry {
        name: name.into(),
        size: 1,
        folder: folder.map(Into::into),
        blake3: None,
    };
    let entries = [
        entry("a.txt", None),
        entry("1.jpg", Some("Trip")),
        entry("2.jpg", Some("Trip/Day 2")),
        entry("b.txt", None),
        entry("x", Some("Other")),
    ];
    assert_eq!(items(&entries), ["a.txt", "Trip", "b.txt", "Other"]);
}

#[test]
fn folders_are_walked() {
    let dir = tempfile::tempdir().unwrap();
    let trip = dir.path().join("Trip");
    std::fs::create_dir_all(trip.join("Day 1")).unwrap();
    std::fs::create_dir_all(trip.join("empty")).unwrap();
    std::fs::write(trip.join("Day 1").join("b.jpg"), "b").unwrap();
    std::fs::write(trip.join("a.jpg"), "a").unwrap();
    std::fs::write(dir.path().join("note.txt"), "n").unwrap();
    let files = outgoing_paths(&[dir.path().join("note.txt"), trip]).unwrap();
    let listed: Vec<(&str, Option<&str>)> =
        files.iter().map(|f| (f.name.as_str(), f.folder.as_deref())).collect();
    assert_eq!(listed, [("note.txt", None), ("b.jpg", Some("Trip/Day 1")), ("a.jpg", Some("Trip"))]);
}

#[test]
fn ids_are_valid() {
    assert!(nectarlink_protocol::messages::is_valid_transfer_id(&new_id()));
    assert_ne!(new_id(), new_id());
}

#[cfg(unix)]
#[test]
fn unique_path_skips_dangling_symlinks() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("never-create.txt");
    let dangling = dir.path().join("report.txt");
    symlink(&target, &dangling).unwrap();
    assert!(!dangling.exists(), "symlink target does not exist yet");

    assert_eq!(unique_path(dir.path(), "report.txt"), dir.path().join("report (2).txt"));

    let staged = tempfile::tempdir().unwrap();
    let src = staged.path().join("staged.bin");
    std::fs::write(&src, b"incoming").unwrap();
    let saved = save_received(dir.path(), "report.txt", &src).unwrap();
    assert_eq!(saved, dir.path().join("report (2).txt"));
    assert_eq!(std::fs::read(&saved).unwrap(), b"incoming");
    assert!(!target.exists(), "must not follow dangling symlink outside dir");
    assert!(
        std::fs::symlink_metadata(&dangling).unwrap().file_type().is_symlink(),
        "dangling symlink itself must remain untouched"
    );
}

#[cfg(unix)]
#[test]
fn unique_path_stops_probing_on_non_not_found_io_error() {
    let dir = tempfile::tempdir().unwrap();
    let not_a_dir = dir.path().join("regular_file");
    std::fs::write(&not_a_dir, b"x").unwrap();

    // Probing `regular_file/a.txt` returns ENOTDIR (not NotFound):
    // unique_path must neither return `regular_file/a.txt` as free nor spin.
    let picked = unique_path(&not_a_dir, "a.txt");
    assert_ne!(picked, not_a_dir.join("a.txt"));
    assert_ne!(picked, not_a_dir.join("a (2).txt"));
}
