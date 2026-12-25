// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! No desktop on Linux has a place for the Windows widget (`win/widget.rs`).

use std::{path::Path, process::ExitCode};

pub const ARG: &str = "--widget-provider";

/// Writes nothing, and removes the file versions up to 0.1.7 left in the data folder.
pub fn write_state_snapshot(dir: &Path) {
    let _ = std::fs::remove_file(dir.join("widget-state.json"));
}

pub fn run_provider(_data_dir: &Path) -> ExitCode {
    ExitCode::SUCCESS
}
