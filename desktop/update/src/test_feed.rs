// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! For the test of whole updates (`scripts/test-updater.ps1`), and only built for that: a feed in
//! a folder, signed with a key made for the test, and stopping in the middle of a swap as a power
//! cut does.

use std::path::{Path, PathBuf};

use nectarlink_feed_signature::{PublicKeys, SigningKey};

/// Where the test's files are. In the program, so a check of a release finds it.
pub const FOLDER: &str = r"C:\nectarlink-test-feed";

pub fn folder() -> PathBuf {
    PathBuf::from(FOLDER)
}

/// The signed feed of `channel`, if there is one, opened with the test's key.
pub fn read(channel: &str) -> Result<Option<String>, String> {
    let Ok(envelope) = std::fs::read(folder().join(format!("{channel}.sig.json"))) else { return Ok(None) };
    let (ed25519, ml_dsa_65) = key(&folder())?.public_keys();
    let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
    nectarlink_feed_signature::open_with(&envelope, &keys).map(Some).map_err(|e| e.to_string())
}

/// Signs `feed` as the channel's, with the test's key, which is made the first time.
pub fn sign(channel: &str, feed: &str) -> Result<(), String> {
    let folder = folder();
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    if !folder.join("key").exists() {
        let (_, line) = SigningKey::generate("test").map_err(|e| e.to_string())?;
        std::fs::write(folder.join("key"), line).map_err(|e| e.to_string())?;
    }
    let envelope = key(&folder)?.seal(feed).map_err(|e| e.to_string())?;
    std::fs::write(folder.join(format!("{channel}.sig.json")), envelope).map_err(|e| e.to_string())
}

fn key(folder: &Path) -> Result<SigningKey, String> {
    let line = std::fs::read_to_string(folder.join("key")).map_err(|e| e.to_string())?;
    SigningKey::parse(&line).map_err(|e| e.to_string())
}

/// Called before setup's last step: waits there while the test's `hold-register` exists, so setup
/// can be ended with the files in place and the rest not done.
pub fn maybe_hold() {
    let file = folder().join("hold-register");
    while file.exists() {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// Whether the task that finishes updates is ended before it does anything, as by a shutdown: while
/// the test's `hold-finish` exists.
pub fn finish_held() -> bool {
    folder().join("hold-finish").exists()
}

/// Called once a new version is in place: does to its program what the test's `break-app` says, as
/// a virus scanner might. `gone`, or anything else for one Windows can't start.
pub fn maybe_break(app: &Path) {
    match std::fs::read_to_string(folder().join("break-app")) {
        Ok(how) if how.trim() == "gone" => _ = std::fs::remove_file(app),
        Ok(_) => _ = std::fs::write(app, "MZ"),
        Err(_) => {}
    }
}

/// Called before each rename: ends the program there, with nothing cleaned up, when the test's
/// `stop-after` has counted down to it.
pub fn maybe_stop() {
    let file = folder().join("stop-after");
    let Some(left) = std::fs::read_to_string(&file).ok().and_then(|n| n.trim().parse::<u32>().ok()) else {
        return;
    };
    if left == 0 {
        let _ = std::fs::remove_file(file);
        std::process::abort();
    }
    let _ = std::fs::write(file, (left - 1).to_string());
}
