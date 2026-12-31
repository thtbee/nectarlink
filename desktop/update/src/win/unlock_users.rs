// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which accounts on this PC unlock with their phone.
//!
//! The sign-in part and its key are there once for the whole PC, and every account's saved password
//! is sealed to that key. So they go only when the last account that uses them turns it off. Each one
//! says that it does with a marker of its own below [`KEY`], kept exactly like the ones for updates
//! ([`update_off`], down to the markers' names). An account that's gone counts no longer.
//!
//! A marker lets nobody unlock anything: it only keeps what an administrator put there.

#![allow(unsafe_code)]

use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

use super::{current_user_sid, update_off};

/// The key, under `HKEY_LOCAL_MACHINE`. It goes when NectarLink is uninstalled.
pub const KEY: &str = r"Software\Nectarlink\UnlockUsers";

/// Makes [`KEY`], or gives an existing one its permissions again, keeping the markers in it.
/// With administrator rights.
pub fn set_up() -> Result<(), String> {
    update_off::set_up_key(KEY)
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
