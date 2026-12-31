// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which accounts on this PC unlock with their phone.
//!
//! The sign-in part and its key are there once for the whole PC, and every account's saved password
//! is sealed to that key. So they go only when the last account that uses them turns it off. Each one
//! says that it does with a marker of its own below [`KEY`], kept exactly like the ones for updates
//! ([`update_off`], down to the markers' names). An account that's gone counts no longer.
//!
//! An account says so only once this version runs in it. So where unlocking was set up before the
//! list was there, and more than one account uses NectarLink, administrators have a marker in it too:
//! the sign-in part then stays until NectarLink is uninstalled. Without an account that serves it,
//! the lock screen shows nothing of it.
//!
//! A marker lets nobody unlock anything: it only keeps what an administrator put there.

use std::path::{Path, PathBuf};

use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

use super::{current_user_sid, registry, update_off};

/// The key, under `HKEY_LOCAL_MACHINE`. It goes when NectarLink is uninstalled.
pub const KEY: &str = r"Software\Nectarlink\UnlockUsers";

/// Makes [`KEY`], or gives an existing one its permissions again, keeping the markers in it.
/// With administrator rights.
pub fn set_up() -> Result<(), String> {
    update_off::set_up_key(KEY)
}

/// The sign-in part, as it's registered for the lock screen.
const SIGN_IN_PART: &str = r"SOFTWARE\Classes\CLSID\{BC7B4BCF-B24C-4C5B-9E55-CB09E19A8799}\InprocServer32";
/// Windows' list of the accounts that have signed in here, by SID.
const PROFILES: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList";

/// [`set_up`] by an installation or an update, which finds what was there before it.
pub fn set_up_after_install() -> Result<(), String> {
    let first = !update_off::is_there(HKEY_LOCAL_MACHINE, KEY);
    set_up()?;
    let registered = || registry::text_in(HKEY_LOCAL_MACHINE, SIGN_IN_PART, "").is_some();
    if first && registered() && with_nectarlink(&homes()) > 1 {
        update_off::add_administrators_marker(HKEY_LOCAL_MACHINE, KEY)?;
    }
    Ok(())
}

/// The accounts' own folders.
fn homes() -> Vec<PathBuf> {
    update_off::names_in(HKEY_LOCAL_MACHINE, PROFILES)
        .into_iter()
        .filter_map(|sid| {
            registry::text_in(HKEY_LOCAL_MACHINE, &format!(r"{PROFILES}\{sid}"), "ProfileImagePath")
        })
        .map(PathBuf::from)
        .collect()
}

/// In how many of `homes` NectarLink was used: it keeps its data there.
fn with_nectarlink(homes: &[PathBuf]) -> usize {
    let data = Path::new("AppData").join("Local").join("Nectarlink");
    homes.iter().filter(|home| home.join(&data).is_dir()).count()
}

/// Records whether this account uses it. Fails when [`KEY`] isn't there or isn't trusted.
pub fn set_mine(uses: bool) -> std::io::Result<()> {
    let sid = current_user_sid().ok_or_else(|| std::io::Error::other("no account"))?;
    update_off::set_at(HKEY_LOCAL_MACHINE, KEY, &sid, uses)
}

/// Whether another account uses it.
pub fn another_account() -> bool {
    current_user_sid().is_some_and(|me| update_off::others_at(HKEY_LOCAL_MACHINE, KEY, &me))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_accounts_that_use_nectarlink_are_told_by_their_data() {
        let users = tempfile::tempdir().unwrap();
        let home = |name: &str, folder: &str| {
            let home = users.path().join(name);
            std::fs::create_dir_all(home.join(folder)).unwrap();
            home
        };
        let homes = [
            home("ann", r"AppData\Local\Nectarlink"),
            home("ben", r"AppData\Local\Other"),
            users.path().join("gone"),
        ];
        assert_eq!(with_nectarlink(&homes), 1);
        let cat = home("cat", r"AppData\Local\Nectarlink");
        assert_eq!(with_nectarlink(&[&homes[..], &[cat]].concat()), 2);
    }

    #[test]
    fn this_accounts_folder_is_among_the_homes() {
        let mine = PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
        let same = |home: &PathBuf| home.as_os_str().eq_ignore_ascii_case(mine.as_os_str());
        assert!(homes().iter().any(same), "{:?}", homes());
    }

    /// The same sign-in part the app registers.
    #[test]
    fn the_sign_in_part_is_named_as_the_app_names_it() {
        let wire = include_str!("../../../credprov/src/wire.rs");
        let id = SIGN_IN_PART.split('\\').nth(3).unwrap();
        assert!(wire.contains(&format!("CLSID_TEXT: &str = \"{id}\"")), "{id}");
    }
}
