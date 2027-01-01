// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The Linux clipboard (`wl-copy`/`wl-paste` on Wayland, `xclip`/`xsel` on X11,
//! with an in-memory fallback for headless test environments): watching for
//! copied text and images, reading them, and writing what a phone sent
//! (docs/protocol/clipboard.md).
//!
//! Content that password managers mark as private (`x-kde-passwordManagerHint`
//! set to `"secret"`, or `x-gnome-privacy-hint`) is never read for sending.
//! Writes from NectarLink record their [`Fingerprint`] in [`LAST_REPORTED`]
//! before updating the system clipboard so the watcher thread never echoes
//! phone clipboard writes back to the phone.

#![allow(unsafe_code)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use super::image::{self, Bitmap};
use crate::same_copy::{Reported, put_back};

/// Content fingerprint used to deduplicate clipboard updates and suppress
/// echoing NectarLink's own writes back to connected phones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fingerprint {
    Text(u64),
    Image(u64),
}

type OnCopy = Box<dyn Fn(Clip, bool) + Send + Sync>;
type WrittenRich = (String, Option<String>, Option<String>);

static ON_COPY: OnceLock<OnCopy> = OnceLock::new();

/// Whether anything takes what's copied now.
static WANTED: OnceLock<fn() -> bool> = OnceLock::new();

/// The most recently reported or locally-written clipboard item, so the watcher
/// thread never echoes our own writes back to the phone. `None` once something was
/// copied that nothing took: copied again, that's a new copy.
static LAST_REPORTED: Mutex<Option<Reported<Fingerprint>>> = Mutex::new(None);

/// What was copied last while nothing took it: what's there before a write, for
/// [`MAYBE_STALE`].
static NOT_TAKEN: Mutex<Option<Fingerprint>> = Mutex::new(None);

/// When the clipboard was last seen empty, and nothing was seen on it since.
static EMPTIED: Mutex<Option<Instant>> = Mutex::new(None);

/// What the PC's clipboard held before a write that may not have reached it. Without
/// focus on GNOME's Wayland, and with no XWayland to write through, Qt reports success for a write that goes nowhere, so the
/// old text is still there, and seeing it again isn't the user copying it.
static MAYBE_STALE: Mutex<Option<Fingerprint>> = Mutex::new(None);

/// Why the clipboard is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cue {
    /// The desktop says that something was put on it.
    Copied,
    /// It may be what was there all along: on Wayland, Qt also says it changed when one of
    /// our windows gets the focus, and a watcher that starts tells what's there first.
    Look,
}

/// What to do with what's on the clipboard now.
#[derive(Debug, PartialEq, Eq)]
enum Seen {
    /// What we last reported or wrote: our write reached the clipboard.
    Same,
    /// What was there before a write that went nowhere.
    Stale,
    New(Reported<Fingerprint>),
}

/// Only a [`Cue::Copied`] can be the same content copied again.
fn classify(
    print: Fingerprint,
    cue: Cue,
    last: Option<&Reported<Fingerprint>>,
    stale: Option<&Fingerprint>,
    now: Instant,
) -> Seen {
    let same = last.is_some_and(|last| last.what == print);
    if same && cue == Cue::Look {
        return Seen::Same;
    }
    if !same && stale == Some(&print) {
        return Seen::Stale;
    }
    let text = matches!(print, Fingerprint::Text(_));
    Reported::copied(print, text, last, now).map_or(Seen::Same, Seen::New)
}

/// Most recent rich-text payload (`(plain_text, html, rtf)`) written by
/// NectarLink so rich formats survive round-trips through plain-text bridges.
static LAST_WRITTEN_RICH: Mutex<Option<WrittenRich>> = Mutex::new(None);

/// In-memory clipboard fallback for headless environments without a live
/// Wayland/X11 clipboard server.
static LAST_CLIP: Mutex<Clip> = Mutex::new(Clip::Empty);

/// Plain text of the most recent `write_private` call so an explicit
/// `read_for_paste` (Ctrl+V in a mirror window) can read it even when
/// `read()` treats it as `Clip::Private`.
static LAST_PRIVATE_TEXT: Mutex<Option<String>> = Mutex::new(None);

/// In-memory file-list fallback for headless environments.
static LAST_FILES: Mutex<Option<Vec<PathBuf>>> = Mutex::new(None);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Image {
    Png(Vec<u8>),
}

impl Image {
    pub fn to_png(&self) -> Result<Vec<u8>, String> {
        match self {
            Image::Png(bytes) => Ok(bytes.clone()),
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

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

pub(crate) fn fingerprint(clip: &Clip) -> Option<Fingerprint> {
    match clip {
        Clip::Text { text, .. } => {
            let normalized = text.replace("\r\n", "\n");
            let stripped = normalized.trim_end_matches('\n');
            if stripped.trim().is_empty() { None } else { Some(Fingerprint::Text(fnv(stripped.as_bytes()))) }
        }
        Clip::Image(Image::Png(bytes)) => {
            if let Ok(bitmap) = image::decode(bytes) {
                Some(Fingerprint::Image(fnv(&bitmap.bgra)))
            } else if !bytes.is_empty() {
                Some(Fingerprint::Image(fnv(bytes)))
            } else {
                None
            }
        }
        Clip::Private | Clip::Excluded | Clip::Empty => None,
    }
}

fn has_display_server() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some()
}

fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

fn has_gnome_privacy_hint(targets: &str) -> bool {
    targets.lines().any(|line| {
        let t = line.trim();
        t.eq_ignore_ascii_case("x-gnome-privacy-hint")
            || t.eq_ignore_ascii_case("ExcludeClipboardContentFromMonitorProcessing")
            || t.eq_ignore_ascii_case("Clipboard Viewer Ignore")
    })
}

fn has_kde_password_hint(targets: &str) -> bool {
    targets.lines().any(|line| line.trim().eq_ignore_ascii_case("x-kde-passwordManagerHint"))
}

fn has_mime_target(targets: &str, wanted: &str) -> bool {
    targets.lines().any(|line| {
        let t = line.trim();
        t.eq_ignore_ascii_case(wanted)
            || t.split(';').next().is_some_and(|base| base.trim().eq_ignore_ascii_case(wanted))
    })
}

pub(crate) fn is_kde_secret_value(bytes: &[u8]) -> bool {
    let trimmed = match bytes.iter().position(|&b| b == 0) {
        Some(end) => &bytes[..end],
        None => bytes,
    };
    std::str::from_utf8(trimmed).ok().is_some_and(|s| s.trim().eq_ignore_ascii_case("secret"))
}

/// Records the fingerprint of whatever is currently on the clipboard so that
/// pre-existing clipboard contents at app startup are never sent to the phone.
pub(crate) fn seed_initial_clipboard() {
    let initial = fingerprint(&read()).map(|print| Reported::written(print, Instant::now()));
    *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) = initial;
}

/// Sets what tells whether a copy will be sent.
pub fn set_wanted(wanted: fn() -> bool) {
    let _ = WANTED.set(wanted);
}

/// Hands what's on the clipboard to the app if it's a new copy.
fn look(cue: Cue) {
    if let Some(on_copy) = ON_COPY.get() {
        let wanted = WANTED.get().is_none_or(|wanted| wanted());
        report_if_changed(read(), cue, wanted, Instant::now(), |clip| on_copy(clip, false));
    }
}

/// Starts watching the Linux clipboard on a background thread (`"clipboard"`).
/// Newly copied text or images that are not marked private and were not
/// written by NectarLink are passed to `on_copy`.
pub fn start<F>(on_copy: F)
where
    F: Fn(Clip, bool) + Send + Sync + 'static,
{
    if ON_COPY.set(Box::new(on_copy)).is_err() {
        return;
    }
    if !has_display_server() {
        return;
    }
    seed_initial_clipboard();
    let spawned = std::thread::Builder::new().name("clipboard".into()).spawn(watcher_loop);
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "can't start Linux clipboard watcher");
    }
    if is_wayland() && super::data_control::start(on_data_control_change) {
        // What was already on the clipboard stays where it is. Qt couldn't see it.
        seed_initial_clipboard();
        return;
    }
    if is_gnome_wayland() {
        // Not here: GNOME may have to start XWayland first.
        let follow = || super::x11_clipboard::follow(seed_initial_clipboard, on_data_control_change);
        if let Err(e) = std::thread::Builder::new().name("clipboard-x11".into()).spawn(follow) {
            tracing::warn!(error = %e, "can't start the X11 clipboard watcher");
        }
        return;
    }
    if wayland_helpers() {
        let spawned = std::thread::Builder::new().name("clipboard-wayland".into()).spawn(wayland_watch_loop);
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "can't start the Wayland clipboard watcher");
        }
    }
}

/// `read` waits on other apps, so not on the connection's own thread: our own
/// clip would then wait on the thread that has to send it.
///
/// One thread reads for all changes. A change during a read asks for one more
/// read after it, however many there were.
fn on_data_control_change() {
    static READER: OnceLock<Option<mpsc::SyncSender<()>>> = OnceLock::new();
    let reader = READER.get_or_init(|| {
        let (changed, changes) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("clipboard-changed".into())
            .spawn(move || {
                while changes.recv().is_ok() {
                    if !kept_by_klipper() {
                        look(Cue::Copied);
                    }
                }
            })
            .ok()
            .map(|_| changed)
    });
    if let Some(reader) = reader {
        let _ = reader.try_send(());
    }
}

/// Follows the clipboard while another app has focus, on compositors with only
/// the older data-control protocol, which wl-clipboard knows.
fn wayland_watch_loop() {
    use std::os::unix::process::CommandExt;

    loop {
        let started = Instant::now();
        let mut command = Command::new("wl-paste");
        command.args(["--watch", "echo"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        // SAFETY: only async-signal-safe `prctl` runs between fork and exec. The
        // signal follows this thread, which lives as long as the app.
        unsafe {
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let Ok(mut child) = command.spawn() else {
            NO_DATA_CONTROL.store(true, Ordering::Release);
            return;
        };
        if let Some(stdout) = child.stdout.take() {
            // The first line is for what was there already.
            let mut cue = Cue::Look;
            for _ in BufReader::new(stdout).lines().map_while(Result::ok) {
                if cue == Cue::Look || !kept_by_klipper() {
                    look(cue);
                }
                cue = Cue::Copied;
            }
        }
        let _ = child.wait();
        if started.elapsed() < Duration::from_secs(2) {
            tracing::info!("the compositor has no data-control; the clipboard follows only with focus");
            NO_DATA_CONTROL.store(true, Ordering::Release);
            return;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn watcher_loop() {
    let mut seeded_from_qt = false;
    let mut last_seq = crate::bridge::native::ffi::linux_clipboard_sequence();
    loop {
        // Every change is announced. Only the first read, which waits for Qt,
        // is worth another look before one.
        let wait = if seeded_from_qt { 10 * 60 * 1000 } else { 2000 };
        let next_seq = crate::bridge::native::ffi::linux_clipboard_wait_change(last_seq, wait);
        if !seeded_from_qt {
            let mut is_priv = false;
            let mut has_files = false;
            let mut text = String::new();
            let mut html = String::new();
            let mut rtf = String::new();
            let mut png = crate::bridge::native::ffi::empty_image_bytes();
            if crate::bridge::native::ffi::linux_clipboard_read(
                true,
                &mut is_priv,
                &mut has_files,
                &mut text,
                &mut html,
                &mut rtf,
                png.pin_mut(),
            ) {
                seeded_from_qt = true;
                seed_initial_clipboard();
            }
        }
        if next_seq == last_seq {
            continue;
        }
        last_seq = next_seq;
        if super::data_control::active() || wayland_helpers() {
            // Another watcher tells of every copy, and Qt only of what's there with focus.
            continue;
        }
        look(if is_wayland() { Cue::Look } else { Cue::Copied });
    }
}

/// Evaluates `clip` against [`LAST_REPORTED`] and [`LAST_WRITTEN_RICH`],
/// invoking `callback` only when `clip` represents new non-private content and
/// it's `wanted`. Only then it's noted as reported.
pub(crate) fn report_if_changed<F>(mut clip: Clip, cue: Cue, wanted: bool, now: Instant, callback: F) -> bool
where
    F: FnOnce(Clip),
{
    let emptied = {
        let mut emptied = EMPTIED.lock().unwrap_or_else(|e| e.into_inner());
        let next = if clip == Clip::Empty { emptied.or(Some(now)) } else { None };
        std::mem::replace(&mut *emptied, next)
    };
    if matches!(clip, Clip::Private | Clip::Excluded | Clip::Empty)
        || matches!(&clip, Clip::Text { text, .. } if crate::last_private::is(text))
    {
        return false;
    }
    // A clipboard manager kept the last copy when its app closed: nobody copied it again.
    let cue = if put_back(emptied, now) { Cue::Look } else { cue };
    if let Clip::Text { ref text, ref mut html, ref mut rtf } = clip
        && html.is_none()
        && rtf.is_none()
        && let Some((prev_text, saved_html, saved_rtf)) =
            LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()).clone()
        && prev_text == *text
    {
        *html = saved_html;
        *rtf = saved_rtf;
    }
    let Some(fp) = fingerprint(&clip) else {
        return false;
    };
    {
        let mut last = LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner());
        let mut stale = MAYBE_STALE.lock().unwrap_or_else(|e| e.into_inner());
        match classify(fp, cue, last.as_ref(), stale.as_ref(), now) {
            Seen::Stale => return false,
            Seen::Same => {
                *stale = None;
                return false;
            }
            Seen::New(copy) => {
                *stale = None;
                *last = wanted.then_some(copy);
                *NOT_TAKEN.lock().unwrap_or_else(|e| e.into_inner()) = (!wanted).then_some(fp);
            }
        }
    }
    if !wanted {
        return false;
    }
    callback(clip);
    true
}

fn is_gnome_wayland() -> bool {
    is_wayland()
        && std::env::var("XDG_CURRENT_DESKTOP").ok().is_some_and(|d| d.to_ascii_lowercase().contains("gnome"))
}

mod files;
mod reader;
mod writer;

use super::data_control;
pub use files::*;
use reader::*;
pub use writer::*;

/// Empties the clipboard if `text` is still what's on it.
pub fn clear_private(text: &str) {
    if read_private_text().is_some_and(|now| now == text)
        && let Err(reason) = write_private("")
    {
        tracing::warn!(reason, "can't clear a password from the clipboard");
    }
}

/// Puts a one-time code on the clipboard as [`write_private`] does, and gives
/// a mark of this copy for [`clear_secret`]: only where the clipboard tells
/// when another app copies over it (Wayland's data-control), and `None`
/// elsewhere, since text alone can't tell our copy from the user's copy of the
/// same code.
pub fn write_secret(text: &str) -> Result<Option<u64>, String> {
    write_text_marked(text, None, None, true)
}

/// Snapshots plain/rich text currently on the clipboard before a Shelf paste so
/// it can be restored afterwards (#1414). Skips private content and images.
pub fn snapshot_for_restore() -> Option<crate::paste::RestorableClip> {
    match read() {
        Clip::Text { text, html, rtf } => Some(crate::paste::RestorableClip { text, html, rtf }),
        _ => None,
    }
}

/// Current clipboard sequence number on Linux, for checking whether anything
/// changed the clipboard after a Shelf paste.
pub fn sequence_number() -> Option<u64> {
    Some(crate::bridge::native::ffi::linux_clipboard_sequence())
}

/// Restores `previous` onto the clipboard only if its sequence number is still
/// `mark` (nothing else copied since our Shelf paste).
pub fn restore_if_unchanged(previous: &crate::paste::RestorableClip, mark: u64) -> bool {
    if crate::bridge::native::ffi::linux_clipboard_sequence() != mark {
        return false;
    }
    write_rich(&previous.text, previous.html.as_deref(), previous.rtf.as_deref()).is_ok()
}

/// Empties the clipboard if it's still our copy of `text` that `mark`
/// ([`write_secret`]) stands for: nothing was copied since, by anyone, not
/// even the same text again.
pub fn clear_secret(text: &str, mark: u64) {
    let ours = LAST_PRIVATE_TEXT.lock().unwrap_or_else(|e| e.into_inner()).as_deref() == Some(text);
    if ours && super::data_control::clear_if_owned(mark) {
        *LAST_PRIVATE_TEXT.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *LAST_CLIP.lock().unwrap_or_else(|e| e.into_inner()) = Clip::Empty;
    }
}

/// The text a password manager marked private, for sending it when the user
/// allows that.
pub fn read_private_text() -> Option<String> {
    match read_from_os(false) {
        Some(Clip::Text { text, .. }) => Some(text),
        _ => None,
    }
}

/// The copied text, for a glance at it (the Shelf).
pub fn peek_text() -> Option<String> {
    match read() {
        Clip::Text { text, .. } if !text.trim().is_empty() => Some(text),
        _ => None,
    }
}

/// Reads the current clipboard contents.
pub fn read() -> Clip {
    if let Some(os_clip) = read_from_os(true) {
        // The password or code written here last, without its mark.
        if matches!(&os_clip, Clip::Text { text, .. } if crate::last_private::is(text)) {
            return Clip::Private;
        }
        return os_clip;
    }

    let fallback = LAST_CLIP.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match fallback {
        Clip::Text { text, html, rtf } => enrich_with_last_written_rich(text, html, rtf),
        other => other,
    }
}

/// Like [`read`], also reporting whether the clip should skip clipboard
/// history (always `false` on Linux, where clipboard owners aren't exposed).
pub fn read_for_sync() -> (Clip, bool) {
    (read(), false)
}

/// Like [`read`], but for an explicit paste (Ctrl+V in a mirror window),
/// where the user asked to send whatever is on the clipboard right now,
/// including items marked excluded from automatic clipboard monitoring.
pub fn read_for_paste() -> Clip {
    if let Some(os_clip) = read_from_os(false) {
        return os_clip;
    }
    let fallback = read();
    if matches!(fallback, Clip::Private)
        && let Some(text) = LAST_PRIVATE_TEXT.lock().unwrap_or_else(|e| e.into_inner()).clone()
    {
        return Clip::Text { text, html: None, rtf: None };
    }
    fallback
}

pub fn read_image_png() -> Option<Vec<u8>> {
    match read() {
        Clip::Image(img) => img.to_png().ok(),
        _ => None,
    }
}

pub fn write(text: &str) -> Result<(), String> {
    write_text(text, None, None, false)
}

pub fn write_rich(text: &str, html: Option<&str>, rtf: Option<&str>) -> Result<(), String> {
    write_text(text, html, rtf, false)
}

pub fn write_private(text: &str) -> Result<(), String> {
    write_text(text, None, None, true)
}

fn write_text(text: &str, html: Option<&str>, rtf: Option<&str>, private: bool) -> Result<(), String> {
    write_text_marked(text, html, rtf, private).map(drop)
}

/// [`write_text`], giving a mark of the copy where the clipboard tells when
/// another app copies over it ([`super::data_control::write_owned`]).
fn write_text_marked(
    text: &str,
    html: Option<&str>,
    rtf: Option<&str>,
    private: bool,
) -> Result<Option<u64>, String> {
    write_text_with(text, html, rtf, private, write_to_desktop)
}

#[cfg(test)]
mod tests;
