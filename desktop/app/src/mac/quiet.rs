// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Whether something of the app's own may pop up on the screen now. macOS
//! tells an app about its Do Not Disturb only with an entitlement NectarLink
//! doesn't have, and never which schedule turned it on, so the app has no
//! pop-ups of its own there (`crate::own_popups::why_not`).

/// Not known here.
pub fn do_not_disturb() -> bool {
    false
}

/// Not known here.
pub fn full_screen() -> bool {
    false
}

/// It can't.
pub fn tells_full_screen() -> bool {
    false
}
