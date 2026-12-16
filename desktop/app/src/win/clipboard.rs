// SPDX-License-Identifier: GPL-3.0-or-later
//! The Windows clipboard: watching for copied text and images, reading them
//! and writing what a phone sent (docs/protocol/clipboard.md).
//!
//! A hidden message-only window on its own thread listens for clipboard
//! changes and owns what NectarLink writes, so text that came from a phone
//! is never sent back. Content that password managers mark as private is
//! never read for sending. Images are read as PNG when the app offers it,
//! or else as a bitmap (converted to PNG off the clipboard thread), and
//! written as a bitmap with alpha, plus PNG when that's what arrived.

#![allow(unsafe_code)]

use std::{
    collections::HashMap,
    ffi::OsString,
    hash::{DefaultHasher, Hash, Hasher},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicIsize, Ordering},
    },
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        Storage::FileSystem::{
            FILE_FLAGS_AND_ATTRIBUTES, GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
        },
        System::{
            DataExchange::{
                AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
                GetClipboardOwner, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
                RegisterClipboardFormatW, SetClipboardData,
            },
            LibraryLoader::GetModuleHandleW,
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
        UI::{
            Shell::{
                DROPFILES, DragQueryFileW, HDROP, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyIcon, DispatchMessageW, EnumChildWindows,
                EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetMessageW, GetWindow, GetWindowLongW,
                GetWindowTextW, GetWindowThreadProcessId, HWND_MESSAGE, IsWindowVisible, KillTimer, MSG,
                RegisterClassExW, SetTimer, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLIPBOARDUPDATE, WM_TIMER,
                WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            },
        },
    },
    core::{BOOL, HSTRING, PWSTR, w},
};

#[path = "photo_clipboard.rs"]
pub(crate) mod photos;

/// Standard clipboard formats.
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const CF_DIBV5: u32 = 17;
/// Copied bitmaps larger than this aren't read (an 8K screenshot is
/// about 130 MB raw).
const MAX_BITMAP_BYTES: usize = 160 * 1024 * 1024;
/// What the watcher reads of a copied image for sending (#688): a PNG over
/// what a phone takes can't be sent, and a bitmap past a 5K screen's is
/// left alone rather than held open while tens of MB are copied.
const WATCH_MAX_PNG_BYTES: usize = nectarlink_core::CLIP_MAX_IMAGE_BYTES as usize;
const WATCH_MAX_BITMAP_BYTES: usize = 64 * 1024 * 1024;
/// How long the clipboard has to stay unchanged before a copy is read: apps
/// such as Snipping Tool write in steps (a bitmap, then a PNG a few hundred
/// ms later), and reading in between would get in their way (#688).
const SETTLE: Duration = Duration::from_millis(400);
/// The watcher's timer for [`SETTLE`].
const SETTLE_TIMER: usize = 1;

/// A copied image, as the app offered it.
#[derive(Clone, PartialEq, Eq)]
pub enum Image {
    Png(Vec<u8>),
    /// A device-independent bitmap (`CF_DIBV5` or `CF_DIB`).
    Bitmap(Vec<u8>),
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (kind, len) = match self {
            Image::Png(b) => ("Png", b.len()),
            Image::Bitmap(b) => ("Bitmap", b.len()),
        };
        f.debug_struct(kind).field("bytes", &len).finish()
    }
}

impl Image {
    /// As a PNG file (bitmaps are converted; this can take a moment).
    pub fn to_png(&self) -> Result<Vec<u8>, String> {
        match self {
            Image::Png(png) => Ok(png.clone()),
            Image::Bitmap(dib) => {
                let bmp = super::image::bmp_from_dib(dib).ok_or("not a bitmap Windows knows")?;
                let bitmap = super::image::decode(&bmp).map_err(|e| e.to_string())?;
                super::image::encode_png(&bitmap).map_err(|e| e.to_string())
            }
        }
    }
}

/// What's on the clipboard, for sending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clip {
    Text {
        text: String,
        html: Option<String>,
        rtf: Option<String>,
    },
    Image(Image),
    /// Marked private (a password manager): never sent.
    Private,
    /// Copied from an app on the user's exclusion list (#1279): never saved or sent.
    Excluded,
    /// Nothing that's text or an image.
    Empty,
}

type OnCopy = Box<dyn Fn(Clip, bool) + Send + Sync>;

type WrittenRich = (Instant, String, Option<String>, Option<String>);

/// The listener window, once started (as an isize: HWND isn't Send).
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static ON_COPY: OnceLock<OnCopy> = OnceLock::new();
/// A fingerprint of the last content reported, so one copy reported several
/// times (apps often write the clipboard in steps) is sent once.
static LAST_REPORTED: Mutex<Option<u64>> = Mutex::new(None);
/// The last rich-text clip written by NectarLink, so if a host-clipboard bridge
/// (such as the Android emulator's QEMU clipboard pipe) immediately echoes the
/// same plain text without rich formats, we preserve the rich formats.
static LAST_WRITTEN_RICH: Mutex<Option<WrittenRich>> = Mutex::new(None);
/// Whether anything takes what's copied now (#688). Until it says yes, a copy
/// isn't read: the clipboard stays free for the app that wrote it.
static WANTED: OnceLock<fn() -> bool> = OnceLock::new();
/// The clipboard's sequence number when the watcher last read it, so a
/// change it already read isn't read again.
static LAST_SEQUENCE: Mutex<Option<u32>> = Mutex::new(None);

/// Sets what [`start`]'s watcher asks before it opens the clipboard for a copy.
pub fn set_wanted(wanted: fn() -> bool) {
    let _ = WANTED.set(wanted);
}

/// A rich text NectarLink wrote in the last 2 s, which a bridge may echo back
/// as plain text: then the copy is read to put the formats back.
fn rich_echo_possible() -> bool {
    LAST_WRITTEN_RICH
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|(at, ..)| at.elapsed() < Duration::from_secs(2))
}

fn fingerprint(clip: &Clip) -> Option<u64> {
    let mut hasher = DefaultHasher::new();
    match clip {
        Clip::Text { text, .. } => text.replace("\r\n", "\n").hash(&mut hasher),
        Clip::Image(Image::Png(bytes) | Image::Bitmap(bytes)) => bytes.hash(&mut hasher),
        Clip::Private | Clip::Excluded | Clip::Empty => return None,
    }
    Some(hasher.finish())
}

/// Starts watching the clipboard; `on_copy` gets each newly copied text or
/// image that isn't private and didn't come from NectarLink, on the watcher
/// thread, along with whether the copy should stay out of clipboard history
/// (`no_history`, #1279).
pub fn start(on_copy: impl Fn(Clip, bool) + Send + Sync + 'static) {
    if ON_COPY.set(Box::new(on_copy)).is_err() {
        return; // already started
    }
    let spawned = std::thread::Builder::new().name("clipboard".into()).spawn(|| {
        if let Err(e) = run() {
            tracing::warn!(error = %e, "can't watch the clipboard");
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "can't watch the clipboard");
    }
}

fn run() -> windows::core::Result<()> {
    // SAFETY: standard class registration and message-only window creation;
    // the window procedure only reads statics.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: w!("Nectarlink.Clipboard"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("Nectarlink.Clipboard"),
            w!("NectarLink clipboard"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance.into()),
            None,
        )?
    };
    WINDOW.store(hwnd.0 as isize, Ordering::Release);
    // SAFETY: registering our own window for clipboard change messages.
    unsafe { AddClipboardFormatListener(hwnd)? };
    let mut msg = MSG::default();
    // SAFETY: a plain message loop for this thread's window.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        // Read once it has settled: each change starts the wait again.
        // SAFETY: a timer on this thread's own window, killed when it fires.
        unsafe { SetTimer(Some(hwnd), SETTLE_TIMER, SETTLE.as_millis() as u32, None) };
        return LRESULT(0);
    }
    if msg == WM_TIMER && wparam.0 == SETTLE_TIMER {
        // SAFETY: the timer set above.
        let _ = unsafe { KillTimer(Some(hwnd), SETTLE_TIMER) };
        // SAFETY: no preconditions.
        let sequence = unsafe { GetClipboardSequenceNumber() };
        let mut last = LAST_SEQUENCE.lock().unwrap_or_else(|e| e.into_inner());
        if *last != Some(sequence) {
            *last = Some(sequence);
            drop(last);
            on_clipboard_changed(hwnd);
        }
        return LRESULT(0);
    }
    // SAFETY: default handling for everything else.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn on_clipboard_changed(hwnd: HWND) {
    // What NectarLink wrote (a phone's text) isn't sent back.
    // SAFETY: GetClipboardOwner has no preconditions.
    if unsafe { GetClipboardOwner() }.is_ok_and(|owner| owner == hwnd) {
        return;
    }
    // Nothing takes it: leave the clipboard alone, unopened (#688).
    if !WANTED.get().is_none_or(|wanted| wanted()) && !rich_echo_possible() {
        return;
    }
    let (clip, no_history) =
        read_limited_with_policy(Some(hwnd), true, WATCH_MAX_PNG_BYTES, WATCH_MAX_BITMAP_BYTES);
    // An app on the user's exclusion list (#1279): never saved or sent.
    if matches!(clip, Clip::Excluded) {
        return;
    }
    // A password manager's: the listener decides, by the user's choice.
    if matches!(clip, Clip::Private) {
        if let Some(on_copy) = ON_COPY.get() {
            on_copy(clip, false);
        }
        return;
    }
    if let Clip::Text { ref text, html: None, rtf: None } = clip {
        let restore = LAST_WRITTEN_RICH
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|(at, prev_text, h, r)| {
                at.elapsed() < Duration::from_secs(2) && prev_text == text && (h.is_some() || r.is_some())
            })
            .map(|(_, _, h, r)| (h.clone(), r.clone()));
        if let Some((saved_html, saved_rtf)) = restore {
            let _ = write_text(text, saved_html.as_deref(), saved_rtf.as_deref(), false);
            return;
        }
    }
    let Some(print) = fingerprint(&clip) else { return };
    {
        let mut last = LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner());
        if *last == Some(print) {
            return;
        }
        *last = Some(print);
    }
    if let Some(on_copy) = ON_COPY.get() {
        on_copy(clip, no_history);
    }
}

fn window() -> Option<HWND> {
    let raw = WINDOW.load(Ordering::Acquire);
    (raw != 0).then_some(HWND(raw as *mut _))
}

/// What's on the clipboard now, for watching it: content marked private
/// (password managers, or kept out of clipboard history) reads as
/// [`Clip::Private`].
pub fn read() -> Clip {
    read_limited_with_policy(window(), true, MAX_BITMAP_BYTES, MAX_BITMAP_BYTES).0
}

/// Like [`read`], also reporting whether the clipboard owner is on the
/// history-only exclusion list (`no_history`, #1279).
pub fn read_for_sync() -> (Clip, bool) {
    read_limited_with_policy(window(), true, MAX_BITMAP_BYTES, MAX_BITMAP_BYTES)
}

/// What's on the clipboard now, for a paste the user asked for (Ctrl+V,
/// or an item picked in clipboard history, which Windows marks to keep
/// monitors away). Pasting it is what any app does; only watchers skip it.
pub fn read_for_paste() -> Clip {
    read_limited_with_policy(window(), false, MAX_BITMAP_BYTES, MAX_BITMAP_BYTES).0
}

/// Empties the clipboard if `text` is still what's on it.
pub fn clear_private(text: &str) {
    let Clip::Text { text: now, .. } = read_for_paste() else { return };
    if now.replace("\r\n", "\n") != text.replace("\r\n", "\n") {
        return;
    }
    let Some(_open) = Opened::open(window()) else { return };
    // SAFETY: the clipboard is open on this thread until `_open` drops.
    if let Err(error) = unsafe { EmptyClipboard() } {
        tracing::warn!(%error, "can't clear a password from the clipboard");
    }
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
    *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) =
        fingerprint(&Clip::Text { text: previous.text.clone(), html: None, rtf: None });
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
    clear_if_unchanged(&mut open, text, mark);
}

/// The clipboard while it's open on this thread: no other app can copy to it
/// until it's closed.
trait HeldClipboard {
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
        read_unicode_text()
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

/// [`clear_secret`]'s check and emptying, on a held clipboard: emptied only
/// while its sequence number is still `mark` and it still holds `text`.
fn clear_if_unchanged(clipboard: &mut impl HeldClipboard, text: &str, mark: u64) -> bool {
    clipboard.sequence() == mark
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
    let image = [(png, true), (CF_DIBV5, false), (CF_DIB, false)]
        .into_iter()
        .filter(|&(format, _)| has(format))
        .find_map(|(format, is_png)| {
            let bytes = read_block(format)?;
            Some(if is_png { Image::Png(bytes) } else { Image::Bitmap(bytes) })
        })?;
    drop(_open);
    Some(image)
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

fn write_text(text: &str, html: Option<&str>, rtf: Option<&str>, private: bool) -> Result<(), String> {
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
    // SAFETY: the clipboard is open; the global block is sized for `wide`,
    // and ownership passes to the clipboard only when SetClipboardData
    // succeeds (it's freed otherwise).
    unsafe {
        EmptyClipboard().map_err(|e| e.to_string())?;
        let block = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).map_err(|e| e.to_string())?;
        let target = GlobalLock(block).cast::<u16>();
        if target.is_null() {
            let _ = GlobalFree(Some(block));
            return Err("can't lock memory".into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len());
        let _ = GlobalUnlock(block);
        if let Err(e) = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(block.0))) {
            let _ = GlobalFree(Some(block));
            return Err(e.to_string());
        }
    }
    if private {
        set_block(format("ExcludeClipboardContentFromMonitorProcessing"), &[0])?;
        set_block(format("CanIncludeInClipboardHistory"), &0u32.to_le_bytes())?;
        set_block(format("CanUploadToCloudClipboard"), &0u32.to_le_bytes())?;
        *LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()) = None;
    } else {
        if no_history {
            set_block(format("CanIncludeInClipboardHistory"), &0u32.to_le_bytes())?;
            set_block(format("CanUploadToCloudClipboard"), &0u32.to_le_bytes())?;
        }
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
    *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) =
        fingerprint(&Clip::Text { text: text.to_owned(), html: None, rtf: None });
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
    let bitmap = super::image::decode(bytes).map_err(|e| e.to_string())?;
    let dib = super::image::dibv5(&bitmap);
    let png = if mime == "image/png" {
        Some(bytes.to_vec())
    } else if history.is_some() {
        super::image::encode_png(&bitmap).ok()
    } else {
        None
    };
    let reported_clip = match &png {
        Some(png) => Clip::Image(Image::Png(png.clone())),
        None => Clip::Image(Image::Bitmap(dib.clone())),
    };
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
    *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) = fingerprint(&reported_clip);
    Ok(())
}

/// Allocates a Windows clipboard block, which the caller must hand off or free.
fn global_block(data: &[u8]) -> windows::core::Result<HGLOBAL> {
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

fn set_block(format: u32, data: &[u8]) -> Result<(), String> {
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
struct Opened;

/// The waits between tries to open the clipboard: about 0.6 s in all.
const OPEN_RETRY_WAITS_MS: [u64; 6] = [10, 20, 40, 80, 160, 320];

impl Opened {
    fn open(owner: Option<HWND>) -> Option<Opened> {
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

fn format(name: &str) -> u32 {
    // SAFETY: registering (or looking up) a named format.
    unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) }
}

fn photo_format() -> u32 {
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
fn read_limited_with_policy(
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

/// The clipboard's text (`CF_UNICODETEXT`). The clipboard must be open.
fn read_unicode_text() -> Option<String> {
    // SAFETY: the caller opened the clipboard; the data handle is valid until
    // it's closed, and the text is read within the block's size.
    unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
        let block = HGLOBAL(handle.0);
        let units = GlobalSize(block) / 2;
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
/// last glance (#688). Content marked private reads as nothing.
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
        Opened::open(window()).and_then(|_open| {
            if let Some(0) = read_dword(format("CanIncludeInClipboardHistory")) {
                return None;
            }
            read_unicode_text().filter(|t| !t.trim().is_empty())
        })
    } else {
        None
    };
    *last = Some((sequence, excluded_gen, text.clone()));
    text
}

/// A format's raw bytes, if present and not too large. The clipboard must
/// be open.
fn read_block(format: u32) -> Option<Vec<u8>> {
    read_block_up_to(format, MAX_BITMAP_BYTES)
}

/// [`read_block`], for a block of at most `max` bytes: a larger one is left
/// where it is, unread.
fn read_block_up_to(format: u32, max: usize) -> Option<Vec<u8>> {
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
fn read_dword(format: u32) -> Option<u32> {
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
    // SAFETY: the clipboard is open; `GetClipboardData(CF_HDROP)` returns an HDROP
    // handle (`HGLOBAL`) directly, which `DragQueryFileW` locks and unlocks itself
    // and which stays valid until `CloseClipboard`.
    unsafe {
        let handle = GetClipboardData(CF_HDROP).ok()?;
        if handle.0.is_null() {
            return None;
        }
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
                let p = PathBuf::from(OsString::from_wide(&buf[..copied as usize]));
                if p.exists() {
                    paths.push(p);
                }
            }
        }
        (!paths.is_empty()).then_some(paths)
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

/// Cached display name and PNG data-URL icon for a Windows executable, keyed
/// by lowercase executable file name.
#[derive(Clone)]
struct CachedAppInfo {
    name: String,
    icon: String,
}

static APP_INFO_CACHE: Mutex<Option<HashMap<String, CachedAppInfo>>> = Mutex::new(None);

/// Full executable path of the window that owns the clipboard now, or `None`
/// when Windows reports no owner or the owning process can't be queried.
fn clipboard_owner_path() -> Option<String> {
    // SAFETY: GetClipboardOwner has no preconditions; no owner returns Err or NULL.
    let owner = unsafe { GetClipboardOwner() }.ok()?;
    if owner.is_invalid() {
        return None;
    }
    window_process_path(owner)
}

fn window_process_path(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    // SAFETY: queries the owning process of a window handle; a stale handle gives 0.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    process_image_path(pid)
}

fn process_image_path(pid: u32) -> Option<String> {
    // SAFETY: plain process query; the handle is closed below.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len)
            .is_ok();
        let _ = CloseHandle(handle);
        ok.then(|| String::from_utf16_lossy(&buffer[..len as usize]))
    }
}

/// Whether the clipboard's current owner matches the user's exclusion list
/// (#1279). Skips all Win32 queries while the list is empty, and never
/// excludes when Windows reports no owner.
fn is_owner_excluded() -> bool {
    if !crate::settings::has_clipboard_excluded_apps() {
        return false;
    }
    let excluded = crate::settings::clipboard_excluded_apps();
    let owner_path = clipboard_owner_path();
    crate::settings::is_excluded_owner(owner_path.as_deref(), &excluded)
}

/// Shell chrome window classes that shouldn't appear in the running-apps picker.
const PICKER_SKIP_CLASSES: &[&str] =
    &["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Windows.UI.Core.CoreWindow"];

fn is_picker_window(hwnd: HWND) -> bool {
    // SAFETY: plain read-only queries on a handle EnumWindows just supplied.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut cloaked).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return false;
        }
        if GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| !owner.is_invalid()) {
            return false;
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex_style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 != 0 {
            return false;
        }
        let mut title = [0u16; 64];
        if GetWindowTextW(hwnd, &mut title) <= 0 {
            return false;
        }
        let mut class = [0u16; 128];
        let class_len = GetClassNameW(hwnd, &mut class).max(0) as usize;
        let class_name = String::from_utf16_lossy(&class[..class_len]);
        !PICKER_SKIP_CLASSES.iter().any(|skip| skip.eq_ignore_ascii_case(&class_name))
    }
}

fn uwp_child_pid(frame: HWND, frame_pid: u32) -> Option<u32> {
    struct Search {
        frame_pid: u32,
        found: Option<u32>,
    }
    unsafe extern "system" fn each(child: HWND, param: LPARAM) -> BOOL {
        // SAFETY: `param` points to `Search` on the caller's stack for the call.
        let search = unsafe { &mut *(param.0 as *mut Search) };
        let mut pid = 0u32;
        // SAFETY: queries the child handle EnumChildWindows just supplied.
        unsafe { GetWindowThreadProcessId(child, Some(&mut pid)) };
        if pid != 0 && pid != search.frame_pid {
            search.found = Some(pid);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut search = Search { frame_pid, found: None };
    // SAFETY: `search` outlives EnumChildWindows; callback only reads/writes it.
    let _ = unsafe { EnumChildWindows(Some(frame), Some(each), LPARAM(&mut search as *mut Search as isize)) };
    search.found
}

fn exe_version_string(path: &str) -> Option<String> {
    let wide = HSTRING::from(path);
    let mut handle = 0u32;
    // SAFETY: GetFileVersionInfoSizeW reads a NUL-terminated path and writes `handle`.
    let size = unsafe { GetFileVersionInfoSizeW(&wide, Some(&mut handle)) };
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: `data` has `size` writable bytes.
    unsafe { GetFileVersionInfoW(&wide, Some(handle), size, data.as_mut_ptr().cast()) }.ok()?;

    let mut trans_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
    let mut trans_len = 0u32;
    // SAFETY: `VerQueryValueW` returns a pointer into `data` valid while `data` lives.
    let (lang, cp) = if unsafe {
        VerQueryValueW(data.as_ptr().cast(), w!(r"\VarFileInfo\Translation"), &mut trans_ptr, &mut trans_len)
    }
    .as_bool()
        && !trans_ptr.is_null()
        && trans_len >= 4
    {
        // SAFETY: `trans_ptr` points to at least 4 readable bytes inside `data`.
        let bytes = unsafe { std::slice::from_raw_parts(trans_ptr.cast::<u8>(), 4) };
        (u16::from_le_bytes([bytes[0], bytes[1]]), u16::from_le_bytes([bytes[2], bytes[3]]))
    } else {
        (0x0409u16, 0x04B0u16)
    };

    for field in ["FileDescription", "ProductName"] {
        let query = HSTRING::from(format!(r"\StringFileInfo\{lang:04x}{cp:04x}\{field}"));
        let mut val_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut val_len = 0u32;
        // SAFETY: `VerQueryValueW` returns a pointer into `data` of `val_len` UTF-16 units.
        let ok =
            unsafe { VerQueryValueW(data.as_ptr().cast(), &query, &mut val_ptr, &mut val_len) }.as_bool();
        if ok && !val_ptr.is_null() && val_len > 0 {
            let byte_len = (val_len as usize).saturating_mul(2);
            // SAFETY: `val_ptr` points to `val_len` UTF-16 code units inside `data`.
            let raw = unsafe { std::slice::from_raw_parts(val_ptr.cast::<u8>(), byte_len) };
            let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
            let text = String::from_utf16_lossy(&units[..end]);
            let trimmed = text.trim();
            if !trimmed.is_empty() && !trimmed.chars().any(char::is_control) {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn exe_icon_data_url(path: &str) -> String {
    let mut info = SHFILEINFOW::default();
    let wide = HSTRING::from(path);
    // SAFETY: SHGetFileInfoW fills `info`; any returned HICON is encoded and destroyed below.
    let ok = unsafe {
        SHGetFileInfoW(
            &wide,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if ok == 0 || info.hIcon.is_invalid() {
        return String::new();
    }
    let encoded = super::image::encode_hicon_png(info.hIcon).ok();
    // SAFETY: we own the HICON returned by SHGetFileInfoW(SHGFI_ICON).
    unsafe {
        let _ = DestroyIcon(info.hIcon);
    }
    encoded
        .filter(|png| !png.is_empty())
        .map(|png| format!("data:image/png;base64,{}", data_encoding::BASE64.encode(&png)))
        .unwrap_or_default()
}

fn load_app_info(exe: &str, path: &str) -> CachedAppInfo {
    let key = exe.to_ascii_lowercase();
    if let Some(cached) =
        APP_INFO_CACHE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&key).cloned())
    {
        return cached;
    }
    let name = exe_version_string(path).unwrap_or_else(|| crate::clipboard::display_name_from_exe(exe));
    let icon = exe_icon_data_url(path);
    let info = CachedAppInfo { name, icon };
    APP_INFO_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(key, info.clone());
    info
}

/// Remembers a browsed `.exe` path so its display name and icon show right away.
pub fn remember_app_path(path: &Path) {
    if !path.is_file() {
        return;
    }
    let raw = path.to_string_lossy();
    let Some(exe) = crate::settings::executable_name(&raw) else {
        return;
    };
    super::with_com(|| {
        let _ = load_app_info(exe, &raw);
    });
}

fn app_paths_lookup(exe: &str) -> Option<String> {
    let subkey = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Some(val) = super::reg_string(root, &subkey, "") {
            let trimmed = val.trim().trim_matches('"');
            if !trimmed.is_empty() && Path::new(trimmed).is_file() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// Lists apps currently running with visible windows on this PC, deduplicated
/// by executable file name and sorted by display name.
pub fn running_windowed_apps() -> Vec<crate::clipboard::ExcludedAppEntry> {
    unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the Vec passed to EnumWindows below, alive for the call.
        let found = unsafe { &mut *(found.0 as *mut Vec<HWND>) };
        found.push(hwnd);
        BOOL(1)
    }
    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes to `handles`, which outlives EnumWindows.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut handles as *mut Vec<HWND> as isize)) };

    let own_pid = std::process::id();
    let mut seen: HashMap<String, (String, String)> = HashMap::new();
    for hwnd in handles {
        if !is_picker_window(hwnd) {
            continue;
        }
        let mut pid = 0u32;
        // SAFETY: plain query on a handle EnumWindows just supplied.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == 0 || pid == own_pid {
            continue;
        }
        let Some(mut path) = process_image_path(pid) else {
            continue;
        };
        let Some(mut exe) = crate::settings::executable_name(&path).map(str::to_owned) else {
            continue;
        };
        if exe.eq_ignore_ascii_case("ApplicationFrameHost.exe") {
            let Some(child_pid) = uwp_child_pid(hwnd, pid) else {
                continue;
            };
            let Some(child_path) = process_image_path(child_pid) else {
                continue;
            };
            let Some(child_exe) = crate::settings::executable_name(&child_path).map(str::to_owned) else {
                continue;
            };
            path = child_path;
            exe = child_exe;
        }
        let key = exe.to_ascii_lowercase();
        seen.entry(key).or_insert((exe, path));
    }

    let mut entries: Vec<crate::clipboard::ExcludedAppEntry> = super::with_com(|| {
        seen.into_values()
            .map(|(exe, path)| {
                let info = load_app_info(&exe, &path);
                crate::clipboard::ExcludedAppEntry {
                    exe,
                    name: info.name,
                    icon: info.icon,
                    mode: String::new(),
                }
            })
            .collect()
    });
    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.exe.to_ascii_lowercase().cmp(&b.exe.to_ascii_lowercase()))
    });
    entries
}

/// Builds UI entries (`{ exe, name, icon, mode }`) for saved excluded app names.
/// When `lookup_icons` is false (startup), skips Shell/registry I/O.
pub fn describe_excluded_apps(
    items: &[(String, &str)],
    lookup_icons: bool,
) -> Vec<crate::clipboard::ExcludedAppEntry> {
    if !lookup_icons {
        return items
            .iter()
            .map(|(exe, mode)| crate::clipboard::ExcludedAppEntry {
                exe: exe.clone(),
                name: crate::clipboard::display_name_from_exe(exe),
                icon: String::new(),
                mode: (*mode).to_owned(),
            })
            .collect();
    }
    super::with_com(|| {
        items
            .iter()
            .map(|(exe, mode)| {
                let key = exe.to_ascii_lowercase();
                if let Some(cached) = APP_INFO_CACHE
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .and_then(|m| m.get(&key).cloned())
                {
                    return crate::clipboard::ExcludedAppEntry {
                        exe: exe.clone(),
                        name: cached.name,
                        icon: cached.icon,
                        mode: (*mode).to_owned(),
                    };
                }
                if let Some(path) = app_paths_lookup(exe) {
                    let info = load_app_info(exe, &path);
                    return crate::clipboard::ExcludedAppEntry {
                        exe: exe.clone(),
                        name: info.name,
                        icon: info.icon,
                        mode: (*mode).to_owned(),
                    };
                }
                crate::clipboard::ExcludedAppEntry {
                    exe: exe.clone(),
                    name: crate::clipboard::display_name_from_exe(exe),
                    icon: String::new(),
                    mode: (*mode).to_owned(),
                }
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clipboard held open, as [`clear_secret`] holds the real one.
    struct FakeClipboard {
        sequence: u64,
        text: Option<String>,
        emptied: bool,
    }

    impl FakeClipboard {
        /// Our automatic copy of `code`, at sequence number `sequence`.
        fn with_our_copy(code: &str, sequence: u64) -> Self {
            Self { sequence, text: Some(code.to_owned()), emptied: false }
        }

        /// Another app copies `text`, which moves the sequence number.
        fn copied_elsewhere(&mut self, text: &str) {
            self.sequence += 1;
            self.text = Some(text.to_owned());
        }
    }

    impl HeldClipboard for FakeClipboard {
        fn sequence(&self) -> u64 {
            self.sequence
        }
        fn text(&self) -> Option<String> {
            self.text.clone()
        }
        fn empty(&mut self) -> bool {
            self.text = None;
            self.emptied = true;
            true
        }
    }

    #[test]
    fn a_code_nothing_was_copied_over_is_cleared() {
        let mut clipboard = FakeClipboard::with_our_copy("482913", 7);
        assert!(clear_if_unchanged(&mut clipboard, "482913", 7));
        assert!(clipboard.emptied);
    }

    #[test]
    fn a_copy_made_since_stays() {
        let mut clipboard = FakeClipboard::with_our_copy("482913", 7);
        clipboard.copied_elsewhere("meeting notes");
        assert!(!clear_if_unchanged(&mut clipboard, "482913", 7));
        assert!(!clipboard.emptied);
        assert_eq!(clipboard.text.as_deref(), Some("meeting notes"));
    }

    #[test]
    fn the_same_code_copied_again_elsewhere_stays() {
        let mut clipboard = FakeClipboard::with_our_copy("482913", 7);
        // The user copies the same digits again from the SMS app.
        clipboard.copied_elsewhere("482913");
        assert!(!clear_if_unchanged(&mut clipboard, "482913", 7));
        assert!(!clipboard.emptied, "the user's own copy of the code stays");
    }

    #[test]
    fn cf_html_and_rtf_round_trip() {
        let frag = "<p><b>Hello</b> <i>NectarLink</i> 🐝</p>";
        let encoded = encode_cf_html(frag);
        assert_eq!(decode_cf_html(&encoded).as_deref(), Some(frag));

        let marker_only = b"Version:0.9\r\n<html><body><!--StartFragment--><span>Fallback</span><!--EndFragment--></body></html>\0";
        assert_eq!(decode_cf_html(marker_only).as_deref(), Some("<span>Fallback</span>"));

        let rtf = r"{\rtf1\ansi\deff0 {\b Hello} world}";
        let rtf_bytes = encode_cf_rtf(rtf);
        assert_eq!(decode_cf_rtf(&rtf_bytes).as_deref(), Some(rtf));
        assert_eq!(decode_cf_rtf(b"not rtf\0"), None);
    }

    #[test]
    fn dropfiles_payload_round_trips_multiple_paths() {
        let paths = vec![
            PathBuf::from(r"C:\Users\Alice\Documents\report.pdf"),
            PathBuf::from(r"D:\Photos\Summer 2026\beach_🐝.jpg"),
        ];
        let payload = build_dropfiles_payload(&paths);
        assert!(payload.len() > 20);
        let parsed = parse_dropfiles_payload(&payload).expect("valid DROPFILES payload");
        assert_eq!(parsed, paths);
        assert!(parse_dropfiles_payload(&[0u8; 8]).is_none());
    }

    #[test]
    fn current_process_path_matches_exclusion_case_insensitively() {
        let path = process_image_path(std::process::id()).expect("own process image path");
        let exe = crate::settings::executable_name(&path).expect("exe file name");
        assert!(crate::settings::is_excluded_owner(Some(&path), &[exe.to_ascii_uppercase()]));
        assert!(crate::settings::is_excluded_owner(Some(&path), &[exe.to_ascii_lowercase()]));
        assert!(!crate::settings::is_excluded_owner(None, &[exe.to_owned()]));
        assert!(!crate::settings::is_excluded_owner(Some(&path), &[]));
    }
}
