// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Lower the volume during calls (#1090): while a phone call rings or goes
//! on, this PC's speakers go down to a quarter of where they were, and back
//! to exactly that when the call ends, when the call's sound moves to this PC
//! (it has to be heard), and when NectarLink quits. `speakers` does the
//! lowering, and puts back what a crash left down.
//!
//! They're lowered only if they're on and above zero, and put back only if
//! they're still where this left them: someone who turns them up or down
//! meanwhile keeps their own level.

use crate::speakers;

/// A call started: lowers the speakers, unless they're lowered already.
pub fn lower() {
    speakers::lower();
}

/// The call ended, or its sound moved here: the speakers go back to where
/// they were, if `lower` turned them down.
pub fn restore() {
    speakers::raise();
}

/// Whether the speakers are down for a call now.
pub fn lowered() -> bool {
    speakers::lowered()
}
