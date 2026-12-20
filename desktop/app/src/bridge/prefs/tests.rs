// SPDX-License-Identifier: GPL-3.0-or-later
//! `Preferences`' helper tests.

use super::new_rule_id;

#[test]
fn only_paths_count_as_folders_without_a_file_url() {
    use super::names_a_path;
    assert!(names_a_path(r"D:\Phone"));
    assert!(names_a_path("D:/plain"));
    assert!(names_a_path(r"\\server\share"));
    assert!(names_a_path("/home/me/Music"));
    assert!(names_a_path("Relative folder"));
    assert!(names_a_path("/home/me/a:b"), "a colon further on");
    // Places the Windows picker can show that aren't folders on disk.
    assert!(!names_a_path("shell:::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}"));
    assert!(!names_a_path("clsid:{20D04FE0-3AEA-1069-A2D8-08002B30309D}"));
    assert!(!names_a_path("file:"));
    assert!(!names_a_path("https://example.com/folder"));
}

#[cfg(windows)]
#[test]
fn a_chosen_folder_reads_as_a_windows_path() {
    use super::folder_from_url;
    use cxx_qt_lib::QString;
    let path = |url: &str| folder_from_url(&QString::from(url)).map(|p| p.to_string_lossy().into_owned());
    assert_eq!(path("file:///C:/Users/me/Phone%20sync").as_deref(), Some(r"C:\Users\me\Phone sync"));
    assert_eq!(path("file://server/share/photos").as_deref(), Some(r"\\server\share\photos"));
    assert_eq!(path("D:/plain").as_deref(), Some(r"D:\plain"));
    assert_eq!(path("  "), None);
}

#[test]
fn a_new_rule_never_gets_an_id_in_use() {
    // The old scheme: rules 1 and 2, rule 1 deleted, the next one became 2 again.
    let first = new_rule_id("sync", ["sync-2"].into_iter());
    assert!(first.starts_with("sync-") && first != "sync-2");
    let second = new_rule_id("sync", ["sync-2", first.as_str()].into_iter());
    assert_ne!(second, first);
    assert!(new_rule_id("auto", std::iter::empty()).starts_with("auto-"));
}
