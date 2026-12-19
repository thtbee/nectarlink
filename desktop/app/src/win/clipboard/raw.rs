// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// Allocates a Windows clipboard block, which the caller must hand off or free.
pub(super) fn global_block(data: &[u8]) -> windows::core::Result<HGLOBAL> {
    // SAFETY: we lock the block before copying exactly the allocated length.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
        let target = GlobalLock(block).cast::<u8>();
        if target.is_null() {
            let _ = GlobalFree(Some(block));
            return Err(windows::Win32::Foundation::E_OUTOFMEMORY.into());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
        let _ = GlobalUnlock(block);
        Ok(block)
    }
}

pub(super) fn set_block(format: u32, data: &[u8]) -> Result<(), String> {
    let block = global_block(data).map_err(|e| e.to_string())?;
    // SAFETY: the clipboard is open and takes ownership only on success.
    if let Err(e) = unsafe { SetClipboardData(format, Some(HANDLE(block.0))) } {
        let _ = unsafe { GlobalFree(Some(block)) };
        return Err(e.to_string());
    }
    Ok(())
}

/// The clipboard, opened; closed when dropped. Other apps hold it briefly
/// while they write, so opening tries again a few times, waiting longer
/// each time rather than asking the busy app again at once (#688).
pub(super) struct Opened;

/// The waits between tries to open the clipboard: about 0.6 s in all.
const OPEN_RETRY_WAITS_MS: [u64; 6] = [10, 20, 40, 80, 160, 320];

impl Opened {
    pub(super) fn open(owner: Option<HWND>) -> Option<Opened> {
        for wait in std::iter::once(0).chain(OPEN_RETRY_WAITS_MS) {
            if wait > 0 {
                std::thread::sleep(Duration::from_millis(wait));
            }
            // SAFETY: opening the clipboard for this thread; closed in Drop.
            if unsafe { OpenClipboard(owner) }.is_ok() {
                return Some(Opened);
            }
        }
        None
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: we opened it.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

pub(super) fn format(name: &str) -> u32 {
    // SAFETY: registering (or looking up) a named format.
    unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) }
}

pub(super) fn photo_format() -> u32 {
    format("NectarLink Photos Copy")
}

/// Discard a staged Photos copy before releasing the clipboard's OLE owner.
pub fn clear_photo_copy() {
    let Some(_open) = Opened::open(None) else { return };
    if read_dword(photo_format()) == Some(std::process::id()) {
        // SAFETY: we hold the clipboard, and its tag belongs to this process.
        let _ = unsafe { EmptyClipboard() };
    }
}

/// Reads a clip and its history-only flag (`no_history`, #1279), reading a
/// PNG of at most `max_png` bytes or a bitmap of at most `max_bitmap`; a
/// larger image reads as [`Clip::Empty`].
pub(super) fn read_limited_with_policy(
    owner: Option<HWND>,
    skip_private: bool,
    max_png: usize,
    max_bitmap: usize,
) -> (Clip, bool) {
    // SAFETY: format availability checks need no open clipboard.
    let has = |format: u32| format != 0 && unsafe { IsClipboardFormatAvailable(format) }.is_ok();
    let png = format("PNG");
    let text = has(CF_UNICODETEXT);
    let has_image = has(png) || has(CF_DIBV5) || has(CF_DIB);
    if !text && !has_image {
        // Keep manual Send clipboard from falling through to read_files() for
        // files copied by a fully excluded app.
        if skip_private && has(CF_HDROP) && is_owner_excluded() {
            return (Clip::Excluded, false);
        }
        return (Clip::Empty, false);
    }
    let owner_path = (skip_private && crate::settings::has_clipboard_exclusion_rules())
        .then(clipboard_owner_path)
        .flatten();
    let (excluded, history_only) = if owner_path.is_some() {
        crate::settings::clipboard_exclusion_lists()
    } else {
        (Vec::new(), Vec::new())
    };
    // An app the user set to Excluded (#1279): never saved or sent, even what
    // it marks private with Sync copied passwords on.
    if skip_private && crate::settings::is_excluded_owner(owner_path.as_deref(), &excluded) {
        return (Clip::Excluded, false);
    }
    // Password managers and other apps mark private content this way. It wins
    // over a History only rule: never a normal synced clip.
    if skip_private
        && (has(format("ExcludeClipboardContentFromMonitorProcessing"))
            || has(format("Clipboard Viewer Ignore")))
    {
        return (Clip::Private, false);
    }
    let Some(_open) = Opened::open(owner) else { return (Clip::Empty, false) };
    if skip_private && has(photo_format()) {
        return (Clip::Empty, false);
    }
    let sensitive = skip_private && read_dword(format("CanIncludeInClipboardHistory")) == Some(0);
    let no_history = if skip_private {
        match crate::settings::decide_clipboard_policy(
            sensitive,
            owner_path.as_deref(),
            &excluded,
            &history_only,
        ) {
            crate::settings::ClipboardPolicy::Private => return (Clip::Private, false),
            crate::settings::ClipboardPolicy::Excluded => return (Clip::Excluded, false),
            crate::settings::ClipboardPolicy::SyncWithoutHistory => true,
            crate::settings::ClipboardPolicy::Allow => false,
        }
    } else {
        false
    };
    // Apps that copy both (a table from a spreadsheet) mean the text.
    if !text {
        let clip = [(png, true), (CF_DIBV5, false), (CF_DIB, false)]
            .into_iter()
            .filter(|&(format, _)| has(format))
            .find_map(|(format, is_png)| {
                let bytes = read_block_up_to(format, if is_png { max_png } else { max_bitmap })?;
                Some(Clip::Image(if is_png { Image::Png(bytes) } else { Image::Bitmap(bytes) }))
            })
            .unwrap_or(Clip::Empty);
        return (clip, no_history);
    }
    let Some(text) = read_unicode_text() else { return (Clip::Empty, false) };
    if text.trim().is_empty() {
        return (Clip::Empty, false);
    }
    let html_fmt = format("HTML Format");
    let html = if has(html_fmt) { read_block(html_fmt).and_then(|b| decode_cf_html(&b)) } else { None };
    let rtf_fmt = format("Rich Text Format");
    let rtf = if has(rtf_fmt) { read_block(rtf_fmt).and_then(|b| decode_cf_rtf(&b)) } else { None };
    (Clip::Text { text, html, rtf }, no_history)
}
