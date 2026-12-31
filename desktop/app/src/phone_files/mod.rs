// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The phone's files in the app (#761, #734): the Files view of the Photos
//! page (`PhoneFilesPane.qml`) browses the phone's shared storage over the
//! storage service (`docs/protocol/storage.md`), the same messages File
//! Explorer's integration and the Messages picker use. Nothing new goes over
//! the wire, and the per-device storage switches gate it as they gate those.
//!
//! A folder is listed when it's opened, never ahead, then sorted and searched
//! here and handed to QML as one JSON list. **Open** brings one file to a
//! temporary copy and opens it in the PC's app for it; **Save** brings files
//! and folders to a folder on this PC; files dropped on the list go up to the
//! folder shown. One of those runs at a time, with its progress and a way to
//! stop it. Rename, New folder and Delete go straight to the phone.
//!
//! Files and folders drag out of the list onto the desktop or any folder
//! (#1389). A drag carries files that are on this PC, so the ones picked are
//! brought to a staging folder first, as a job with its progress and Stop,
//! and the system drag starts once they're here: at once while the button is
//! still held, or on the next drag. Nothing waits on the phone meanwhile.
//!
//! A path typed or pasted in the path bar is checked by listing it first, so
//! a wrong one leaves the folder shown and says so. **Move to** moves entries
//! to the folder shown with `storage.rename`, which the phone does within its
//! storage; there's no copy on the phone, so there's no Copy to (#1104).

use std::{
    cmp::Ordering as Order,
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{
    CancellationToken, DeviceId, Error, LinkState, Node, NodeEvent, StorageEntry, StorageFetchOptions,
    StorageFetchProgress,
};
use serde_json::{Value, json};

use crate::{
    core_host,
    i18n::tr,
    messages::Status,
    phone_picker::{crumbs, join},
    state::Changes,
    storage::{moving, name_key},
    storage_thumbs::{self, ThumbKey},
};

/// The largest file Open brings to a temporary copy; Save takes any size.
const LARGEST_TO_OPEN: u64 = 4 * 1024 * 1024 * 1024;
/// The most files one Save or one drop walks through.
pub(crate) const MOST_FILES: usize = 10_000;
/// How deep a Save or a drop goes into folders.
const DEEPEST: usize = 16;
/// How long a file on its way here waits for a phone that went away, as one that's sent does.
const PHONE_BACK_WITHIN: Duration = Duration::from_secs(10 * 60);
/// How often a running job's progress is shown.
const PROGRESS_EVERY: Duration = Duration::from_millis(120);
/// How long files brought over for a drag stay for the app they were dropped
/// on to read.
const KEEP_DRAGGED: Duration = Duration::from_secs(60 * 60);
/// What the drive keeps free when files come over to drag, as for files a
/// browser sends by QR code.
const DRAG_SPACE_MARGIN: u64 = 64 * 1024 * 1024;
/// Folders at the root kept out of sight unless hidden files are shown:
/// Android's own, and where it puts what a disk check recovers.
const SYSTEM_FOLDERS: [&str; 2] = ["Android", "LOST.DIR"];
/// Folders at the root listed as places, in this order, when the phone has them.
const PLACES: [&str; 6] = ["Download", "Documents", "DCIM", "Pictures", "Movies", "Music"];
/// What the phone moves to its trash instead of deleting (the phone app's
/// `PhoneStorage.MEDIA_EXTENSIONS`), on Android 11 and later.
const MEDIA: [&str; 19] = [
    "jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "mp4", "mov", "mkv", "webm", "avi", "mp3", "m4a",
    "aac", "wav", "flac", "ogg", "opus",
];
/// Photo and video extensions the phone can make a thumbnail for (`storage.thumb`).
const THUMB_EXTENSIONS: [&str; 19] = [
    "jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "bmp", "avif", "dng", "mp4", "mov", "mkv", "webm",
    "avi", "3gp", "m4v", "wmv", "ts",
];
/// Files that run code when opened, or put something in place that does.
const RUNS_CODE: &[&str] = &[
    // Windows
    "exe",
    "msi",
    "msp",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "appinstaller",
    "application",
    "bat",
    "cmd",
    "com",
    "scr",
    "pif",
    "cpl",
    "ps1",
    "ps1xml",
    "psm1",
    "psd1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "ws",
    "wsc",
    "wsf",
    "wsh",
    "sct",
    "hta",
    "chm",
    "lnk",
    "url",
    "scf",
    "reg",
    "jar",
    "jnlp",
    "msc",
    "inf",
    "settingcontent-ms",
    "library-ms",
    "search-ms",
    "diagcab",
    "rdp",
    "iso",
    "img",
    "vhd",
    "vhdx",
    // Office files with macros
    "docm",
    "dotm",
    "xlsm",
    "xltm",
    "xlam",
    "xll",
    "pptm",
    "potm",
    "ppsm",
    "ppam",
    // Linux and macOS
    "sh",
    "bash",
    "run",
    "appimage",
    "desktop",
    "deb",
    "rpm",
    "flatpakref",
    "command",
    "app",
    "pkg",
    "dmg",
    "terminal",
    "workflow",
    "scpt",
    "mobileconfig",
    "py",
    "pyw",
];
/// Pictures, sound, video and text that open from the phone, besides what
/// opens on arrival (`nectarlink_core::is_safe_handoff_document`).
const OPENS_TOO: &[&str] = &[
    "heic", "heif", "avif", "tif", "tiff", "dng", "avi", "3gp", "m4v", "wmv", "ts", "aac", "opus", "amr",
    "wma", "mid", "midi", "log", "srt", "vtt",
];

mod browse;
mod drag;
mod edit;
mod jobs;
mod kind;
mod names;
mod paths;
mod sort;
mod state;
mod thumbs;
mod transfer;

pub use browse::*;
pub use drag::*;
pub use edit::*;
pub use jobs::*;
pub(crate) use kind::*;
pub(crate) use names::*;
pub(crate) use paths::*;
pub use sort::*;
pub use state::*;
pub use thumbs::*;
pub use transfer::*;

#[cfg(test)]
mod tests;
