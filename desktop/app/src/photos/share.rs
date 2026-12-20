// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[cfg(windows)]
#[derive(Debug)]
pub(super) struct GalleryClipboard {
    pub(super) downloaded: Vec<PathBuf>,
    directory: tempfile::TempDir,
    pub(super) paths: Vec<PathBuf>,
    pub(super) image: Option<Vec<u8>>,
}

#[cfg(windows)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ClipboardTransfer {
    pub(super) phone: DeviceId,
    pub(super) ids: Vec<String>,
    pub(super) downloaded: Vec<PathBuf>,
    pub(super) rotation_quarter_turns: u8,
}

#[cfg(windows)]
impl ClipboardTransfer {
    pub(super) fn next_batch(&self) -> &[String] {
        let remaining = &self.ids[self.downloaded.len()..];
        let limit = nectarlink_protocol::messages::photos::MAX_GET_ITEMS;
        &remaining[..remaining.len().min(limit)]
    }
}

#[cfg(windows)]
pub fn copy_items(ids: Vec<String>) {
    copy_items_with_rotation(ids, 0);
}

#[cfg(windows)]
pub fn copy_rotated(id: String, quarter_turns: i32) {
    if id.is_empty() {
        return;
    }
    copy_items_with_rotation(vec![id], crate::photo_exif::normalize_quarter_turns(quarter_turns));
}

#[cfg(windows)]
fn copy_items_with_rotation(ids: Vec<String>, rotation_quarter_turns: u8) {
    let mut unique = HashSet::new();
    if ids.is_empty()
        || ids.len() > GALLERY_SELECTION_LIMIT
        || !ids
            .iter()
            .all(|id| nectarlink_protocol::messages::is_valid_photo_id(id) && unique.insert(id.as_str()))
    {
        return;
    }
    let Some(phone) = gallery_state(|g| {
        let phone = g.device.filter(|_| !g.saving && !g.has_active_download())?;
        g.saving = true;
        Some(phone)
    }) else {
        return;
    };
    gallery_changed();
    fetch_clipboard_batch(ClipboardTransfer {
        phone,
        ids,
        downloaded: Vec::new(),
        rotation_quarter_turns: rotation_quarter_turns % 4,
    });
}

#[cfg(windows)]
fn fetch_clipboard_batch(transfer: ClipboardTransfer) {
    core_host::spawn(async move {
        let result = match core_host::node() {
            Some(node) => node.fetch_photos_quietly(transfer.phone, transfer.next_batch().to_vec()).await,
            None => Err(Error::Offline),
        };
        match result {
            Ok(id) => asked(id, Intent::GalleryClipboard(transfer)),
            Err(error) => finish_clipboard_copy(transfer.phone, describe(&error)),
        }
    });
}

#[cfg(windows)]
pub(super) fn complete_clipboard_batch(mut transfer: ClipboardTransfer, device: DeviceId, saved: &[PathBuf]) {
    let phone = transfer.phone;
    if device != phone || saved.len() != transfer.next_batch().len() {
        finish_clipboard_copy(
            phone,
            tr!("Photos", "Couldn't download all selected items. The phone originals were kept."),
        );
        return;
    }
    transfer.downloaded.extend_from_slice(saved);
    if !transfer.next_batch().is_empty() {
        fetch_clipboard_batch(transfer);
        return;
    }
    let staged = stage_clipboard_files(&transfer.downloaded, transfer.rotation_quarter_turns);
    gallery_state(|g| {
        if g.device == Some(phone) {
            g.saving = false;
        }
        if g.device == Some(phone) {
            g.clipboard_ready = staged.map(|(directory, paths, image)| GalleryClipboard {
                directory,
                paths,
                image,
                downloaded: transfer.downloaded,
            });
        }
    });
    gallery_changed();
}

#[cfg(windows)]
pub(super) fn stage_clipboard_files(
    files: &[PathBuf],
    rotation_quarter_turns: u8,
) -> Option<(tempfile::TempDir, Vec<PathBuf>, Option<Vec<u8>>)> {
    let turns = rotation_quarter_turns % 4;
    let result = (|| -> std::io::Result<_> {
        let directory = tempfile::Builder::new().prefix("nectarlink-photos-").tempdir()?;
        let mut paths = Vec::with_capacity(files.len());
        // Leave Downloads intact until every file is staged successfully.
        for source in files {
            let target = free_path(directory.path(), &file_name_of(source));
            let linked = turns == 0 && std::fs::hard_link(source, &target).is_ok();
            if !linked {
                if crate::platform::free_space(directory.path()).is_some_and(|available| {
                    std::fs::metadata(source).is_ok_and(|file| file.len() > available)
                }) {
                    return Err(std::io::ErrorKind::StorageFull.into());
                }
                std::fs::copy(source, &target)?;
            }
            if turns != 0 {
                crate::photo_exif::apply_jpeg_rotation_to_file(&target, turns);
            }
            paths.push(target);
        }
        let image = match paths.as_slice() {
            [single] if std::fs::metadata(single)?.len() <= 32 * 1024 * 1024 => {
                std::fs::read(single).ok().and_then(|bytes| {
                    let mut bitmap = crate::platform::image::decode(&bytes).ok()?;
                    let orientation = if turns != 0 {
                        crate::photo_exif::read_jpeg_orientation(&bytes)
                            .unwrap_or_else(|| crate::photo_exif::rotate_orientation_cw(1, turns))
                    } else {
                        crate::photo_exif::read_jpeg_orientation(&bytes).unwrap_or(1)
                    };
                    if orientation != 1
                        && let Some((width, height, bgra)) = crate::photo_exif::transform_bgra(
                            bitmap.width,
                            bitmap.height,
                            &bitmap.bgra,
                            orientation,
                        )
                    {
                        bitmap = crate::platform::image::Bitmap { width, height, bgra };
                    }
                    Some(crate::platform::image::dibv5(&bitmap))
                })
            }
            _ => None,
        };
        Ok((directory, paths, image))
    })();
    match result {
        Ok(staged) => Some(staged),
        Err(error) => {
            tracing::warn!(%error, "can't stage photos for the clipboard");
            show_message(tr!("Photos", "Couldn't prepare the clipboard. Downloaded items are in Downloads."));
            None
        }
    }
}

#[cfg(windows)]
pub fn publish_clipboard() {
    let Some(GalleryClipboard { directory, paths, image, downloaded }) =
        gallery_state(|g| g.clipboard_ready.take())
    else {
        return;
    };
    match crate::platform::clipboard::photos::publish(directory, &paths, image) {
        Ok(()) => {
            for path in downloaded {
                let _ = std::fs::remove_file(path);
            }
            show_message(tr!("Photos", "Copied to clipboard."));
        }
        Err(error) => {
            tracing::warn!(%error, "can't publish photos to the clipboard");
            show_message(tr!("Photos", "Couldn't set the clipboard. The phone originals were kept."));
        }
    }
}

/// Copies one image `id` to the PC clipboard, downloading it first if needed.
#[cfg(not(windows))]
pub fn copy_item(id: String) {
    copy_item_with_rotation(id, 0);
}

#[cfg(not(windows))]
pub fn copy_rotated(id: String, quarter_turns: i32) {
    copy_item_with_rotation(id, crate::photo_exif::normalize_quarter_turns(quarter_turns));
}

#[cfg(not(windows))]
fn copy_item_with_rotation(id: String, rotation_quarter_turns: u8) {
    let turns = rotation_quarter_turns % 4;
    if id.is_empty() {
        return;
    }
    if let Some(existing) = gallery_state(|s| s.full_files.get(&id).filter(|p| p.exists()).cloned()) {
        copy_file_to_clipboard(&existing, false, true, turns);
        return;
    }
    let Some(device) = gallery_state(|s| {
        s.saving = true;
        s.busy_item = Some(id.clone());
        s.device
    }) else {
        return;
    };
    gallery_changed();
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        match node.fetch_photo(device, id.clone()).await {
            Ok(transfer) => asked(
                transfer,
                Intent::Copy { item_id: Some(id), notify_ui: true, rotation_quarter_turns: turns },
            ),
            Err(e) => {
                gallery_state(|s| {
                    s.saving = false;
                    s.busy_item = None;
                });
                gallery_changed();
                show_photo_error(&e);
            }
        }
    });
}

#[cfg(windows)]
fn finish_clipboard_copy(phone: DeviceId, message: String) {
    gallery_state(|s| {
        if s.device == Some(phone) {
            s.saving = false;
        }
    });
    gallery_changed();
    show_message(message);
}

/// Opens the system's share sheet for these photos or videos, bringing them from
/// the phone first unless they're all here already.
pub fn share_items(ids: Vec<String>) {
    let ids: Vec<String> = ids.into_iter().filter(|id| !id.is_empty()).collect();
    let limit = nectarlink_protocol::messages::photos::MAX_GET_ITEMS;
    if ids.len() > limit {
        show_message(tr!("Photos", "Select at most %1 items to share at once.", limit));
        return;
    }
    if ids.is_empty() {
        return;
    }
    let (cached, device) = gallery_state(|s| {
        let cached: Option<Vec<(PathBuf, String)>> = ids
            .iter()
            .map(|id| {
                let path = s.full_files.get(id).filter(|p| p.exists())?.clone();
                let name = s.items.iter().find(|i| &i.id == id).map(|i| i.name.clone());
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("jpg").to_owned();
                Some((path, sanitize_drag_filename(&name.unwrap_or_default(), &ext)))
            })
            .collect();
        s.saving = true;
        (cached, s.device)
    });
    gallery_changed();
    if let Some(files) = cached {
        let spawned = nectarlink_core::threads::spawn("photos-share", move || {
            share_ready(stage_for_share(&share_dir(), files, true));
        });
        if spawned.is_none() {
            share_ready(Vec::new());
        }
        return;
    }
    let (Some(device), Some(node)) = (device, core_host::node()) else {
        share_ready(Vec::new());
        return;
    };
    core_host::spawn(async move {
        match node.fetch_photos(device, ids).await {
            Ok(transfer) => asked(transfer, Intent::Share),
            Err(e) => {
                gallery_state(|s| {
                    s.saving = false;
                    s.busy_item = None;
                });
                gallery_changed();
                show_photo_error(&e);
            }
        }
    });
}

/// Where shared files wait for the app picked in the sheet to read them. Emptied
/// by the next share and when the app quits.
pub(crate) fn share_dir() -> PathBuf {
    std::env::temp_dir().join("NectarLink-share")
}

pub fn clear_shared_files() {
    let _ = std::fs::remove_dir_all(share_dir());
}

pub(super) fn file_name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Puts `files` (path and the name to give it) alone in `dir`, returning where each
/// one ended up. One that can't be put there is left out.
pub(crate) fn stage_for_share(dir: &Path, files: Vec<(PathBuf, String)>, keep_source: bool) -> Vec<PathBuf> {
    let _ = std::fs::remove_dir_all(dir);
    if let Err(error) = std::fs::create_dir_all(dir) {
        tracing::warn!(%error, "can't make the folder for shared files");
        return Vec::new();
    }
    files
        .into_iter()
        .filter_map(|(src, name)| {
            let dst = free_path(dir, &name);
            let done =
                if keep_source { std::fs::copy(&src, &dst).map(|_| ()) } else { move_or_copy(&src, &dst) };
            match done {
                Ok(()) => Some(dst),
                Err(error) => {
                    tracing::warn!(%error, "can't get a photo ready to share");
                    None
                }
            }
        })
        .collect()
}

pub(super) fn share_ready(files: Vec<PathBuf>) {
    let empty = files.is_empty();
    gallery_state(|s| {
        s.saving = false;
        s.busy_item = None;
        s.share_ready = (!empty).then_some(files);
    });
    gallery_changed();
    if empty {
        show_share_failed();
    }
}

/// Files waiting for the share sheet, once.
pub fn take_share_ready() -> Option<Vec<PathBuf>> {
    gallery_state(|s| s.share_ready.take())
}

pub fn show_share_failed() {
    show_message(tr!("Photos", "Couldn't open the share window. Try Save instead."));
}

pub(super) fn show_photo_error(error: &Error) {
    match error {
        Error::NotFound => show_message(tr!("Photos", "That photo isn't on the phone anymore.")),
        Error::Denied => show_message(tr!("Photos", "The phone doesn't share photos or files with this PC.")),
        other => show_message(describe(other)),
    }
}

/// `raw_name`'s last part as a file name every PC accepts (Windows' reserved
/// names and characters taken out), or "" when nothing of it is left.
pub(crate) fn safe_file_name(raw_name: &str) -> String {
    let leaf = raw_name.rsplit(['/', '\\']).next().unwrap_or(raw_name);
    let cleaned: String =
        leaf.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let name = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = name.trim_matches(['.', ' ']).chars().take(120).collect();
    let stem = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved { format!("_{name}") } else { name }
}

/// Sanitizes a photo's display name into a safe Windows filename for drag-and-drop.
pub(crate) fn sanitize_drag_filename(raw_name: &str, fallback_ext: &str) -> String {
    let mut name = safe_file_name(raw_name);
    if name.is_empty() {
        name = "photo".into();
    }
    let ext = fallback_ext.trim_start_matches('.');
    let ext = if ext.is_empty() { "jpg" } else { ext };
    if Path::new(&name).extension().is_none() { format!("{name}.{ext}") } else { name }
}

pub(super) fn stage_for_drag_in(id: &str, drag_dir: &Path) -> Option<PathBuf> {
    if id.is_empty() {
        return None;
    }
    let (device, name, is_video, full_now) = gallery_state(|s| {
        let item = s.items.iter().find(|i| i.id == id);
        let name = item
            .map(|i| i.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("photo-{:016x}.jpg", fingerprint(id)));
        let is_video = id.starts_with("video:") || item.is_some_and(|i| i.duration.is_some());
        let mut full = s.full_files.get(id).filter(|p| p.exists()).cloned();
        if full.is_none()
            && let Some(dev) = s.device
        {
            let dir = thumbs_dir(dev);
            for ext in ["jpg", "jpeg", "png", "webp", "heic"] {
                let candidate = dir.join(format!("full-{:016x}.{ext}", fingerprint(id)));
                if candidate.exists() {
                    s.full_files.insert(id.to_owned(), candidate.clone());
                    full = Some(candidate);
                    break;
                }
            }
        }
        (s.device, name, is_video, full)
    });

    let mut source = full_now;
    if source.is_none() && !is_video && device.is_some() {
        ensure_full(id.to_owned());
        let deadline = Instant::now() + Duration::from_millis(2500);
        while Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
            if let Some(full) = gallery_state(|s| s.full_files.get(id).filter(|p| p.exists()).cloned()) {
                source = Some(full);
                break;
            }
        }
    }

    let preview = source.is_none();
    if preview {
        source = gallery_state(|s| {
            s.thumbs.get(id).filter(|p| p.exists()).cloned().or_else(|| {
                let dev = s.device.or(device)?;
                let path = thumb_path(dev, id);
                path.exists().then_some(path)
            })
        });
    }

    let src = source?;
    if !src.exists() {
        return None;
    }
    let fallback_ext = src.extension().and_then(|e| e.to_str()).unwrap_or("jpg");
    let mut file_name = sanitize_drag_filename(&name, fallback_ext);
    // The thumbnail, when the photo itself didn't come in time: named so,
    // not as if it were the full photo.
    if preview {
        file_name = match file_name.rsplit_once('.') {
            Some((stem, ext)) => format!("{stem} (preview).{ext}"),
            None => format!("{file_name} (preview)"),
        };
    }
    std::fs::create_dir_all(drag_dir).ok()?;
    let dst = drag_dir.join(file_name);
    if dst != src {
        let _ = std::fs::remove_file(&dst);
        if std::fs::hard_link(&src, &dst).is_err() {
            std::fs::copy(&src, &dst).ok()?;
        }
    }
    Some(dst)
}

/// The photo or video `id` from `device` as it came, if the gallery already
/// brought it over (opened in the viewer, say): a mirror window's drag-out
/// (`crate::mirror_drag`) takes it from here instead of asking again.
pub(crate) fn cached_full(device: DeviceId, id: &str) -> Option<PathBuf> {
    let dir = thumbs_dir(device);
    let prefix = format!("full-{:016x}.", fingerprint(id));
    std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).find(|p| {
        p.is_file() && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&prefix))
    })
}

/// Stages a gallery photo on disk under `<data_dir>/cache/photos/drag/<name>`
/// so dragging a tile out to the Desktop or File Explorer drops the photo with
/// its real filename. Prefers the full-resolution image (waiting up to ~2.5s
/// if it is still arriving), falling back to the cached thumbnail.
pub fn stage_for_drag(id: &str) -> Option<PathBuf> {
    stage_for_drag_in(id, &photos_drag_dir())
}
