// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `Preferences`' helper tests.

use super::new_rule_id;

/// The code of the method `name` in `source`, without its comment lines.
fn method(source: &str, name: &str) -> String {
    let code = source.split(&format!("\n    fn {name}(")).nth(1);
    let code = code.or_else(|| source.split(&format!("\n    pub(super) fn {name}(")).nth(1));
    let code = code.unwrap_or_else(|| panic!("no fn {name}")).split("\n    }\n").next().unwrap();
    code.lines().filter(|line| !line.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
}

/// Every name in `code` that comes right after `before`, with what follows it.
fn names_after<'a>(code: &'a str, before: &str) -> Vec<(&'a str, &'a str)> {
    let in_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    code.match_indices(before)
        // `p.` isn't the end of `map.`.
        .filter(|(at, _)| !before.starts_with(in_name) || !code[..*at].ends_with(in_name))
        .map(|(at, _)| {
            let rest = &code[at + before.len()..];
            rest.split_at(rest.find(|c: char| !in_name(c)).unwrap_or(rest.len()))
        })
        .collect()
}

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
    let load = method(&init, "project_settings");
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

/// Saving writes every setting. One that's saved from the object but never
/// loaded onto it shows its default, and the next save of anything else puts
/// that default in the file. The compiler can't see it, so this reads the
/// source. Settings kept elsewhere aren't read from `p.` and don't count.
#[test]
fn every_setting_saved_from_the_object_is_loaded_onto_it() {
    use crate::bridge::pins::sources;
    use std::collections::BTreeSet;
    let prefs = sources(&["src/bridge/prefs.rs"]);
    let mut load = method(&sources(&["src/bridge/prefs/init.rs"]), "project_settings");
    // Some are set by a method that also shows more about them.
    let shown: Vec<String> = names_after(&load, ".show_")
        .iter()
        .filter(|(_, rest)| rest.starts_with('('))
        .map(|(name, _)| method(&prefs, &format!("show_{name}")))
        .collect();
    load.push_str(&shown.concat());

    // `.set_`, since `crate::..::set_` hands the value to another part of the app.
    let mut loaded: BTreeSet<&str> = names_after(&load, ".set_").into_iter().map(|(name, _)| name).collect();
    loaded.extend(
        names_after(&load, ".rust_mut().")
            .into_iter()
            .filter(|(_, rest)| rest.starts_with(" = "))
            .map(|(name, _)| name),
    );
    let save = method(&prefs, "current_settings");
    let saved: BTreeSet<&str> = names_after(&save, "p.").into_iter().map(|(name, _)| name).collect();
    assert!(saved.len() > 150, "only {} settings found: {saved:?}", saved.len());
    let forgotten: Vec<&&str> = saved.difference(&loaded).collect();
    assert!(forgotten.is_empty(), "saved but not loaded in `project_settings`: {forgotten:?}");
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
