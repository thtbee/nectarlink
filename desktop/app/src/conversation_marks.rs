// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The key for what the app keeps about conversations between runs: what was done with
//! them here ([`crate::messages_local`]) and what was looked at ([`crate::badges`]). A
//! chat's ID and a notification's key can name a person, so both files are sealed, as
//! the notification history is ([`SealedList`]), with a key of their own: clearing the
//! notification history costs nothing here.

use std::{
    path::Path,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use nectarlink_core::{DataKey, KeyProtector};

use crate::{
    badges, messages_local,
    notification_store::{SealedList, remove_aside, remove_old},
};

/// The key both are sealed with, itself sealed by the platform's key store.
pub const KEY_FILE: &str = "conversations.key";
const LISTS: [&SealedList; 2] = [&messages_local::FILE, &badges::FILE];

/// Known once the platform's key store is.
static SEAL: OnceLock<Arc<DataKey>> = OnceLock::new();
/// The key store has opened this PC's own key in this run. What it still can't open then
/// is another account's, another PC's or damaged, not just locked.
static KEY_STORE_OPENS: AtomicBool = AtomicBool::new(false);

/// What seals them. `None` until the platform's key store is known: nothing is read or
/// written before.
pub fn seal() -> Option<Arc<DataKey>> {
    SEAL.get().cloned()
}

/// Whether a file that doesn't open is set aside: see [`SealedList::read`].
pub fn give_up() -> bool {
    KEY_STORE_OPENS.load(Ordering::Acquire)
}

/// Opens both with the platform's key `store`. Before the core starts, whose events go by
/// them. `without_chats`: the user starts without the chats.
pub fn open(dir: &Path, store: Arc<dyn KeyProtector>, without_chats: bool) {
    SEAL.get_or_init(|| Arc::new(DataKey::new(dir, KEY_FILE, store)));
    read_now();
    if without_chats {
        messages_local::forget_chats();
    }
}

/// The key store opened this PC's own key: what it still can't open here is set aside, so
/// what comes from now on is kept.
pub fn key_store_opens() {
    let Some(seal) = SEAL.get() else { return };
    match seal.set_aside_unreadable() {
        Ok(true) => tracing::warn!("the conversations' key can't be opened here; set aside"),
        Ok(false) => {}
        // Held by something: what it seals isn't given up on for that.
        Err(e) => return tracing::warn!(error = %e, "can't read the conversations' key yet"),
    }
    KEY_STORE_OPENS.store(true, Ordering::Release);
    read_now();
}

fn read_now() {
    messages_local::read_now();
    badges::read_now();
}

/// Forgets all of it, on the disk too, with every copy.
pub fn clear(dir: &Path) {
    // Nothing is sealed with it after this, so an unreadable one can go.
    remove_aside(dir, KEY_FILE);
    if let Some(seal) = SEAL.get() {
        seal.replace_unreadable();
    }
    messages_local::clear();
    badges::clear();
}

/// Lets go of what was set aside long ago.
pub fn remove_old_copies(dir: &Path) {
    remove_old(dir, &LISTS, KEY_FILE);
}
