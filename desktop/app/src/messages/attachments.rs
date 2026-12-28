// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Pictures in a conversation ----

/// The cached file for a picture's URL, when it is one of this page's own.
fn cached_picture(url: &str) -> Result<PathBuf, String> {
    let path = url_to_path(url);
    let own = path.file_name().and_then(|n| n.to_str()).is_some_and(is_message_cache_file);
    let same = |a: &Path, b: &Path| match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    };
    if own && path.parent().is_some_and(|dir| same(dir, &files_dir())) && path.is_file() {
        Ok(path)
    } else {
        Err("not a picture of a conversation".to_owned())
    }
}

/// The picture's MIME type, from what the file starts with.
pub(super) fn picture_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { "image/png" } else { "image/jpeg" }
}

/// Where the Save dialog for a picture starts: a file URL for "Picture" in
/// the Pictures folder (else Downloads), with the picture's own extension.
pub fn picture_save_suggestion(url: &str) -> String {
    let ext = Path::new(&url_to_path(url))
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty())
        .unwrap_or("jpg")
        .to_owned();
    let dir = dirs::picture_dir().or_else(dirs::download_dir).unwrap_or_default();
    crate::icons::file_url(&dir.join(format!("Picture.{ext}")))
}

/// Puts a picture on the clipboard.
pub fn copy_picture(url: &str) -> Result<(), String> {
    let bytes = std::fs::read(cached_picture(url)?).map_err(|e| e.to_string())?;
    crate::platform::clipboard::write_image(picture_mime(&bytes), &bytes)
}

/// Saves a picture where the user chose (a file URL or a path).
pub fn save_picture(url: &str, to: &str) -> Result<(), String> {
    let from = cached_picture(url)?;
    let to = url_to_path(to);
    if to.as_os_str().is_empty() || to.is_dir() {
        return Err("no file chosen".to_owned());
    }
    std::fs::copy(from, to).map(|_| ()).map_err(|e| e.to_string())
}

/// Opens the system's share sheet for a picture, where there is one (Windows
/// and macOS). Has to run on Qt's thread.
pub fn share_picture(url: &str) -> Result<(), String> {
    let from = cached_picture(url)?;
    let ext = from.extension().and_then(|e| e.to_str()).unwrap_or("jpg");
    let staged = crate::photos::stage_for_share(
        &crate::photos::share_dir(),
        vec![(from.clone(), format!("Picture.{ext}"))],
        true,
    );
    if staged.is_empty() {
        return Err("can't get the picture ready to share".to_owned());
    }
    crate::platform::share::show(&staged)
}

// ---- MMS Attachment Staging ----

/// Formats a byte count into a human-readable string (`245 KB`, `1.4 MB`).
pub fn format_attachment_size(bytes: usize) -> String {
    if bytes < 1024 {
        crate::i18n::size(&bytes.to_string(), "B")
    } else if bytes < 1024 * 1024 {
        let kb = (bytes + 512) / 1024;
        crate::i18n::size(&kb.max(1).to_string(), "KB")
    } else {
        crate::i18n::size(&format!("{:.1}", bytes as f64 / (1024.0 * 1024.0)), "MB")
    }
}

pub(crate) fn url_to_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    let Some(rest) = trimmed.strip_prefix("file://") else {
        return PathBuf::from(trimmed);
    };
    // `file:///home/a.png` is `/home/a.png`, and `file:///C:/a.png` is
    // `C:/a.png`; `file://server/share/a.png` is a network path.
    let stripped: std::borrow::Cow<'_, str> = match rest.strip_prefix('/') {
        Some(local) if is_drive_path(local) => local.into(),
        Some(_) => rest.into(),
        None => format!("//{rest}").into(),
    };
    let bytes = stripped.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    PathBuf::from(String::from_utf8_lossy(&out).into_owned())
}

/// Whether `path` starts with a Windows drive, as in `C:/` (a file URL's path
/// after its first `/`). Never on Linux or macOS, where `/C:/x` is a real path.
fn is_drive_path(path: &str) -> bool {
    let b = path.as_bytes();
    cfg!(windows) && b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

fn detect_or_convert_attachment(path: &Path, raw: Vec<u8>) -> Result<(String, Vec<u8>), String> {
    if raw.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok(("image/png".into(), raw));
    }
    if raw.starts_with(b"\xff\xd8\xff") {
        return Ok(("image/jpeg".into(), raw));
    }
    if raw.starts_with(b"GIF87a") || raw.starts_with(b"GIF89a") {
        return Ok(("image/gif".into(), raw));
    }
    if raw.len() >= 12 && &raw[0..4] == b"RIFF" && &raw[8..12] == b"WEBP" {
        return Ok(("image/webp".into(), raw));
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    match ext.as_str() {
        "png" => return Ok(("image/png".into(), raw)),
        "jpg" | "jpeg" => return Ok(("image/jpeg".into(), raw)),
        "gif" => return Ok(("image/gif".into(), raw)),
        "webp" => return Ok(("image/webp".into(), raw)),
        "m4a" | "mp4" => return Ok(("audio/mp4".into(), raw)),
        "aac" => return Ok(("audio/aac".into(), raw)),
        "mp3" => return Ok(("audio/mpeg".into(), raw)),
        "ogg" | "oga" => return Ok(("audio/ogg".into(), raw)),
        "wav" => return Ok(("audio/wav".into(), raw)),
        "amr" => return Ok(("audio/amr".into(), raw)),
        "3gp" => return Ok(("audio/3gpp".into(), raw)),
        _ => {}
    }
    // Convert BMP/TIFF/ICO or other Windows-decodable images to PNG.
    let bitmap = crate::platform::image::decode(&raw)
        .map_err(|_| tr!("Messages", "Only image or voice-note audio files can be attached."))?;
    let png = crate::platform::image::encode_png(&bitmap).map_err(|e| e.to_string())?;
    Ok(("image/png".into(), png))
}

pub(super) fn attachment_bytes(name: String, mime: String, data: Vec<u8>) -> StagedAttachment {
    let size_text = format_attachment_size(data.len());
    let is_audio = mime.starts_with("audio/");
    let ext = if mime.contains("png") {
        "png"
    } else if mime.contains("gif") {
        "gif"
    } else if mime.contains("webp") {
        "webp"
    } else if mime.contains("mp4") || mime.contains("m4a") || mime.contains("aac") {
        "m4a"
    } else if mime.contains("mpeg") || mime.contains("mp3") {
        "mp3"
    } else if mime.contains("ogg") {
        "ogg"
    } else if mime.contains("wav") {
        "wav"
    } else if mime.contains("amr") {
        "amr"
    } else if mime.contains("3gp") {
        "3gp"
    } else {
        "jpg"
    };
    let dir = files_dir();
    let showable = is_audio || crate::icons::is_picture(&data);
    let preview_path = showable.then(|| std::fs::create_dir_all(&dir).ok()).flatten().and_then(|()| {
        let p = dir.join(format!("mms-stage-{:016x}.{ext}", crate::photos::fingerprint_bytes(&data)));
        (p.exists() || std::fs::write(&p, &data).is_ok()).then_some(p)
    });
    let preview_url = if is_audio {
        String::new()
    } else {
        preview_path.as_ref().map(|p| crate::icons::file_url(p)).unwrap_or_default()
    };
    let (data, error) = if data.len() > MAX_ATTACHMENT_BYTES {
        (Vec::new(), tr!("Messages", "Attachment is %1 (MMS supports up to 900 KB)", size_text))
    } else {
        (data, String::new())
    };
    StagedAttachment { pending: None, name, mime, data, preview_path, preview_url, size_text, error }
}

/// A JPEG of `data`, a picture too big for a message, that fits one: smaller
/// and less sharp until it does. `None` when it already fits, isn't a picture
/// to shrink (an animation would stop moving), or can't be made to fit.
pub(super) fn shrink_to_fit(mime: &str, data: &[u8]) -> Option<Vec<u8>> {
    const STEPS: [(i32, i32); 5] = [(2048, 80), (1600, 75), (1280, 70), (1024, 65), (800, 60)];
    if data.len() <= MAX_ATTACHMENT_BYTES || !matches!(mime, "image/jpeg" | "image/png" | "image/webp") {
        return None;
    }
    for (side, quality) in STEPS {
        let jpeg = crate::bridge::native::ffi::shrink_image_jpeg(data, side, quality);
        let jpeg = jpeg.as_ref()?.bytes();
        if jpeg.is_empty() {
            return None;
        }
        if jpeg.len() <= MAX_ATTACHMENT_BYTES {
            return Some(jpeg.to_vec());
        }
    }
    None
}

/// Accept a picker or drop immediately. The placeholder belongs to this composer only.
pub fn attach_file(path_or_url: String) -> bool {
    let path = url_to_path(&path_or_url);
    if !path.is_absolute() || path.file_name().is_none() {
        return false;
    }
    let pending = prepare_attachment(path);
    core_host::spawn(async move {
        pending.await;
    });
    true
}

/// Reserve before dispatch so even a second pick of the same file replaces this one.
/// The phone picker awaits completion before removing its temporary file.
pub fn prepare_attachment(path: PathBuf) -> impl Future<Output = bool> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("attachment").to_owned();
    prepare_from(name, move || load_attachment(&path))
}

fn prepare_from(
    name: String,
    load: impl FnOnce() -> Result<(String, Vec<u8>), String> + Send + 'static,
) -> impl Future<Output = bool> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    static DECODER: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    state(|s| {
        s.staged_attachment =
            Some(StagedAttachment { pending: Some(id), name: name.clone(), ..Default::default() })
    });
    changed();
    async move {
        let _permit = DECODER.acquire().await.expect("attachment decoder stays open");
        if !state(|s| s.pending_attachment(id)) {
            return false;
        }
        let attachment = tokio::task::spawn_blocking(move || match load() {
            Ok((mime, data)) => match shrink_to_fit(&mime, &data) {
                Some(smaller) => {
                    let name = Path::new(&name).with_extension("jpg").to_string_lossy().into_owned();
                    attachment_bytes(name, "image/jpeg".into(), smaller)
                }
                None => attachment_bytes(name, mime, data),
            },
            Err(error) => StagedAttachment { name, error, ..Default::default() },
        })
        .await
        .ok();
        let current = state(|s| s.finish_attachment(id, attachment));
        if current {
            changed();
        }
        current
    }
}

impl State {
    pub(super) fn pending_attachment(&self, id: u64) -> bool {
        self.staged_attachment.as_ref().is_some_and(|a| a.pending == Some(id))
    }

    pub(super) fn finish_attachment(&mut self, id: u64, attachment: Option<StagedAttachment>) -> bool {
        if !self.pending_attachment(id) {
            return false;
        }
        self.staged_attachment = attachment;
        true
    }
}

pub(super) fn read_attachment(reader: impl Read, limit: u64) -> std::io::Result<Vec<u8>> {
    let mut raw = Vec::new();
    reader.take(limit + 1).read_to_end(&mut raw)?;
    Ok(raw)
}

fn load_attachment(path: &Path) -> Result<(String, Vec<u8>), String> {
    const LARGEST_SOURCE: u64 = 50 * 1024 * 1024;
    let failed = || tr!("PhonePicker", "That file can't be attached.");
    let too_large = |size| {
        tr!(
            "Messages",
            "Attachment is %1 (MMS supports up to 900 KB)",
            format_attachment_size(usize::try_from(size).unwrap_or(usize::MAX))
        )
    };
    let info = std::fs::metadata(path).map_err(|_| failed())?;
    if !info.is_file() || info.len() == 0 {
        return Err(failed());
    }
    if info.len() > LARGEST_SOURCE {
        return Err(too_large(info.len()));
    }
    let raw = std::fs::File::open(path)
        .and_then(|file| read_attachment(file, LARGEST_SOURCE))
        .map_err(|_| failed())?;
    if raw.is_empty() {
        return Err(failed());
    }
    if raw.len() as u64 > LARGEST_SOURCE {
        return Err(too_large(raw.len() as u64));
    }
    detect_or_convert_attachment(path, raw)
}

pub fn stage_error(name: String, error: String) {
    state(|s| s.staged_attachment = Some(StagedAttachment { name, error, ..Default::default() }));
    changed();
}

/// Whether a file with this name can be sent as an attachment: a picture or
/// a voice note, as the attach dialog offers.
pub fn is_attachable_name(name: &str) -> bool {
    let ext = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "gif"
            | "bmp"
            | "m4a"
            | "mp3"
            | "aac"
            | "ogg"
            | "wav"
            | "amr"
            | "3gp"
    )
}

/// Stages an image from the clipboard (`Ctrl+V`) as an MMS attachment,
/// returning `true` when an image was on the clipboard.
pub fn paste_clipboard_image() -> bool {
    // Ctrl+V still has to fall through to the text field when there's no image.
    #[cfg(any(windows, target_os = "macos"))]
    let Some(image) = crate::platform::clipboard::read_image_for_paste() else {
        return false;
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let Some(png) = crate::platform::clipboard::read_image_png() else {
        return false;
    };
    let pending = prepare_from("Clipboard image.png".into(), move || {
        #[cfg(any(windows, target_os = "macos"))]
        let png = match image {
            crate::platform::clipboard::Image::Png(bytes) => bytes,
            bitmap => bitmap.to_png().map_err(|_| tr!("PhonePicker", "That file can't be attached."))?,
        };
        Ok(("image/png".into(), png))
    });
    core_host::spawn(async move {
        pending.await;
    });
    true
}

/// Clears any staged MMS image attachment.
pub fn clear_attachment() {
    let had = state(|s| s.staged_attachment.take().is_some());
    if had {
        changed();
    }
}
