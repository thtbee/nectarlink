// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Checks that every property, function and signal the app's QML uses on a
//! Rust singleton (`Updater.updateBusy`) is one the singleton has. QML finds
//! a name that isn't there only when it runs that line, as `undefined` or a
//! TypeError in the log.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use super::pins::bridge_members;

/// Signals a list model has from Qt (`QAbstractItemModel`) that QML connects to.
const LIST_MODEL_SIGNALS: &[&str] = &[
    "rowsAboutToBeInserted",
    "rowsInserted",
    "rowsAboutToBeRemoved",
    "rowsRemoved",
    "rowsMoved",
    "modelReset",
    "dataChanged",
];

/// Every file under `dir` with this extension, in name order.
fn files(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
    entries.sort();
    let mut out = Vec::new();
    for entry in entries {
        if entry.is_dir() {
            out.extend(files(&entry, extension));
        } else if entry.extension().is_some_and(|e| e == extension) {
            out.push(entry);
        }
    }
    out
}

/// Each QML singleton `source` declares, with every name QML can use on it.
/// Singletons declared in one file share their names.
fn singletons(source: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut types = Vec::new();
    let (mut singleton, mut list_model) = (false, false);
    for line in source.lines().map(str::trim) {
        if line == "#[qml_singleton]" {
            singleton = true;
        } else if line.starts_with("#[base = QAbstractListModel") {
            list_model = true;
        } else if let Some(rest) = line.strip_prefix("type ")
            && std::mem::take(&mut singleton)
        {
            types.push(rest.split([' ', '=']).next().unwrap().to_owned());
        }
    }
    let members = bridge_members(source);
    let mut names = BTreeSet::new();
    for property in &members.properties {
        let name = property.split(':').next().unwrap();
        let (first, rest) = name.split_at(1);
        names.insert(format!("set{}{rest}", first.to_uppercase()));
        names.insert(format!("{name}Changed"));
        names.insert(name.to_owned());
    }
    for function in members.invokables.iter().chain(&members.signals) {
        names.insert(function.split('(').next().unwrap().to_owned());
    }
    if list_model {
        names.extend(LIST_MODEL_SIGNALS.iter().map(|s| (*s).to_owned()));
    }
    types.into_iter().map(|t| (t, names.clone())).collect()
}

/// `line` without a `//` comment. The two slashes of a web address stay.
fn code(line: &str) -> &str {
    let comment = line.match_indices("//").find(|(at, _)| !line[..*at].ends_with(':'));
    comment.map_or(line, |(at, _)| &line[..at])
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The `Name.member` pairs in `line` whose name starts one: not `a.Name.member`.
fn uses(line: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    for (dot, _) in line.match_indices('.') {
        let before = &line[..dot];
        let start = before
            .rfind(|c| !is_word(c))
            .map_or(0, |at| at + before[at..].chars().next().map_or(0, char::len_utf8));
        let after = &line[dot + 1..];
        let member = &after[..after.find(|c| !is_word(c)).unwrap_or(after.len())];
        if start < dot && !member.is_empty() && !before[..start].ends_with(['.', '$']) {
            out.push((&before[start..], member));
        }
    }
    out
}

/// The signals each `Connections` in `qml` handles, with its target's name
/// and the line it starts on. One without a singleton for a target is left out.
fn handled(qml: &str) -> Vec<(String, String, usize)> {
    let lines: Vec<&str> = qml.lines().collect();
    let mut out = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if !line.trim_start().starts_with("Connections {") {
            continue;
        }
        let indent = &line[..line.len() - line.trim_start().len()];
        let end = if line.trim_end().ends_with('}') {
            at
        } else {
            let close = format!("{indent}}}");
            (at..lines.len()).find(|&i| lines[i] == close).expect("the Connections ends")
        };
        let block = lines[at..=end].iter().map(|l| code(l)).collect::<Vec<_>>().join("\n");
        let Some(target) = block.split("target: ").nth(1) else { continue };
        let target = target.split(['\n', ';', '}']).next().unwrap().trim();
        for handler in block.split("function on").skip(1) {
            let name = &handler[..handler.find('(').unwrap_or(0)];
            let Some(first) = name.chars().next().filter(char::is_ascii_uppercase) else { continue };
            let signal = format!("{}{}", first.to_ascii_lowercase(), &name[1..]);
            out.push((target.to_owned(), signal, at + 1));
        }
    }
    out
}

#[test]
fn every_name_qml_uses_on_a_rust_singleton_exists() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut known = BTreeMap::new();
    for file in files(&root.join("src/bridge"), "rs") {
        let source = std::fs::read_to_string(&file).unwrap();
        // This file has the word in a string.
        if source.lines().any(|l| l.trim() == "#[qml_singleton]") {
            known.extend(singletons(&source));
        }
    }
    let (mut checked, mut missing) = (0, Vec::new());
    for file in files(&root.join("qml"), "qml") {
        let qml = std::fs::read_to_string(&file).unwrap();
        let name = file.strip_prefix(root).unwrap().display().to_string();
        let mut check = |singleton: &str, member: &str, line: usize| {
            let Some(names) = known.get(singleton) else { return };
            checked += 1;
            if !names.contains(member) {
                missing.push(format!("{name}:{line}: {singleton}.{member}"));
            }
        };
        for (at, line) in qml.lines().enumerate() {
            for (singleton, member) in uses(code(line)) {
                check(singleton, member, at + 1);
            }
        }
        for (singleton, signal, line) in handled(&qml) {
            check(&singleton, &signal, line);
        }
    }
    assert!(missing.is_empty(), "QML uses names the Rust side doesn't have:\n{}", missing.join("\n"));
    // Enough to know that both sides were read.
    assert!(known.len() > 30, "{:?}", known.keys());
    assert!(checked > 2_000, "{checked}");
}

#[test]
fn the_check_sees_what_qml_uses() {
    assert_eq!(uses("Updater.busy && !root.Updater.gone"), [("Updater", "busy"), ("root", "Updater")]);
    assert_eq!(uses("é.x Photos.open(\"a.b\")"), [("Photos", "open"), ("a", "b")]);
    assert_eq!(code("Links.open(\"https://a.b\") // Updater.gone"), "Links.open(\"https://a.b\") ");
    let qml = "Item {\n    Connections {\n        target: Updater\n        function onBusyChanged() {}\n    }\n    \
               Connections { target: Prompts; function onAsked() {} }\n}";
    assert_eq!(
        handled(qml),
        [("Updater".to_owned(), "busyChanged".to_owned(), 2), ("Prompts".to_owned(), "asked".to_owned(), 6)]
    );
}

#[test]
fn a_singleton_has_its_members_setters_and_change_signals() {
    let source = "\
        #[auto_cxx_name]\n\
        unsafe extern \"RustQt\" {\n\
        #[qobject]\n\
        #[base = QAbstractListModel]\n\
        #[qml_singleton]\n\
        #[qproperty(bool, is_busy)]\n\
        type Model = super::ModelRust;\n\
        #[qinvokable]\n\
        fn open_it(self: &Model, id: &QString) -> bool;\n\
        #[qsignal]\n\
        fn went_away(self: Pin<&mut Model>);\n\
        }\n";
    let found = singletons(source);
    let names = &found["Model"];
    for name in ["isBusy", "setIsBusy", "isBusyChanged", "openIt", "wentAway", "rowsInserted"] {
        assert!(names.contains(name), "{name}: {names:?}");
    }
    assert!(!names.contains("is_busy"));
}
