// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `Preferences`' helper tests.

use super::new_rule_id;

/// The object needs a running Qt to be built, so this reads the source. A
/// handler connected before the settings are loaded saves them as they load,
/// and one never connected loses every change made in that part of Settings.
#[test]
fn the_settings_load_before_any_handler_and_every_handler_is_connected() {
    use crate::bridge::pins::{fn_body, sources};
    let body = fn_body(
        &sources(&["src/bridge/prefs.rs"]),
        "impl cxx_qt::Initialize for qobject::Preferences",
        "initialize",
    );
    let steps: Vec<&str> =
        body.split("self.as_mut().").skip(1).map(|step| step.split('(').next().unwrap()).collect();
    let load = steps.iter().position(|s| *s == "project_settings").expect("the settings are loaded");
    let first = steps.iter().position(|s| s.starts_with("connect_")).expect("handlers are connected");
    assert!(load < first, "{steps:?}");
    assert!(!steps[first..].iter().any(|s| s.starts_with("project_") || s.starts_with("set_")), "{steps:?}");

    let init = sources(&["src/bridge/prefs/init.rs"]);
    let load = init.split("fn project_settings(").nth(1).expect("the settings are loaded in a step");
    let load = load.split("\n    }\n").next().unwrap();
    assert!(load.contains("set_theme(") && !load.contains("_changed("), "loading connects no handler");
    let mut made: Vec<&str> = init
        .lines()
        .filter_map(|line| line.trim().strip_prefix("pub(super) fn connect_")?.split('(').next())
        .collect();
    let mut connected: Vec<&str> = steps.iter().filter_map(|s| s.strip_prefix("connect_")).collect();
    assert!(made.len() > 20, "{made:?}");
    made.sort_unstable();
    connected.sort_unstable();
    assert_eq!(connected, made, "each once");
}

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

/// A dock says several things in a row, and Windows can take longer for the first.
#[test]
fn an_older_read_of_the_monitors_is_never_shown_over_a_newer_one() {
    let reads = super::Reads::new();
    let (first, second) = (reads.next(), reads.next());
    assert!(reads.is_newest(second));
    assert!(!reads.is_newest(first));
    assert!(reads.is_newest(reads.next()));
}
