// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(super) static NO_DATA_CONTROL: AtomicBool = AtomicBool::new(false);

/// Maximum wall-clock wait for clipboard target listing or tool version checks.
const CLIPBOARD_TARGETS_TIMEOUT: Duration = Duration::from_secs(3);
/// Maximum wall-clock wait for clipboard MIME/text reads (large images included).
const CLIPBOARD_READ_TIMEOUT: Duration = Duration::from_secs(5);
/// Maximum wall-clock wait for clipboard write helpers (`wl-copy`, `xclip`, `xsel`).
pub(super) const CLIPBOARD_WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// Upper bound on clipboard read output, matching `data_control::MAX_READ`.
const MAX_CLIPBOARD_READ: usize = 64 << 20;

/// Runs a clipboard read/probe CLI helper with `PR_SET_PDEATHSIG(SIGTERM)`, a
/// bounded stdout read, and a wall-clock timeout, killing and reaping the child
/// if it stalls or exceeds [`MAX_CLIPBOARD_READ`].
pub(super) fn run_clipboard_cmd(program: &str, args: &[&str], timeout: Duration) -> Option<Vec<u8>> {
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
/// and `wl-paste` there maps a surface that steals focus. It goes through
/// XWayland there (`x11_clipboard.rs`).
pub(super) fn wayland_helpers() -> bool {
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

/// Whether Klipper only put the last copy back so the clipboard isn't empty, after the app
/// it's from closed. It says so with a type of its own.
pub(super) fn kept_by_klipper() -> bool {
    query_os_targets()
        .is_some_and(|(_, targets)| has_mime_target(&targets, "application/x-kde-onlyReplaceEmpty"))
}

pub(super) fn read_os_mime(wayland: bool, mime: &str) -> Option<Vec<u8>> {
    if super::data_control::active() {
        let res = super::data_control::read(mime);
        if res.is_some() || super::data_control::active() {
            return res;
        }
    }
    if wayland {
        // On GNOME it would take the focus (see `query_os_targets`).
        if is_gnome_wayland() {
            return None;
        }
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

pub(super) fn read_os_plain_text(wayland: bool) -> Option<String> {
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

pub(super) fn enrich_with_last_written_rich(
    text: String,
    mut html: Option<String>,
    mut rtf: Option<String>,
) -> Clip {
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

pub(super) fn read_plain_text_fallback(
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

pub(super) fn read_from_os(check_privacy: bool) -> Option<Clip> {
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
    let mut qt_png = crate::bridge::native::ffi::empty_image_bytes();
    if !super::data_control::active()
        && !wayland_helpers()
        && crate::bridge::native::ffi::linux_clipboard_read(
            check_privacy,
            &mut is_private,
            &mut has_files,
            &mut qt_text,
            &mut qt_html,
            &mut qt_rtf,
            qt_png.pin_mut(),
        )
    {
        if is_private {
            return Some(Clip::Private);
        }
        let png = qt_png.bytes();
        if !png.is_empty() {
            return Some(Clip::Image(Image::Png(png.to_vec())));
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
