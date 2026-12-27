// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(super) fn write_text_with(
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

    let written = fingerprint(&text_clip).map(|print| Reported::written(print, Instant::now()));

    // The watcher ignores marked copies. For ordinary text it needs the
    // fingerprint before the desktop announces our own write.
    if private {
        let mark = write(text, None, None, true)?;
        crate::last_private::note(text);
        *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) = written;
        *LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *LAST_PRIVATE_TEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(text.to_owned());
        *LAST_CLIP.lock().unwrap_or_else(|e| e.into_inner()) = Clip::Private;
        if !cfg!(test) {
            crate::mirror::note_remote_clipboard(text);
        }
        return Ok(mark);
    }
    let previous = std::mem::replace(&mut *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()), written)
        .map(|last| last.what)
        .or_else(|| NOT_TAKEN.lock().unwrap_or_else(|e| e.into_inner()).take());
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

pub(super) fn write_to_desktop(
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
pub(super) fn fallback_writers(private: bool) -> &'static [(&'static str, &'static [&'static str])] {
    if private {
        &[("wl-copy", &["--sensitive"])]
    } else {
        &[("wl-copy", &[]), ("xclip", &["-selection", "clipboard"]), ("xsel", &["--clipboard", "--input"])]
    }
}

/// Longest edge (in pixels) for the `image/png` clipboard offer when the
/// user opts into smaller PNG copies on Linux (#1352).
pub(super) const MAX_SMALLER_PNG_EDGE: u32 = 2048;

pub fn write_image(mime: &str, bytes: &[u8]) -> Result<(), String> {
    write_image_with_options(mime, bytes, crate::settings::smaller_copied_photo_png())
}

pub(super) fn prepare_image_png(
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

pub(super) fn write_image_with_options(mime: &str, bytes: &[u8], smaller_png: bool) -> Result<(), String> {
    let bitmap: Bitmap = image::decode(bytes).map_err(|e| e.to_string())?;
    let (png, fingerprint_hash) = prepare_image_png(mime, bytes, &bitmap, smaller_png)?;
    // A phone photo as PNG is many times bigger than its JPEG, and some apps
    // stall pulling tens of megabytes over X11 (#1352). Apps that take JPEG
    // get the original bytes instead: same pixels, nothing re-encoded.
    let jpeg = original_jpeg(bytes);

    // Record fingerprint BEFORE updating the system clipboard.
    *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) =
        Reported::copied(Fingerprint::Image(fingerprint_hash), false, None, Instant::now());
    *LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LAST_PRIVATE_TEXT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    // With a display the clipboard itself has the picture: no second copy here.
    *LAST_CLIP.lock().unwrap_or_else(|e| e.into_inner()) =
        if cfg!(test) || !has_display_server() { Clip::Image(Image::Png(png.clone())) } else { Clip::Empty };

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

pub(super) const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

/// `bytes` when they're a JPEG file, whatever type the caller named.
pub(super) fn original_jpeg(bytes: &[u8]) -> Option<&[u8]> {
    bytes.starts_with(&[0xFF, 0xD8, 0xFF]).then_some(bytes)
}

/// An image as the types other apps ask for. The original JPEG comes first,
/// so an app that takes the first image type it knows gets the small one.
pub(super) fn image_offers(png: &[u8], jpeg: Option<&[u8]>) -> Vec<(String, Vec<u8>)> {
    let mut offers = Vec::with_capacity(2);
    if let Some(jpeg) = jpeg {
        offers.push(("image/jpeg".to_owned(), jpeg.to_vec()));
    }
    offers.push(("image/png".to_owned(), png.to_vec()));
    offers
}

/// A text clip as the types other apps ask for, with the same privacy hints as
/// a write through Qt.
pub(super) fn text_offers(
    text: &str,
    html: Option<&str>,
    rtf: Option<&str>,
    private: bool,
) -> Vec<(String, Vec<u8>)> {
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

pub(super) fn pipe_to_cmd_timeout(
    program: &str,
    args: &[&str],
    bytes: &[u8],
    timeout: Duration,
) -> std::io::Result<()> {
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

pub(super) fn pipe_to_cmd(program: &str, args: &[&str], bytes: &[u8]) -> std::io::Result<()> {
    pipe_to_cmd_timeout(program, args, bytes, CLIPBOARD_WRITE_TIMEOUT)
}
