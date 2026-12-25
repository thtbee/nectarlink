// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// User-configured folder synchronization rule persisted in `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderSyncRule {
    pub id: String,
    pub phone_id: String,
    /// Relative path on the phone (e.g. `"DCIM/Camera"` or `"Download"`).
    pub phone_folder: String,
    /// Absolute path on this PC (e.g. `"C:\\Users\\Alice\\Pictures\\Phone"`).
    pub pc_folder: String,
    /// [`MODE_PHONE_TO_PC`], [`MODE_PC_TO_PHONE`] or [`MODE_TWO_WAY`].
    pub mode: String,
    pub enabled: bool,
    /// A synced file removed on the side it's copied from also leaves the other: the
    /// PC's goes to the Recycle Bin, the phone's to its trash where Android has one.
    /// Not for PC to phone.
    #[serde(default)]
    pub remove_deleted: bool,
    /// Gitignore-style patterns (relative to the synced folder root) to skip on
    /// both the phone and PC. Negation (`!pattern`) re-includes matching paths,
    /// including specific dotfiles when [`include_dotfiles`](Self::include_dotfiles)
    /// is false.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignore_patterns: Vec<String>,
    /// Sync dot-prefixed files and folders (such as `.env` or `.config`) unless
    /// excluded by [`ignore_patterns`](Self::ignore_patterns). Off by default,
    /// matching earlier releases.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_dotfiles: bool,
}

impl FolderSyncRule {
    /// A rule that isn't saved yet, on and with nothing else chosen.
    pub fn between(phone: &str, phone_folder: String, pc_folder: String, mode: &str) -> Self {
        // Anything unknown gets the mode that can't change the phone.
        let mode = if [MODE_PC_TO_PHONE, MODE_TWO_WAY].contains(&mode) { mode } else { MODE_PHONE_TO_PC };
        FolderSyncRule {
            id: String::new(),
            phone_id: phone.trim().to_owned(),
            phone_folder,
            pc_folder,
            mode: mode.to_owned(),
            enabled: true,
            remove_deleted: false,
            ignore_patterns: Vec::new(),
            include_dotfiles: false,
        }
    }

    /// Compiles this rule's ignore patterns and dotfile setting into a matcher
    /// evaluated identically on both the phone and PC listings.
    pub fn ignore_matcher(&self) -> IgnoreMatcher {
        IgnoreMatcher::new(&self.ignore_patterns, self.include_dotfiles)
    }
}

pub const MODE_PHONE_TO_PC: &str = "one_way_phone_to_pc";

/// `base` with the phone folder's own name added (`DCIM/Camera` in
/// `D:\\Phone` is `D:\\Phone\\Camera`), for "Keep each folder's name" (#491).
pub fn pc_folder_keeping_name(base: &str, phone_folder: &str) -> Option<String> {
    let path = phone_folder_path(phone_folder)?;
    let name = path.rsplit('/').next().unwrap_or(&path);
    let base = base.trim().trim_end_matches(['/', '\\']);
    if base.is_empty() {
        return None;
    }
    // Already ends in that name: picked that folder itself.
    if base.rsplit(['/', '\\']).next().is_some_and(|last| last.eq_ignore_ascii_case(name)) {
        return Some(base.to_owned());
    }
    Some(PathBuf::from(base).join(name).to_string_lossy().into_owned())
}

pub const MODE_PC_TO_PHONE: &str = "one_way_pc_to_phone";

pub const MODE_TWO_WAY: &str = "two_way";

/// A phone folder as typed or picked (`DCIM/Camera`, `/Download/`,
/// `Documents\Notes`, `/storage/emulated/0/Download`), relative to the
/// phone's storage and tidied; `None` for an empty path or one that climbs
/// out with `..`.
pub fn phone_folder_path(raw: &str) -> Option<String> {
    let parts: Vec<&str> =
        raw.split(['/', '\\']).map(str::trim).filter(|p| !p.is_empty() && *p != ".").collect();
    // Typed from the storage's root, as file managers show paths
    // (`/storage/emulated/0/Download`): folders on the phone are sent
    // relative to it, and the phone looked for `storage/emulated/0/Download`
    // inside it, where it isn't (#1166). The Files page's path bar does the same.
    let parts = &parts[crate::phone_files::storage_root_len(&parts)..];
    (!parts.is_empty() && !parts.contains(&"..")).then(|| parts.join("/"))
}

/// A rule's phone folder as the phone's storage takes it: relative, without
/// the storage root that rules saved before #1166 may still start with.
/// `None` when nothing is left: a rule saved as the root alone
/// (`storage/emulated/0`, `sdcard`) named a folder that couldn't be read
/// then, and mustn't become the whole of the phone's storage now.
pub(super) fn phone_storage_relative(folder: &str) -> Option<String> {
    let parts: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
    let root = crate::phone_files::storage_root_len(&parts);
    (root == 0 || root < parts.len()).then(|| parts[root..].join("/"))
}

/// Where `phone_folder` could go on this PC: photos and screenshots in
/// Pictures, music in Music, videos in Videos, anything else in Documents,
/// each in a "Phone <name>" folder.
pub fn suggested_pc_folder(phone_folder: &str) -> Option<PathBuf> {
    let path = phone_folder_path(phone_folder)?;
    let lower = path.to_ascii_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    let base = if lower.starts_with("dcim") || lower.starts_with("pictures") {
        dirs::picture_dir()
    } else if lower.starts_with("music") {
        dirs::audio_dir()
    } else if lower.starts_with("movies") {
        dirs::video_dir()
    } else {
        dirs::document_dir()
    }?;
    Some(base.join(format!("Phone {name}")))
}
