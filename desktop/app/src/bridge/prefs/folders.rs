// SPDX-License-Identifier: GPL-3.0-or-later
//! Folders picked in Settings: the path a picker's URL names, and whether
//! files can be saved there.

use super::*;

/// The folder a picker's `file:` URL (or a plain path) names, with this
/// system's separators: Qt gives `C:/x`, and a network share keeps its `//`.
pub(super) fn folder_from_url(url: &QString) -> Option<PathBuf> {
    let raw = match QUrl::from(url).to_local_file().map(|p| String::from(&p)).filter(|s| !s.is_empty()) {
        Some(local) => local,
        // Not a `file:` URL: a plain path, or a place with no folder on disk
        // behind it (Windows' Home or Gallery), which isn't one.
        None => Some(String::from(url)).filter(|text| names_a_path(text))?,
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    #[cfg(windows)]
    let trimmed = trimmed.replace('/', "\\");
    Some(PathBuf::from(trimmed))
}

/// Whether `text` reads as a path rather than a URL: nothing before a colon
/// that could be a URL's scheme, or a single letter, a Windows drive
/// (`D:/Phone`).
pub(super) fn names_a_path(text: &str) -> bool {
    let Some((scheme, _)) = text.trim().split_once(':') else {
        return true;
    };
    let is_scheme = scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    !is_scheme
}

/// The folder a folder picker chose for `what` ("recordings", "received
/// files"), when files can be saved in it. Otherwise the user hears why
/// (#1102): a choice that just doesn't stick looks like a picker that's broken.
pub(super) fn local_folder(url: &QString, what: &str) -> Option<PathBuf> {
    let Some(path) = folder_from_url(url) else {
        tracing::warn!(what, "the folder picker gave no folder on this PC");
        crate::bridge::app::show_message(tr!(
            "Prefs",
            "That isn't a folder on this PC. Choose a folder on one of its drives."
        ));
        return None;
    };
    Some(path)
}

pub(super) fn folder_unwritable(what: &str) {
    tracing::warn!(what, "the folder picked can't take files");
    crate::bridge::app::show_message(tr!(
        "Prefs",
        "Files can't be saved in that folder. Choose another one."
    ));
}

pub(super) fn picked_folder(url: &QString, what: &str) -> Option<PathBuf> {
    let path = local_folder(url, what)?;
    if !crate::settings::folder_is_writable(&path) {
        folder_unwritable(what);
        return None;
    }
    tracing::info!(what, "a new folder was picked");
    Some(path)
}
