// SPDX-License-Identifier: GPL-3.0-or-later
//! AI agents never reach a phone's input. Neither the actions an agent can run
//! (this crate) nor the MCP server that offers them to agents (nectarlink-mcp)
//! may use the calls that put taps, keys or text on a phone: the phone's
//! Accessibility service acts only on the user's own mouse and keyboard in its
//! window on the PC. Google Play's Accessibility policy bans autonomous use, and
//! the Play declaration says so (docs/technical/app-stores.md).

use std::path::{Path, PathBuf};

/// The ways into a phone's input: the mirror's input stream, typing from the
/// PC without mirroring, and the touchpad between devices.
const PHONE_INPUT: &[&str] = &[
    "mirror_input",
    "MIRROR_INPUT",
    "MirrorInput",
    "mirror.input",
    "device_input",
    "DeviceInput",
    "keyboard_on",
    "KEYBOARD_ON",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn agents_never_reach_a_phones_input() {
    let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for krate in ["nectarlink-actions", "nectarlink-mcp"] {
        let mut files = Vec::new();
        rust_files(&core.join(krate).join("src"), &mut files);
        assert!(!files.is_empty(), "{krate}: found no sources");
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
            for call in PHONE_INPUT {
                assert!(
                    !text.contains(call),
                    "{} uses {call}: agents must not reach a phone's input",
                    file.display()
                );
            }
        }
    }
}
