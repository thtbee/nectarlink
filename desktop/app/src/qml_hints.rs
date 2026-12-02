// SPDX-License-Identifier: GPL-3.0-or-later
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
