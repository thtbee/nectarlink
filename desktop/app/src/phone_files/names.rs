// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Names ----

/// Why a name can't be given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameProblem {
    Empty,
    /// Has `/`, `\` or a control character, is `.` or `..`, or is too long.
    Invalid,
    /// Something in the folder has it (any case).
    Taken,
}

/// The name to give, trimmed, or why it can't be: `current` is the entry
/// being renamed, which may keep its name or change only its case.
pub(crate) fn check_name(
    name: &str,
    entries: &[StorageEntry],
    current: Option<&str>,
) -> Result<String, NameProblem> {
    let name = name.trim();
    if name.is_empty() {
        return Err(NameProblem::Empty);
    }
    if !nectarlink_core::is_valid_storage_name(name) {
        return Err(NameProblem::Invalid);
    }
    let lower = name.to_lowercase();
    let renaming_itself = current.is_some_and(|c| c.to_lowercase() == lower);
    if !renaming_itself && entries.iter().any(|e| e.name.to_lowercase() == lower) {
        return Err(NameProblem::Taken);
    }
    Ok(name.to_owned())
}

/// `name`, or `name (2)`, `name (3)` and so on: the first one `taken` says is free.
pub(crate) fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_owned();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => (stem, Some(ext)),
        _ => (name, None),
    };
    let numbered = |n: u128| match ext {
        Some(ext) => format!("{stem} ({n}).{ext}"),
        None => format!("{stem} ({n})"),
    };
    for n in 2..10_000 {
        let candidate = numbered(n);
        if !taken(&candidate) {
            return candidate;
        }
    }
    // Never a name that's taken: the caller writes over what it gets.
    numbered(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()))
}

/// A name for a phone file on this PC: the phone allows names Windows doesn't.
pub(crate) fn local_name(name: &str) -> String {
    nectarlink_core::storable_name(&nectarlink_core::safe_file_name(name))
}
