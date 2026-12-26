// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Does what was asked with a photo that arrived, in the order they came. On a
/// thread of its own: it may decode a picture or copy whole videos, and it's
/// called where every core event is handed out.
pub(super) fn deliver(transfer_id: String, device: DeviceId, intent: Intent, ended: Ended) {
    static WORKER: crate::worker::Worker = crate::worker::Worker::new("photos-deliver");
    WORKER.run(move || deliver_now(&transfer_id, device, intent, &ended));
}

fn deliver_now(transfer_id: &str, device: DeviceId, intent: Intent, ended: &Ended) {
    if ended.files().is_none()
        && let Intent::Attach { token } = intent
    {
        crate::phone_picker::failed(token, &nectarlink_core::Error::Internal(String::new()));
        return;
    }
    let saved = ended.files().unwrap_or_default();
    if let Intent::GallerySave(job) = intent {
        complete_gallery_batch(transfer_id, device, job, saved, matches!(ended, Ended::Cancelled));
        return;
    }
    #[cfg(windows)]
    if let Intent::GalleryClipboard(transfer) = intent {
        complete_clipboard_batch(transfer, device, saved);
        return;
    }
    let Some(first) = saved.first() else {
        if let Intent::Attach { token } = intent {
            crate::phone_picker::failed(token, &nectarlink_core::Error::NotFound);
        } else if let Intent::DragOut { token } = intent {
            crate::mirror_drag::photo_failed(token);
        }
        gallery_state(|g| {
            g.saving = false;
            g.busy_item = None;
        });
        gallery_changed();
        return;
    };
    match intent {
        #[cfg(windows)]
        Intent::GalleryClipboard(_) => unreachable!("handled before single-file intents"),
        Intent::ToastSave => {}
        Intent::Open { item_id } => {
            if let Some(id) = item_id {
                gallery_state(|g| {
                    g.full_files.insert(id, first.clone());
                    if g.busy_item.is_some() {
                        g.busy_item = None;
                    }
                    g.saving = false;
                });
                gallery_changed();
            }
            open_photo_file(first);
        }
        Intent::Copy { item_id: _, notify_ui, rotation_quarter_turns } => {
            if let Some(node) = core_host::node() {
                node.delete_timeline_by_ref(transfer_id);
            }
            gallery_state(|g| {
                g.saving = false;
                g.busy_item = None;
            });
            gallery_changed();
            copy_file_to_clipboard(first, true, notify_ui, rotation_quarter_turns);
        }
        Intent::View { device, item_id, to_show } => {
            if let Some(node) = core_host::node() {
                node.delete_timeline_by_ref(transfer_id);
            }
            let name = gallery_state(|g| g.items.iter().find(|i| i.id == item_id).map(|i| i.name.clone()));
            let viewed = viewed_as(name.as_deref(), first, known_formats());
            let ext = first.extension().and_then(|e| e.to_str()).filter(|e| !e.is_empty()).unwrap_or("jpg");
            let dir = thumbs_dir(device);
            let kind = if viewed == ViewedAs::Shown { "shown" } else { "full" };
            let cached = dir.join(format!("{kind}-{}.{ext}", cache_key(device, &item_id)));
            let final_path =
                if std::fs::create_dir_all(&dir).and_then(|()| move_or_copy(first, &cached)).is_ok() {
                    cached
                } else {
                    first.clone()
                };
            gallery_state(|g| {
                // The Shelf asks for its own device's photos too.
                if g.device != Some(device) {
                    return;
                }
                match viewed {
                    ViewedAs::Shown => {
                        g.shown_files.insert(item_id.clone(), final_path);
                    }
                    ViewedAs::Full => {
                        g.full_files.insert(item_id.clone(), final_path);
                    }
                    ViewedAs::FullUnshown => {
                        g.full_files.insert(item_id.clone(), final_path);
                        // The phone sends no JPEG of it: asking again won't either.
                        if to_show {
                            g.unshown.insert(item_id.clone());
                        }
                    }
                }
                if g.busy_item.as_deref() == Some(item_id.as_str()) {
                    g.busy_item = None;
                }
            });
            gallery_changed();
        }
        Intent::Attach { token } => {
            if let Some(node) = core_host::node() {
                node.delete_timeline_by_ref(transfer_id);
            }
            crate::phone_picker::downloaded(token, first.clone());
        }
        Intent::DragOut { token } => {
            if let Some(node) = core_host::node() {
                node.delete_timeline_by_ref(transfer_id);
            }
            crate::mirror_drag::photo_arrived(token, first.clone());
        }
        Intent::Share => {
            if let Some(node) = core_host::node() {
                node.delete_timeline_by_ref(transfer_id);
            }
            let files = saved.iter().map(|p| (p.clone(), file_name_of(p))).collect();
            share_ready(stage_for_share(&share_dir(), files, false));
        }
        Intent::GallerySave(_) => unreachable!("handled before single-file intents"),
    }
}

/// Opens a photo or video that came from the phone in this PC's app for it.
/// The name is the phone's, so anything else is shown in its folder instead.
pub(super) fn open_photo_file(path: &Path) {
    if opens_as_photo(path) {
        crate::transfers::open(path);
    } else {
        show_message(tr!(
            "Photos",
            "What came isn't a photo or video, so it didn't open. It's shown in its folder."
        ));
        crate::transfers::show_in_folder(path);
    }
}

pub(super) fn opens_as_photo(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(crate::phone_files::is_picture_or_video)
}

fn complete_gallery_batch(
    transfer_id: &str,
    device: DeviceId,
    mut job: GalleryDownload,
    saved: &[PathBuf],
    cancelled: bool,
) {
    let batch_size = job.next_batch().len();
    // Its phone fell asleep before it sent any: the same ones again once it's awake.
    if saved.is_empty()
        && !cancelled
        && device == job.phone
        && crate::sleepers::sleeps(&device)
        && !is_online(device)
    {
        hold_gallery_download(job);
        return;
    }
    // Cancelling a batch stops the whole job; a Move goes on only with every item.
    if device != job.phone || cancelled || (job.moving && saved.len() != batch_size) {
        stop_gallery_download(&job);
        return;
    }
    if saved.is_empty() || saved.len() > batch_size {
        job.processed += batch_size;
        continue_gallery_save(job);
        return;
    }
    // A short batch (an item gone from the phone meanwhile) is still saved,
    // though which file is which item isn't known then.
    let whole = saved.len() == batch_size;
    let mut final_paths = Vec::with_capacity(saved.len());
    let mut placed_paths = Vec::with_capacity(saved.len());
    // Files that cannot be placed in the chosen folder stay where they were received.
    let mut not_moved = 0usize;
    let received_in =
        saved.first().and_then(|path| path.parent()).map_or_else(core_host::downloads_dir, Path::to_path_buf);
    let received_label = core_host::folder_label(&received_in);
    let dest_label = match &job.folder {
        Some(dir) => {
            let _ = std::fs::create_dir_all(dir);
            let target = dir.canonicalize().ok();
            for src in saved {
                // An item already received in the chosen folder has its final name.
                if already_in_folder(src, dir, target.as_deref()) {
                    final_paths.push(src.clone());
                    placed_paths.push(src.clone());
                    continue;
                }
                let dst = free_path(dir, &file_name_of(src));
                let placed = if job.moving { save_for_move(src, &dst) } else { move_or_copy(src, &dst) };
                if placed.is_ok() {
                    final_paths.push(dst.clone());
                    placed_paths.push(dst);
                } else {
                    not_moved += 1;
                    final_paths.push(src.clone());
                }
            }
            core_host::folder_label(dir)
        }
        None => {
            final_paths.extend(saved.iter().cloned());
            placed_paths.extend(saved.iter().cloned());
            received_label.clone()
        }
    };
    if !job.rotation_quarter_turns.is_multiple_of(4) {
        for path in &final_paths {
            rotate_received(path, job.rotation_quarter_turns);
        }
    }
    core_host::host().hub.update(|s| s.update_transfer_saved(transfer_id, final_paths.clone()));
    if let Some(node) = core_host::node() {
        let target =
            final_paths.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n");
        let title = match final_paths.as_slice() {
            [one] => one.file_name().and_then(|n| n.to_str()).unwrap_or("Photo").to_owned(),
            many => format!("{} photos", many.len()),
        };
        let size: u64 = final_paths.iter().filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len())).sum();
        node.update_timeline_by_ref(
            transfer_id,
            nectarlink_core::TimelineKind::Photo,
            &title,
            &dest_label,
            &target,
            size,
        );
    }
    let end = job.processed + batch_size;
    gallery_state(|g| {
        if whole
            && !job.as_jpeg
            && g.device == Some(job.phone)
            && job.rotation_quarter_turns.is_multiple_of(4)
        {
            for (id, path) in job.ids[job.processed..end].iter().zip(&final_paths) {
                g.full_files.insert(id.clone(), path.clone());
            }
        }
    });
    job.processed = end;
    job.completed += saved.len() - not_moved;
    job.saved_paths.extend(placed_paths);
    if !job.moving {
        continue_gallery_save(job);
        return;
    }
    if not_moved > 0 {
        stop_gallery_download(&job);
        return;
    }
    if !job.next_batch().is_empty() {
        request_gallery_batch(job);
    } else if job.saved_paths.iter().any(|path| sync_photo(path).is_err()) {
        stop_gallery_download(&job);
    } else {
        gallery_state(|s| s.download = Some(job.progress("")));
        gallery_changed();
        trash_after_save(job, dest_label);
    }
}

fn continue_gallery_save(job: GalleryDownload) {
    if !job.next_batch().is_empty() {
        request_gallery_batch(job);
    } else if job.completed != job.ids.len() {
        stop_gallery_download(&job);
    } else {
        let folder = job.destination_folder();
        let label = core_host::folder_label(&folder);
        let message = if job.completed == 1 {
            tr!("Photos", "Saved 1 item to %1.", label)
        } else {
            tr!("Photos", "Saved %1 items to %2.", job.completed, label)
        };
        finish_gallery_download(&job, false, None, message);
    }
}

pub(super) fn already_in_folder(src: &Path, dir: &Path, canonical_dir: Option<&Path>) -> bool {
    src.parent().is_some_and(|parent| {
        parent == dir || canonical_dir.is_some_and(|target| parent.canonicalize().is_ok_and(|p| p == target))
    })
}

fn sync_photo(path: &Path) -> std::io::Result<()> {
    std::fs::OpenOptions::new().write(true).open(path)?.sync_all()
}

pub(super) fn save_for_move(src: &Path, dst: &Path) -> std::io::Result<()> {
    // Reserve the name before copying so another save cannot be overwritten.
    std::fs::OpenOptions::new().write(true).create_new(true).open(dst)?;
    if let Err(error) = std::fs::copy(src, dst).and_then(|_| sync_photo(dst)) {
        let _ = std::fs::remove_file(dst);
        return Err(error);
    }
    let _ = std::fs::remove_file(src);
    Ok(())
}

pub(crate) fn move_or_copy(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src == dst {
        return Ok(());
    }
    if std::fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    copy_into_place(dst, |part| std::fs::copy(src, part).map(|_| ()))?;
    let _ = std::fs::remove_file(src);
    Ok(())
}

pub(super) fn copy_into_place(
    dst: &Path,
    copy: impl FnOnce(&Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let part = tempfile::NamedTempFile::new_in(dst.parent().unwrap_or(Path::new(".")))?.into_temp_path();
    copy(&part)?;
    part.persist(dst).map_err(|e| e.error)
}

pub(crate) fn free_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let path = Path::new(name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = path.extension().and_then(|e| e.to_str());
    for n in 2..10_000u32 {
        let candidate = match ext {
            Some(ext) => dir.join(format!("{stem} ({n}).{ext}")),
            None => dir.join(format!("{stem} ({n})")),
        };
        if !candidate.exists() {
            return candidate;
        }
    }
    // Never the existing file: the caller writes over what it gets.
    let nanos =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    match ext {
        Some(ext) => dir.join(format!("{stem} ({nanos}).{ext}")),
        None => dir.join(format!("{stem} ({nanos})")),
    }
}

pub(super) fn copy_file_to_clipboard(
    path: &Path,
    remove_after: bool,
    notify_ui: bool,
    rotation_quarter_turns: u8,
) {
    let mime = match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("png") => "image/png",
        _ => "image/jpeg",
    };
    let copied = std::fs::read(path).map_err(|e| e.to_string()).and_then(|bytes| {
        let turns = rotation_quarter_turns % 4;
        let orientation = crate::photo_exif::rotate_orientation_cw(
            crate::photo_exif::read_jpeg_orientation(&bytes).unwrap_or(1),
            turns,
        );
        if turns == 0 && orientation == 1 {
            return crate::platform::clipboard::write_image(mime, &bytes);
        }
        if let Ok(bitmap) = crate::platform::image::decode(&bytes)
            && let Some((width, height, bgra)) =
                crate::photo_exif::transform_bgra(bitmap.width, bitmap.height, &bitmap.bgra, orientation)
            && let Ok(png) =
                crate::platform::image::encode_png(&crate::platform::image::Bitmap { width, height, bgra })
        {
            return crate::platform::clipboard::write_image("image/png", &png);
        }
        let payload = crate::photo_exif::rotate_jpeg_bytes(&bytes, turns).unwrap_or(bytes);
        crate::platform::clipboard::write_image(mime, &payload)
    });
    match copied {
        Ok(()) => {
            if remove_after {
                let _ = std::fs::remove_file(path);
            }
            if notify_ui {
                show_message(tr!("Photos", "Copied to clipboard."));
            }
        }
        Err(reason) => {
            tracing::warn!(reason, "can't copy a photo");
            if remove_after {
                let folder = path.parent().map_or_else(core_host::downloads_dir, Path::to_path_buf);
                show_message(tr!(
                    "Photos",
                    "The photo couldn't be copied. It's in %1.",
                    core_host::folder_label(&folder)
                ));
            } else {
                show_message(tr!("Photos", "The photo couldn't be copied to the clipboard."));
            }
        }
    }
}

/// Turns a received JPEG `quarter_turns` times (its EXIF orientation). The
/// turned file is a new one, so it's marked as from elsewhere again, as every
/// received file is.
pub(crate) fn rotate_received(path: &Path, quarter_turns: u8) {
    if crate::photo_exif::apply_jpeg_rotation_to_file(path, quarter_turns) {
        nectarlink_core::mark_from_elsewhere(path);
    }
}
