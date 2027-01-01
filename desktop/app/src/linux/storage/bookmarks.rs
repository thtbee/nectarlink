// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Encodes a local directory path as a `file://` URI suitable for `~/.config/gtk-3.0/bookmarks`
/// and `~/.local/share/user-places.xbel`.
pub fn format_file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut encoded = String::with_capacity(raw.len() + 16);
    encoded.push_str("file://");
    for b in raw.as_bytes() {
        match *b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'/'
            | b'-'
            | b'_'
            | b'.'
            | b'~'
            | b':'
            | b'@'
            | b'('
            | b')' => encoded.push(*b as char),
            other => {
                encoded.push_str(&format!("%{other:02X}"));
            }
        }
    }
    encoded
}

/// Formats a single GTK3 bookmark entry (`file://<encoded_path> <DeviceName> (NectarLink)`).
pub fn format_gtk_bookmark_line(mount_path: &Path, device_name: &str) -> String {
    let uri = format_file_uri(mount_path);
    let label = sanitize_folder_name(device_name);
    format!("{uri} {label} (NectarLink)")
}

/// Upserts a NectarLink device bookmark line in the contents of `~/.config/gtk-3.0/bookmarks`.
pub fn upsert_gtk_bookmarks_content(existing: &str, mount_path: &Path, device_name: &str) -> String {
    let uri = format_file_uri(mount_path);
    let prefix = format!("{uri} ");
    let new_line = format_gtk_bookmark_line(mount_path, device_name);
    let mut lines: Vec<String> = Vec::new();
    let mut replaced = false;
    for line in existing.lines() {
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == uri || trimmed.starts_with(&prefix) {
            if !replaced {
                lines.push(new_line.clone());
                replaced = true;
            }
        } else {
            lines.push(trimmed.to_owned());
        }
    }
    if !replaced {
        lines.push(new_line);
    }
    if lines.is_empty() { String::new() } else { format!("{}\n", lines.join("\n")) }
}

/// Removes a NectarLink device bookmark line matching `mount_path` from `~/.config/gtk-3.0/bookmarks` content.
pub fn remove_gtk_bookmarks_content(existing: &str, mount_path: &Path) -> String {
    let uri = format_file_uri(mount_path);
    let prefix = format!("{uri} ");
    let lines: Vec<&str> = existing
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty() && *line != uri && !line.starts_with(&prefix))
        .collect();
    if lines.is_empty() { String::new() } else { format!("{}\n", lines.join("\n")) }
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

/// Adds a NectarLink device bookmark to KDE Dolphin / freedesktop `~/.local/share/user-places.xbel`.
/// One that's there stays as it is: the user may have moved, renamed or hidden it.
pub fn upsert_xbel_bookmarks_content(existing: &str, mount_path: &Path, device_name: &str) -> String {
    let uri = escape_xml(&format_file_uri(mount_path));
    if existing.contains(&format!("<bookmark href=\"{uri}\"")) {
        return existing.to_owned();
    }
    // Written another way, it's put in anew.
    let cleaned = remove_xbel_bookmarks_content(existing, mount_path);
    let label = escape_xml(&format!("{} (NectarLink)", sanitize_folder_name(device_name)));
    let entry = format!(
        " <bookmark href=\"{uri}\" id=\"nectarlink\"><title>{label}</title><info><metadata owner=\"http://freedesktop.org\"><bookmark:icon name=\"smartphone\"/></metadata></info></bookmark>"
    );

    if let Some(close_idx) = cleaned.rfind("</xbel>") {
        let mut out = String::with_capacity(cleaned.len() + entry.len() + 2);
        out.push_str(&cleaned[..close_idx]);
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&entry);
        out.push('\n');
        out.push_str(&cleaned[close_idx..]);
        out
    } else {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xbel>\n<xbel xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\" xmlns:kdepriv=\"http://www.kde.org/kdepriv\" xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\">\n{entry}\n</xbel>\n"
        )
    }
}

/// Removes a NectarLink device bookmark matching `mount_path` from `~/.local/share/user-places.xbel` content.
pub fn remove_xbel_bookmarks_content(existing: &str, mount_path: &Path) -> String {
    if existing.trim().is_empty() {
        return String::new();
    }
    let uri = escape_xml(&format_file_uri(mount_path));
    let needle = format!("href=\"{uri}\"");
    remove_xbel_blocks_matching(existing, |block| block.contains(&needle))
}

pub(super) fn remove_xbel_blocks_matching(existing: &str, predicate: impl Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(existing.len());
    let mut rest = existing;
    while let Some(start) = rest.find("<bookmark ") {
        let prefix = &rest[..start];
        let after_start = &rest[start..];
        let Some(end_rel) = after_start.find("</bookmark>") else {
            out.push_str(rest);
            return out;
        };
        let end = end_rel + "</bookmark>".len();
        let block = &after_start[..end];
        if predicate(block) {
            let trimmed_prefix = prefix.strip_suffix(' ').unwrap_or(prefix);
            out.push_str(trimmed_prefix);
            let mut next = &after_start[end..];
            if let Some(stripped) = next.strip_prefix("\r\n") {
                next = stripped;
            } else if let Some(stripped) = next.strip_prefix('\n') {
                next = stripped;
            }
            rest = next;
        } else {
            out.push_str(prefix);
            out.push_str(block);
            rest = &after_start[end..];
        }
    }
    out.push_str(rest);
    out
}

pub(super) fn gtk_bookmarks_path() -> Option<PathBuf> {
    dirs::config_dir()
        .filter(|p| p.is_absolute())
        .or_else(|| dirs::home_dir().filter(|p| p.is_absolute()).map(|h| h.join(".config")))
        .map(|cfg| cfg.join("gtk-3.0").join("bookmarks"))
}

pub(super) fn xbel_bookmarks_path() -> Option<PathBuf> {
    dirs::data_local_dir()
        .filter(|p| p.is_absolute())
        .or_else(|| dirs::home_dir().filter(|p| p.is_absolute()).map(|h| h.join(".local").join("share")))
        .map(|dir| dir.join("user-places.xbel"))
}

/// Changes a bookmarks file with `change`, only when that makes a difference.
/// A file that isn't there counts as empty; one that can't be read is left as
/// it is, never taken for empty and written over.
pub(super) fn change_bookmarks(
    file: &Path,
    create: bool,
    change: impl FnOnce(&str) -> String,
) -> std::io::Result<()> {
    let existing = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && create => String::new(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let updated = change(&existing);
    if updated != existing {
        crate::platform::autostart::write_if_changed(file, &updated)?;
    }
    Ok(())
}

fn log_failure(result: std::io::Result<()>) {
    if let Err(error) = result {
        tracing::warn!(%error, "can't change the file manager's bookmarks, so they stay as they are");
    }
}

pub(super) fn register_sidebar_bookmarks(mount_path: &Path, device_name: &str) {
    if let Some(file) = gtk_bookmarks_path() {
        log_failure(change_bookmarks(&file, true, |existing| {
            upsert_gtk_bookmarks_content(existing, mount_path, device_name)
        }));
    }
    if let Some(file) = xbel_bookmarks_path() {
        log_failure(change_bookmarks(&file, true, |existing| {
            upsert_xbel_bookmarks_content(existing, mount_path, device_name)
        }));
    }
}

pub(super) fn unregister_sidebar_bookmarks(mount_path: &Path) {
    if let Some(file) = gtk_bookmarks_path() {
        log_failure(change_bookmarks(&file, false, |existing| {
            remove_gtk_bookmarks_content(existing, mount_path)
        }));
    }
    if let Some(file) = xbel_bookmarks_path() {
        log_failure(change_bookmarks(&file, false, |existing| {
            remove_xbel_bookmarks_content(existing, mount_path)
        }));
    }
}

/// Removes every phone's bookmark (when uninstalling).
pub(super) fn unregister_all_bookmarks() {
    if let Some(file) = gtk_bookmarks_path() {
        log_failure(change_bookmarks(&file, false, |existing| {
            let kept: Vec<&str> = existing
                .lines()
                .map(str::trim_end)
                .filter(|line| !line.is_empty() && !line.ends_with(" (NectarLink)"))
                .collect();
            if kept.is_empty() { String::new() } else { format!("{}\n", kept.join("\n")) }
        }));
    }
    if let Some(file) = xbel_bookmarks_path() {
        log_failure(change_bookmarks(&file, false, |existing| {
            remove_xbel_blocks_matching(existing, |b| {
                b.contains("id=\"nectarlink\"") || b.contains("(NectarLink)</title>")
            })
        }));
    }
}
