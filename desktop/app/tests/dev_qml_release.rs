// SPDX-License-Identifier: GPL-3.0-or-later
//! Loading the app's QML from a folder (`--qml-from`, src/dev_qml.rs and
//! `dev_qml_install` in cpp/app_helpers.cpp) is for debug builds only, and a
//! release build must contain none of it. This looks for the text each part
//! leaves in the executable. Run it on a release build with
//!
//! ```text
//! cargo test --release --locked -p nectarlink-desktop --test dev_qml_release
//! ```
//!
//! In a debug build it checks the opposite, that every marker is there, so
//! the search is known to find them.

/// The flag, its environment variable, the C++ interceptor's RTTI type name,
/// and the prefix of the C++ side's warnings. Nothing else in the app may
/// contain them, QML comments included (the QML source is compiled in).
const MARKERS: [&str; 4] = ["--qml-from", "NECTARLINK_QML_FROM", "DevQmlUrlInterceptor", "dev-qml: "];

#[test]
fn loading_qml_from_a_folder_is_only_in_debug_builds() {
    let exe = env!("CARGO_BIN_EXE_nectarlink-desktop");
    let bytes = std::fs::read(exe).unwrap_or_else(|e| panic!("read {exe}: {e}"));
    // Lossy, to search with std's (optimized) string search.
    let text = String::from_utf8_lossy(&bytes);
    let found: Vec<&str> = MARKERS.into_iter().filter(|marker| text.contains(marker)).collect();
    if cfg!(debug_assertions) {
        assert_eq!(found, MARKERS, "the debug build lacks part of --qml-from: {exe}");
    } else {
        assert!(found.is_empty(), "the release build has dev-only QML loading ({found:?}): {exe}");
    }
}
