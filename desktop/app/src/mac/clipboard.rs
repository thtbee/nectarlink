// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The Mac's clipboard: its text (`cpp/mac_helpers.cpp`) and pictures
//! (`cpp/mac_clipboard.mm`).

use std::{
    ffi::{CStr, c_char, c_void},
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use nectarlink_core::CLIP_MAX_IMAGE_BYTES;

use crate::{chat_paste::Copied, qt_image::MAX_PIXELS, same_copy::Reported};

/// The most that's read of a copied picture, in bytes. A larger one reads as
/// [`Clip::Empty`].
#[derive(Clone, Copy)]
struct Limits {
    png: u64,
    tiff: u64,
}

impl Limits {
    /// For the watcher: what can be sent. A TIFF is mostly not compressed (a 5K
    /// screen is 59 MB), and its PNG is smaller.
    const WATCHED: Limits = Limits { png: CLIP_MAX_IMAGE_BYTES, tiff: 2 * CLIP_MAX_IMAGE_BYTES };
    /// For a read the user asked for, as on Windows: a picture that's too large
    /// is then said to be, or made smaller for a text.
    const ASKED: Limits = Limits { png: 160 * 1024 * 1024, tiff: 160 * 1024 * 1024 };
}

/// A copied picture, as the app offered it.
#[derive(Clone, PartialEq, Eq)]
pub enum Image {
    Png(Vec<u8>),
    /// A TIFF.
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
    /// As a PNG file (a TIFF is converted; this can take a moment).
    pub fn to_png(&self) -> Result<Vec<u8>, String> {
        match self {
            Image::Png(png) => Ok(png.clone()),
            Image::Bitmap(tiff) => convert_to_png(tiff, MAX_PIXELS),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clip {
    Text {
        text: String,
        html: Option<String>,
        rtf: Option<String>,
    },
    Image(Image),
    Private,
    #[allow(dead_code)]
    Excluded,
    Empty,
}

type OnCopy = Box<dyn Fn(Clip, bool) + Send + Sync>;
static ON_COPY: OnceLock<OnCopy> = OnceLock::new();
/// The last text sent from here or written here.
static LAST_TEXT: Mutex<Option<Reported<String>>> = Mutex::new(None);
static LAST_COUNT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(-1);
/// Whether anything takes what's copied now. Until it says yes a copy isn't
/// read: macOS may ask the user each time (15.4 and later).
static WANTED: OnceLock<fn() -> bool> = OnceLock::new();
/// [`LAST_TEXT`] is a password or a code. A copy after it is read even when
/// nothing takes it: if another app only put the same text there again,
/// [`clear_private`] still has to empty the clipboard.
static LAST_TEXT_PRIVATE: AtomicBool = AtomicBool::new(false);

/// Sets what [`start`]'s watcher asks before it reads a copy.
pub fn set_wanted(wanted: fn() -> bool) {
    let _ = WANTED.set(wanted);
}

pub fn start(on_copy: impl Fn(Clip, bool) + Send + Sync + 'static) {
    let _ = ON_COPY.set(Box::new(on_copy));
    // Record initial changeCount at startup so we never broadcast existing clipboard contents
    let initial_count = crate::bridge::native::ffi::mac_clipboard_change_count();
    LAST_COUNT.store(initial_count, Ordering::Relaxed);

    std::thread::Builder::new()
        .name("mac-clipboard-watcher".into())
        .spawn(|| {
            loop {
                let poll = if crate::core_host::has_online_device() {
                    std::time::Duration::from_millis(500)
                } else {
                    std::time::Duration::from_millis(2000)
                };
                std::thread::sleep(poll);
                if crate::bridge::native::ffi::mac_clipboard_change_count()
                    == LAST_COUNT.load(Ordering::Relaxed)
                {
                    continue;
                }
                let wanted = WANTED.get().is_none_or(|wanted| wanted());
                // A write publishes the pasteboard and its change count together.
                let mut last_text = LAST_TEXT.lock().unwrap_or_else(|e| e.into_inner());
                let count = crate::bridge::native::ffi::mac_clipboard_change_count();
                let last = LAST_COUNT.load(Ordering::Relaxed);
                if count != last {
                    LAST_COUNT.store(count, Ordering::Relaxed);
                    if !wanted && !LAST_TEXT_PRIVATE.load(Ordering::Relaxed) {
                        // Something was copied: the text from before is a new copy again.
                        *last_text = None;
                        continue;
                    }
                    // Nothing takes it: only whether it's the same text again matters, and a
                    // picture isn't read for that.
                    let clip = if wanted { read_with_picture(Limits::WATCHED) } else { read() };
                    match &clip {
                        // Put back by another app: [`clear_private`] still has to end it.
                        Clip::Text { text, .. } if crate::last_private::is(text) => {
                            *last_text = Some(Reported::written(text.clone(), Instant::now()));
                            LAST_TEXT_PRIVATE.store(true, Ordering::Relaxed);
                        }
                        Clip::Text { text, .. } => {
                            if let Some(copy) =
                                Reported::copied(text.clone(), true, last_text.as_ref(), Instant::now())
                            {
                                // Sent to nobody, the same text is a new copy the next time.
                                *last_text = wanted.then_some(copy);
                                LAST_TEXT_PRIVATE.store(false, Ordering::Relaxed);
                                drop(last_text);
                                if let Some(cb) = ON_COPY.get() {
                                    cb(clip, false);
                                }
                            }
                        }
                        Clip::Private | Clip::Image(_) => {
                            // Only external copies reach here. Private text isn't readable.
                            // The text from before is gone: copied again, it's a new copy.
                            *last_text = None;
                            LAST_TEXT_PRIVATE.store(false, Ordering::Relaxed);
                            drop(last_text);
                            if let Some(cb) = ON_COPY.get() {
                                cb(clip, false);
                            }
                        }
                        // Something else was copied: the same text again is a new copy.
                        Clip::Excluded | Clip::Empty => {
                            *last_text = None;
                            LAST_TEXT_PRIVATE.store(false, Ordering::Relaxed);
                        }
                    }
                }
            }
        })
        .ok();
}

/// Whether `last` is `text`.
fn is_text(last: Option<&Reported<String>>, text: &str) -> bool {
    last.is_some_and(|last| last.what == text)
}

/// Empties the clipboard if nothing has been copied since NectarLink wrote `text`.
pub fn clear_private(text: &str) {
    let ours = is_text(LAST_TEXT.lock().unwrap_or_else(|e| e.into_inner()).as_ref(), text);
    let unchanged =
        LAST_COUNT.load(Ordering::Relaxed) == crate::bridge::native::ffi::mac_clipboard_change_count();
    if ours
        && unchanged
        && let Err(reason) = write_private("")
    {
        tracing::warn!(reason, "can't clear a password from the clipboard");
    }
}

/// Puts a one-time code on the clipboard as [`write_private`] does, and gives
/// the pasteboard's change count for this copy, for [`clear_secret`].
pub fn write_secret(text: &str) -> Result<Option<u64>, String> {
    Ok(u64::try_from(write_text(text, true)?).ok())
}

/// Snapshots the text currently on the pasteboard, with its formatting, before
/// a Shelf paste so it can be restored afterwards (#1414). Skips private content.
pub fn snapshot_for_restore() -> Option<crate::paste::RestorableClip> {
    let of_type = |kind: &str| {
        let data = crate::bridge::native::ffi::mac_clipboard_read_type(kind);
        (!data.is_empty()).then_some(data)
    };
    match read() {
        Clip::Text { text, .. } => Some(crate::paste::RestorableClip {
            text,
            html: of_type("public.html"),
            rtf: of_type("public.rtf"),
        }),
        _ => None,
    }
}

/// Whether the user set macOS never to let NectarLink read what other apps
/// copied (Privacy & Security; macOS 15.4 and later). Reading then gives
/// nothing, as an empty clipboard does.
pub fn blocked() -> bool {
    /// `NSPasteboardAccessBehaviorAlwaysDeny`.
    const ALWAYS_DENY: i32 = 3;
    crate::bridge::native::ffi::mac_clipboard_access() == ALWAYS_DENY
}

/// Current NSPasteboard changeCount, for checking whether anything else copied
/// since a Shelf paste.
pub fn sequence_number() -> Option<u64> {
    u64::try_from(crate::bridge::native::ffi::mac_clipboard_change_count()).ok()
}

/// Restores `previous` onto the pasteboard only if `changeCount` still equals `mark`.
pub fn restore_if_unchanged(previous: &crate::paste::RestorableClip, mark: u64) -> bool {
    if u64::try_from(crate::bridge::native::ffi::mac_clipboard_change_count()) != Ok(mark) {
        return false;
    }
    let mut last_text = LAST_TEXT.lock().unwrap_or_else(|e| e.into_inner());
    if !crate::bridge::native::ffi::mac_clipboard_write_rich(
        &previous.text,
        previous.html.as_deref().unwrap_or_default(),
        previous.rtf.as_deref().unwrap_or_default(),
    ) {
        return false;
    }
    *last_text = Some(Reported::written(previous.text.clone(), Instant::now()));
    LAST_COUNT.store(crate::bridge::native::ffi::mac_clipboard_change_count(), Ordering::Relaxed);
    true
}

/// Empties the clipboard if it's still our copy of `text` that `mark`
/// ([`write_secret`]) stands for: nothing was copied since, by anyone, not
/// even the same text again.
pub fn clear_secret(text: &str, mark: u64) {
    let ours = is_text(LAST_TEXT.lock().unwrap_or_else(|e| e.into_inner()).as_ref(), text);
    if ours
        && u64::try_from(crate::bridge::native::ffi::mac_clipboard_change_count()) == Ok(mark)
        && let Err(reason) = write_private("")
    {
        tracing::warn!(reason, "can't clear a code from the clipboard");
    }
}

/// macOS gives the text only when it isn't marked private, so a password stays
/// out of reach here.
pub fn read_private_text() -> Option<String> {
    None
}

/// The copied text, for a glance at it (the Shelf).
pub fn peek_text() -> Option<String> {
    match read() {
        Clip::Text { text, .. } if !text.trim().is_empty() => Some(text),
        _ => None,
    }
}

/// The copied text. A picture reads as [`Clip::Empty`], so whoever only wants
/// text never reads one; [`read_for_sync`] and [`read_image_for_paste`] do.
pub fn read() -> Clip {
    let mut is_private = false;
    let text = crate::bridge::native::ffi::mac_clipboard_read_text(&mut is_private);
    if is_private {
        return Clip::Private;
    }
    if !text.is_empty() {
        return Clip::Text { text, html: None, rtf: None };
    }
    Clip::Empty
}

/// The copied text, or the picture when there's no text.
fn read_with_picture(limits: Limits) -> Clip {
    match read() {
        Clip::Empty => read_picture(None, limits),
        clip => clip,
    }
}

/// The copied text or picture, for sending it.
pub fn read_for_sync() -> (Clip, bool) {
    (read_with_picture(Limits::ASKED), false)
}

pub fn read_for_paste() -> Clip {
    read()
}

/// The copied picture, for pasting it into a conversation: as it is, to be
/// converted off the UI thread. `None` when there's text with it, or when it's
/// marked private.
pub fn read_image_for_paste() -> Option<Image> {
    match read_picture(None, Limits::ASKED) {
        Clip::Image(image) => Some(image),
        _ => None,
    }
}

/// The files or the picture that's copied, for a paste into Chat (#1828). `None` with text
/// that says more than the files' names, and for a copy marked private.
pub fn read_for_chat() -> Option<Copied> {
    let files = copied_files(None);
    if files.is_empty() {
        return read_image_for_paste().map(Copied::Picture);
    }
    let text = match read() {
        Clip::Text { text, .. } => text,
        Clip::Private => return None,
        _ => String::new(),
    };
    (!crate::chat_paste::text_wins(&text, &files)).then_some(Copied::Files(files))
}

/// The files on the pasteboard `name` (the one everyone copies to for `None`), none when
/// it's marked private.
#[allow(unsafe_code)]
fn copied_files(name: Option<&CStr>) -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut bytes = Vec::new();
    // SAFETY: the name is NULL or NUL-terminated and outlives the call, and
    // `collect` gets the Vec it expects, only during the call.
    unsafe {
        nl_mac_clipboard_files(name.map_or(std::ptr::null(), CStr::as_ptr), (&raw mut bytes).cast(), collect);
    }
    // Each path ends with a NUL.
    bytes
        .split(|&b| b == 0)
        .filter(|path| !path.is_empty())
        .map(|path| PathBuf::from(std::ffi::OsString::from_vec(path.to_vec())))
        .collect()
}

/// Takes the bytes the calls below give.
type TakeBytes = unsafe extern "C" fn(context: *mut c_void, bytes: *const u8, size: usize);

/// One form of what's copied (`NlClipPart`).
#[repr(C)]
struct Part {
    kind: *const c_char,
    bytes: *const u8,
    size: usize,
}

#[allow(unsafe_code)]
unsafe extern "C" {
    /// 1 when it gave a picture, 0 for none, 2 for a private clipboard, 3 for
    /// a picture over `max_png` or `max_tiff` bytes.
    fn nl_mac_clipboard_picture(
        name: *const c_char,
        max_png: u64,
        max_tiff: u64,
        context: *mut c_void,
        take: TakeBytes,
    ) -> i32;
    /// Gives each copied file's path with a NUL after it, unless the clipboard is private.
    fn nl_mac_clipboard_files(name: *const c_char, context: *mut c_void, take: TakeBytes);
    /// The change count of this copy, or -1.
    fn nl_mac_clipboard_put(name: *const c_char, parts: *const Part, count: usize) -> i64;
    fn nl_mac_picture_png(
        bytes: *const u8,
        size: usize,
        max_pixels: u64,
        context: *mut c_void,
        take: TakeBytes,
    ) -> bool;
}

/// Adds the bytes to the `Vec<u8>` that `context` is.
///
/// # Safety
/// `context` is a `Vec<u8>` nothing else uses now, and `bytes` holds `size` bytes.
#[allow(unsafe_code)]
unsafe extern "C" fn collect(context: *mut c_void, bytes: *const u8, size: usize) {
    if bytes.is_null() {
        return;
    }
    // SAFETY: promised by the caller.
    let (out, bytes) = unsafe { (&mut *context.cast::<Vec<u8>>(), std::slice::from_raw_parts(bytes, size)) };
    out.extend_from_slice(bytes);
}

/// The picture on the pasteboard `name` (the one everyone copies to for
/// `None`), when there's no text and no file with it. One over `limits` or
/// [`MAX_PIXELS`] isn't given.
#[allow(unsafe_code)]
fn read_picture(name: Option<&CStr>, limits: Limits) -> Clip {
    let mut bytes = Vec::new();
    // SAFETY: the name is NULL or NUL-terminated and outlives the call, and
    // `collect` gets the Vec it expects, only during the call.
    let found = unsafe {
        nl_mac_clipboard_picture(
            name.map_or(std::ptr::null(), CStr::as_ptr),
            limits.png,
            limits.tiff,
            (&raw mut bytes).cast(),
            collect,
        )
    };
    match found {
        1 if png_pixels(&bytes).is_some_and(|pixels| pixels > MAX_PIXELS) => {
            tracing::debug!("the copied picture has too many pixels to read");
            Clip::Empty
        }
        1 if bytes.starts_with(PNG) => Clip::Image(Image::Png(bytes)),
        1 => Clip::Image(Image::Bitmap(bytes)),
        2 => Clip::Private,
        3 => {
            tracing::debug!("the copied picture is too large to read");
            Clip::Empty
        }
        _ => Clip::Empty,
    }
}

/// Copies `parts`, each a type and its bytes, to the pasteboard `name` and
/// gives the change count of this copy.
#[allow(unsafe_code)]
fn put(name: Option<&CStr>, parts: &[(&CStr, &[u8])]) -> Option<i64> {
    let parts: Vec<Part> = parts
        .iter()
        .map(|(kind, bytes)| Part { kind: kind.as_ptr(), bytes: bytes.as_ptr(), size: bytes.len() })
        .collect();
    // SAFETY: the name is NULL or NUL-terminated, and it and everything the
    // parts point to outlive the call.
    let count = unsafe {
        nl_mac_clipboard_put(name.map_or(std::ptr::null(), CStr::as_ptr), parts.as_ptr(), parts.len())
    };
    (count >= 0).then_some(count)
}

/// How a PNG file starts.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// How many pixels a PNG file says it has.
fn png_pixels(bytes: &[u8]) -> Option<u64> {
    if !bytes.starts_with(PNG) || bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    let side = |at: usize| Some(u64::from(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?)));
    Some(side(16)?.saturating_mul(side(20)?))
}

/// A picture of any format macOS reads as a PNG, unless it's over `max_pixels`.
#[allow(unsafe_code)]
fn convert_to_png(bytes: &[u8], max_pixels: u64) -> Result<Vec<u8>, String> {
    let mut png = Vec::new();
    // SAFETY: the picture outlives the call, and `collect` gets the Vec it
    // expects, only during the call.
    let converted = unsafe {
        nl_mac_picture_png(bytes.as_ptr(), bytes.len(), max_pixels, (&raw mut png).cast(), collect)
    };
    if converted { Ok(png) } else { Err("macOS can't read the picture, or it's too big".into()) }
}

pub fn write(text: &str) -> Result<(), String> {
    write_text(text, false).map(|_| ())
}

fn write_text(text: &str, private: bool) -> Result<i64, String> {
    let mut last_text = LAST_TEXT.lock().unwrap_or_else(|e| e.into_inner());
    if crate::bridge::native::ffi::mac_clipboard_write_text(text, private) {
        *last_text = Some(Reported::written(text.to_string(), Instant::now()));
        LAST_TEXT_PRIVATE.store(private && !text.is_empty(), Ordering::Relaxed);
        if private {
            crate::last_private::note(text);
        }
        let count = crate::bridge::native::ffi::mac_clipboard_change_count();
        LAST_COUNT.store(count, Ordering::Relaxed);
        Ok(count)
    } else {
        Err("mac_clipboard_write_text failed".into())
    }
}

pub fn write_rich(text: &str, _html: Option<&str>, _rtf: Option<&str>) -> Result<(), String> {
    write(text)
}

pub fn write_private(text: &str) -> Result<(), String> {
    write_text(text, true).map(|_| ())
}

pub fn write_image(mime: &str, bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Err("empty image data".into());
    }
    let png_bytes = if mime == "image/png" && bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        bytes.to_vec()
    } else {
        let bitmap = super::image::decode(bytes)?;
        super::image::encode_png(&bitmap)?
    };

    // Held until the count is noted, so the watcher doesn't take this for a copy.
    let mut last_text = LAST_TEXT.lock().unwrap_or_else(|e| e.into_inner());
    let count = put(None, &[(c"public.png", &png_bytes)]).ok_or("can't put the picture on the clipboard")?;
    // The count of this copy, not the one there is by now: what the user copied
    // meanwhile is still new to the watcher.
    LAST_COUNT.store(count, Ordering::Relaxed);
    // The text from before is gone: copied again, it's sent again.
    *last_text = None;
    LAST_TEXT_PRIVATE.store(false, Ordering::Relaxed);
    Ok(())
}

#[allow(dead_code)]
pub fn read_files() -> Option<Vec<PathBuf>> {
    None
}

#[allow(dead_code)]
pub fn write_files(_paths: &[PathBuf]) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_image_rejects_empty_data() {
        assert!(write_image("image/png", &[]).is_err());
    }

    #[test]
    fn write_image_rejects_corrupted_jpeg() {
        assert!(write_image("image/jpeg", &[0xff, 0xd8, 0x00, 0x00]).is_err());
    }

    #[test]
    fn a_jpeg_is_converted_for_the_clipboard() {
        #[rustfmt::skip]
        const TINY_JPEG: &[u8] = &[
            255, 216, 255, 224, 0, 16, 74, 70, 73, 70, 0, 1, 1, 0, 0, 1, 0, 1, 0, 0, 255, 219, 0, 67, 0, 8,
            6, 6, 7, 6, 5, 8, 7, 7, 7, 9, 9, 8, 10, 12, 20, 13, 12, 11, 11, 12, 25, 18, 19, 15, 20, 29, 26,
            31, 30, 29, 26, 28, 28, 32, 36, 46, 39, 32, 34, 44, 35, 28, 28, 40, 55, 41, 44, 48, 49, 52, 52,
            52, 31, 39, 57, 61, 56, 50, 60, 46, 51, 52, 50, 255, 219, 0, 67, 1, 9, 9, 9, 12, 11, 12, 24,
            13, 13, 24, 50, 33, 28, 33, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50,
            50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50, 50,
            50, 50, 50, 50, 50, 50, 50, 50, 50, 255, 192, 0, 17, 8, 0, 1, 0, 1, 3, 1, 34, 0, 2, 17, 1, 3,
            17, 1, 255, 196, 0, 31, 0, 0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6,
            7, 8, 9, 10, 11, 255, 196, 0, 181, 16, 0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125, 1, 2,
            3, 0, 4, 17, 5, 18, 33, 49, 65, 6, 19, 81, 97, 7, 34, 113, 20, 50, 129, 145, 161, 8, 35, 66,
            177, 193, 21, 82, 209, 240, 36, 51, 98, 114, 130, 9, 10, 22, 23, 24, 25, 26, 37, 38, 39, 40,
            41, 42, 52, 53, 54, 55, 56, 57, 58, 67, 68, 69, 70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89,
            90, 99, 100, 101, 102, 103, 104, 105, 106, 115, 116, 117, 118, 119, 120, 121, 122, 131, 132,
            133, 134, 135, 136, 137, 138, 146, 147, 148, 149, 150, 151, 152, 153, 154, 162, 163, 164, 165,
            166, 167, 168, 169, 170, 178, 179, 180, 181, 182, 183, 184, 185, 186, 194, 195, 196, 197, 198,
            199, 200, 201, 202, 210, 211, 212, 213, 214, 215, 216, 217, 218, 225, 226, 227, 228, 229, 230,
            231, 232, 233, 234, 241, 242, 243, 244, 245, 246, 247, 248, 249, 250, 255, 196, 0, 31, 1, 0,
            3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 255, 196, 0,
            181, 17, 0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119, 0, 1, 2, 3, 17, 4, 5, 33, 49, 6, 18,
            65, 81, 7, 97, 113, 19, 34, 50, 129, 8, 20, 66, 145, 161, 177, 193, 9, 35, 51, 82, 240, 21, 98,
            114, 209, 10, 22, 36, 52, 225, 37, 241, 23, 24, 25, 26, 38, 39, 40, 41, 42, 53, 54, 55, 56, 57,
            58, 67, 68, 69, 70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89, 90, 99, 100, 101, 102, 103,
            104, 105, 106, 115, 116, 117, 118, 119, 120, 121, 122, 130, 131, 132, 133, 134, 135, 136, 137,
            138, 146, 147, 148, 149, 150, 151, 152, 153, 154, 162, 163, 164, 165, 166, 167, 168, 169, 170,
            178, 179, 180, 181, 182, 183, 184, 185, 186, 194, 195, 196, 197, 198, 199, 200, 201, 202, 210,
            211, 212, 213, 214, 215, 216, 217, 218, 226, 227, 228, 229, 230, 231, 232, 233, 234, 242, 243,
            244, 245, 246, 247, 248, 249, 250, 255, 218, 0, 12, 3, 1, 0, 2, 17, 3, 17, 0, 63, 0, 226, 232,
            162, 138, 249, 147, 247, 19, 255, 217,
        ];
        // What write_image does before it hands over the PNG: the tests leave
        // this Mac's own clipboard alone.
        let bitmap = super::super::image::decode(TINY_JPEG).expect("a JPEG is read");
        let png = super::super::image::encode_png(&bitmap).expect("and written as a PNG");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    const PNG_TYPE: &CStr = c"public.png";
    const TIFF_TYPE: &CStr = c"public.tiff";
    const TEXT_TYPE: &CStr = c"public.utf8-plain-text";

    /// A pasteboard only one test uses, emptied afterwards. The one everyone
    /// copies to is left alone.
    struct Board(std::ffi::CString);

    impl Board {
        fn new(test: &str) -> Self {
            let name = format!("org.nectarlink.test.{}.{test}", std::process::id());
            Self(std::ffi::CString::new(name).unwrap())
        }

        fn copy(&self, parts: &[(&CStr, &[u8])]) -> i64 {
            put(Some(&self.0), parts).expect("copied")
        }

        fn read(&self) -> Clip {
            read_picture(Some(&self.0), Limits::WATCHED)
        }
    }

    impl Drop for Board {
        fn drop(&mut self) {
            let _ = put(Some(&self.0), &[]);
        }
    }

    /// Two pixels, red and blue.
    fn png() -> Vec<u8> {
        let bitmap =
            super::super::image::Bitmap { width: 2, height: 1, bgra: vec![0, 0, 255, 255, 255, 0, 0, 255] };
        super::super::image::encode_png(&bitmap).unwrap()
    }

    /// The same as an uncompressed TIFF.
    fn tiff() -> Vec<u8> {
        const SHORT: u16 = 3;
        const LONG: u16 = 4;
        const BITS_AT: u32 = 8 + 2 + 9 * 12 + 4;
        let entries: [(u16, u16, u32, u32); 9] = [
            (256, SHORT, 1, 2),          // width
            (257, SHORT, 1, 1),          // height
            (258, SHORT, 3, BITS_AT),    // bits per colour
            (259, SHORT, 1, 1),          // not compressed
            (262, SHORT, 1, 2),          // RGB
            (273, LONG, 1, BITS_AT + 6), // where the pixels are
            (277, SHORT, 1, 3),          // colours per pixel
            (278, SHORT, 1, 1),          // rows per strip
            (279, LONG, 1, 6),           // bytes of pixels
        ];
        let mut file = b"II*\0\x08\0\0\0\x09\0".to_vec();
        for (tag, kind, count, value) in entries {
            file.extend(tag.to_le_bytes());
            file.extend(kind.to_le_bytes());
            file.extend(count.to_le_bytes());
            file.extend(value.to_le_bytes());
        }
        file.extend([0; 4]);
        file.extend([8, 0, 8, 0, 8, 0]);
        file.extend([255, 0, 0, 0, 0, 255]);
        file
    }

    #[test]
    fn a_copied_png_is_read_as_it_is() {
        let board = Board::new("png");
        board.copy(&[(TIFF_TYPE, &tiff()), (PNG_TYPE, &png())]);
        assert_eq!(board.read(), Clip::Image(Image::Png(png())));
    }

    #[test]
    fn a_picture_copied_only_as_a_tiff_becomes_a_png() {
        let board = Board::new("tiff");
        board.copy(&[(TIFF_TYPE, &tiff())]);
        let Clip::Image(image) = board.read() else { panic!("no picture") };
        assert_eq!(image, Image::Bitmap(tiff()));
        let png = image.to_png().expect("converted");
        assert!(png.starts_with(PNG));
        let shown = super::super::image::decode(&png).expect("a picture");
        assert_eq!((shown.width, shown.height), (2, 1));
        assert_eq!(shown.bgra, [0, 0, 255, 255, 255, 0, 0, 255]);
    }

    #[test]
    fn text_wins_over_a_picture() {
        let board = Board::new("text");
        board.copy(&[(TEXT_TYPE, b"a table"), (PNG_TYPE, &png())]);
        assert_eq!(board.read(), Clip::Empty);
    }

    #[test]
    fn a_copied_files_icon_is_no_picture() {
        let board = Board::new("file");
        board.copy(&[(c"public.file-url", b"file:///tmp/report.pdf"), (TIFF_TYPE, &tiff())]);
        assert_eq!(board.read(), Clip::Empty);
    }

    #[test]
    fn a_private_picture_stays_private() {
        let board = Board::new("private");
        for mark in [
            c"org.nspasteboard.ConcealedType",
            c"org.nspasteboard.TransientType",
            c"org.nspasteboard.AutoGeneratedType",
        ] {
            board.copy(&[(PNG_TYPE, &png()), (mark, b"1")]);
            assert_eq!(board.read(), Clip::Private, "{mark:?}");
        }
    }

    #[test]
    fn a_picture_too_big_to_read_isnt_given() {
        let board = Board::new("big");
        board.copy(&[(PNG_TYPE, &png())]);
        let read = |png, tiff| read_picture(Some(&board.0), Limits { png, tiff });
        let size = png().len() as u64;
        assert_eq!(read(size, 0), Clip::Image(Image::Png(png())));
        assert_eq!(read(size - 1, u64::MAX), Clip::Empty);
        board.copy(&[(TIFF_TYPE, &tiff())]);
        let size = tiff().len() as u64;
        assert_eq!(read(0, size), Clip::Image(Image::Bitmap(tiff())));
        assert_eq!(read(u64::MAX, size - 1), Clip::Empty);

        // A small file that says it's 60000 x 60000.
        let mut huge = png();
        huge[16..20].copy_from_slice(&60_000u32.to_be_bytes());
        huge[20..24].copy_from_slice(&60_000u32.to_be_bytes());
        board.copy(&[(PNG_TYPE, &huge)]);
        assert_eq!(board.read(), Clip::Empty);

        assert!(convert_to_png(&tiff(), 2).is_ok());
        assert!(convert_to_png(&tiff(), 1).is_err());
        assert!(convert_to_png(b"not a picture", MAX_PIXELS).is_err());
    }

    /// One the watcher leaves alone still comes when the user asks for it, so the
    /// app can say it's too large to send, or make it smaller.
    #[test]
    fn a_larger_picture_is_read_when_the_user_asks() {
        let board = Board::new("asked");
        let mut large = png();
        large.resize(CLIP_MAX_IMAGE_BYTES as usize + 1, 0);
        board.copy(&[(PNG_TYPE, &large)]);
        assert!(board.read() == Clip::Empty);
        assert!(read_picture(Some(&board.0), Limits::ASKED) == Clip::Image(Image::Png(large)));

        let mut large = tiff();
        large.resize(2 * CLIP_MAX_IMAGE_BYTES as usize + 1, 0);
        board.copy(&[(TIFF_TYPE, &large)]);
        assert!(board.read() == Clip::Empty);
        assert!(read_picture(Some(&board.0), Limits::ASKED) == Clip::Image(Image::Bitmap(large)));
    }

    #[test]
    fn copied_files_are_read_unless_private() {
        let board = Board::new("files");
        let url: (&CStr, &[u8]) = (c"public.file-url", b"file:///tmp/a%20b.pdf");
        board.copy(&[url]);
        assert_eq!(copied_files(Some(&board.0)), [PathBuf::from("/tmp/a b.pdf")]);
        board.copy(&[url, (c"org.nspasteboard.ConcealedType", b"")]);
        assert!(copied_files(Some(&board.0)).is_empty());
        board.copy(&[(c"public.url", b"https://nectarlink.org")]);
        assert!(copied_files(Some(&board.0)).is_empty(), "a web address is no file");
    }

    #[test]
    fn each_copy_has_a_count_of_its_own() {
        let board = Board::new("count");
        let first = board.copy(&[(PNG_TYPE, &png())]);
        let second = board.copy(&[(PNG_TYPE, &png())]);
        assert!(second > first);
    }
}
