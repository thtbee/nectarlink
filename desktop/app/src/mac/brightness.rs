// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! macOS has no public way for apps to set the brightness: a Mac doesn't offer
//! `pc.brightness`, and none of this is asked.

pub fn displays() -> Vec<nectarlink_core::PcBacklight> {
    Vec::new()
}

pub fn set(_id: &str, _percent: u8) -> Result<(), String> {
    Err("not on the Mac".into())
}

pub fn forget() {}
