// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Wraps an HTML fragment in Windows' `"HTML Format"` (`CF_HTML`) header with
/// 10-digit zero-padded byte offsets and a trailing NUL byte.
pub(crate) fn encode_cf_html(fragment: &str) -> Vec<u8> {
    const HEADER_TEMPLATE: &str = "Version:0.9\r\nStartHTML:0000000000\r\nEndHTML:0000000000\r\nStartFragment:0000000000\r\nEndFragment:0000000000\r\n";
    const PREFIX: &str = "<html>\r\n<body>\r\n<!--StartFragment-->";
    const SUFFIX: &str = "<!--EndFragment-->\r\n</body>\r\n</html>";
    let start_html = HEADER_TEMPLATE.len();
    let start_fragment = start_html + PREFIX.len();
    let end_fragment = start_fragment + fragment.len();
    let end_html = end_fragment + SUFFIX.len();
    let header = format!(
        "Version:0.9\r\nStartHTML:{start_html:010}\r\nEndHTML:{end_html:010}\r\nStartFragment:{start_fragment:010}\r\nEndFragment:{end_fragment:010}\r\n"
    );
    debug_assert_eq!(header.len(), HEADER_TEMPLATE.len());
    let mut out = Vec::with_capacity(end_html + 1);
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(PREFIX.as_bytes());
    out.extend_from_slice(fragment.as_bytes());
    out.extend_from_slice(SUFFIX.as_bytes());
    out.push(0);
    out
}

/// Extracts the HTML fragment from a Windows `"HTML Format"` (`CF_HTML`) block.
pub(crate) fn decode_cf_html(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    let raw = &bytes[..end];
    if raw.is_empty() || raw.len() > nectarlink_core::CLIP_MAX_BYTES {
        return None;
    }
    let text = std::str::from_utf8(raw).ok()?;
    let parse_offset = |key: &str| -> Option<usize> {
        text.lines()
            .take(12)
            .find_map(|line| line.strip_prefix(key))
            .and_then(|val| val.trim().parse::<usize>().ok())
    };
    if let (Some(sf), Some(ef)) = (parse_offset("StartFragment:"), parse_offset("EndFragment:"))
        && sf > 0
        && sf < ef
        && ef <= raw.len()
        && let Ok(frag) = std::str::from_utf8(&raw[sf..ef])
    {
        let trimmed = frag.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    const START_MARKER: &str = "<!--StartFragment-->";
    const END_MARKER: &str = "<!--EndFragment-->";
    if let Some(s_idx) = text.find(START_MARKER) {
        let content_start = s_idx + START_MARKER.len();
        if let Some(rel_end) = text[content_start..].find(END_MARKER) {
            let trimmed = text[content_start..content_start + rel_end].trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    if let (Some(sh), Some(eh)) = (parse_offset("StartHTML:"), parse_offset("EndHTML:"))
        && sh > 0
        && sh < eh
        && eh <= raw.len()
        && let Ok(html) = std::str::from_utf8(&raw[sh..eh])
    {
        let trimmed = html.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    None
}

pub(crate) fn encode_cf_rtf(rtf: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(rtf.len() + 1);
    out.extend_from_slice(rtf.as_bytes());
    out.push(0);
    out
}

pub(crate) fn decode_cf_rtf(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    let raw = &bytes[..end];
    if raw.is_empty() || raw.len() > nectarlink_core::CLIP_MAX_BYTES {
        return None;
    }
    let s = std::str::from_utf8(raw).ok()?.trim();
    s.starts_with("{\\rtf").then(|| s.to_owned())
}

/// The clipboard's text (`CF_UNICODETEXT`), unless it's more than `max`
/// UTF-16 units: then it's left where it is, unread. The clipboard must be open.
pub(super) fn read_unicode_text(max: usize) -> Option<String> {
    // SAFETY: the caller opened the clipboard; the data handle is valid until
    // it's closed, and the text is read within the block's size.
    unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
        let block = HGLOBAL(handle.0);
        let units = GlobalSize(block) / 2;
        if units > max {
            return None;
        }
        let data = GlobalLock(block).cast::<u16>();
        if data.is_null() {
            return None;
        }
        let slice = std::slice::from_raw_parts(data, units);
        let len = slice.iter().position(|&c| c == 0).unwrap_or(units);
        let text = String::from_utf16_lossy(&slice[..len]);
        let _ = GlobalUnlock(block);
        Some(text)
    }
}

/// The copied text, for a glance at it (the Shelf): only text, never an
/// image or rich formats, and read only when the clipboard changed since the
/// last glance (#688). Content marked private reads as nothing, and so does a
/// text too long to send. Never waits long for a busy clipboard: it's called on
/// the window's thread, and the next glance looks again.
pub fn peek_text() -> Option<String> {
    static LAST: Mutex<Option<(u32, u64, Option<String>)>> = Mutex::new(None);
    // SAFETY: no preconditions.
    let sequence = unsafe { GetClipboardSequenceNumber() };
    let excluded_gen = crate::settings::clipboard_excluded_generation();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((seen, seen_gen, text)) = last.as_ref()
        && *seen == sequence
        && *seen_gen == excluded_gen
    {
        return text.clone();
    }
    // SAFETY: format availability checks need no open clipboard.
    let has = |format: u32| format != 0 && unsafe { IsClipboardFormatAvailable(format) }.is_ok();
    let private = is_owner_excluded()
        || has(format("ExcludeClipboardContentFromMonitorProcessing"))
        || has(format("Clipboard Viewer Ignore"));
    let text = if has(CF_UNICODETEXT) && !private {
        let _open = Opened::open_quickly(window())?;
        if read_dword(format("CanIncludeInClipboardHistory")) == Some(0) {
            None
        } else {
            read_unicode_text(WATCH_MAX_TEXT_UNITS).filter(|t| !t.trim().is_empty())
        }
    } else {
        None
    };
    *last = Some((sequence, excluded_gen, text.clone()));
    text
}

/// A format's raw bytes, if present and not too large. The clipboard must
/// be open.
pub(super) fn read_block(format: u32) -> Option<Vec<u8>> {
    read_block_up_to(format, MAX_BITMAP_BYTES)
}

/// [`read_block`], for a block of at most `max` bytes: a larger one is left
/// where it is, unread.
pub(super) fn read_block_up_to(format: u32, max: usize) -> Option<Vec<u8>> {
    // SAFETY: the caller opened the clipboard; the block is read within its
    // size while locked.
    unsafe {
        let handle = GetClipboardData(format).ok()?;
        let block = HGLOBAL(handle.0);
        let size = GlobalSize(block);
        if size == 0 || size > max {
            return None;
        }
        let data = GlobalLock(block).cast::<u8>();
        if data.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(data, size).to_vec();
        let _ = GlobalUnlock(block);
        Some(bytes)
    }
}

/// A DWORD-valued clipboard format, if present. The clipboard must be open.
pub(super) fn read_dword(format: u32) -> Option<u32> {
    if format == 0 {
        return None;
    }
    // SAFETY: the caller opened the clipboard; the block is read only if it
    // holds at least four bytes.
    unsafe {
        let handle = GetClipboardData(format).ok()?;
        let block = HGLOBAL(handle.0);
        if GlobalSize(block) < 4 {
            return None;
        }
        let data = GlobalLock(block).cast::<u32>();
        if data.is_null() {
            return None;
        }
        let value = data.read_unaligned();
        let _ = GlobalUnlock(block);
        Some(value)
    }
}

/// Builds a `CF_HDROP` (`DROPFILES`) binary payload for `paths` (UTF-16LE,
/// double-null-terminated).
pub fn build_dropfiles_payload(paths: &[PathBuf]) -> Vec<u8> {
    let header_size = std::mem::size_of::<DROPFILES>();
    debug_assert_eq!(header_size, 20);
    let mut wide_units: Vec<u16> = Vec::new();
    for path in paths {
        wide_units.extend(path.as_os_str().encode_wide());
        wide_units.push(0);
    }
    wide_units.push(0);

    let mut out = Vec::with_capacity(header_size + wide_units.len() * 2);
    out.extend_from_slice(&(header_size as u32).to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&1i32.to_le_bytes());
    for unit in wide_units {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

/// Parses a `CF_HDROP` (`DROPFILES`) binary payload into file paths.
#[cfg(test)]
pub fn parse_dropfiles_payload(bytes: &[u8]) -> Option<Vec<PathBuf>> {
    let header_size = std::mem::size_of::<DROPFILES>();
    if bytes.len() < header_size {
        return None;
    }
    let p_files = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    let f_wide = i32::from_le_bytes(bytes[16..20].try_into().ok()?) != 0;
    if !f_wide || p_files < header_size || p_files > bytes.len() {
        return None;
    }
    let tail = &bytes[p_files..];
    if tail.len() < 2 {
        return None;
    }
    let units: Vec<u16> = tail.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
    let mut paths = Vec::new();
    let mut start = 0usize;
    for (idx, &u) in units.iter().enumerate() {
        if u == 0 {
            if idx == start {
                break;
            }
            paths.push(PathBuf::from(OsString::from_wide(&units[start..idx])));
            start = idx + 1;
        }
    }
    Some(paths)
}

/// Reads copied file paths (`CF_HDROP`) from the Windows clipboard, returning
/// only paths that exist on disk.
pub fn read_files() -> Option<Vec<PathBuf>> {
    // SAFETY: format availability check needs no open clipboard.
    if unsafe { IsClipboardFormatAvailable(CF_HDROP) }.is_err() {
        return None;
    }
    let _open = Opened::open(None)?;
    let paths: Vec<_> = dropped_files().into_iter().filter(|path| path.exists()).collect();
    (!paths.is_empty()).then_some(paths)
}

/// The copied files (`CF_HDROP`), there or not. The clipboard must be open.
pub(super) fn dropped_files() -> Vec<PathBuf> {
    // SAFETY: the caller opened the clipboard; `GetClipboardData(CF_HDROP)` returns an HDROP
    // handle (`HGLOBAL`) directly, which `DragQueryFileW` locks and unlocks itself
    // and which stays valid until `CloseClipboard`.
    unsafe {
        let Some(handle) = GetClipboardData(CF_HDROP).ok().filter(|handle| !handle.0.is_null()) else {
            return Vec::new();
        };
        let hdrop = HDROP(handle.0);
        let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
        let mut paths = Vec::with_capacity(count as usize);
        for i in 0..count {
            let len = DragQueryFileW(hdrop, i, None);
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; (len as usize) + 1];
            let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
            if copied > 0 {
                paths.push(PathBuf::from(OsString::from_wide(&buf[..copied as usize])));
            }
        }
        paths
    }
}

/// Places `paths` onto the Windows clipboard as `CF_HDROP` so the user can
/// immediately press `Ctrl+V` in File Explorer or any desktop app.
pub fn write_files(paths: &[PathBuf]) -> bool {
    if paths.is_empty() {
        return false;
    }
    let payload = build_dropfiles_payload(paths);
    let Some(_open) = Opened::open(window()) else {
        return false;
    };
    // SAFETY: the clipboard is open.
    if unsafe { EmptyClipboard() }.is_err() {
        return false;
    }
    set_block(CF_HDROP, &payload).is_ok()
}
