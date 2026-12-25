// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What follows a saved switch: the local API and agents, and the update
//! task's own copy of the install setting.

/// After the preferences are on disk: the local API and agents follow them.
pub(super) fn preferences_saved() {
    crate::local_api::sync_from_settings();
    crate::agents::sync_from_settings();
}

/// Tells the update task whether updates install by themselves: files under
/// a shared folder, so off the GUI thread, in order with the other switches.
/// A failure only means the task keeps its last answer (it's logged); the
/// switch itself has taken effect in the app.
pub(super) fn set_machine_auto_in_background(on: bool) {
    crate::switch_worker::run(move || crate::updater::set_machine_auto(on, true));
}
