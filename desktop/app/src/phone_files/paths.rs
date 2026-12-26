// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

// ---- Paths typed in the path bar ----

/// What phones call their storage's root, as a path starts with it.
const ROOT_NAMES: [&[&str]; 4] =
    [&["storage", "emulated", "*"], &["storage", "self", "primary"], &["sdcard"], &["mnt", "sdcard"]];

/// A path typed or pasted in the path bar, as a folder of the phone's
/// storage ("" for its root): `\` reads as `/`, quotes around it and the
/// phone's own names for its storage (`/storage/emulated/0`, `/sdcard`) go,
/// and so do empty parts. `None` when what's left can't be a path.
pub(crate) fn typed_path(text: &str) -> Option<String> {
    let text = text.trim();
    let text = text
        .strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .or_else(|| text.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')))
        .unwrap_or(text)
        .replace('\\', "/");
    let parts: Vec<&str> = text.split('/').filter(|p| !p.is_empty()).collect();
    let path = parts[storage_root_len(&parts)..].join("/");
    nectarlink_core::is_valid_storage_dir_path(&path).then_some(path)
}

/// How many of a path's `parts` are the phone's own name for its storage's
/// root (`storage/emulated/0`, `sdcard`): 0 when it doesn't start with one.
/// Folder sync takes them off too (#1166).
pub(crate) fn storage_root_len(parts: &[&str]) -> usize {
    ROOT_NAMES
        .iter()
        .find(|root| {
            parts.len() >= root.len()
                && root.iter().zip(parts).all(|(want, part)| {
                    if *want == "*" {
                        !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())
                    } else {
                        part.eq_ignore_ascii_case(want)
                    }
                })
        })
        .map_or(0, |root| root.len())
}

/// The folder at `path` as the path bar shows it: from `/`, the storage's root.
pub(crate) fn shown_path(path: &str) -> String {
    format!("/{path}")
}
