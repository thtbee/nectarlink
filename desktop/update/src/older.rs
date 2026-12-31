// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Asking a running copy from before 0.1.8 to quit, for setup.
//!
//! Such a copy doesn't hear setup (`setup_asks.rs` in the app): it only reads requests that
//! another copy leaves in the user's data folder. Setup has administrator rights and writes
//! nothing there, so the new version does, which is unpacked by then, as the signed-in user.

use std::{path::Path, process::ExitCode, time::Duration};

use crate::{swap::APP_EXE, win::elevated::run_as_the_user};

/// `--ask-older --dir <install folder>`: succeeds when a copy was asked.
pub const ASK_ARG: &str = "--ask-older";
/// What the new version gets for it.
pub const APP_ARG: &str = "--ask-older-to-quit";

pub fn ask(dir: &Path) -> ExitCode {
    let app = dir.join("new").join(APP_EXE);
    match run_as_the_user(&app, APP_ARG, Duration::from_secs(10)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
