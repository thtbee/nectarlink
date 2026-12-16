// SPDX-License-Identifier: GPL-3.0-or-later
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
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::image::{self, Bitmap};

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

/// Fingerprint of the most recently reported or locally-written clipboard
/// item so the watcher thread never echoes our own writes back to the phone.
static LAST_REPORTED: Mutex<Option<Fingerprint>> = Mutex::new(None);

/// What the PC's clipboard held before a write that may not have reached it. Without
/// focus on GNOME's Wayland, Qt reports success for a write that goes nowhere, so the
/// old text is still there, and seeing it again isn't the user copying it.
static MAYBE_STALE: Mutex<Option<Fingerprint>> = Mutex::new(None);

/// What to do with what's on the clipboard now.
#[derive(Debug, PartialEq, Eq)]
enum Seen {
    /// What we last reported or wrote: our write reached the clipboard.
    Same,
    /// What was there before a write that went nowhere.
    Stale,
    New,
}

fn classify(now: &Fingerprint, last: Option<&Fingerprint>, stale: Option<&Fingerprint>) -> Seen {
    if last == Some(now) {
        Seen::Same
    } else if stale == Some(now) {
        Seen::Stale
    } else {
        Seen::New
    }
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
    let initial = fingerprint(&read());
    *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) = initial;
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
    if wayland_helpers() {
        let spawned = std::thread::Builder::new().name("clipboard-wayland".into()).spawn(wayland_watch_loop);
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "can't start the Wayland clipboard watcher");
        }
    }
}

/// `read` waits on other apps, so not on the connection's own thread: our own
/// clip would then wait on the thread that has to send it.
fn on_data_control_change() {
    let _ = std::thread::Builder::new().name("clipboard-changed".into()).spawn(|| {
        if let Some(on_copy) = ON_COPY.get() {
            let _ = report_if_changed(read(), |clip| on_copy(clip, false));
        }
    });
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
            for _ in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(on_copy) = ON_COPY.get() {
                    let _ = report_if_changed(read(), |clip| on_copy(clip, false));
                }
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
        let next_seq = crate::bridge::native::ffi::linux_clipboard_wait_change(last_seq, 2000);
        if !seeded_from_qt {
            let mut is_priv = false;
            let mut has_files = false;
            let mut text = String::new();
            let mut html = String::new();
            let mut rtf = String::new();
            let mut png = Vec::new();
            if crate::bridge::native::ffi::linux_clipboard_read(
                true,
                &mut is_priv,
                &mut has_files,
                &mut text,
                &mut html,
                &mut rtf,
                &mut png,
            ) {
                seeded_from_qt = true;
                seed_initial_clipboard();
            }
        }
        if next_seq == last_seq {
            continue;
        }
        last_seq = next_seq;
        let clip = read();
        if let Some(on_copy) = ON_COPY.get() {
            let _ = report_if_changed(clip, |c| on_copy(c, false));
        }
    }
}

/// Evaluates `clip` against [`LAST_REPORTED`] and [`LAST_WRITTEN_RICH`],
/// invoking ` callback ` only when `clip` represents new non-private content.
pub(crate) fn report_if_changed<F>(mut clip: Clip, callback: F) -> bool
where
    F: FnOnce(Clip),
{
    if matches!(clip, Clip::Private | Clip::Excluded | Clip::Empty) {
        return false;
    }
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
        match classify(&fp, last.as_ref(), stale.as_ref()) {
            Seen::Stale => return false,
            Seen::Same => {
                *stale = None;
                return false;
            }
            Seen::New => {
                *stale = None;
                *last = Some(fp);
            }
        }
    }
    callback(clip);
    true
}

fn is_gnome_wayland() -> bool {
    is_wayland()
        && std::env::var("XDG_CURRENT_DESKTOP").ok().is_some_and(|d| d.to_ascii_lowercase().contains("gnome"))
}

static NO_DATA_CONTROL: AtomicBool = AtomicBool::new(false);

/// Maximum wall-clock wait for clipboard target listing or tool version checks.
const CLIPBOARD_TARGETS_TIMEOUT: Duration = Duration::from_secs(3);
/// Maximum wall-clock wait for clipboard MIME/text reads (large images included).
const CLIPBOARD_READ_TIMEOUT: Duration = Duration::from_secs(5);
/// Maximum wall-clock wait for clipboard write helpers (`wl-copy`, `xclip`, `xsel`).
const CLIPBOARD_WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// Upper bound on clipboard read output, matching `data_control::MAX_READ`.
const MAX_CLIPBOARD_READ: usize = 64 << 20;

/// Runs a clipboard read/probe CLI helper with `PR_SET_PDEATHSIG(SIGTERM)`, a
/// bounded stdout read, and a wall-clock timeout, killing and reaping the child
/// if it stalls or exceeds [`MAX_CLIPBOARD_READ`].
fn run_clipboard_cmd(program: &str, args: &[&str], timeout: Duration) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::os::unix::process::CommandExt;

    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    // SAFETY: `prctl(PR_SET_PDEATHSIG, SIGTERM)` is async-signal-safe.
    unsafe {
        cmd.pre_exec(|| {
            let _ = libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let too_large = Arc::new(AtomicBool::new(false));
    let reader_too_large = Arc::clone(&too_large);
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let limit = (MAX_CLIPBOARD_READ as u64).saturating_add(1);
        if (&mut stdout).take(limit).read_to_end(&mut buf).is_err() {
            return None;
        }
        if buf.len() > MAX_CLIPBOARD_READ {
            reader_too_large.store(true, Ordering::Release);
            return None;
        }
        Some(buf)
    });

    let deadline = Instant::now() + timeout;
    loop {
        if too_large.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let out = reader.join().ok().flatten()?;
                return status.success().then_some(out);
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Whether wl-clipboard handles the clipboard. On Wayland only the focused
/// window can use it through Qt, which still reports success for a write from
/// the background that goes nowhere. wl-clipboard works from the background
/// where the compositor has the older data-control protocol; GNOME has none,
/// and `wl-paste` there maps a surface that steals focus.
fn wayland_helpers() -> bool {
    static INSTALLED: OnceLock<bool> = OnceLock::new();
    is_wayland()
        && !is_gnome_wayland()
        && !super::data_control::active()
        && !NO_DATA_CONTROL.load(Ordering::Acquire)
        && *INSTALLED.get_or_init(|| {
            ["wl-copy", "wl-paste"]
                .iter()
                .all(|tool| run_clipboard_cmd(tool, &["--version"], CLIPBOARD_TARGETS_TIMEOUT).is_some())
        })
}

fn query_os_targets() -> Option<(bool, String)> {
    if let Some(targets) = super::data_control::targets() {
        return Some((true, targets));
    }
    // Never spawn `wl-paste` on GNOME Wayland where Mutter lacks data-control
    // and `wl-paste` maps a transient surface that steals window focus.
    if is_wayland()
        && !is_gnome_wayland()
        && let Some(out) = run_clipboard_cmd("wl-paste", &["--list-types"], CLIPBOARD_TARGETS_TIMEOUT)
    {
        return Some((true, String::from_utf8_lossy(&out).into_owned()));
    }
    if std::env::var_os("DISPLAY").is_some()
        && let Some(out) = run_clipboard_cmd(
            "xclip",
            &["-selection", "clipboard", "-t", "TARGETS", "-o"],
            CLIPBOARD_TARGETS_TIMEOUT,
        )
    {
        return Some((false, String::from_utf8_lossy(&out).into_owned()));
    }
    None
}

fn read_os_mime(wayland: bool, mime: &str) -> Option<Vec<u8>> {
    if super::data_control::active() {
        let res = super::data_control::read(mime);
        if res.is_some() || super::data_control::active() {
            return res;
        }
    }
    if wayland {
        run_clipboard_cmd("wl-paste", &["--no-newline", "--type", mime], CLIPBOARD_READ_TIMEOUT)
    } else {
        run_clipboard_cmd("xclip", &["-selection", "clipboard", "-t", mime, "-o"], CLIPBOARD_READ_TIMEOUT)
    }
}

fn clean_valid_utf8_text(bytes: Vec<u8>) -> Option<String> {
    if bytes.is_empty()
        || bytes.starts_with(b"\xFF\xD8\xFF")
        || bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || bytes.starts_with(b"RIFF")
        || bytes.starts_with(b"BM")
    {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    let trimmed = text.trim_matches('\0');
    if trimmed.trim().is_empty() {
        return None;
    }
    Some(trimmed.to_owned())
}

fn read_os_plain_text(wayland: bool) -> Option<String> {
    if super::data_control::active() {
        let res = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"]
            .into_iter()
            .find_map(|mime| clean_valid_utf8_text(super::data_control::read(mime)?));
        if res.is_some() || super::data_control::active() {
            return res;
        }
    }
    if wayland {
        for mime in ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"] {
            if let Some(out) =
                run_clipboard_cmd("wl-paste", &["--no-newline", "--type", mime], CLIPBOARD_READ_TIMEOUT)
                && let Some(text) = clean_valid_utf8_text(out)
            {
                return Some(text);
            }
        }
    } else {
        for mime in ["UTF8_STRING", "text/plain;charset=utf-8", "text/plain", "STRING"] {
            if let Some(out) = run_clipboard_cmd(
                "xclip",
                &["-selection", "clipboard", "-t", mime, "-o"],
                CLIPBOARD_READ_TIMEOUT,
            ) && let Some(text) = clean_valid_utf8_text(out)
            {
                return Some(text);
            }
        }
        if let Some(out) = run_clipboard_cmd("xsel", &["--clipboard", "--output"], CLIPBOARD_READ_TIMEOUT)
            && let Some(text) = clean_valid_utf8_text(out)
        {
            return Some(text);
        }
    }
    None
}

fn enrich_with_last_written_rich(text: String, mut html: Option<String>, mut rtf: Option<String>) -> Clip {
    if html.is_none()
        && rtf.is_none()
        && let Some((prev_text, saved_html, saved_rtf)) =
            LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()).clone()
        && prev_text == text
    {
        html = saved_html;
        rtf = saved_rtf;
    }
    Clip::Text { text, html, rtf }
}

pub(crate) fn has_copied_files_mime(targets: &str) -> bool {
    has_mime_target(targets, "text/uri-list")
        || has_mime_target(targets, "x-special/gnome-copied-files")
        || has_mime_target(targets, "x-special/mate-copied-files")
        || has_mime_target(targets, "application/x-kde-cutselection")
}

pub(crate) fn is_copied_file_uri_text(text: &str) -> bool {
    let mut found_file_uri = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || matches!(trimmed, "copy" | "cut") {
            continue;
        }
        if from_file_uri(trimmed).is_some() {
            found_file_uri = true;
        } else {
            return false;
        }
    }
    found_file_uri
}

fn read_plain_text_fallback(
    check_privacy: bool,
    gnome_wayland: bool,
    read_plain: impl FnOnce() -> Option<String>,
) -> Option<Clip> {
    if check_privacy || gnome_wayland {
        return None;
    }
    let text = read_plain()?;
    if is_copied_file_uri_text(&text) {
        return Some(Clip::Empty);
    }
    Some(enrich_with_last_written_rich(text, None, None))
}

fn read_from_os(check_privacy: bool) -> Option<Clip> {
    if cfg!(test) || !has_display_server() {
        return None;
    }

    // Primary path: read directly from Qt's in-process `QClipboard`/`QMimeData`
    // without spawning external helper processes.
    let mut is_private = false;
    let mut has_files = false;
    let mut qt_text = String::new();
    let mut qt_html = String::new();
    let mut qt_rtf = String::new();
    let mut qt_png = Vec::new();
    if !super::data_control::active()
        && !wayland_helpers()
        && crate::bridge::native::ffi::linux_clipboard_read(
            check_privacy,
            &mut is_private,
            &mut has_files,
            &mut qt_text,
            &mut qt_html,
            &mut qt_rtf,
            &mut qt_png,
        )
    {
        if is_private {
            return Some(Clip::Private);
        }
        if !qt_png.is_empty() {
            return Some(Clip::Image(Image::Png(qt_png)));
        }
        if has_files {
            return Some(Clip::Empty);
        }
        if let Some(text) = clean_valid_utf8_text(qt_text.into_bytes()) {
            if is_copied_file_uri_text(&text) {
                return Some(Clip::Empty);
            }
            let html = {
                let trimmed = qt_html.trim_matches('\0').trim();
                if trimmed.is_empty() {
                    None
                } else {
                    decode_cf_html(trimmed.as_bytes()).or_else(|| Some(trimmed.to_owned()))
                }
            };
            let rtf = decode_cf_rtf(qt_rtf.as_bytes());
            return Some(enrich_with_last_written_rich(text, html, rtf));
        }
        return Some(Clip::Empty);
    }

    if let Some((wayland, targets)) = query_os_targets() {
        if check_privacy {
            if has_gnome_privacy_hint(&targets) {
                return Some(Clip::Private);
            }
            if has_kde_password_hint(&targets) {
                match read_os_mime(wayland, "x-kde-passwordManagerHint") {
                    Some(val) if is_kde_secret_value(&val) => return Some(Clip::Private),
                    None => return Some(Clip::Private),
                    _ => {}
                }
            }
        }

        if has_mime_target(&targets, "image/png")
            && let Some(bytes) = read_os_mime(wayland, "image/png")
            && !bytes.is_empty()
        {
            return Some(Clip::Image(Image::Png(bytes)));
        }
        for img_mime in
            ["image/jpeg", "image/jpg", "image/webp", "image/bmp", "image/x-bmp", "image/x-MS-bmp"]
        {
            if has_mime_target(&targets, img_mime)
                && let Some(bytes) = read_os_mime(wayland, img_mime)
                && let Ok(bitmap) = image::decode(&bytes)
                && let Ok(png) = image::encode_png(&bitmap)
            {
                return Some(Clip::Image(Image::Png(png)));
            }
        }

        if has_copied_files_mime(&targets) {
            return Some(Clip::Empty);
        }

        if let Some(text) = read_os_plain_text(wayland) {
            if is_copied_file_uri_text(&text) {
                return Some(Clip::Empty);
            }
            let html = if has_mime_target(&targets, "text/html") {
                read_os_mime(wayland, "text/html").and_then(|b| {
                    decode_cf_html(&b).or_else(|| {
                        let s = String::from_utf8(b).ok()?;
                        let trimmed = s.trim_matches('\0').trim();
                        (!trimmed.is_empty()).then(|| trimmed.to_owned())
                    })
                })
            } else {
                None
            };
            let rtf = if has_mime_target(&targets, "text/rtf") {
                read_os_mime(wayland, "text/rtf").and_then(|b| decode_cf_rtf(&b))
            } else if has_mime_target(&targets, "application/rtf") {
                read_os_mime(wayland, "application/rtf").and_then(|b| decode_cf_rtf(&b))
            } else {
                None
            };
            return Some(enrich_with_last_written_rich(text, html, rtf));
        }
        return Some(Clip::Empty);
    }

    // When privacy checks are enabled and MIME targets could not be queried,
    // fail closed rather than falling back to a plain-text read without
    // inspecting password-manager hints.
    read_plain_text_fallback(check_privacy, is_gnome_wayland(), || read_os_plain_text(is_wayland()))
}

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
        // If we wrote a private clip whose fingerprint matches what's still on
        // the OS clipboard, keep treating it as `Clip::Private`.
        if let Some(fp) = fingerprint(&os_clip)
            && *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) == Some(fp)
            && matches!(*LAST_CLIP.lock().unwrap_or_else(|e| e.into_inner()), Clip::Private)
        {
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

fn write_text_with(
    text: &str,
    html: Option<&str>,
    rtf: Option<&str>,
    private: bool,
    write: impl FnOnce(&str, Option<&str>, Option<&str>, bool) -> Result<Option<u64>, String>,
) -> Result<Option<u64>, String> {
    let mut html_owned = html.filter(|s| !s.trim().is_empty()).map(str::to_owned);
    let mut rtf_owned = rtf.filter(|s| !s.trim().is_empty()).map(str::to_owned);

    if !private
        && html_owned.is_none()
        && rtf_owned.is_none()
        && let Some((prev_text, prev_h, prev_r)) =
            LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        && prev_text == text
    {
        html_owned = prev_h.clone();
        rtf_owned = prev_r.clone();
    }

    let text_clip = Clip::Text { text: text.to_owned(), html: html_owned.clone(), rtf: rtf_owned.clone() };

    // The watcher ignores marked copies. For ordinary text it needs the
    // fingerprint before the desktop announces our own write.
    if private {
        let mark = write(text, None, None, true)?;
        *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) = fingerprint(&text_clip);
        *LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *LAST_PRIVATE_TEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(text.to_owned());
        *LAST_CLIP.lock().unwrap_or_else(|e| e.into_inner()) = Clip::Private;
        if !cfg!(test) {
            crate::mirror::note_remote_clipboard(text);
        }
        return Ok(mark);
    }
    let previous = std::mem::replace(
        &mut *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()),
        fingerprint(&text_clip),
    );
    // Everywhere else a write lands, so copying the old text again is a real copy.
    if !cfg!(test) && is_gnome_wayland() && !super::data_control::active() {
        *MAYBE_STALE.lock().unwrap_or_else(|e| e.into_inner()) = previous;
    }

    {
        *LAST_PRIVATE_TEXT.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()) =
            if html_owned.is_some() || rtf_owned.is_some() {
                Some((text.to_owned(), html_owned.clone(), rtf_owned.clone()))
            } else {
                None
            };
        *LAST_CLIP.lock().unwrap_or_else(|e| e.into_inner()) = text_clip;
    }

    if !cfg!(test) {
        crate::mirror::note_remote_clipboard(text);
    }

    write(text, html_owned.as_deref(), rtf_owned.as_deref(), false)
}

fn write_to_desktop(
    text: &str,
    html: Option<&str>,
    rtf: Option<&str>,
    private: bool,
) -> Result<Option<u64>, String> {
    if !cfg!(test)
        && super::data_control::active()
        && let Some(mark) = super::data_control::write_owned(text_offers(text, html, rtf, private))
    {
        return Ok(Some(mark));
    }

    if !cfg!(test) && wayland_helpers() {
        let args: &[&str] = if private { &["--sensitive"] } else { &[] };
        if pipe_to_cmd("wl-copy", args, text.as_bytes()).is_ok() {
            return Ok(None);
        }
    }

    if !cfg!(test) && has_display_server() {
        let html_str = html.unwrap_or("");
        let rtf_str = rtf.unwrap_or("");
        if !crate::bridge::native::ffi::linux_clipboard_write_text(text, html_str, rtf_str, private) {
            let written = fallback_writers(private)
                .iter()
                .any(|(program, args)| pipe_to_cmd(program, args, text.as_bytes()).is_ok());
            if !written && private {
                return Err("can't mark the clipboard copy as private".into());
            }
        }
    } else if private && !cfg!(test) {
        return Err("no clipboard available for a private copy".into());
    }
    Ok(None)
}

/// Command-line tools to try when the marked writes fail. Only `wl-copy --sensitive` can mark a
/// password, so a private copy never falls back to a plain one that history managers keep.
fn fallback_writers(private: bool) -> &'static [(&'static str, &'static [&'static str])] {
    if private {
        &[("wl-copy", &["--sensitive"])]
    } else {
        &[("wl-copy", &[]), ("xclip", &["-selection", "clipboard"]), ("xsel", &["--clipboard", "--input"])]
    }
}

/// Longest edge (in pixels) for the `image/png` clipboard offer when the
/// user opts into smaller PNG copies on Linux (#1352).
const MAX_SMALLER_PNG_EDGE: u32 = 2048;

pub fn write_image(mime: &str, bytes: &[u8]) -> Result<(), String> {
    write_image_with_options(mime, bytes, crate::settings::smaller_copied_photo_png())
}

fn prepare_image_png(
    mime: &str,
    bytes: &[u8],
    bitmap: &Bitmap,
    smaller_png: bool,
) -> Result<(Vec<u8>, u64), String> {
    if smaller_png && bitmap.width.max(bitmap.height) > MAX_SMALLER_PNG_EDGE {
        let scaled = image::scale_to(bitmap, MAX_SMALLER_PNG_EDGE);
        let png = image::encode_png(&scaled).map_err(|e| e.to_string())?;
        return Ok((png, fnv(&scaled.bgra)));
    }
    let png = if mime == "image/png" && bytes.starts_with(PNG_MAGIC) {
        bytes.to_vec()
    } else {
        image::encode_png(bitmap).map_err(|e| e.to_string())?
    };
    Ok((png, fnv(&bitmap.bgra)))
}

fn write_image_with_options(mime: &str, bytes: &[u8], smaller_png: bool) -> Result<(), String> {
    let bitmap: Bitmap = image::decode(bytes).map_err(|e| e.to_string())?;
    let (png, fingerprint_hash) = prepare_image_png(mime, bytes, &bitmap, smaller_png)?;
    // A phone photo as PNG is many times bigger than its JPEG, and some apps
    // stall pulling tens of megabytes over X11 (#1352). Apps that take JPEG
    // get the original bytes instead: same pixels, nothing re-encoded.
    let jpeg = original_jpeg(bytes);

    // Record fingerprint BEFORE updating the system clipboard.
    *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Fingerprint::Image(fingerprint_hash));
    *LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LAST_PRIVATE_TEXT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LAST_CLIP.lock().unwrap_or_else(|e| e.into_inner()) = Clip::Image(Image::Png(png.clone()));

    if !cfg!(test) && super::data_control::active() && super::data_control::write(image_offers(&png, jpeg)) {
        return Ok(());
    }

    // wl-copy offers one type per copy, so it gets the PNG every app takes.
    if !cfg!(test) && wayland_helpers() && pipe_to_cmd("wl-copy", &["--type", "image/png"], &png).is_ok() {
        return Ok(());
    }

    if !cfg!(test)
        && has_display_server()
        && !crate::bridge::native::ffi::linux_clipboard_write_image_png(&png, jpeg.unwrap_or_default())
    {
        let _ = pipe_to_cmd("wl-copy", &["--type", "image/png"], &png)
            .or_else(|_| pipe_to_cmd("xclip", &["-selection", "clipboard", "-t", "image/png"], &png));
    }
    Ok(())
}

const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

/// `bytes` when they're a JPEG file, whatever type the caller named.
fn original_jpeg(bytes: &[u8]) -> Option<&[u8]> {
    bytes.starts_with(&[0xFF, 0xD8, 0xFF]).then_some(bytes)
}

/// An image as the types other apps ask for. The original JPEG comes first,
/// so an app that takes the first image type it knows gets the small one.
fn image_offers(png: &[u8], jpeg: Option<&[u8]>) -> Vec<(String, Vec<u8>)> {
    let mut offers = Vec::with_capacity(2);
    if let Some(jpeg) = jpeg {
        offers.push(("image/jpeg".to_owned(), jpeg.to_vec()));
    }
    offers.push(("image/png".to_owned(), png.to_vec()));
    offers
}

/// A text clip as the types other apps ask for, with the same privacy hints as
/// a write through Qt.
fn text_offers(text: &str, html: Option<&str>, rtf: Option<&str>, private: bool) -> Vec<(String, Vec<u8>)> {
    let mut offers: Vec<(String, Vec<u8>)> = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"]
        .into_iter()
        .map(|mime| (mime.to_owned(), text.as_bytes().to_vec()))
        .collect();
    if private {
        offers.extend([
            ("x-kde-passwordManagerHint".to_owned(), b"secret".to_vec()),
            ("x-gnome-privacy-hint".to_owned(), b"1".to_vec()),
            ("ExcludeClipboardContentFromMonitorProcessing".to_owned(), b"1".to_vec()),
            ("Clipboard Viewer Ignore".to_owned(), b"1".to_vec()),
        ]);
        return offers;
    }
    if let Some(html) = html.filter(|h| !h.is_empty()) {
        offers.push(("text/html".to_owned(), html.as_bytes().to_vec()));
    }
    if let Some(rtf) = rtf.filter(|r| !r.is_empty()) {
        offers.push(("text/rtf".to_owned(), rtf.as_bytes().to_vec()));
        offers.push(("application/rtf".to_owned(), rtf.as_bytes().to_vec()));
    }
    offers
}

fn pipe_to_cmd_timeout(program: &str, args: &[&str], bytes: &[u8], timeout: Duration) -> std::io::Result<()> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdin = child.stdin.take();
    let payload = bytes.to_vec();
    let writer =
        std::thread::spawn(
            move || {
                if let Some(mut pipe) = stdin.take() { pipe.write_all(&payload) } else { Ok(()) }
            },
        );
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let write_res =
                    writer.join().unwrap_or_else(|_| Err(std::io::Error::other("clipboard writer panicked")));
                if status.success() && write_res.is_ok() {
                    return Ok(());
                }
                return Err(write_res
                    .err()
                    .unwrap_or_else(|| std::io::Error::other("clipboard helper exited with error")));
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "clipboard helper timed out",
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        }
    }
}

fn pipe_to_cmd(program: &str, args: &[&str], bytes: &[u8]) -> std::io::Result<()> {
    pipe_to_cmd_timeout(program, args, bytes, CLIPBOARD_WRITE_TIMEOUT)
}

/// Converts a filesystem path into a percent-encoded `file:///...` URI suitable
/// for `text/uri-list`.
pub(crate) fn to_file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let normalized = raw.replace('\\', "/");
    let mut encoded = String::with_capacity(normalized.len() + 16);
    if !normalized.starts_with('/') {
        encoded.push('/');
    }
    for &b in normalized.as_bytes() {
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
    let path_str = String::from_utf8(decoded).ok()?;
    (!path_str.is_empty()).then(|| PathBuf::from(path_str))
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
        if !is_gnome_wayland() {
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

pub fn write_files(paths: &[PathBuf]) -> bool {
    if paths.is_empty() {
        return false;
    }
    let uri_list = format_uri_list(paths);
    let trimmed = uri_list.trim_end_matches(&['\r', '\n'][..]);
    *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(Fingerprint::Text(fnv(trimmed.as_bytes())));
    *LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LAST_PRIVATE_TEXT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LAST_CLIP.lock().unwrap_or_else(|e| e.into_inner()) = Clip::Empty;
    *LAST_FILES.lock().unwrap_or_else(|e| e.into_inner()) = Some(paths.to_vec());
    if !cfg!(test) && has_display_server() {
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_private_copy_never_falls_back_to_an_unmarked_tool() {
        assert_eq!(super::fallback_writers(true), [("wl-copy", ["--sensitive"].as_slice())]);
        let plain: Vec<_> = super::fallback_writers(false).iter().map(|(program, _)| *program).collect();
        assert_eq!(plain, ["wl-copy", "xclip", "xsel"]);
        assert!(super::fallback_writers(false).iter().all(|(_, args)| !args.contains(&"--sensitive")));
    }

    #[test]
    fn text_offers_carry_rich_types_and_private_hints() {
        let names = |offers: Vec<(String, Vec<u8>)>| offers.into_iter().map(|(m, _)| m).collect::<Vec<_>>();
        let plain = names(super::text_offers("hi", None, None, false));
        assert!(plain.contains(&"text/plain;charset=utf-8".to_owned()));
        assert!(!plain.iter().any(|m| is_private_offer(m)));

        let rich = names(super::text_offers("hi", Some("<b>hi</b>"), Some("{\\rtf1}"), false));
        assert!(rich.contains(&"text/html".to_owned()) && rich.contains(&"text/rtf".to_owned()));

        // What a password manager marks private stays marked, and carries nothing richer.
        let private = names(super::text_offers("pw", Some("<b>pw</b>"), None, true));
        assert!(is_private_offer(&private.join("\n")));
        assert!(!private.contains(&"text/html".to_owned()));
    }

    use super::*;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn cf_html_round_trips_utf8_fragment() {
        let fragment = "<p>Hello <b>world</b> · café 日本</p>";
        let encoded = encode_cf_html(fragment);
        assert_eq!(encoded.last(), Some(&0));
        let decoded = decode_cf_html(&encoded).expect("decoded fragment");
        assert_eq!(decoded, fragment);
    }

    #[test]
    fn cf_html_falls_back_to_markers_when_offsets_invalid() {
        let raw = b"Version:0.9\r\nStartFragment:99999\r\nEndFragment:99999\r\n<html><body><!--StartFragment--><em>fallback</em><!--EndFragment--></body></html>\0";
        assert_eq!(decode_cf_html(raw).as_deref(), Some("<em>fallback</em>"));
    }

    #[test]
    fn cf_rtf_round_trips_and_validates_prefix() {
        let rtf = "{\\rtf1\\ansi\\b Hello\\b0}";
        let encoded = encode_cf_rtf(rtf);
        assert_eq!(decode_cf_rtf(&encoded).as_deref(), Some(rtf));
        assert!(decode_cf_rtf(b"not rtf\0").is_none());
    }

    #[test]
    fn failed_private_write_keeps_the_previous_copy() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        write("previous").unwrap();
        let before = read();
        assert!(write_text_with("new", None, None, true, |_, _, _, _| Err("busy".into())).is_err());
        assert_eq!(read(), before);
        assert!(!report_if_changed(before, |_| panic!("previous copy echoed")));
    }

    #[test]
    fn text_and_rich_text_round_trip_and_preserve_last_written_rich() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        write("plain clip").expect("write plain");
        assert_eq!(read(), Clip::Text { text: "plain clip".to_string(), html: None, rtf: None });

        let html = "<p><b>Rich</b> clip</p>";
        let rtf = "{\\rtf1\\ansi{\\b Rich} clip}";
        write_rich("Rich clip", Some(html), Some(rtf)).expect("write rich");
        assert_eq!(
            read(),
            Clip::Text {
                text: "Rich clip".to_string(),
                html: Some(html.to_string()),
                rtf: Some(rtf.to_string()),
            }
        );

        // If a clipboard bridge echoes the same plain text without rich MIME
        // formats, LAST_WRITTEN_RICH preserves the HTML and RTF formats.
        write("Rich clip").expect("echo plain text");
        assert_eq!(
            read(),
            Clip::Text {
                text: "Rich clip".to_string(),
                html: Some(html.to_string()),
                rtf: Some(rtf.to_string()),
            }
        );

        // Writing private text marks the clipboard as Private and clears rich state.
        write_private("948271").expect("write private");
        assert_eq!(read(), Clip::Private);
        assert!(LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()).is_none());
    }

    #[test]
    fn read_for_paste_returns_private_text() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        write_private("secret").expect("write_private");
        assert_eq!(read(), Clip::Private);
        assert_eq!(read_for_paste(), Clip::Text { text: "secret".into(), html: None, rtf: None });
    }

    #[test]
    fn image_png_round_trips() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let bmp = Bitmap { width: 4, height: 4, bgra: [0x42, 0x84, 0xC6, 0xFF].repeat(16) };
        let png = image::encode_png(&bmp).expect("encode png");
        write_image("image/png", &png).expect("write image");
        let read_png = read_image_png().expect("read_image_png");
        let decoded = image::decode(&read_png).expect("decode round-trip png");
        assert_eq!(decoded, bmp);
    }

    #[test]
    fn a_jpeg_goes_out_as_its_own_bytes_before_the_png() {
        let bmp = Bitmap { width: 4, height: 4, bgra: [0x42, 0x84, 0xC6, 0xFF].repeat(16) };
        let jpeg = image::encode_jpeg(&bmp, 90).expect("encode jpeg");
        let png = image::encode_png(&bmp).expect("encode png");

        let offers = image_offers(&png, original_jpeg(&jpeg));
        let types: Vec<&str> = offers.iter().map(|(mime, _)| mime.as_str()).collect();
        assert_eq!(types, ["image/jpeg", "image/png"]);
        assert_eq!(offers[0].1, jpeg);
        assert_eq!(offers[1].1, png);
    }

    #[test]
    fn a_png_or_other_image_goes_out_as_png_only() {
        let bmp = Bitmap { width: 4, height: 4, bgra: [0x42, 0x84, 0xC6, 0xFF].repeat(16) };
        let png = image::encode_png(&bmp).expect("encode png");
        assert_eq!(original_jpeg(&png), None);
        // A HEIC or WebP named image/jpeg by its caller isn't a JPEG.
        assert_eq!(original_jpeg(b"\0\0\0\x18ftypheic"), None);
        assert_eq!(original_jpeg(b"RIFF\0\0\0\0WEBPVP8 "), None);
        assert_eq!(image_offers(&png, None), [("image/png".to_owned(), png.clone())]);
    }

    #[test]
    fn a_jpeg_written_reads_back_as_png() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let bmp = Bitmap { width: 8, height: 8, bgra: [0x42, 0x84, 0xC6, 0xFF].repeat(64) };
        let jpeg = image::encode_jpeg(&bmp, 90).expect("encode jpeg");
        write_image("image/jpeg", &jpeg).expect("write image");
        let read_png = read_image_png().expect("read_image_png");
        assert!(read_png.starts_with(PNG_MAGIC));
        let decoded = image::decode(&read_png).expect("decode png");
        assert_eq!((decoded.width, decoded.height), (8, 8));
    }

    #[test]
    fn smaller_png_option_scales_only_png_offer_and_keeps_original_jpeg() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Wide strip exceeding 2048 px on the longest edge while keeping encode fast.
        let wide = Bitmap { width: 2400, height: 16, bgra: [0x30, 0x60, 0x90, 0xFF].repeat(2400 * 16) };
        let jpeg = image::encode_jpeg(&wide, 90).expect("encode jpeg");
        let decoded_wide = image::decode(&jpeg).expect("decode jpeg");

        // Off (default): full-size PNG and original JPEG.
        let (full_png, _) = prepare_image_png("image/jpeg", &jpeg, &decoded_wide, false).expect("full png");
        let full_decoded = image::decode(&full_png).expect("decode full png");
        assert_eq!((full_decoded.width, full_decoded.height), (2400, 16));

        // On: only image/png is scaled to longest edge <= 2048 px; JPEG stays exact original bytes.
        let (small_png, small_fp) =
            prepare_image_png("image/jpeg", &jpeg, &decoded_wide, true).expect("small png");
        let small_decoded = image::decode(&small_png).expect("decode small png");
        assert_eq!(small_decoded.width, MAX_SMALLER_PNG_EDGE);
        assert_eq!(small_decoded.height, 13);
        assert_eq!(small_fp, fnv(&small_decoded.bgra));

        let offers = image_offers(&small_png, original_jpeg(&jpeg));
        assert_eq!(offers[0].0, "image/jpeg");
        assert_eq!(offers[0].1, jpeg, "JPEG offer stays the original full-resolution bytes");
        assert_eq!(offers[1].0, "image/png");
        assert_eq!(offers[1].1, small_png);

        // Portrait photo exceeding 2048 px scales height to 2048 px.
        let tall = Bitmap { width: 16, height: 2400, bgra: [0x20, 0x40, 0x80, 0xFF].repeat(16 * 2400) };
        let tall_png = image::encode_png(&tall).expect("encode tall png");
        let (scaled_tall_png, _) =
            prepare_image_png("image/png", &tall_png, &tall, true).expect("scaled tall png");
        let scaled_tall = image::decode(&scaled_tall_png).expect("decode scaled tall png");
        assert_eq!((scaled_tall.width, scaled_tall.height), (13, MAX_SMALLER_PNG_EDGE));

        // Already at or below 2048 px: untouched even when the setting is on.
        let exact = Bitmap { width: 2048, height: 16, bgra: [0x10, 0x20, 0x30, 0xFF].repeat(2048 * 16) };
        let exact_png = image::encode_png(&exact).expect("encode exact png");
        let (kept_png, _) = prepare_image_png("image/png", &exact_png, &exact, true).expect("kept png");
        assert_eq!(kept_png, exact_png);

        // Full write_image_with_options records the scaled PNG fingerprint so the watcher won't echo it.
        write_image_with_options("image/jpeg", &jpeg, true).expect("write smaller image");
        let read_png = read_image_png().expect("read_image_png");
        let read_bmp = image::decode(&read_png).expect("decode read png");
        assert_eq!((read_bmp.width, read_bmp.height), (MAX_SMALLER_PNG_EDGE, 13));
        assert_eq!(
            *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()),
            Some(Fingerprint::Image(fnv(&read_bmp.bgra)))
        );
    }

    #[test]
    fn file_uri_encoding_and_write_read_files_round_trip() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let path = PathBuf::from("/path/with spaces/doc #1 (final).pdf");
        let uri = to_file_uri(&path);
        assert_eq!(uri, "file:///path/with%20spaces/doc%20%231%20%28final%29.pdf");
        assert_eq!(from_file_uri(&uri), Some(path.clone()));
        assert_eq!(
            from_file_uri("file://localhost/home/alice/notes%202.txt"),
            Some(PathBuf::from("/home/alice/notes 2.txt"))
        );
        assert_eq!(from_file_uri("# comment line"), None);

        let paths =
            vec![PathBuf::from("/tmp/nectarlink_a.txt"), PathBuf::from("/tmp/nectarlink dir/b café.png")];
        let list = format_uri_list(&paths);
        assert_eq!(parse_uri_list(&list), paths);

        assert!(!write_files(&[]));
        assert!(write_files(&paths));
        assert_eq!(read_files(), Some(paths));
    }

    #[test]
    fn loop_prevention_fingerprint_deduplicates_writes_and_copies() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        write("from phone").expect("write from phone");

        // Because write() updated LAST_REPORTED, report_if_changed() must not
        // echo "from phone" back to the phone (even with CRLF differences).
        let mut reported = Vec::new();
        assert!(!report_if_changed(
            Clip::Text { text: "from phone\r\n".into(), html: None, rtf: None },
            |c| reported.push(c)
        ));
        let _ = write("from phone");
        assert!(!report_if_changed(Clip::Text { text: "from phone".into(), html: None, rtf: None }, |c| {
            reported.push(c)
        }));
        assert!(reported.is_empty());

        // When new user content appears on the PC, it is reported exactly once.
        let user_clip = Clip::Text { text: "copied on PC".into(), html: None, rtf: None };
        assert!(report_if_changed(user_clip.clone(), |c| reported.push(c)));
        assert!(!report_if_changed(user_clip, |c| reported.push(c)));
        assert_eq!(reported.len(), 1);

        // Pre-existing clipboard contents when start() runs must be seeded into
        // LAST_REPORTED so the first clipboard event does not send stale content.
        *LAST_CLIP.lock().unwrap_or_else(|e| e.into_inner()) =
            Clip::Text { text: "already on clipboard before launch".into(), html: None, rtf: None };
        *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) = None;
        seed_initial_clipboard();
        assert!(!report_if_changed(read(), |c| reported.push(c)));
        assert_eq!(reported.len(), 1);
    }

    #[test]
    fn password_manager_mime_hint_detection() {
        let normal_targets = "TIMESTAMP\nTARGETS\ntext/plain\ntext/plain;charset=utf-8\n";
        assert!(!is_private_offer(normal_targets));

        let kde_targets = "TARGETS\nx-kde-passwordManagerHint\ntext/plain\n";
        assert!(is_private_offer(kde_targets));
        assert!(is_kde_secret_value(b"secret\n"));
        assert!(is_kde_secret_value(b"secret\0"));
        assert!(!is_kde_secret_value(b"public"));

        let gnome_targets = "text/plain\nx-gnome-privacy-hint\n";
        assert!(is_private_offer(gnome_targets));
    }

    #[test]
    fn plain_text_fallback_skips_read_when_privacy_check_required() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut called = false;
        let clip = read_plain_text_fallback(true, false, || {
            called = true;
            Some("fallback secret".into())
        });
        assert_eq!(clip, None);
        assert!(!called, "plain-text fallback must not read when MIME targets are unavailable");

        let mut called_gnome = false;
        let gnome_clip = read_plain_text_fallback(false, true, || {
            called_gnome = true;
            Some("fallback plain".into())
        });
        assert_eq!(gnome_clip, None);
        assert!(!called_gnome);

        let allowed = read_plain_text_fallback(false, false, || Some("fallback plain".into()));
        assert_eq!(allowed, Some(Clip::Text { text: "fallback plain".into(), html: None, rtf: None }));

        let file_uri = read_plain_text_fallback(false, false, || Some("file:///tmp/example.txt".into()));
        assert_eq!(file_uri, Some(Clip::Empty));
    }

    #[test]
    fn copied_files_uri_list_is_not_treated_as_text_clip() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let targets = "text/plain\ntext/uri-list\n";
        assert!(has_copied_files_mime(targets));
        let gnome_targets = "x-special/gnome-copied-files\nUTF8_STRING\n";
        assert!(has_copied_files_mime(gnome_targets));

        assert!(is_copied_file_uri_text(
            "file:///home/jochen/Downloads/Nectarlink/PXL_20261016_130349832.MP.jpg\r\n"
        ));
        assert!(is_copied_file_uri_text(
            "copy\nfile:///home/jochen/Downloads/Nectarlink/PXL_20261016_130349832.MP.jpg"
        ));
        assert!(!is_copied_file_uri_text("Check out file:///tmp/a.txt and https://example.com"));

        // After write_files, read() must return Clip::Empty (so send_now falls through to
        // read_files() and the background watcher never echoes file:///... as text).
        let paths = vec![PathBuf::from("/home/jochen/Downloads/Nectarlink/PXL_20261016_130349832.MP.jpg")];
        assert!(write_files(&paths));
        assert_eq!(read(), Clip::Empty);
        let mut reported = Vec::new();
        assert!(!report_if_changed(
            Clip::Text {
                text: "file:///home/jochen/Downloads/Nectarlink/PXL_20261016_130349832.MP.jpg".into(),
                html: None,
                rtf: None,
            },
            |c| reported.push(c)
        ));
        assert!(reported.is_empty());
    }

    fn print(text: &str) -> Fingerprint {
        fingerprint(&Clip::Text { text: text.into(), html: None, rtf: None }).unwrap()
    }

    #[test]
    fn old_pc_text_seen_after_a_write_that_went_nowhere_isnt_a_new_copy() {
        let (phone, old, other) = (print("from the phone"), print("old on the PC"), print("copied now"));
        // The phone's text is what we last wrote; the PC still shows its old text.
        assert_eq!(classify(&old, Some(&phone), Some(&old)), Seen::Stale);
        // Something really copied since still goes.
        assert_eq!(classify(&other, Some(&phone), Some(&old)), Seen::New);
        // The write landed after all.
        assert_eq!(classify(&phone, Some(&phone), Some(&old)), Seen::Same);
        // Elsewhere nothing's stale, so copying the old text again goes too.
        assert_eq!(classify(&old, Some(&phone), None), Seen::New);
    }

    /// Whether these clipboard targets carry a password manager's privacy hint,
    /// the way the clipboard watcher checks them.
    fn is_private_offer(targets: &str) -> bool {
        has_gnome_privacy_hint(targets) || has_kde_password_hint(targets)
    }

    fn encode_cf_html(fragment: &str) -> Vec<u8> {
        const PREFIX: &str = "<!DOCTYPE html><html><body><!--StartFragment-->";
        const SUFFIX: &str = "<!--EndFragment--></body></html>";
        const HEADER_TEMPLATE: &str = concat!(
            "Version:0.9\r\n",
            "StartHTML:0000000000\r\n",
            "EndHTML:0000000000\r\n",
            "StartFragment:0000000000\r\n",
            "EndFragment:0000000000\r\n",
        );

        let start_html = HEADER_TEMPLATE.len();
        let start_fragment = start_html + PREFIX.len();
        let end_fragment = start_fragment + fragment.len();
        let end_html = end_fragment + SUFFIX.len();

        let header = format!(
            "Version:0.9\r\nStartHTML:{start_html:010}\r\nEndHTML:{end_html:010}\r\nStartFragment:{start_fragment:010}\r\nEndFragment:{end_fragment:010}\r\n"
        );
        debug_assert_eq!(header.len(), start_html);

        let mut out = Vec::with_capacity(end_html + 1);
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(PREFIX.as_bytes());
        out.extend_from_slice(fragment.as_bytes());
        out.extend_from_slice(SUFFIX.as_bytes());
        out.push(0);
        out
    }

    fn encode_cf_rtf(rtf: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(rtf.len() + 1);
        out.extend_from_slice(rtf.as_bytes());
        out.push(0);
        out
    }

    #[test]
    fn clipboard_helper_reads_large_output_and_bounds_hanging_tools() {
        // Large output (> 128 KiB pipe buffer) must succeed without deadlocking.
        let large = run_clipboard_cmd(
            "/bin/sh",
            &["-c", "dd if=/dev/zero bs=4096 count=40 2>/dev/null"],
            Duration::from_secs(3),
        )
        .expect("large helper output");
        assert_eq!(large.len(), 4096 * 40);

        // Hanging read helper times out promptly and is killed/reaped.
        let started = Instant::now();
        assert!(run_clipboard_cmd("/bin/sh", &["-c", "sleep 30"], Duration::from_millis(80)).is_none());
        assert!(started.elapsed() < Duration::from_secs(2));

        // Hanging write helper times out promptly and is killed/reaped.
        let started = Instant::now();
        let err = pipe_to_cmd_timeout("/bin/sh", &["-c", "sleep 30"], b"payload", Duration::from_millis(80))
            .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
