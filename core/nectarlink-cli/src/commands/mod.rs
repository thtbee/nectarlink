// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What each command does once the node is up: one handler per command,
//! which `run()` picks.

pub(crate) mod comms;
pub(crate) mod devices;
pub(crate) mod diagnostics;
pub(crate) mod files;
pub(crate) mod mirror_media;
pub(crate) mod phone;
pub(crate) mod storage;
