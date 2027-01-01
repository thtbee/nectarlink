// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
use crate::chat_paste::Copied;

/// Converts a filesystem path into a percent-encoded `file:///...` URI suitable
/// for `text/uri-list`.
pub(crate) fn to_file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let raw = path.as_os_str().as_bytes();
    let mut encoded = String::with_capacity(raw.len() + 16);
    if !raw.starts_with(b"/") {
        encoded.push('/');
    }
    for &b in raw {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/' | b':') {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    format!("file://{encoded}")
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Parses a `file://` URI from a `text/uri-list` line and percent-decodes it
/// into a [`PathBuf`].
pub(crate) fn from_file_uri(uri: &str) -> Option<PathBuf> {
    let trimmed = uri.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let rest = if let Some(after) = trimmed.strip_prefix("file://localhost/") {
        format!("/{after}")
    } else {
        let after = trimmed.strip_prefix("file://")?;
        if after.is_empty() {
            return None;
        }
        after.to_owned()
    };

    let bytes = rest.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            decoded.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    use std::os::unix::ffi::OsStringExt;
    (!decoded.is_empty()).then(|| PathBuf::from(std::ffi::OsString::from_vec(decoded)))
}

pub(crate) fn format_uri_list(paths: &[PathBuf]) -> String {
    let mut out = String::new();
    for path in paths {
        out.push_str(&to_file_uri(path));
        out.push_str("\r\n");
    }
    out
}

pub(crate) fn parse_uri_list(uri_list: &str) -> Vec<PathBuf> {
    uri_list.lines().filter_map(from_file_uri).collect()
}

pub fn read_files() -> Option<Vec<PathBuf>> {
    if !cfg!(test) && has_display_server() {
        let qt_files = crate::bridge::native::ffi::linux_clipboard_read_files();
        if !qt_files.is_empty() {
            let parsed: Vec<PathBuf> =
                qt_files.into_iter().map(PathBuf::from).filter(|p| p.exists()).collect();
            if !parsed.is_empty() {
                return Some(parsed);
            }
        }
        if !is_gnome_wayland() || super::data_control::active() {
            let wayland = is_wayland();
            for mime in ["text/uri-list", "x-special/gnome-copied-files", "x-special/mate-copied-files"] {
                if let Some(bytes) = read_os_mime(wayland, mime)
                    && let Ok(text) = String::from_utf8(bytes)
                {
                    let parsed: Vec<PathBuf> =
                        parse_uri_list(&text).into_iter().filter(|p| p.exists()).collect();
                    if !parsed.is_empty() {
                        return Some(parsed);
                    }
                }
            }
            if let Some(text) = read_os_plain_text(wayland)
                && is_copied_file_uri_text(&text)
            {
                let parsed: Vec<PathBuf> = parse_uri_list(&text).into_iter().filter(|p| p.exists()).collect();
                if !parsed.is_empty() {
                    return Some(parsed);
                }
            }
        }
    }
    LAST_FILES.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|v| !v.is_empty())
}

/// The files or the picture that's copied, for a paste into Chat (#1828). Read through Qt,
/// also on Wayland: one of our windows has the focus then, and what's copied may be our own,
/// which a helper program would wait for in vain while this thread does.
pub fn read_for_chat() -> Option<Copied> {
    use crate::bridge::native::ffi::{linux_clipboard_data, linux_clipboard_formats};
    if !has_display_server() {
        return None;
    }
    copied_in(&linux_clipboard_formats().join("\n"), linux_clipboard_data)
}

/// What to offer of a clipboard with these types, one a line, that gives `read` its data.
/// Nothing is read of one with text alone, and nothing but the mark of a private one.
pub(crate) fn copied_in(targets: &str, read: impl Fn(&str) -> Vec<u8>) -> Option<Copied> {
    const FILES: [&str; 3] = ["text/uri-list", "x-special/gnome-copied-files", "x-special/mate-copied-files"];
    const PICTURES: [&str; 6] =
        ["image/png", "image/jpeg", "image/jpg", "image/webp", "image/bmp", "image/x-bmp"];
    let there = |mime: &&str| has_mime_target(targets, mime);
    if !FILES.iter().chain(&PICTURES).any(there) || has_gnome_privacy_hint(targets) {
        return None;
    }
    if has_kde_password_hint(targets) {
        let mark = read("x-kde-passwordManagerHint");
        if mark.trim_ascii().is_empty() || is_kde_secret_value(&mark) {
            return None;
        }
    }
    let files = FILES
        .into_iter()
        .filter(there)
        .map(|mime| parse_uri_list(&String::from_utf8_lossy(&read(mime))))
        .find(|files| !files.is_empty())
        .unwrap_or_default();
    let text = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"]
        .into_iter()
        .filter(there)
        .map(read_text(&read))
        .find(|text| !text.is_empty())
        .unwrap_or_default();
    if crate::chat_paste::text_wins(&text, &files) {
        return None;
    }
    if !files.is_empty() {
        return Some(Copied::Files(files));
    }
    PICTURES.into_iter().filter(there).find_map(|mime| {
        let bytes = read(mime);
        if bytes.is_empty() {
            return None;
        }
        let png =
            if mime == "image/png" { bytes } else { image::encode_png(&image::decode(&bytes).ok()?).ok()? };
        Some(Copied::Picture(Image::Png(png)))
    })
}

fn read_text(read: &impl Fn(&str) -> Vec<u8>) -> impl Fn(&str) -> String {
    move |mime| String::from_utf8_lossy(&read(mime)).into_owned()
}

/// Copied files as the types file managers ask for.
pub(super) fn file_offers(paths: &[PathBuf], uri_list: &str) -> Vec<(String, Vec<u8>)> {
    let uris: Vec<String> = paths.iter().map(|path| to_file_uri(path)).collect();
    vec![
        ("text/uri-list".to_owned(), uri_list.as_bytes().to_vec()),
        ("x-special/gnome-copied-files".to_owned(), format!("copy\n{}", uris.join("\n")).into_bytes()),
    ]
}

pub fn write_files(paths: &[PathBuf]) -> bool {
    if paths.is_empty() {
        return false;
    }
    let uri_list = format_uri_list(paths);
    let trimmed = uri_list.trim_end_matches(&['\r', '\n'][..]);
    *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(Reported::written(Fingerprint::Text(fnv(trimmed.as_bytes())), Instant::now()));
    *LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LAST_PRIVATE_TEXT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LAST_CLIP.lock().unwrap_or_else(|e| e.into_inner()) = Clip::Empty;
    *LAST_FILES.lock().unwrap_or_else(|e| e.into_inner()) = Some(paths.to_vec());
    if !cfg!(test) && has_display_server() {
        // Without focus, GNOME takes nothing from Qt.
        if is_gnome_wayland() && super::data_control::write(file_offers(paths, &uri_list)) {
            return true;
        }
        let string_paths: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        if !crate::bridge::native::ffi::linux_clipboard_write_files(&string_paths) {
            let _ = pipe_to_cmd("wl-copy", &["--type", "text/uri-list"], uri_list.as_bytes()).or_else(|_| {
                pipe_to_cmd("xclip", &["-selection", "clipboard", "-t", "text/uri-list"], uri_list.as_bytes())
            });
        }
    }
    true
}

pub(crate) fn decode_cf_html(bytes: &[u8]) -> Option<String> {
    let trimmed = match bytes.iter().position(|&b| b == 0) {
        Some(end) => &bytes[..end],
        None => bytes,
    };
    if trimmed.is_empty() {
        return None;
    }
    let text = std::str::from_utf8(trimmed).ok()?;

    let start_frag = parse_cf_html_offset(text, "StartFragment:");
    let end_frag = parse_cf_html_offset(text, "EndFragment:");
    if let (Some(s), Some(e)) = (start_frag, end_frag)
        && s <= e
        && e <= trimmed.len()
        && let Ok(slice) = std::str::from_utf8(&trimmed[s..e])
    {
        let cleaned = slice.trim();
        if !cleaned.is_empty() {
            return Some(cleaned.to_string());
        }
    }

    const START_MARK: &str = "<!--StartFragment-->";
    const END_MARK: &str = "<!--EndFragment-->";
    if let Some(s_idx) = text.find(START_MARK) {
        let after = &text[s_idx + START_MARK.len()..];
        if let Some(e_idx) = after.find(END_MARK) {
            let cleaned = after[..e_idx].trim();
            if !cleaned.is_empty() {
                return Some(cleaned.to_string());
            }
        }
    }
    None
}

fn parse_cf_html_offset(text: &str, key: &str) -> Option<usize> {
    for line in text.lines().take(12) {
        if let Some(rest) = line.trim().strip_prefix(key) {
            return rest.trim().parse::<usize>().ok();
        }
    }
    None
}

pub(crate) fn decode_cf_rtf(bytes: &[u8]) -> Option<String> {
    let trimmed = match bytes.iter().position(|&b| b == 0) {
        Some(end) => &bytes[..end],
        None => bytes,
    };
    let s = std::str::from_utf8(trimmed).ok()?.trim();
    if s.starts_with("{\\rtf") { Some(s.to_string()) } else { None }
}
