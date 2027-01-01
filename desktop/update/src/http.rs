// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! How feeds and files are fetched. The updater has Windows' own way (`win::http`), and the app
//! brings the one of the system it runs on.

use std::path::Path;

/// What a conditional GET found.
#[derive(Debug, PartialEq, Eq)]
pub enum Fresh {
    /// The same as the copy with that ETag.
    NotModified,
    /// New content, and its ETag when the server gave one.
    Changed { body: Vec<u8>, etag: Option<String> },
}

pub type Progress<'a> = &'a mut dyn FnMut(u64, u64);

/// Downloads a URL into a file, up to a number of bytes, going on with what's there. After an
/// error it only tries again while the function given says so.
pub type Download = fn(&str, &Path, u64, &dyn Fn() -> bool, Progress<'_>) -> Result<(), String>;

/// [`Download`] with how many tries may bring nothing.
pub type DownloadFirst = fn(&str, &Path, u64, u32, &dyn Fn() -> bool, Progress<'_>) -> Result<(), String>;

/// The requests an update needs, as functions of the system's `http`.
#[derive(Debug, Clone, Copy)]
pub struct Http {
    /// Fetches a URL unless it's unchanged since the ETag, up to a number of bytes.
    pub get_fresh: fn(&str, usize, Option<&str>) -> Result<Fresh, String>,
    /// Fetches a URL and gives up soon.
    pub get_soon: fn(&str, usize) -> Result<Vec<u8>, String>,
    /// Fetches a URL without following a redirect, and gives up soon.
    pub get_direct: fn(&str, usize) -> Result<Vec<u8>, String>,
    pub download: Download,
    /// Of a file that's somewhere else too: it's tried only so many times as long as nothing comes.
    pub download_first: DownloadFirst,
    /// Without following a redirect, and with one try as long as nothing comes.
    pub download_direct: Download,
}
