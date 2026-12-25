// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What's around Nectar Island (#949). Only Windows can tell yet, so here the
//! Island always sees a clear desktop and behaves as it always has.

/// Nothing but the desktop is under the Island.
pub const CLEAR: i32 = 0;

/// What's under `area`: always [`CLEAR`] here.
pub fn cover(_area: (i32, i32, i32, i32)) -> i32 {
    CLEAR
}

/// Hands [`cover`] for `area` to `answer`. There's nothing to look up here,
/// so it answers at once.
pub fn cover_in_background(area: (i32, i32, i32, i32), answer: impl FnOnce(i32) + Send + 'static) {
    answer(cover(area));
}

/// Where the pointer is: not known here.
pub fn cursor() -> Option<(i32, i32)> {
    None
}
