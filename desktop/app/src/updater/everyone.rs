// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! From a copy that's installed only for this account to one for everyone on the PC, for what
//! Windows only takes from there: Phone unlock, and the camera in other apps. It opens setup, whose
//! window asks and does the rest (`crate::setup`).

use super::*;

/// What setup is opened with, so its window offers an installation for everyone
/// (`nectarlink.nsi`).
#[cfg(windows)]
const EVERYONE_SWITCH: &str = "/EVERYONE";

/// Setup ran from the downloads of the copy it took the place of, so they couldn't go with that. They
/// go once this account has no copy of its own any more.
pub(super) fn clear_leftover(data_dir: &Path) {
    #[cfg(windows)]
    if crate::platform::scope::mine().is_none()
        && let Err(e) = std::fs::remove_dir_all(data_dir.join("update"))
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::info!(error = %e, "can't remove the last copy's downloads yet");
    }
    #[cfg(not(windows))]
    let _ = data_dir;
}

/// Whether setup for `offered` may take the place of `current`: never an older version, which
/// couldn't use the data.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn fits(offered: &str, current: &str) -> bool {
    version::compare(offered, current).is_some() && !is_newer(current, offered)
}

/// Downloads the newest setup on this copy's channel, reporting `progress(done, total)`, checks it
/// like an update and opens it. Blocking. The error is for the user.
#[cfg(windows)]
pub fn install_for_everyone(progress: impl FnMut(u64, u64)) -> Result<(), String> {
    /// Setup runs itself once more as an administrator. Until this copy quits for that, nobody
    /// changes the file that was checked.
    static HELD: Mutex<Option<std::fs::File>> = Mutex::new(None);
    let mut again = feed::Again::default();
    // Any version is newer than that: this very one has to be found too.
    let found =
        nectarlink_update::offer::latest_for(channel(), "0.0.0-nightly.0", install_suffixes(), |channel| {
            read_feed(channel, &mut again)
        });
    let setup = match found {
        Ok(Some(setup)) if fits(&setup.version, env!("CARGO_PKG_VERSION")) => setup,
        Ok(_) => {
            tracing::warn!("no setup of this version or a newer one is offered");
            return Err(couldnt_open());
        }
        Err(e) => {
            tracing::warn!(error = e, "couldn't look for setup");
            return Err(tr!("Updater", "Couldn't check for updates. Check your internet connection."));
        }
    };
    let path = stage(&setup, progress).map_err(|e| {
        tracing::warn!(error = %e, "setup couldn't be downloaded");
        e.for_user()
    })?;
    let opened = nectarlink_update::download::open_checked(&path, &setup.sha256).and_then(|held| {
        let mut held_now = HELD.lock().unwrap_or_else(|e| e.into_inner());
        std::process::Command::new(&path)
            .arg(EVERYONE_SWITCH)
            .current_dir(std::env::temp_dir())
            .spawn()
            .map_err(|e| e.to_string())?;
        *held_now = Some(held);
        Ok(())
    });
    opened.map_err(|e| {
        tracing::warn!(error = e, "setup couldn't be opened");
        couldnt_open()
    })
}

#[cfg(windows)]
fn couldnt_open() -> String {
    tr!("Updater", "Setup couldn't be opened. Download it from the release page.")
}

#[cfg(not(windows))]
pub fn install_for_everyone(_progress: impl FnMut(u64, u64)) -> Result<(), String> {
    Err("only on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_for_everyone_is_never_an_older_version() {
        assert!(fits("0.1.9", "0.1.9"));
        assert!(fits("0.1.10", "0.1.9"));
        assert!(!fits("0.1.8", "0.1.9"));
        assert!(!fits("0.1.9-nightly.3", "0.1.9"));
        assert!(!fits("", "0.1.9"));
    }
}
