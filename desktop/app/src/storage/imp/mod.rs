// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(unsafe_code)]

use std::path::{Path, PathBuf};

use nectarlink_core::{DeviceId, NodeEvent};

use crate::{core_host, platform};

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use unix::*;

/// Difference between Windows FILETIME epoch (1601-01-01) and Unix epoch
/// (1970-01-01) in 100-nanosecond intervals.
#[cfg_attr(not(windows), allow(dead_code))]
const EPOCH_DIFF_100NS: i64 = 116_444_736_000_000_000;

/// Folders being read again after the phone said they changed, each with
/// whether another change came while it was read. A burst of changes to
/// one folder reads it now and once more after, not once per change (#1283).
#[derive(Debug, Default)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Rereads(std::collections::HashMap<(DeviceId, String), bool>);

#[cfg_attr(not(windows), allow(dead_code))]
impl Rereads {
    /// Whether to read `folder` now: false when it's being read, which
    /// then reads it once more.
    fn begin(&mut self, device: DeviceId, folder: &str) -> bool {
        match self.0.get_mut(&(device, folder.to_owned())) {
            Some(again) => {
                *again = true;
                false
            }
            None => {
                self.0.insert((device, folder.to_owned()), false);
                true
            }
        }
    }

    /// A read of `folder` finished: whether to read it once more.
    fn finish(&mut self, device: DeviceId, folder: &str) -> bool {
        let key = (device, folder.to_owned());
        match self.0.get_mut(&key) {
            Some(again) if *again => {
                *again = false;
                true
            }
            _ => {
                self.0.remove(&key);
                false
            }
        }
    }
}

/// Returns the local sync root path for a paired phone (`%USERPROFILE%\Nectarlink\<Phone name>`).
pub fn sync_root_path_for(device: DeviceId) -> Option<PathBuf> {
    #[cfg(windows)]
    if let Some(active) = get_active_root(&device) {
        return Some(active.root_path.clone());
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(path) = platform::storage::mounted_path_for(&device) {
        return Some(path);
    }
    let mut folders = core_host::host()
        .hub
        .read(|s| folder_names(s.devices.iter().map(|d| (d.id, d.info.name.as_str()))));
    Some(base_sync_dir()?.join(folders.remove(&device)?))
}

/// Each phone's folder under `Nectarlink`: its name, or its name and
/// short ID when another paired phone has the same name, so two phones
/// of the same model never share one folder (or remove each other's).
pub fn folder_names<'a>(
    devices: impl Iterator<Item = (DeviceId, &'a str)>,
) -> std::collections::HashMap<DeviceId, String> {
    let named: Vec<(DeviceId, String)> =
        devices.map(|(id, name)| (id, sanitize_folder_name(name))).collect();
    named
        .iter()
        .map(|(id, folder)| {
            let shared = named.iter().any(|(other, f)| other != id && f.eq_ignore_ascii_case(folder));
            let folder = if shared { format!("{folder} ({})", id.short()) } else { folder.clone() };
            (*id, folder)
        })
        .collect()
}

/// Opens a paired phone's sync root folder in File Explorer.
pub fn open_in_explorer(device: DeviceId) -> Result<(), String> {
    let path = sync_root_path_for(device)
        .ok_or_else(|| crate::i18n::tr!("Storage", "Phone storage folder is not available"))?;
    if !path.exists() {
        std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    }
    #[cfg(windows)]
    {
        platform::shell::run(Path::new("explorer.exe"), &format!("\"{}\"", path.display()))
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        platform::shell::open_folder(&path)
    }
}

pub(crate) fn base_sync_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join("Nectarlink"))
}

/// Sanitizes a phone's display name into a valid Windows directory name.
pub fn sanitize_folder_name(device_name: &str) -> String {
    let cleaned: String = device_name
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c })
        .collect();
    let mut name = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    name = name.trim_end_matches(['.', ' ']).chars().take(64).collect();
    let stem = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if name.is_empty() {
        "Phone".into()
    } else if reserved {
        format!("{name} phone")
    } else {
        name
    }
}

/// Whether Windows can store a name from the phone as is. It can't show
/// one with `:`, `CON` or a trailing dot, and `C:x` would even join to a
/// path outside the folder.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_can_store(name: &str) -> bool {
    nectarlink_core::storable_name(name) == name
}

/// Converts a Unix timestamp in milliseconds to Windows FILETIME 100ns ticks
/// since 1601-01-01. Negative (pre-1970) timestamps clamp to 1970-01-01 so
/// Cloud Files placeholders never get zero or negative `FILE_BASIC_INFO` times.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn unix_ms_to_filetime_ticks(unix_ms: i64) -> i64 {
    EPOCH_DIFF_100NS.saturating_add(unix_ms.max(0).saturating_mul(10_000))
}

/// Converts Windows FILETIME 100ns ticks since 1601-01-01 to Unix milliseconds.
/// Pre-1970 ticks clamp to `0`, matching [`unix_ms_to_filetime_ticks`] and
/// [`crate::storage_thumbs::normalize_mtime`] so File Explorer and the Files
/// view produce the same cache key.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn filetime_ticks_to_unix_ms(ticks: i64) -> i64 {
    ticks.saturating_sub(EPOCH_DIFF_100NS).max(0) / 10_000
}

/// Computes the slash-separated relative path inside `root_path` from a full
/// local path (`""` for the sync root itself). Returns `None` if `full_path` is
/// not inside `root_path`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn relative_path_under_root(root_path: &Path, full_path: &Path) -> Option<String> {
    let root_norm = normalize_win_path(root_path);
    let full_norm = normalize_win_path(full_path);
    // Compared name by name, ignoring case. (Cutting the path at the length
    // of a lowercased copy breaks on letters whose lowercase is longer,
    // such as the Turkish "İ" in a phone's name.)
    let root_parts: Vec<&str> = root_norm.split('\\').filter(|s| !s.is_empty()).collect();
    let full_parts: Vec<&str> = full_norm.split('\\').filter(|s| !s.is_empty()).collect();
    if full_parts.len() < root_parts.len()
        || !root_parts.iter().zip(&full_parts).all(|(a, b)| a.to_lowercase() == b.to_lowercase())
    {
        return None;
    }
    let parts = &full_parts[root_parts.len()..];
    if parts.iter().any(|p| *p == "." || *p == "..") {
        return None;
    }
    Some(parts.join("/"))
}

/// When to try registering a phone's folder again after it failed: a
/// minute, then twice as long each time up to half an hour. A new name
/// or folder is worth trying at once.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
struct RetryLater {
    name: String,
    folder: String,
    next: std::time::Instant,
    delay: std::time::Duration,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl RetryLater {
    const FIRST: std::time::Duration = std::time::Duration::from_secs(60);
    const MOST: std::time::Duration = std::time::Duration::from_secs(30 * 60);

    fn new(name: &str, folder: &str, now: std::time::Instant) -> RetryLater {
        RetryLater {
            name: name.to_owned(),
            folder: folder.to_owned(),
            next: now + Self::FIRST,
            delay: Self::FIRST,
        }
    }

    /// Whether to leave this phone alone for now.
    fn waits(&self, name: &str, folder: &str, now: std::time::Instant) -> bool {
        self.name == name && self.folder == folder && now < self.next
    }

    fn failed_again(&mut self, name: &str, folder: &str, now: std::time::Instant) {
        if self.name != name || self.folder != folder {
            *self = RetryLater::new(name, folder, now);
            return;
        }
        self.delay = (self.delay * 2).min(Self::MOST);
        self.next = now + self.delay;
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn normalize_win_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    stripped.trim_end_matches('\\').to_owned()
}

#[cfg(test)]
mod tests;
