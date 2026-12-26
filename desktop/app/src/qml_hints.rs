// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Text field hints go through `Theme.hintShown` (#857), which also hides
//! them while an input method is composing. A bare `field.text.length === 0`
//! check leaves the hint on top of pinyin that isn't committed yet.

use std::path::Path;

#[test]
fn field_hints_hide_while_an_input_method_composes() {
    fn walk(dir: &Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|e| e == "qml") {
                let text = std::fs::read_to_string(&path).unwrap();
                for (i, line) in text.lines().enumerate() {
                    let line = line.trim();
                    if line.starts_with("visible:") && line.contains(".text.length === 0") {
                        found.push(format!("{}:{}", path.display(), i + 1));
                    }
                }
            }
        }
    }
    let mut found = Vec::new();
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("qml"), &mut found);
    assert!(found.is_empty(), "use Theme.hintShown(field) for these hints: {found:?}");
}

/// Every feature and switch the Features guide asks about is one the core
/// has: an unknown name never shows a status, and nothing else notices.
#[test]
fn the_features_guide_asks_for_names_the_core_knows() {
    let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("qml/pages/FeaturesGuidePage.qml");
    let text = std::fs::read_to_string(page).unwrap();
    let values = |key: &str| -> Vec<String> {
        text.lines()
            .filter_map(|line| line.trim().strip_prefix(key)?.trim().strip_prefix('"')?.split('"').next())
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let features = values("capKey:");
    assert!(features.len() > 10, "{features:?}");
    for id in features {
        assert!(nectarlink_core::features::FEATURES.iter().any(|f| f.id == id), "no feature {id}");
    }
    let toggles = values("toggleKey:");
    assert!(toggles.len() > 10, "{toggles:?}");
    for name in toggles {
        assert!(nectarlink_core::features::toggle_default(&name).is_some(), "no switch {name}");
    }
}
