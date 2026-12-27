// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
        atomic::{AtomicIsize, AtomicU32, Ordering},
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
/// The same content again this soon is still the same copy: apps write one in
/// steps, and clipboard tools write it again. Later it's a copy of its own,
/// which the phone may have copied over meanwhile.
const SAME_COPY: Duration = Duration::from_secs(2);
/// The same for a text NectarLink wrote here: another tool that shares the
/// clipboard between the same PCs puts it there again, a little later, and
/// sent back it would go round.
const WRITTEN_COPY: Duration = Duration::from_secs(30);
/// And for a password or a code NectarLink wrote: put there again by another
/// app, without its mark, it must never be sent.
const PRIVATE_COPY: Duration = Duration::MAX;
/// Unseen for this long, a text that was copied again and again starts over
/// at [`SAME_COPY`].
const COPIED_LONG_AGO: Duration = Duration::from_secs(60);
/// How many times in a row the watcher finds the clipboard busy before it
/// gives a copy up.
const BUSY_TRIES: u32 = 5;
/// Copied text of more UTF-16 units than this is more than a phone takes,
/// however it's encoded; the rest allows for how Windows rounds sizes up.
const WATCH_MAX_TEXT_UNITS: usize = nectarlink_core::CLIP_MAX_BYTES + 4096;
/// HTML and RTF blocks larger than this aren't read: they'd be refused.
const MAX_RICH_BYTES: usize = nectarlink_core::CLIP_MAX_BYTES + 4096;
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
/// The last content reported or written here, so one copy reported several
/// times (apps often write the clipboard in steps) is sent once.
static LAST_REPORTED: Mutex<Option<Reported>> = Mutex::new(None);

/// Content that was reported or written here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reported {
    /// Its [`fingerprint`].
    print: u64,
    at: Instant,
    /// How long after `at` the same content is still the same copy.
    same_for: Duration,
}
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

/// The fingerprint of an image's bytes.
fn image_print(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

fn fingerprint(clip: &Clip) -> Option<u64> {
    let mut hasher = DefaultHasher::new();
    match clip {
        Clip::Text { text, .. } => text.replace("\r\n", "\n").hash(&mut hasher),
        Clip::Image(Image::Png(bytes) | Image::Bitmap(bytes)) => return Some(image_print(bytes)),
        Clip::Private | Clip::Excluded | Clip::Empty => return None,
    }
    Some(hasher.finish())
}

/// Notes `clip`, a text, as the last content, written here by NectarLink.
fn note_written(clip: &Clip, same_for: Duration) {
    *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) =
        fingerprint(clip).map(|print| Reported { print, at: Instant::now(), same_for });
}

/// What to note for content with this fingerprint found on the clipboard
/// `now`, after `last`. `None` when it's still the same copy.
///
/// A text copied again soon is the same copy for longer each time, up to
/// [`WRITTEN_COPY`]: when it's a tool that puts it back after each send, that
/// comes to an end. The core does the same for pictures, which it knows by
/// what they show (`clipboard/exchanged.rs`).
fn new_copy(print: u64, text: bool, last: Option<Reported>, now: Instant) -> Option<Reported> {
    let mut same_for = SAME_COPY;
    if let Some(last) = last.filter(|last| last.print == print) {
        let since = now.saturating_duration_since(last.at);
        if since < last.same_for {
            return None;
        }
        if text && since < COPIED_LONG_AGO {
            same_for = (last.same_for * 2).min(WRITTEN_COPY);
        }
    }
    Some(Reported { print, at: now, same_for })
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
            /// Times in a row it was busy.
            static BUSY: AtomicU32 = AtomicU32::new(0);
            if on_clipboard_changed(hwnd) {
                BUSY.store(0, Ordering::Relaxed);
            } else if BUSY.fetch_add(1, Ordering::Relaxed) + 1 < BUSY_TRIES {
                // Another app still holds it: this copy hasn't been read yet.
                *LAST_SEQUENCE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                // SAFETY: as above.
                unsafe { SetTimer(Some(hwnd), SETTLE_TIMER, SETTLE.as_millis() as u32, None) };
            } else {
                BUSY.store(0, Ordering::Relaxed);
                tracing::info!("the clipboard stayed busy; a copy wasn't read");
            }
        }
        return LRESULT(0);
    }
    // SAFETY: default handling for everything else.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Reads a new copy and hands it on. False when another app holds the
/// clipboard, so it has to be tried again.
fn on_clipboard_changed(hwnd: HWND) -> bool {
    // What NectarLink wrote (a phone's text) isn't sent back.
    // SAFETY: GetClipboardOwner has no preconditions.
    if unsafe { GetClipboardOwner() }.is_ok_and(|owner| owner == hwnd) {
        return true;
    }
    // Nothing takes it: leave the clipboard alone, unopened (#688).
    if !WANTED.get().is_none_or(|wanted| wanted()) && !rich_echo_possible() {
        return true;
    }
    let limits =
        Limits { text: WATCH_MAX_TEXT_UNITS, png: WATCH_MAX_PNG_BYTES, bitmap: WATCH_MAX_BITMAP_BYTES };
    let Some((clip, no_history)) = try_read(Some(hwnd), true, limits) else { return false };
    if fingerprint(&clip).is_none() {
        // Something else was copied: what was before it is a new copy again.
        *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    // An app on the user's exclusion list (#1279): never saved or sent.
    if matches!(clip, Clip::Excluded) {
        return true;
    }
    // A password manager's: the listener decides, by the user's choice.
    if matches!(clip, Clip::Private) {
        if let Some(on_copy) = ON_COPY.get() {
            on_copy(clip, false);
        }
        return true;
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
            return true;
        }
    }
    let Some(print) = fingerprint(&clip) else { return true };
    if matches!(&clip, Clip::Text { text, .. } if crate::last_private::is(text)) {
        return true;
    }
    {
        let mut last = LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner());
        let text = matches!(clip, Clip::Text { .. });
        let Some(copy) = new_copy(print, text, *last, Instant::now()) else { return true };
        *last = Some(copy);
    }
    if let Some(on_copy) = ON_COPY.get() {
        on_copy(clip, no_history);
    }
    true
}

fn window() -> Option<HWND> {
    let raw = WINDOW.load(Ordering::Acquire);
    (raw != 0).then_some(HWND(raw as *mut _))
}

mod access;
mod apps;
mod formats;
mod raw;

use super::{image, reg_string, with_com};
pub use access::*;
pub use apps::*;
pub use formats::*;
pub use raw::*;

#[cfg(test)]
mod tests;
