// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

pub fn displays() -> Vec<nectarlink_core::PcBacklight> {
    Vec::new()
}

pub fn set(_id: &str, _percent: u8) -> Result<(), String> {
    Err("not on the Mac".into())
}

pub fn forget() {}
