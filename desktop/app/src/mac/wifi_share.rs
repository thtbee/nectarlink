// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Sharing a Wi-Fi network on a Mac (crate::wifi_share): macOS asks for an administrator for
//! each saved password, and shows an app the networks around only with the location. So the
//! user types a network to share, and one that's shared here is copied by hand.

use nectarlink_core::{WifiNetwork, WifiSecurity};

use crate::wifi_share::{AddError, ReadError, Saved};

pub fn networks() -> Vec<Saved> {
    Vec::new()
}

pub fn read(_network: &Saved, _reason: &str) -> Result<WifiNetwork, ReadError> {
    Err(ReadError::Failed)
}

pub fn check(_ssid: &[u8], _security: WifiSecurity) -> Result<(), AddError> {
    Ok(())
}

pub fn add(_network: &WifiNetwork) -> Result<String, AddError> {
    Err(AddError::NotHere)
}

pub fn join(_id: &str) -> Result<(), String> {
    Err("not on macOS".into())
}

pub fn open_settings() {
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.wifi-settings-extension")
        .spawn();
}
