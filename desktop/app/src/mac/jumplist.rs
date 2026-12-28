// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! macOS task argument stubs.

use std::path::Path;

pub const ARG: &str = "--task";

pub fn register(_data_dir: Option<&Path>, _screens: &[(nectarlink_core::DeviceId, String)]) {}

pub fn unregister() {}
