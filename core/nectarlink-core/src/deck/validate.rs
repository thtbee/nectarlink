// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Validates a shortcut key and modifier list.
pub fn is_valid_shortcut(key: &str, mods: &[KeyMod]) -> bool {
    if mods.len() > 4 {
        return false;
    }
    for (i, m) in mods.iter().enumerate() {
        if mods[..i].contains(m) {
            return false;
        }
    }
    if remote_keys::SHORTCUTS.contains(&key) {
        return mods.is_empty();
    }
    if remote_keys::NAMED.contains(&key) {
        return true;
    }
    key.len() == 1 && key.as_bytes()[0].is_ascii_lowercase()
        || (key.len() == 1 && key.as_bytes()[0].is_ascii_digit())
}

/// Formats a shortcut for display (e.g. `"Ctrl + Shift + M"`).
pub fn format_shortcut(key: &str, mods: &[KeyMod]) -> String {
    let mut parts: Vec<String> = mods
        .iter()
        .map(|m| {
            match m {
                KeyMod::Ctrl => "Ctrl",
                KeyMod::Alt => "Alt",
                KeyMod::Shift => "Shift",
                KeyMod::Win => "Win",
            }
            .into()
        })
        .collect();
    let key_label = if key.len() == 1 { key.to_ascii_uppercase() } else { key.replace('_', " ") };
    parts.push(key_label);
    parts.join(" + ")
}

/// Validates that `url` is a well-formed `http` or `https` URL.
pub fn is_valid_http_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.len() <= MAX_URL_BYTES && crate::actions::valid_link(trimmed)
}

/// Validates a text snippet for `TypeText`.
pub fn is_valid_snippet(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= remote::MAX_TEXT_BYTES
        && !text.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
}

/// Validates that `path` is a non-empty `.exe`, `.lnk`, `.desktop`, or `.appimage`
/// file path, or an absolute (or `~/`) Unix executable path excluding shells,
/// `.sh` scripts, and non-application system/temp directories.
pub fn is_valid_app_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_PATH_BYTES || trimmed.chars().any(char::is_control) {
        return false;
    }
    if trimmed.split(['/', '\\']).any(|seg| seg == "..") {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    for ext in [".exe", ".lnk", ".desktop", ".appimage"] {
        if let Some(stem) = lower.strip_suffix(ext) {
            let file_stem = stem.rsplit(['/', '\\']).next().unwrap_or(stem);
            return !file_stem.is_empty();
        }
    }
    if !trimmed.starts_with('/') && !trimmed.starts_with("~/") {
        return false;
    }
    let Some((parent, name)) = trimmed.rsplit_once('/') else {
        return false;
    };
    let lower_name = name.to_ascii_lowercase();
    let is_shell =
        matches!(lower_name.as_str(), "sh" | "bash" | "dash" | "zsh" | "fish" | "csh" | "tcsh" | "ksh");
    if parent.is_empty()
        || parent == "~"
        || name.is_empty()
        || name == "."
        || name.contains('\\')
        || lower_name.ends_with(".sh")
        || is_shell
    {
        return false;
    }
    let parent_segments = parent.strip_prefix("~/").unwrap_or_else(|| &parent[1..]);
    if parent_segments.split('/').any(|seg| seg.is_empty() || seg == ".") {
        return false;
    }
    !matches!(parent, "/etc" | "/tmp" | "/var/tmp" | "/dev" | "/proc" | "/sys")
        && !parent.starts_with("/etc/")
        && !parent.starts_with("/tmp/")
        && !parent.starts_with("/var/tmp/")
        && !parent.starts_with("/dev/")
        && !parent.starts_with("/proc/")
        && !parent.starts_with("/sys/")
}

/// Validates a command string for `RunCommand`.
pub fn is_valid_command(command: &str) -> bool {
    let trimmed = command.trim();
    !trimmed.is_empty() && trimmed.len() <= MAX_COMMAND_BYTES && !trimmed.chars().any(char::is_control)
}
