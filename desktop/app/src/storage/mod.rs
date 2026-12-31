// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Phone storage in File Explorer (`docs/protocol/storage.md`, `PLAN.md` §3.6).
//!
//! Registers a Windows Cloud Files (`cfapi`) sync root per paired phone under
//! `%USERPROFILE%\Nectarlink\<Phone name>` when the phone's `storage` toggle is
//! enabled. Placeholders are populated on demand when folders are opened
//! (`CF_CALLBACK_TYPE_FETCH_PLACEHOLDERS`) and hydrated on open via ranged
//! reads (`CF_CALLBACK_TYPE_FETCH_DATA`). Renames, deletes, and new or modified
//! files dropped into the sync root are forwarded to the phone.

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod imp;

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod imp {
    #![allow(dead_code)]

    use nectarlink_core::{DeviceId, NodeEvent};
    use std::path::{Path, PathBuf};

    pub fn start() {}

    pub fn sync() {}

    pub fn on_event(_event: &NodeEvent) {}

    pub fn shutdown() {}

    pub fn unregister_all() {}

    pub fn copies_here() -> (usize, u64) {
        (0, 0)
    }

    pub fn free_copies() -> bool {
        true
    }

    pub fn sync_root_path_for(_device: DeviceId) -> Option<PathBuf> {
        None
    }

    pub fn open_in_explorer(_device: DeviceId) -> Result<(), String> {
        Err("phone storage exploration is not supported on this platform".into())
    }

    pub fn sanitize_folder_name(device_name: &str) -> String {
        device_name.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).collect()
    }

    pub fn unix_ms_to_filetime_ticks(unix_ms: i64) -> i64 {
        116_444_736_000_000_000i64.saturating_add(unix_ms.max(0).saturating_mul(10_000))
    }

    pub fn filetime_ticks_to_unix_ms(ticks: i64) -> i64 {
        ticks.saturating_sub(116_444_736_000_000_000).max(0) / 10_000
    }

    pub fn name_key(name: &str) -> String {
        use unicode_normalization::UnicodeNormalization;
        name.to_lowercase().nfc().collect()
    }

    pub fn is_trash_name(name: &str) -> bool {
        name.starts_with(".trashed-")
    }

    pub fn relative_path_under_root(root_path: &Path, full_path: &Path) -> Option<String> {
        full_path.strip_prefix(root_path).ok().and_then(|p| p.to_str()).map(|s| s.replace('\\', "/"))
    }
}

pub(crate) mod moving;

pub use imp::*;
