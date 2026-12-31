// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
use crate::chat_paste::Copied;

/// What's on the clipboard now, for watching it: content marked private
/// (password managers, or kept out of clipboard history) reads as
/// [`Clip::Private`].
pub fn read() -> Clip {
    read_with_policy(window(), true, Limits::ASKED).0
}

/// Like [`read`], also reporting whether the clipboard owner is on the
/// history-only exclusion list (`no_history`, #1279).
pub fn read_for_sync() -> (Clip, bool) {
    read_with_policy(window(), true, Limits::ASKED)
}

/// What's on the clipboard now, for a paste the user asked for (Ctrl+V,
/// or an item picked in clipboard history, which Windows marks to keep
/// monitors away). Pasting it is what any app does; only watchers skip it.
pub fn read_for_paste() -> Clip {
    read_with_policy(window(), false, Limits::ASKED).0
}

/// Empties the clipboard if `text` is still what's on it.
pub fn clear_private(text: &str) {
    let Some(mut open) = Opened::open(window()) else { return };
    clear_if_unchanged(&mut open, text, None);
}

/// Puts a one-time code on the clipboard as [`write_private`] does, and gives
/// the clipboard's sequence number for this copy, for [`clear_secret`].
pub fn write_secret(text: &str) -> Result<Option<u64>, String> {
    write_private(text)?;
    // SAFETY: no preconditions.
    Ok(Some(u64::from(unsafe { GetClipboardSequenceNumber() })))
}

/// Snapshots plain/rich text currently on the clipboard before a Shelf paste so
/// it can be restored afterwards (#1414). Skips files, images, and content
/// marked private or from an excluded app.
pub fn snapshot_for_restore() -> Option<crate::paste::RestorableClip> {
    // SAFETY: format availability check needs no open clipboard.
    if unsafe { IsClipboardFormatAvailable(CF_HDROP) }.is_ok() {
        return None;
    }
    match read() {
        Clip::Text { text, html, rtf } => Some(crate::paste::RestorableClip { text, html, rtf }),
        _ => None,
    }
}

/// Current Windows clipboard sequence number, incremented on every copy.
pub fn sequence_number() -> Option<u64> {
    // SAFETY: no preconditions.
    Some(u64::from(unsafe { GetClipboardSequenceNumber() }))
}

/// Restores `previous` onto the clipboard only if its sequence number is still
/// `mark` (nothing else copied since our Shelf paste). Holds the clipboard open
/// across the check and write so no copy can land in between.
pub fn restore_if_unchanged(previous: &crate::paste::RestorableClip, mark: u64) -> bool {
    let Some(owner) = window() else { return false };
    let Some(_open) = Opened::open(Some(owner)) else { return false };
    // SAFETY: the clipboard is open on this thread until `_open` drops.
    if u64::from(unsafe { GetClipboardSequenceNumber() }) != mark {
        return false;
    }
    let wide: Vec<u16> = previous.text.encode_utf16().chain(Some(0)).collect();
    let text_bytes: Vec<u8> = wide.iter().flat_map(|u| u.to_le_bytes()).collect();
    // SAFETY: the clipboard is open on this thread.
    if unsafe { EmptyClipboard() }.is_err() {
        return false;
    }
    if set_block(CF_UNICODETEXT, &text_bytes).is_err() {
        return false;
    }
    if let Some(ref h) = previous.html {
        let _ = set_block(format("HTML Format"), &encode_cf_html(h));
    }
    if let Some(ref r) = previous.rtf {
        let _ = set_block(format("Rich Text Format"), &encode_cf_rtf(r));
    }
    note_written(&Clip::Text { text: previous.text.clone(), html: None, rtf: None });
    // SAFETY: no preconditions.
    let next_seq = unsafe { GetClipboardSequenceNumber() };
    *LAST_SEQUENCE.lock().unwrap_or_else(|e| e.into_inner()) = Some(next_seq);
    true
}

/// Empties the clipboard if it still holds the copy of `text` that `mark`
/// ([`write_secret`]) stands for: nothing was copied since, by anyone, not
/// even the same text again. The clipboard stays open from the check to the
/// emptying, so no copy can land in between.
pub fn clear_secret(text: &str, mark: u64) {
    let Some(mut open) = Opened::open(window()) else { return };
    clear_if_unchanged(&mut open, text, Some(mark));
}

/// The clipboard while it's open on this thread: no other app can copy to it
/// until it's closed.
pub(super) trait HeldClipboard {
    /// The clipboard's sequence number, which moves with every copy.
    fn sequence(&self) -> u64;
    fn text(&self) -> Option<String>;
    fn empty(&mut self) -> bool;
}

impl HeldClipboard for Opened {
    fn sequence(&self) -> u64 {
        // SAFETY: no preconditions.
        u64::from(unsafe { GetClipboardSequenceNumber() })
    }

    fn text(&self) -> Option<String> {
        read_unicode_text(usize::MAX)
    }

    fn empty(&mut self) -> bool {
        // SAFETY: the clipboard is open on this thread while `self` lives.
        match unsafe { EmptyClipboard() } {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(%error, "can't clear a code from the clipboard");
                false
            }
        }
    }
}

/// The check and emptying of [`clear_secret`] and [`clear_private`], on a held
/// clipboard: emptied only while it still holds `text` and, given a `mark`,
/// its sequence number is still that.
pub(super) fn clear_if_unchanged(clipboard: &mut impl HeldClipboard, text: &str, mark: Option<u64>) -> bool {
    mark.is_none_or(|mark| clipboard.sequence() == mark)
        && clipboard.text().is_some_and(|now| now.replace("\r\n", "\n") == text.replace("\r\n", "\n"))
        && clipboard.empty()
}

/// The text a password manager marked private, for sending it when the user
/// allows that.
pub fn read_private_text() -> Option<String> {
    match read_for_paste() {
        Clip::Text { text, .. } => Some(text),
        _ => None,
    }
}

/// Snapshots the original image for conversion off the UI thread, if an image (`PNG`,
/// `CF_DIBV5`, or `CF_DIB`) is on the clipboard and isn't marked private.
pub fn read_image_for_paste() -> Option<Image> {
    // SAFETY: format availability checks need no open clipboard.
    let has = |format: u32| format != 0 && unsafe { IsClipboardFormatAvailable(format) }.is_ok();
    let png = format("PNG");
    if !has(png) && !has(CF_DIBV5) && !has(CF_DIB) {
        return None;
    }
    if is_owner_excluded()
        || has(format("ExcludeClipboardContentFromMonitorProcessing"))
        || has(format("Clipboard Viewer Ignore"))
    {
        return None;
    }
    let _open = Opened::open(window())?;
    if let Some(0) = read_dword(format("CanIncludeInClipboardHistory")) {
        return None;
    }
    copied_image()
}

/// The copied picture. The clipboard must be open.
fn copied_image() -> Option<Image> {
    [(format("PNG"), true), (CF_DIBV5, false), (CF_DIB, false)].into_iter().find_map(|(format, is_png)| {
        // SAFETY: format availability checks have no preconditions.
        if format == 0 || unsafe { IsClipboardFormatAvailable(format) }.is_err() {
            return None;
        }
        let bytes = read_block(format)?;
        Some(if is_png { Image::Png(bytes) } else { Image::Bitmap(bytes) })
    })
}

/// The files or the picture that's copied, for a paste into Chat (#1828). `None` with text
/// that says more than the files' names, and for a copy marked private or from an app the
/// user excluded.
pub fn read_for_chat() -> Option<Copied> {
    // SAFETY: format availability checks need no open clipboard.
    let has = |format: u32| format != 0 && unsafe { IsClipboardFormatAvailable(format) }.is_ok();
    if ![CF_HDROP, format("PNG"), CF_DIBV5, CF_DIB].into_iter().any(has) {
        return None;
    }
    if is_owner_excluded()
        || has(format("ExcludeClipboardContentFromMonitorProcessing"))
        || has(format("Clipboard Viewer Ignore"))
    {
        return None;
    }
    let _open = Opened::open(window())?;
    // As the watcher has it: what Windows may not sync is private, unless NectarLink wrote it.
    // SAFETY: GetClipboardOwner has no preconditions.
    let ours = || unsafe { GetClipboardOwner() }.is_ok_and(|by| Some(by) == window());
    if read_dword(format("CanIncludeInClipboardHistory")) == Some(0)
        || (read_dword(format("CanUploadToCloudClipboard")) == Some(0) && !ours())
    {
        return None;
    }
    let files = if has(CF_HDROP) { dropped_files() } else { Vec::new() };
    let text = if has(CF_UNICODETEXT) { read_unicode_text(usize::MAX) } else { None };
    if crate::chat_paste::text_wins(&text.unwrap_or_default(), &files) {
        return None;
    }
    if files.is_empty() { copied_image().map(Copied::Picture) } else { Some(Copied::Files(files)) }
}

/// Puts text on the clipboard (owned by the watcher window, so it isn't
/// reported as a new copy).
pub fn write(text: &str) -> Result<(), String> {
    write_text(text, None, None, false)
}

/// Puts text (and optional HTML and RTF rich text) on the clipboard.
pub fn write_rich(text: &str, html: Option<&str>, rtf: Option<&str>) -> Result<(), String> {
    write_text(text, html, rtf, false)
}

/// Puts a secret (a one-time code) on the clipboard, marked the way password
/// managers mark theirs, so Windows' clipboard history, cloud clipboard and
/// other clipboard tools leave it alone.
pub fn write_private(text: &str) -> Result<(), String> {
    write_text(text, None, None, true)
}

pub(super) fn write_text(
    text: &str,
    html: Option<&str>,
    rtf: Option<&str>,
    private: bool,
) -> Result<(), String> {
    write_text_with_history(text, html, rtf, private, false)
}

pub fn write_without_history(text: &str, html: Option<&str>, rtf: Option<&str>) -> Result<(), String> {
    write_text_with_history(text, html, rtf, false, true)
}

fn write_text_with_history(
    text: &str,
    html: Option<&str>,
    rtf: Option<&str>,
    private: bool,
    no_history: bool,
) -> Result<(), String> {
    let owner = window().ok_or("the clipboard watcher isn't running")?;
    let mut html_owned = html.filter(|s| !s.trim().is_empty()).map(str::to_owned);
    let mut rtf_owned = rtf.filter(|s| !s.trim().is_empty()).map(str::to_owned);
    if !private
        && html_owned.is_none()
        && rtf_owned.is_none()
        && let Some((at, prev_text, prev_h, prev_r)) =
            LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        && at.elapsed() < Duration::from_secs(2)
        && prev_text == text
    {
        html_owned = prev_h.clone();
        rtf_owned = prev_r.clone();
    }
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let _open = Opened::open(Some(owner)).ok_or("the clipboard is busy")?;
    // SAFETY: the clipboard is open.
    unsafe { EmptyClipboard() }.map_err(|e| e.to_string())?;
    // The marks go first, so the text is never there without them: with one
    // missing, the clipboard stays empty.
    if private || no_history {
        let marked = private
            .then(|| set_block(format("ExcludeClipboardContentFromMonitorProcessing"), &[0]))
            .into_iter()
            .chain(
                ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"]
                    .map(|mark| set_block(format(mark), &0u32.to_le_bytes())),
            )
            .collect::<Result<(), String>>();
        if let Err(e) = marked {
            // SAFETY: as above.
            let _ = unsafe { EmptyClipboard() };
            return Err(e);
        }
    }
    let bytes: Vec<u8> = wide.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    set_block(CF_UNICODETEXT, &bytes)?;
    if private {
        *LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()) = None;
    } else {
        if let Some(ref h) = html_owned {
            let _ = set_block(format("HTML Format"), &encode_cf_html(h));
        }
        if let Some(ref r) = rtf_owned {
            let _ = set_block(format("Rich Text Format"), &encode_cf_rtf(r));
        }
        *LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()) =
            if html_owned.is_some() || rtf_owned.is_some() {
                Some((Instant::now(), text.to_owned(), html_owned, rtf_owned))
            } else {
                None
            };
    }
    if private {
        crate::last_private::note(text);
    }
    note_written(&Clip::Text { text: text.to_owned(), html: None, rtf: None });
    crate::mirror::note_remote_clipboard(text);
    Ok(())
}

/// Puts an image a phone sent (`image/png` or `image/jpeg`) on the
/// clipboard: as a bitmap with alpha, which every app pastes, and also as
/// PNG when it is one, which keeps it exact for apps that read PNG.
pub fn write_image(mime: &str, bytes: &[u8]) -> Result<(), String> {
    write_clipboard_image(mime, bytes, None)
}

/// Applies the sender's history choice to Windows clipboard history.
pub fn write_received_image(mime: &str, bytes: &[u8], no_history: bool) -> Result<(), String> {
    write_clipboard_image(mime, bytes, Some(!no_history))
}

fn write_clipboard_image(mime: &str, bytes: &[u8], history: Option<bool>) -> Result<(), String> {
    let owner = window().ok_or("the clipboard watcher isn't running")?;
    let bitmap = super::image::decode_received(bytes).map_err(|e| e.to_string())?;
    let png = if mime == "image/png" {
        Some(bytes.to_vec())
    } else if history.is_some() {
        super::image::encode_png(&bitmap).ok()
    } else {
        None
    };
    let dib = super::image::dibv5(&bitmap);
    // A photo's pixels are tens of MB: each copy goes as soon as it's used.
    drop(bitmap);
    let print = image_print(png.as_deref().unwrap_or(&dib));
    let mut blocks = Vec::with_capacity(4);
    if let Some(png) = png {
        blocks.push((format("PNG"), png));
    }
    blocks.push((CF_DIBV5, dib));
    if let Some(include) = history {
        blocks.push((format("CanIncludeInClipboardHistory"), u32::from(include).to_le_bytes().to_vec()));
        blocks.push((format("CanUploadToCloudClipboard"), 0u32.to_le_bytes().to_vec()));
    }
    let _open = Opened::open(Some(owner)).ok_or("the clipboard is busy")?;
    // SAFETY: the clipboard is open.
    unsafe { EmptyClipboard() }.map_err(|e| e.to_string())?;
    for (format, data) in blocks {
        set_block(format, &data)?;
    }
    *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) =
        Reported::copied(print, false, None, Instant::now());
    Ok(())
}
