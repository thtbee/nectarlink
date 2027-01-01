// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The Bluetooth SIG's Battery Service: one byte, 0 to 100 percent.

/// The level in a Battery Level value; `None` for anything else than one byte
/// up to 100 (more is reserved).
pub fn level(value: &[u8]) -> Option<u8> {
    match value {
        [level @ 0..=100] => Some(*level),
        _ => None,
    }
}
