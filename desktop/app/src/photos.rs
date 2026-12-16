// SPDX-License-Identifier: GPL-3.0-or-later
//! Photos and videos from a phone (docs/protocol/photos.md):
//! - Windows notification with preview when a new photo or screenshot is taken,
//!   to open, save, or copy it.
//! - The Photos gallery page: albums, paged items newest-first, on-demand
//!   batched thumbnails cached on disk, in-app viewer, Save (to a chosen
//!   folder or `Downloads\Nectarlink`), Copy to clipboard, and Open in the
//!   Windows Photos app or default video player.

use crate::i18n::tr;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use nectarlink_core::{
    DeviceId, Direction, Error, FeatureState, LinkState, NodeEvent, Photo, PhotoAlbum, PhotoItem, PhotoThumb,
    Transfer, TransferState,
};
use serde_json::{Value, json};

use crate::{
    bridge::app::{describe, show_message},
    core_host,
    messages::Status,
    platform::toast::{self, Toast},
    state::Changes,
};

/// The toast "device" for photos; their key is `<device ID> <photo ID>`.
pub const TOAST_GROUP: &str = "photos";
pub const ACTION_SAVE: &str = "save";
pub const ACTION_COPY: &str = "copy";

/// Items requested per gallery page, and thumbnails requested per batch.
const PAGE: u32 = 80;
const THUMB_BATCH: usize = 24;
const MAX_THUMB_IN_FLIGHT: usize = 4;
pub const GALLERY_SELECTION_LIMIT: usize = 500;

/// What the user wants done with a transfer bringing one or more photos/videos.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Intent {
    /// Kept in Downloads from a toast (the usual "saved" notification says so).
    ToastSave,
    /// Opened in its default app (Windows Photos or video player).
    Open { item_id: Option<String> },
    /// Put on the clipboard; not kept in Downloads.
    Copy { item_id: Option<String>, notify_ui: bool, rotation_quarter_turns: u8 },
    #[cfg(windows)]
    GalleryClipboard(ClipboardTransfer),
    /// Downloaded for the in-app viewer (moved into the gallery cache).
    /// `to_show`: asked only to show it, so it may come as a JPEG of it.
    View { device: DeviceId, item_id: String, to_show: bool },
    /// Saved from the gallery to `Downloads\Nectarlink` or a user-chosen folder.
    GallerySave(GalleryDownload),
    /// Handed to the system's share sheet; not kept in Downloads.
    Share,
    /// Picked in the Messages composer's phone picker: staged as the
    /// attachment (`crate::phone_picker`), not kept.
    Attach { token: u64 },
    /// Brought over to be dragged out of a mirror window onto the PC
    /// (`crate::mirror_drag`): moved to its staging folder, not kept here.
    DragOut { token: u64 },
}

#[derive(Debug, Default)]
struct State {
    /// Transfers bringing photos the user asked for.
    pending: HashMap<String, Intent>,
    /// Transfers whose completion is handled here (so `transfers.rs` suppresses
    /// its generic "saved in Downloads" toast).
    handled: HashMap<String, Instant>,
    /// Transfers that bring a file the user doesn't keep (the viewer's, or
    /// one only for the clipboard): not listed with the others.
    private: HashMap<String, Instant>,
    /// Incoming transfers that finished lately, in case one finishes
    /// before the phone's answer says which it was.
    finished: HashMap<String, (Instant, DeviceId, Ended)>,
}

/// How an incoming transfer ended.
#[derive(Debug, Clone)]
enum Ended {
    Saved(Vec<PathBuf>),
    Failed,
    /// Cancelled on either side: a gallery save stops instead of going on.
    Cancelled,
}

impl Ended {
    fn files(&self) -> Option<&[PathBuf]> {
        match self {
            Ended::Saved(files) => Some(files),
            Ended::Failed | Ended::Cancelled => None,
        }
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
const KEEP_FINISHED: Duration = Duration::from_secs(60);
/// How long a private transfer stays out of the list (longer than any
/// photo or video takes to arrive).
const KEEP_PRIVATE: Duration = Duration::from_secs(6 * 60 * 60);

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

pub fn on_event(event: &NodeEvent) {
    let page_device = gallery_state(|s| s.device);
    match event {
        NodeEvent::PhotoAdded { device, photo } => {
            show(*device, photo);
            if !photo.thumb.is_empty() {
                let _ = write_thumb(*device, &photo.id, &photo.thumb);
            }
            if Some(*device) == page_device {
                reload_quiet();
            }
        }
        NodeEvent::PhotosChanged { device } if Some(*device) == page_device => {
            reload_quiet();
        }
        NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } if Some(*device) == page_device => {
            if gallery_state(|s| s.status != Status::Ready) {
                reload();
            }
        }
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } => {
            if crate::settings::clear_photo_thumbnails_on_disconnect() {
                clear_device_cache(*device);
            } else if Some(*device) == page_device {
                gallery_state(|s| {
                    s.status = Status::Offline;
                    s.loading_older = false;
                });
                gallery_changed();
            }
        }
        NodeEvent::Capabilities(matrix) if Some(matrix.device) == page_device => {
            match matrix.state("files.recent_photos") {
                Some(FeatureState::Available)
                    if gallery_state(|s| !matches!(s.status, Status::Ready | Status::Loading)) =>
                {
                    reload();
                }
                Some(FeatureState::Locked { .. } | FeatureState::Unsupported { .. })
                    if gallery_state(|s| s.status == Status::Ready) =>
                {
                    reload();
                }
                _ => {}
            }
        }
        NodeEvent::DeviceRemoved(device) => {
            if Some(*device) == page_device {
                gallery_state(|g| {
                    let download = g.download.take();
                    let finished_download = g.finished_download.take();
                    let save_folder = g.save_folder.take();
                    let generation = g.generation.wrapping_add(1);
                    let in_flight_thumbs = g.in_flight_thumbs;
                    let active_thumb_rpcs = g.active_thumb_rpcs;
                    *g = GalleryState {
                        download,
                        finished_download,
                        save_folder,
                        generation,
                        in_flight_thumbs,
                        active_thumb_rpcs,
                        ..GalleryState::default()
                    };
                });
                gallery_changed();
            }
            let dir = thumbs_dir(*device);
            let _ = std::thread::Builder::new().name("photos-forget".into()).spawn(move || {
                let _ = std::fs::remove_dir_all(dir);
            });
        }
        // A photo backup's downloads are its own (crate::photo_backup).
        NodeEvent::Transfer(t) if t.direction == Direction::Incoming && !crate::photo_backup::claims(t) => {
            finished(t)
        }
        _ => {}
    }
}

/// Whether this transfer brings a photo the user asked to open, copy, view, or
/// save from the gallery, so the usual "saved" toast notification isn't wanted.
/// Whether this transfer brings a file the user doesn't keep, so it isn't
/// listed with the other transfers.
pub fn is_private(transfer_id: &str) -> bool {
    state(|s| s.private.contains_key(transfer_id))
}

pub fn handles(transfer_id: &str) -> bool {
    state(|s| {
        s.handled.contains_key(transfer_id)
            || s.pending.get(transfer_id).is_some_and(|intent| *intent != Intent::ToastSave)
    })
}

fn show(device: DeviceId, photo: &Photo) {
    tracing::debug!(
        screenshot = photo.screenshot,
        preview = !photo.thumb.is_empty(),
        "a phone has a new photo"
    );
    let preview = save_preview(device, photo);
    let name = core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_else(|| tr!("App", "your phone"));
    toast::show(Toast {
        device: TOAST_GROUP.into(),
        key: format!("{device} {}", photo.id),
        title: if photo.screenshot { tr!("Photos", "New screenshot") } else { tr!("Photos", "New photo") },
        body: tr!("Photos", "From %1", name),
        attribution: "NectarLink".into(),
        icon: None,
        image: preview,
        actions: vec![
            (ACTION_SAVE.into(), tr!("Photos", "Save")),
            (ACTION_COPY.into(), tr!("Photos", "Copy")),
        ],
        reply: None,
        silent: true,
        progress: None,
        call: false,
        persistent: false,
    });
}

/// The preview as a file, for the notification.
fn save_preview(device: DeviceId, photo: &Photo) -> Option<PathBuf> {
    if photo.thumb.is_empty() {
        return None;
    }
    let dir = crate::notifications::images_dir();
    let path = dir.join(format!("photo-{device}-{:016x}.jpg", fingerprint(&photo.id)));
    let written = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, &photo.thumb));
    match written {
        Ok(()) => Some(path),
        Err(e) => {
            tracing::warn!(error = %e, "can't keep a photo preview");
            None
        }
    }
}

pub(crate) fn fingerprint(text: &str) -> u64 {
    fingerprint_bytes(text.as_bytes())
}

/// FNV-1a: a stable name for cached files.
pub(crate) fn fingerprint_bytes(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, b| (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// The user clicked the notification (`action` None) or one of its buttons.
pub fn on_toast(key: &str, action: Option<&str>) {
    let Some((device, photo_id)) = key.split_once(' ') else { return };
    let Ok(device) = device.parse::<DeviceId>() else { return };
    let intent = match action {
        None => Intent::Open { item_id: Some(photo_id.to_owned()) },
        Some(ACTION_SAVE) => Intent::ToastSave,
        Some(ACTION_COPY) => {
            Intent::Copy { item_id: Some(photo_id.to_owned()), notify_ui: false, rotation_quarter_turns: 0 }
        }
        Some(_) => return,
    };
    let Some(node) = core_host::node() else { return };
    let photo_id = photo_id.to_owned();
    core_host::spawn(async move {
        match node.fetch_photo(device, photo_id).await {
            Ok(transfer) => asked(transfer, intent),
            Err(Error::NotFound) => show_message(tr!("Photos", "That photo isn't on the phone anymore.")),
            Err(Error::Denied) => {
                show_message(tr!("Photos", "The phone doesn't share photos or files with this PC."))
            }
            Err(e) => show_message(crate::bridge::app::describe_for(device, &e)),
        }
    });
}

/// A photo picked for a message (`crate::phone_picker`) is coming as `transfer`.
pub(crate) fn attach_requested(transfer: String, token: u64) {
    asked(transfer, Intent::Attach { token });
}

/// A photo or video to drag out of a mirror window (`crate::mirror_drag`)
/// is coming as `transfer`.
pub(crate) fn drag_requested(transfer: String, token: u64) {
    asked(transfer, Intent::DragOut { token });
}

fn asked(transfer: String, intent: Intent) {
    let private = matches!(
        intent,
        Intent::View { .. }
            | Intent::Copy { .. }
            | Intent::Share
            | Intent::Attach { .. }
            | Intent::DragOut { .. }
    );
    #[cfg(windows)]
    let private = private || matches!(intent, Intent::GalleryClipboard(_));
    let id = transfer.clone();
    let done = state(|s| {
        let now = Instant::now();
        s.finished.retain(|_, (at, _, _)| now.duration_since(*at) < KEEP_FINISHED);
        s.handled.retain(|_, at| now.duration_since(*at) < KEEP_FINISHED);
        s.private.retain(|_, at| now.duration_since(*at) < KEEP_PRIVATE);
        if intent != Intent::ToastSave {
            s.handled.insert(transfer.clone(), now);
        }
        if private {
            s.private.insert(transfer.clone(), now);
        }
        match s.finished.remove(&transfer) {
            Some((_, device, ended)) => Some((device, ended)),
            None => {
                s.pending.insert(transfer, intent.clone());
                None
            }
        }
    });
    if private {
        // It may have started before the phone said which transfer it was.
        core_host::host().hub.update(|s| s.forget_transfer(&id));
        if let Some(node) = core_host::node() {
            node.delete_timeline_by_ref(&id);
        }
    }
    // Already here: the usual notification came first.
    if let Some((device, ended)) = done {
        if let (true, Some(first)) = (intent != Intent::ToastSave, ended.files().and_then(<[_]>::first)) {
            toast::remove(crate::transfers::TOAST_GROUP, &first.to_string_lossy());
        }
        deliver(&id, device, intent, &ended);
    }
}

fn finished(t: &Transfer) {
    let ended = match &t.state {
        TransferState::Done { saved } => Ended::Saved(saved.clone()),
        TransferState::Failed(_) => Ended::Failed,
        TransferState::Cancelled => Ended::Cancelled,
        _ => return,
    };
    let intent = state(|s| {
        let now = Instant::now();
        s.handled.retain(|_, at| now.duration_since(*at) < KEEP_FINISHED);
        match s.pending.remove(&t.id) {
            Some(intent) => {
                if intent != Intent::ToastSave {
                    s.handled.insert(t.id.clone(), now);
                }
                Some(intent)
            }
            None => {
                s.finished.insert(t.id.clone(), (now, t.device, ended.clone()));
                None
            }
        }
    });
    if let Some(intent) = intent {
        deliver(&t.id, t.device, intent, &ended);
    }
}

fn deliver(transfer_id: &str, device: DeviceId, intent: Intent, ended: &Ended) {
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
            crate::transfers::open(first);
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
            let cached = dir.join(format!("{kind}-{:016x}.{ext}", fingerprint(&item_id)));
            let final_path =
                if std::fs::create_dir_all(&dir).and_then(|()| move_or_copy(first, &cached)).is_ok() {
                    cached
                } else {
                    first.clone()
                };
            gallery_state(|g| {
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

fn complete_gallery_batch(
    transfer_id: &str,
    device: DeviceId,
    mut job: GalleryDownload,
    saved: &[PathBuf],
    cancelled: bool,
) {
    let batch_size = job.next_batch().len();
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
            crate::photo_exif::apply_jpeg_rotation_to_file(path, job.rotation_quarter_turns);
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
        if whole && g.device == Some(job.phone) && job.rotation_quarter_turns.is_multiple_of(4) {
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

fn already_in_folder(src: &Path, dir: &Path, canonical_dir: Option<&Path>) -> bool {
    src.parent().is_some_and(|parent| {
        parent == dir || canonical_dir.is_some_and(|target| parent.canonicalize().is_ok_and(|p| p == target))
    })
}

fn sync_photo(path: &Path) -> std::io::Result<()> {
    std::fs::OpenOptions::new().write(true).open(path)?.sync_all()
}

fn save_for_move(src: &Path, dst: &Path) -> std::io::Result<()> {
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

fn copy_into_place(dst: &Path, copy: impl FnOnce(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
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

fn copy_file_to_clipboard(path: &Path, remove_after: bool, notify_ui: bool, rotation_quarter_turns: u8) {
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

// ---- Photos gallery page ----

/// What a cell of the gallery's grid holds (#388): a photo, or space that
/// ends a day's last row so the next day starts on a row of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellKind {
    #[default]
    Photo,
    Gap,
}

impl CellKind {
    pub fn name(self) -> &'static str {
        match self {
            CellKind::Photo => "photo",
            CellKind::Gap => "gap",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ItemRow {
    pub kind: CellKind,
    /// The photo's ID, or the cell's own for a day's row or a gap.
    pub id: String,
    pub name: String,
    pub date: i64,
    pub prev_date: i64,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub duration: u32,
    pub is_video: bool,
    pub album: String,
    pub thumb: String,
    pub full_url: String,
}

/// Gallery rows for the page: all of them, or the changes to what it shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Rows {
    All(Vec<ItemRow>),
    /// The first `keep` rows stay, some of them replaced by index; the rest
    /// go and `appended` follows.
    Patch {
        keep: usize,
        changed: Vec<(usize, ItemRow)>,
        appended: Vec<ItemRow>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub device: Option<DeviceId>,
    pub status: Status,
    pub albums: Value,
    pub album: String,
    pub rows: Rows,
    /// Photos and videos loaded, without the cells around them.
    pub photo_count: usize,
    pub more: bool,
    pub loading_older: bool,
    pub saving: bool,
    pub busy_item: String,
    pub save_folder: String,
    pub download: Value,
}

#[derive(Debug, Default)]
struct GalleryState {
    device: Option<DeviceId>,
    status: Status,
    albums: Vec<PhotoAlbum>,
    album: String,
    items: Vec<PhotoItem>,
    more: bool,
    loading_older: bool,
    thumbs: HashMap<String, PathBuf>,
    failed_thumbs: HashSet<String>,
    full_files: HashMap<String, PathBuf>,
    /// JPEGs a phone made of photos this PC can't show (#559), for the
    /// viewer only: saving, sharing or dragging out takes the photo as it is.
    shown_files: HashMap<String, PathBuf>,
    /// Photos asked for to show that came as they are, in a format this PC
    /// can't show (from a phone app before 0.1.6): the viewer keeps the preview.
    unshown: HashSet<String>,
    wanted_thumbs: VecDeque<String>,
    wanted_album_thumbs: VecDeque<String>,
    in_flight_thumbs: usize,
    active_thumb_rpcs: usize,
    /// The grid's columns, to start each day on a row of its own; 0 or 1
    /// lays photos out without day rows.
    columns: u32,
    saving: bool,
    busy_item: Option<String>,
    /// Files waiting for Qt's thread to open the share sheet.
    share_ready: Option<Vec<PathBuf>>,
    #[cfg(windows)]
    clipboard_ready: Option<GalleryClipboard>,
    save_folder: Option<PathBuf>,
    download: Option<Value>,
    /// Destination folder and saved paths for a finished download card (#1342),
    /// kept until the user closes the card or starts another save.
    finished_download: Option<(PathBuf, Vec<PathBuf>)>,
    generation: u64,
}

impl GalleryState {
    fn has_active_download(&self) -> bool {
        self.download.as_ref().is_some_and(|d| !d["done"].as_bool().unwrap_or(false))
    }
}

static GALLERY: Mutex<Option<GalleryState>> = Mutex::new(None);

fn gallery_state<T>(f: impl FnOnce(&mut GalleryState) -> T) -> T {
    f(GALLERY.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

fn gallery_changed() {
    core_host::host().hub.changed(Changes::PHOTOS);
}

/// Drops in-memory gallery items, album lists, and thumbnail path maps while
/// the window is closed to the tray; reopening the Photos page reloads them.
pub fn release_idle_resources() {
    let mut released = false;
    gallery_state(|g| {
        if !g.saving
            && !g.has_active_download()
            && (g.device.is_some() || !g.items.is_empty() || !g.albums.is_empty())
        {
            let save_folder = g.save_folder.take();
            let generation = g.generation.wrapping_add(1);
            let in_flight_thumbs = g.in_flight_thumbs;
            let active_thumb_rpcs = g.active_thumb_rpcs;
            *g = GalleryState {
                save_folder,
                generation,
                in_flight_thumbs,
                active_thumb_rpcs,
                ..GalleryState::default()
            };
            released = true;
        }
    });
    if released {
        gallery_changed();
    }
}

fn photos_cache_root() -> PathBuf {
    core_host::host().data_dir.join("cache").join("photos-thumbs")
}

fn photos_drag_dir() -> PathBuf {
    core_host::host().data_dir.join("cache").join("photos").join("drag")
}

fn thumbs_dir(device: DeviceId) -> PathBuf {
    photos_cache_root().join(device.to_string())
}

/// How much the gallery keeps on disk per phone: thumbnails, and full
/// photos opened in the viewer. The least recently written go first.
const THUMBS_BUDGET: u64 = 64 << 20;
const FULL_BUDGET: u64 = 512 << 20;

/// Retention limits for cached photo thumbnails (30 days, max 500 files).
pub const MAX_PHOTO_CACHE_AGE_SECS: u64 = 30 * 86_400;
pub const MAX_PHOTO_CACHE_FILES: usize = 500;

fn collect_cache_files(dir: &Path, out: &mut Vec<(std::time::SystemTime, u64, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            collect_cache_files(&path, out);
        } else if meta.is_file() {
            let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            out.push((modified, meta.len(), path));
        }
    }
}

/// Trims the photo thumbnail and viewer cache to the 30-day age limit,
/// 500-file cap, and per-phone byte budgets.
pub fn prune_cache() {
    let root = photos_cache_root();
    let now = std::time::SystemTime::now();
    let max_age = Duration::from_secs(MAX_PHOTO_CACHE_AGE_SECS);

    let mut all_files = Vec::new();
    collect_cache_files(&root, &mut all_files);

    // 1. Remove any cached file older than 30 days.
    all_files.retain(|(modified, _, path)| {
        let expired = now.duration_since(*modified).unwrap_or_default() > max_age;
        if expired {
            let _ = std::fs::remove_file(path);
        }
        !expired
    });

    // 2. Enforce the 500-file cap across the thumbnail cache (newest first).
    if all_files.len() > MAX_PHOTO_CACHE_FILES {
        all_files.sort_by_key(|f| std::cmp::Reverse(f.0));
        for (_, _, path) in all_files.drain(MAX_PHOTO_CACHE_FILES..) {
            let _ = std::fs::remove_file(path);
        }
    }

    // 3. Enforce per-device byte budgets for thumbnails and full-res viewer files.
    let Ok(device_dirs) = std::fs::read_dir(&root) else { return };
    for dev_entry in device_dirs.flatten() {
        if !dev_entry.metadata().is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(dev_entry.path()) else { continue };
        let (mut thumbs, mut full): (Vec<_>, Vec<_>) = entries
            .filter_map(|e| {
                let e = e.ok()?;
                let meta = e.metadata().ok().filter(|m| m.is_file())?;
                Some((meta.modified().ok()?, meta.len(), e.path()))
            })
            .partition(|(_, _, path)| {
                path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("thumb-"))
            });
        for (files, budget) in [(&mut thumbs, THUMBS_BUDGET), (&mut full, FULL_BUDGET)] {
            files.sort_by_key(|f| std::cmp::Reverse(f.0));
            let mut kept = 0u64;
            for (_, len, path) in files.iter() {
                kept += len;
                if kept > budget {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }
}

/// Deletes all cached photo thumbnails, drag staging files, and toast previews
/// under `data_dir` on disk (used both by [`clear_cache`] and at startup before
/// `core_host::start` runs).
pub fn clear_cache_at(data_dir: &Path) {
    let cache = data_dir.join("cache");
    let _ = std::fs::remove_dir_all(cache.join("photos-thumbs"));
    let _ = std::fs::remove_dir_all(cache.join("photos").join("drag"));
    if let Ok(entries) = std::fs::read_dir(cache.join("images")) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("photo-")) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// Immediately deletes all cached photo thumbnails and viewer files on disk
/// and resets in-memory thumbnail state.
pub fn clear_cache() {
    crate::phone_files::clear_thumbnails(None);
    clear_cache_at(&core_host::host().data_dir);
    gallery_state(|s| {
        s.generation = s.generation.wrapping_add(1);
        s.thumbs.clear();
        s.failed_thumbs.clear();
        s.full_files.clear();
        s.shown_files.clear();
        s.unshown.clear();
        s.wanted_thumbs.clear();
        s.wanted_album_thumbs.clear();
    });
    gallery_changed();
}

fn reset_gallery_for_offline(s: &mut GalleryState, device: DeviceId) -> bool {
    if s.device != Some(device) {
        return false;
    }
    s.status = Status::Offline;
    s.albums.clear();
    s.items.clear();
    s.more = false;
    s.loading_older = false;
    s.thumbs.clear();
    s.failed_thumbs.clear();
    s.full_files.clear();
    s.wanted_thumbs.clear();
    s.wanted_album_thumbs.clear();
    s.saving = false;
    s.busy_item = None;
    s.generation = s.generation.wrapping_add(1);
    true
}

fn clear_device_disk_cache_at(
    cache_root: &Path,
    images_dir: &Path,
    drag_dir: Option<&Path>,
    device: DeviceId,
) {
    let _ = std::fs::remove_dir_all(cache_root.join(device.to_string()));
    if let Some(drag_dir) = drag_dir {
        let _ = std::fs::remove_dir_all(drag_dir);
    }
    let prefix = format!("photo-{device}-");
    if let Ok(entries) = std::fs::read_dir(images_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&prefix)) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// Immediately clears cached thumbnails and preview files for a single device
/// and empties the active gallery if that device is open (#802).
pub fn clear_device_cache(device: DeviceId) {
    if gallery_state(|s| reset_gallery_for_offline(s, device)) {
        gallery_changed();
    }
    let cache_root = photos_cache_root();
    let images_dir = crate::notifications::images_dir();
    let drag_dir = photos_drag_dir();
    let any_online =
        core_host::host().hub.read(|s| s.devices.iter().any(|d| matches!(d.link, LinkState::Online { .. })));
    let _ = std::thread::Builder::new().name("photos-clear-device".into()).spawn(move || {
        clear_device_disk_cache_at(
            &cache_root,
            &images_dir,
            (!any_online).then_some(drag_dir.as_path()),
            device,
        );
        core_host::host().hub.changed(Changes::DATA_RETENTION);
    });
}

/// Clears cached thumbnails for all paired devices that are currently offline (#802).
pub fn clear_offline_devices_cache() {
    let (offline, any_online): (Vec<DeviceId>, bool) = core_host::host().hub.read(|s| {
        let offline =
            s.devices.iter().filter(|d| matches!(d.link, LinkState::Offline { .. })).map(|d| d.id).collect();
        let any_online = s.devices.iter().any(|d| matches!(d.link, LinkState::Online { .. }));
        (offline, any_online)
    });
    if offline.is_empty() {
        return;
    }
    let reset = gallery_state(|s| offline.iter().any(|&device| reset_gallery_for_offline(s, device)));
    if reset {
        gallery_changed();
    }
    let cache_root = photos_cache_root();
    let images_dir = crate::notifications::images_dir();
    let drag_dir = photos_drag_dir();
    let _ = std::thread::Builder::new().name("photos-clear-offline".into()).spawn(move || {
        for (idx, device) in offline.into_iter().enumerate() {
            crate::phone_files::clear_thumbnails(Some(device));
            let clear_drag = (!any_online && idx == 0).then_some(drag_dir.as_path());
            clear_device_disk_cache_at(&cache_root, &images_dir, clear_drag, device);
        }
        core_host::host().hub.changed(Changes::DATA_RETENTION);
    });
}

/// Returns `(file_count, total_bytes)` for cached photo thumbnails and previews.
pub fn cache_stats() -> (usize, u64) {
    let mut files = Vec::new();
    collect_cache_files(&photos_cache_root(), &mut files);
    let (mut count, mut bytes) = crate::storage_thumbs::cache_stats();
    count += files.len();
    bytes += files.iter().map(|(_, len, _)| *len).sum::<u64>();
    if let Ok(entries) = std::fs::read_dir(crate::notifications::images_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("photo-"))
                && let Ok(meta) = entry.metadata()
                && meta.is_file()
            {
                count += 1;
                bytes += meta.len();
            }
        }
    }
    (count, bytes)
}

pub(crate) fn thumb_path(device: DeviceId, id: &str) -> PathBuf {
    thumbs_dir(device).join(format!("thumb-{:016x}.jpg", fingerprint(id)))
}

pub(crate) fn write_thumb(device: DeviceId, id: &str, jpeg: &[u8]) -> Option<PathBuf> {
    if jpeg.is_empty() {
        return None;
    }
    let dir = thumbs_dir(device);
    let path = thumb_path(device, id);
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&path, jpeg).ok()?;
    gallery_state(|s| {
        if s.device == Some(device) {
            s.thumbs.insert(id.to_owned(), path.clone());
        }
    });
    Some(path)
}

fn populate_disk_thumbs(device: DeviceId, ids: impl IntoIterator<Item = String>) {
    let mut found = Vec::new();
    for id in ids {
        let already = gallery_state(|s| s.thumbs.contains_key(&id));
        if already {
            continue;
        }
        let path = thumb_path(device, &id);
        if path.exists() {
            found.push((id, path));
        }
    }
    if !found.is_empty() {
        gallery_state(|s| {
            if s.device == Some(device) {
                for (id, path) in found {
                    s.thumbs.insert(id, path);
                }
            }
        });
    }
}

/// The whole gallery as rows, for a page showing nothing yet.
#[cfg(test)]
pub fn view() -> View {
    view_since(&[])
}

/// The gallery as changes to `shown`, the rows the page has now. While the
/// list only grows at the end, only rows whose thumbnail, file or details
/// changed are built again: with thousands of photos, building every row for
/// each thumbnail that arrived kept the whole app busy.
pub fn view_since(shown: &[ItemRow]) -> View {
    gallery_state(|s| {
        let cells = cells(s);
        let keep = cells.iter().zip(shown).take_while(|(cell, row)| cell.id() == row.id).count();
        let rows = if keep == 0 {
            Rows::All(cells.iter().map(|cell| cell.row(s)).collect())
        } else {
            let changed = cells[..keep]
                .iter()
                .zip(shown)
                .enumerate()
                .filter(|(_, (cell, row))| cell.differs(s, row))
                .map(|(i, (cell, _))| (i, cell.row(s)))
                .collect();
            Rows::Patch { keep, changed, appended: cells[keep..].iter().map(|cell| cell.row(s)).collect() }
        };
        let albums = Value::Array(
            s.albums
                .iter()
                .map(|a| {
                    let cover = a.cover.clone().unwrap_or_default();
                    let thumb = (!cover.is_empty())
                        .then(|| s.thumbs.get(&cover))
                        .flatten()
                        .map(|p| crate::icons::file_url(p))
                        .unwrap_or_default();
                    json!({
                        "id": a.id,
                        "name": a.name,
                        "count": a.count,
                        "cover": cover,
                        "thumb": thumb,
                    })
                })
                .collect(),
        );
        let save_folder = s
            .save_folder
            .as_deref()
            .map(core_host::folder_label)
            .unwrap_or_else(|| core_host::folder_label(&core_host::downloads_dir()));
        View {
            device: s.device,
            status: s.status,
            albums,
            album: s.album.clone(),
            rows,
            photo_count: s.items.len(),
            more: s.more,
            loading_older: s.loading_older,
            saving: s.saving || s.has_active_download(),
            download: s.download.clone().unwrap_or(Value::Null),
            busy_item: s.busy_item.clone().unwrap_or_default(),
            save_folder,
        }
    })
}

/// What the viewer shows at full size: a JPEG made to show it here, made only
/// when the photo itself can't be, or else the photo.
fn full_url_of(s: &GalleryState, id: &str) -> String {
    s.shown_files
        .get(id)
        .filter(|p| p.exists())
        .or_else(|| s.full_files.get(id).filter(|p| p.exists()))
        .map(|p| crate::icons::file_url(p))
        .unwrap_or_default()
}

/// A cell of the grid, before it's a row.
enum Cell<'a> {
    Photo { item: &'a PhotoItem, prev_date: i64 },
    Filler { kind: CellKind, id: String, date: i64 },
}

impl Cell<'_> {
    fn id(&self) -> &str {
        match self {
            Cell::Photo { item, .. } => &item.id,
            Cell::Filler { id, .. } => id,
        }
    }

    fn row(&self, s: &GalleryState) -> ItemRow {
        match self {
            Cell::Photo { item, prev_date } => item_row(s, item, *prev_date),
            Cell::Filler { kind, id, date } => ItemRow {
                kind: *kind,
                id: id.clone(),
                name: String::new(),
                date: *date,
                prev_date: 0,
                size: 0,
                width: 0,
                height: 0,
                duration: 0,
                is_video: false,
                album: String::new(),
                thumb: String::new(),
                full_url: String::new(),
            },
        }
    }

    fn differs(&self, s: &GalleryState, row: &ItemRow) -> bool {
        match self {
            Cell::Photo { item, prev_date } => row_differs(s, item, *prev_date, row),
            Cell::Filler { date, .. } => row.date != *date,
        }
    }
}

const DAY_MS: i64 = 86_400_000;

/// The cells of the grid: with columns known, each day's last row is filled
/// up, so the next day starts on a row of its own.
fn cells(s: &GalleryState) -> Vec<Cell<'_>> {
    let columns = s.columns as usize;
    let mut cells = Vec::with_capacity(s.items.len() + if columns > 1 { s.items.len() / 4 } else { 0 });
    let mut prev_date = 0i64;
    let mut day_now: Option<i64> = None;
    let mut in_row = 0usize;
    // The local offset only changes with the clocks: look it up once an hour of photos.
    let mut offset: Option<(i64, i64)> = None;
    for item in &s.items {
        if columns > 1 {
            let hour = item.date.div_euclid(3_600_000);
            let off = match offset {
                Some((h, off)) if h == hour => off,
                _ => {
                    let off = crate::platform::local_offset_ms(item.date);
                    offset = Some((hour, off));
                    off
                }
            };
            let day = (item.date + off).div_euclid(DAY_MS);
            if day_now != Some(day) {
                if let Some(ended) = day_now
                    && in_row > 0
                {
                    for k in in_row..columns {
                        cells.push(Cell::Filler {
                            kind: CellKind::Gap,
                            id: format!("gap:{ended}:{k}"),
                            date: prev_date,
                        });
                    }
                }
                day_now = Some(day);
                in_row = 0;
            }
            in_row = (in_row + 1) % columns;
        }
        cells.push(Cell::Photo { item, prev_date });
        prev_date = item.date;
    }
    cells
}

/// Lays the grid out for `columns` (#388).
pub fn set_columns(columns: u32) {
    let changed = gallery_state(|s| std::mem::replace(&mut s.columns, columns) != columns);
    if changed {
        gallery_changed();
    }
}

fn item_row(s: &GalleryState, item: &PhotoItem, prev_date: i64) -> ItemRow {
    ItemRow {
        kind: CellKind::Photo,
        id: item.id.clone(),
        name: item.name.clone(),
        date: item.date,
        prev_date,
        size: item.size,
        width: item.width,
        height: item.height,
        duration: item.duration.unwrap_or(0),
        is_video: item.duration.is_some() || item.id.starts_with("video:"),
        album: item.album.clone().unwrap_or_default(),
        thumb: s.thumbs.get(&item.id).map(|p| crate::icons::file_url(p)).unwrap_or_default(),
        full_url: full_url_of(s, &item.id),
    }
}

/// Whether `row` no longer shows `item`, without building a new row. A
/// thumbnail's path depends only on the photo, so having one or not is
/// enough, and only photos with a full file are looked up on disk.
fn row_differs(s: &GalleryState, item: &PhotoItem, prev_date: i64, row: &ItemRow) -> bool {
    row.prev_date != prev_date
        || row.date != item.date
        || row.size != item.size
        || row.width != item.width
        || row.height != item.height
        || row.duration != item.duration.unwrap_or(0)
        || row.name != item.name
        || row.album != item.album.as_deref().unwrap_or_default()
        || row.thumb.is_empty() == s.thumbs.contains_key(&item.id)
        || ((!row.full_url.is_empty()
            || s.full_files.contains_key(&item.id)
            || s.shown_files.contains_key(&item.id))
            && row.full_url != full_url_of(s, &item.id))
}

fn should_skip_reload(s: &GalleryState, device: DeviceId) -> bool {
    s.device == Some(device)
        && (s.status == Status::Loading || (s.status == Status::Ready && !s.items.is_empty()))
}

/// Opens the gallery for `device` (reloads albums and items when switching
/// devices or recovering from an unready state, and reuses loaded state on
/// tab revisits).
pub fn open_device(device: DeviceId) {
    let (same, already_loaded) = gallery_state(|s| {
        let same = s.device == Some(device);
        if !same {
            let download = s.download.take();
            let finished_download = s.finished_download.take();
            let save_folder = s.save_folder.take();
            let in_flight_thumbs = s.in_flight_thumbs;
            let active_thumb_rpcs = s.active_thumb_rpcs;
            *s = GalleryState {
                device: Some(device),
                download,
                finished_download,
                save_folder,
                generation: s.generation + 1,
                in_flight_thumbs,
                active_thumb_rpcs,
                ..GalleryState::default()
            };
            return (false, false);
        }
        (true, should_skip_reload(s, device))
    });
    if !same {
        gallery_changed();
        core_host::spawn(async move {
            let _ = tokio::task::spawn_blocking(prune_cache).await;
        });
    }
    if already_loaded {
        gallery_changed();
        spawn_thumb_workers();
        return;
    }
    reload();
}

/// Switches to `album` (`""` for All photos) and loads its items.
pub fn select_album(album: String) {
    let changed_album = gallery_state(|s| {
        if s.album == album && !s.items.is_empty() {
            return false;
        }
        s.album = album;
        s.items.clear();
        s.more = false;
        s.loading_older = false;
        s.wanted_thumbs.clear();
        s.generation += 1;
        true
    });
    if changed_album {
        gallery_changed();
        load_items(None);
    }
}

pub fn reload() {
    load_albums();
    load_items(None);
}

fn reload_quiet() {
    load_albums();
    load_items(None);
}

pub fn load_older() {
    let before = gallery_state(|s| {
        if s.loading_older || !s.more {
            return None;
        }
        s.loading_older = true;
        s.items.last().map(|i| (i.date, i.id.clone()))
    });
    if before.is_some() {
        gallery_changed();
        load_items(before);
    }
}

fn load_albums() {
    let Some((device, generation)) = gallery_state(|s| s.device.map(|d| (d, s.generation))) else {
        return;
    };
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let Ok(albums) = node.photo_albums(device).await else {
            return;
        };
        let covers: Vec<String> =
            albums.iter().filter_map(|a| a.cover.clone()).filter(|c| !c.is_empty()).collect();
        populate_disk_thumbs(device, covers.clone());
        let applied = gallery_state(|s| {
            if s.device != Some(device) || s.generation != generation {
                return false;
            }
            s.albums = albums;
            true
        });
        if !applied {
            return;
        }
        gallery_changed();
        // Queue missing cover thumbnails at lower priority than visible grid tiles.
        for cover in covers {
            need_album_thumb(cover);
        }
    });
}

fn load_items(before: Option<(i64, String)>) {
    let Some((device, album, generation)) = gallery_state(|s| {
        if before.is_none() && s.items.is_empty() {
            s.status = Status::Loading;
        }
        let album = (!s.album.is_empty()).then(|| s.album.clone());
        s.device.map(|d| (d, album, s.generation))
    }) else {
        return;
    };
    gallery_changed();
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let first_page = before.is_none();
        let result = node.photo_list(device, album, before, PAGE).await;
        if let Ok(ref page) = result {
            populate_disk_thumbs(device, page.iter().map(|i| i.id.clone()));
        }
        gallery_state(|s| {
            s.loading_older = false;
            if s.device != Some(device) || s.generation != generation {
                return;
            }
            match result {
                Ok(page) => {
                    let full = page.len() as u32 >= PAGE;
                    if first_page {
                        // A refresh: keep the older pages already loaded
                        // beyond this one.
                        let oldest = page.last().map(|i| i.date).unwrap_or(i64::MAX);
                        let fresh: HashSet<&str> = page.iter().map(|i| i.id.as_str()).collect();
                        let older: Vec<PhotoItem> = s
                            .items
                            .drain(..)
                            .filter(|i| full && i.date <= oldest && !fresh.contains(i.id.as_str()))
                            .collect();
                        s.items = page;
                        s.items.extend(older);
                        s.more = full;
                    } else {
                        let existing: HashSet<String> = s.items.iter().map(|i| i.id.clone()).collect();
                        s.items.extend(page.into_iter().filter(|i| !existing.contains(&i.id)));
                        s.more = full;
                    }
                    s.status = Status::Ready;
                }
                Err(e) => {
                    tracing::debug!(error = %e, "can't list photos");
                    s.status = Status::of(&e);
                }
            }
        });
        gallery_changed();
    });
}

/// Requests a thumbnail for `id` (called by visible tiles in `GridView`).
pub fn need_thumb(id: String) {
    enqueue_thumb(id, false);
}

fn need_album_thumb(id: String) {
    enqueue_thumb(id, true);
}

fn enqueue_thumb(id: String, album_cover: bool) {
    if id.is_empty() {
        return;
    }
    let Some(device) = gallery_state(|s| s.device) else { return };
    if gallery_state(|s| s.thumbs.contains_key(&id) || s.failed_thumbs.contains(&id)) {
        return;
    }
    let disk_path = thumb_path(device, &id);
    if disk_path.exists() {
        gallery_state(|s| {
            if s.device == Some(device) {
                s.thumbs.insert(id, disk_path);
            }
        });
        gallery_changed();
        return;
    }
    let start_pump = gallery_state(|s| {
        if s.device != Some(device) {
            return None;
        }
        if album_cover {
            if !s.wanted_thumbs.contains(&id) && !s.wanted_album_thumbs.contains(&id) {
                s.wanted_album_thumbs.push_back(id);
            }
        } else {
            s.wanted_album_thumbs.retain(|wanted| wanted != &id);
            if !s.wanted_thumbs.contains(&id) {
                s.wanted_thumbs.push_back(id);
            }
        }
        take_thumb_worker_slot(s)
    });
    if let Some((device, generation)) = start_pump {
        pump_thumbs(device, generation);
    }
}

/// Drops a pending thumbnail request when a tile scrolls off-screen before
/// being fetched.
pub fn drop_thumb(id: &str) {
    if id.is_empty() {
        return;
    }
    gallery_state(|s| {
        s.wanted_thumbs.retain(|wanted| wanted != id);
    });
}

fn take_thumb_worker_slot(s: &mut GalleryState) -> Option<(DeviceId, u64)> {
    let device = s.device?;
    let total = s.wanted_thumbs.len() + s.wanted_album_thumbs.len();
    if total == 0 {
        return None;
    }
    let target = (s.active_thumb_rpcs + total.div_ceil(THUMB_BATCH)).min(MAX_THUMB_IN_FLIGHT);
    if s.in_flight_thumbs < target {
        s.in_flight_thumbs += 1;
        Some((device, s.generation))
    } else {
        None
    }
}

fn spawn_thumb_workers() {
    while let Some((device, generation)) = gallery_state(take_thumb_worker_slot) {
        pump_thumbs(device, generation);
    }
}

fn drain_thumb_batch(s: &mut GalleryState, max: usize) -> Vec<String> {
    let mut batch = Vec::with_capacity(max);
    while batch.len() < max {
        let Some(id) = s.wanted_thumbs.pop_front().or_else(|| s.wanted_album_thumbs.pop_front()) else {
            break;
        };
        batch.push(id);
    }
    batch
}

fn pump_thumbs(device: DeviceId, generation: u64) {
    let Some(node) = core_host::node() else {
        gallery_state(|s| s.in_flight_thumbs = s.in_flight_thumbs.saturating_sub(1));
        return;
    };
    core_host::spawn(async move {
        loop {
            // Brief coalesce window when fewer than a full batch is queued so
            // tiles becoming visible in the same frame share one RPC. Skip the
            // wait when a full batch is already ready to send.
            let should_sleep = gallery_state(|s| {
                s.device == Some(device)
                    && s.generation == generation
                    && s.wanted_thumbs.len() < THUMB_BATCH
                    && (s.wanted_thumbs.len() + s.wanted_album_thumbs.len()) < THUMB_BATCH
            });
            if should_sleep {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            let (batch, spawn_more) = gallery_state(|s| {
                if s.device != Some(device) || s.generation != generation {
                    s.in_flight_thumbs = s.in_flight_thumbs.saturating_sub(1);
                    return (Vec::new(), true);
                }
                let batch = drain_thumb_batch(s, THUMB_BATCH);
                if batch.is_empty() {
                    s.in_flight_thumbs = s.in_flight_thumbs.saturating_sub(1);
                    return (Vec::new(), false);
                }
                s.active_thumb_rpcs += 1;
                let more = !(s.wanted_thumbs.is_empty() && s.wanted_album_thumbs.is_empty());
                (batch, more)
            });
            if batch.is_empty() {
                if spawn_more {
                    spawn_thumb_workers();
                }
                return;
            }
            if spawn_more {
                spawn_thumb_workers();
            }
            match node.photo_thumbs(device, batch.clone()).await {
                Ok(thumbs) => {
                    save_thumb_batch(device, generation, &batch, thumbs);
                    gallery_state(|s| {
                        s.active_thumb_rpcs = s.active_thumb_rpcs.saturating_sub(1);
                    });
                    gallery_changed();
                }
                Err(e) => {
                    tracing::debug!(error = %e, "can't fetch photo thumbnails");
                    gallery_state(|s| {
                        if s.device == Some(device) && s.generation == generation {
                            for id in &batch {
                                s.failed_thumbs.insert(id.clone());
                            }
                        }
                        s.active_thumb_rpcs = s.active_thumb_rpcs.saturating_sub(1);
                        s.in_flight_thumbs = s.in_flight_thumbs.saturating_sub(1);
                    });
                    spawn_thumb_workers();
                    return;
                }
            }
        }
    });
}

fn should_skip_disk_thumb_write(clear_on_disconnect: bool, is_offline: bool) -> bool {
    clear_on_disconnect && is_offline
}

fn save_thumb_batch(device: DeviceId, generation: u64, requested: &[String], thumbs: Vec<PhotoThumb>) {
    let is_offline = core_host::try_host().is_some_and(|host| {
        host.hub.read(|s| {
            s.devices
                .iter()
                .find(|d| d.id == device)
                .is_none_or(|d| matches!(d.link, LinkState::Offline { .. }))
        })
    });
    if should_skip_disk_thumb_write(crate::settings::clear_photo_thumbnails_on_disconnect(), is_offline) {
        return;
    }
    let dir = thumbs_dir(device);
    let _ = std::fs::create_dir_all(&dir);
    let mut saved = HashMap::new();
    for t in thumbs {
        if t.data.is_empty() {
            continue;
        }
        let path = thumb_path(device, &t.id);
        if std::fs::write(&path, &t.data).is_ok() {
            saved.insert(t.id, path);
        }
    }
    gallery_state(|s| {
        if s.device != Some(device) || s.generation != generation {
            return;
        }
        for id in requested {
            if !saved.contains_key(id) {
                s.failed_thumbs.insert(id.clone());
            }
        }
        s.thumbs.extend(saved);
    });
}

/// Ensures the full-resolution image for `id` is downloaded for the in-app
/// viewer (for still photos; videos are opened in the default player on click).
pub fn ensure_full(id: String) {
    if id.is_empty() || id.starts_with("video:") {
        return;
    }
    let Some(device) = gallery_state(|s| {
        if s.full_files.get(&id).is_some_and(|p| p.exists()) {
            return None;
        }
        let is_video = s.items.iter().find(|i| i.id == id).is_some_and(|i| i.duration.is_some());
        if is_video {
            return None;
        }
        let dir = s.device.map(thumbs_dir)?;
        for ext in ["jpg", "jpeg", "png", "webp", "heic"] {
            let candidate = dir.join(format!("full-{:016x}.{ext}", fingerprint(&id)));
            if candidate.exists() {
                s.full_files.insert(id.clone(), candidate);
                return None;
            }
        }
        s.busy_item = Some(id.clone());
        s.device
    }) else {
        gallery_changed();
        return;
    };
    gallery_changed();
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        match node.fetch_photo(device, id.clone()).await {
            Ok(transfer) => asked(transfer, Intent::View { device, item_id: id, to_show: false }),
            Err(e) => {
                tracing::debug!(error = %e, "can't fetch full photo for viewer");
                gallery_state(|s| {
                    if s.busy_item.as_deref() == Some(id.as_str()) {
                        s.busy_item = None;
                    }
                });
                gallery_changed();
            }
        }
    });
}

static IMAGE_FORMATS: OnceLock<Vec<String>> = OnceLock::new();

/// The image formats this PC shows, as lowercase file extensions, read from
/// Qt the first time. On Qt's thread: its plugins load on the way.
fn image_formats() -> &'static [String] {
    IMAGE_FORMATS.get_or_init(|| {
        let mut formats = crate::bridge::native::ffi::readable_image_formats();
        formats.sort();
        formats.dedup();
        tracing::debug!(?formats, "image formats the viewer shows");
        formats
    })
}

/// [`image_formats`] once read, from any thread; empty before.
fn known_formats() -> &'static [String] {
    IMAGE_FORMATS.get().map_or(&[], Vec::as_slice)
}

/// The lowercase extension of a file `name` (or path), or "".
fn extension_of(name: &str) -> String {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match file.rfind('.') {
        Some(dot) if dot > 0 => file[dot + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Whether this PC shows a picture called `name`. With no list (not read
/// yet), it's taken that it does, as before 0.1.6.
fn can_show(name: &str, formats: &[String]) -> bool {
    formats.is_empty() || formats.contains(&extension_of(name))
}

/// How a file that came for the viewer is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewedAs {
    /// The photo as it is, which this PC shows.
    Full,
    /// The photo as it is, in a format this PC can't show.
    FullUnshown,
    /// A JPEG the phone made of it to show here (#559), never taken for the photo.
    Shown,
}

/// What `received` is, for the photo called `name` (`None`: no longer listed).
/// A phone only renames a photo when it makes a JPEG of it to show.
fn viewed_as(name: Option<&str>, received: &Path, formats: &[String]) -> ViewedAs {
    let got = received.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if !can_show(got, formats) {
        return ViewedAs::FullUnshown;
    }
    match name {
        Some(name) if extension_of(name) == extension_of(got) || can_show(name, formats) => ViewedAs::Full,
        _ => ViewedAs::Shown,
    }
}

/// Gets the photo `id` ready for the in-app viewer. A photo in a format this
/// PC shows is downloaded as it is ([`ensure_full`]). Another (HEIC on Windows
/// and Linux, #559) is asked for as a JPEG to show, kept apart from the photo;
/// a phone app before 0.1.6 sends it as it is, and the viewer keeps the preview.
pub fn ensure_shown(id: String) {
    enum Next {
        Done,
        Full,
        ToShow(DeviceId),
    }
    if id.is_empty() || id.starts_with("video:") {
        return;
    }
    let formats = image_formats();
    let next = gallery_state(|s| {
        let Some(item) = s.items.iter().find(|i| i.id == id) else { return Next::Full };
        if item.duration.is_some() || can_show(&item.name, formats) {
            return Next::Full;
        }
        let has = |files: &HashMap<String, PathBuf>| files.get(&id).is_some_and(|p| p.exists());
        if has(&s.shown_files)
            || (s.unshown.contains(&id) && has(&s.full_files))
            || s.busy_item.as_deref() == Some(id.as_str())
        {
            return Next::Done;
        }
        let Some(device) = s.device else { return Next::Done };
        let kept = thumbs_dir(device).join(format!("shown-{:016x}.jpg", fingerprint(&id)));
        if kept.exists() {
            s.shown_files.insert(id.clone(), kept);
            return Next::Done;
        }
        s.busy_item = Some(id.clone());
        Next::ToShow(device)
    });
    let device = match next {
        Next::Full => return ensure_full(id),
        Next::Done => return gallery_changed(),
        Next::ToShow(device) => device,
    };
    gallery_changed();
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        match node.fetch_photo_to_show(device, id.clone(), formats.to_vec()).await {
            Ok(transfer) => asked(transfer, Intent::View { device, item_id: id, to_show: true }),
            Err(e) => {
                tracing::debug!(error = %e, "can't fetch a photo to show in the viewer");
                gallery_state(|s| {
                    if s.busy_item.as_deref() == Some(id.as_str()) {
                        s.busy_item = None;
                    }
                });
                gallery_changed();
            }
        }
    });
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum OpenAction {
    Cached(PathBuf),
    Fetch(DeviceId),
    Busy,
}

fn prepare_open(id: &str) -> OpenAction {
    let already_pending = state(|s| {
        s.pending.values().any(|intent| matches!(intent, Intent::Open { item_id: Some(item) } if item == id))
    });
    gallery_state(|s| {
        if let Some(existing) = s.full_files.get(id).filter(|p| p.exists()).cloned() {
            return OpenAction::Cached(existing);
        }
        if s.saving || already_pending {
            return OpenAction::Busy;
        }
        let Some(device) = s.device else {
            return OpenAction::Busy;
        };
        s.saving = true;
        s.busy_item = Some(id.to_owned());
        OpenAction::Fetch(device)
    })
}

fn clear_open_busy(id: &str) {
    gallery_state(|s| {
        s.saving = false;
        if s.busy_item.as_deref() == Some(id) {
            s.busy_item = None;
        }
    });
}

/// Opens `id` in the Windows Photos app (or default video player), downloading
/// it first if needed.
pub fn open_item(id: String) {
    if id.is_empty() {
        return;
    }
    match prepare_open(&id) {
        OpenAction::Cached(existing) => crate::transfers::open(&existing),
        OpenAction::Fetch(device) => {
            gallery_changed();
            let Some(node) = core_host::node() else {
                clear_open_busy(&id);
                gallery_changed();
                return;
            };
            core_host::spawn(async move {
                match node.fetch_photo(device, id.clone()).await {
                    Ok(transfer) => asked(transfer, Intent::Open { item_id: Some(id) }),
                    Err(e) => {
                        clear_open_busy(&id);
                        gallery_changed();
                        show_photo_error(&e);
                    }
                }
            });
        }
        OpenAction::Busy => {}
    }
}

/// Opens the most recent photo from `device` in the default viewer, using a
/// cached local copy when available or fetching it from the phone.
pub fn open_latest_photo(device: DeviceId) {
    let cached_or_first = gallery_state(|s| {
        if s.device != Some(device) {
            return None;
        }
        let first = s.items.first()?;
        if let Some(existing) = s.full_files.get(&first.id).filter(|p| p.exists()).cloned() {
            return Some((first.id.clone(), Some(existing)));
        }
        let dir = thumbs_dir(device);
        for ext in ["jpg", "jpeg", "png", "webp", "heic"] {
            let candidate = dir.join(format!("full-{:016x}.{ext}", fingerprint(&first.id)));
            if candidate.exists() {
                s.full_files.insert(first.id.clone(), candidate.clone());
                return Some((first.id.clone(), Some(candidate)));
            }
        }
        Some((first.id.clone(), None))
    });

    if let Some((id, Some(path))) = cached_or_first {
        let _ = id;
        crate::transfers::open(&path);
        return;
    }

    let Some(node) = core_host::node() else { return };

    if let Some((id, None)) = cached_or_first {
        show_message(tr!("Photos", "Opening latest photo…"));
        core_host::spawn(async move {
            match node.fetch_photo(device, id.clone()).await {
                Ok(transfer) => asked(transfer, Intent::Open { item_id: Some(id) }),
                Err(e) => show_photo_error(&e),
            }
        });
        return;
    }

    // Check if the timeline already has a local saved photo for this phone while we also query the phone.
    let timeline_fallback = node
        .timeline_page(&nectarlink_core::TimelineQuery {
            kind: Some(nectarlink_core::TimelineKind::Photo),
            device: Some(device),
            limit: 10,
            ..nectarlink_core::TimelineQuery::default()
        })
        .map(|p| p.entries)
        .unwrap_or_default()
        .into_iter()
        .find_map(|entry| {
            let first_target = entry.target.lines().next().unwrap_or("").trim();
            let p = PathBuf::from(first_target);
            (!first_target.is_empty() && p.exists()).then_some(p)
        });

    let online = core_host::host().hub.read(|s| {
        s.devices
            .iter()
            .any(|d| d.id == device && matches!(d.link, nectarlink_core::LinkState::Online { .. }))
    });
    if !online {
        if let Some(path) = timeline_fallback {
            crate::transfers::open(&path);
        } else {
            show_message(tr!("Photos", "The phone isn't connected right now."));
        }
        return;
    }

    show_message(tr!("Photos", "Opening latest photo…"));
    core_host::spawn(async move {
        match node.photo_list(device, None, None, 1).await {
            Ok(items) => {
                let Some(item) = items.into_iter().next() else {
                    if let Some(path) = timeline_fallback {
                        crate::transfers::open(&path);
                    } else {
                        show_message(tr!("Photos", "No recent photos found on the phone."));
                    }
                    return;
                };
                let dir = thumbs_dir(device);
                for ext in ["jpg", "jpeg", "png", "webp", "heic"] {
                    let candidate = dir.join(format!("full-{:016x}.{ext}", fingerprint(&item.id)));
                    if candidate.exists() {
                        crate::transfers::open(&candidate);
                        return;
                    }
                }
                match node.fetch_photo(device, item.id.clone()).await {
                    Ok(transfer) => asked(transfer, Intent::Open { item_id: Some(item.id) }),
                    Err(e) => {
                        if let Some(path) = timeline_fallback {
                            crate::transfers::open(&path);
                        } else {
                            show_photo_error(&e);
                        }
                    }
                }
            }
            Err(e) => {
                if let Some(path) = timeline_fallback {
                    crate::transfers::open(&path);
                } else {
                    show_photo_error(&e);
                }
            }
        }
    });
}

#[cfg(windows)]
#[derive(Debug)]
struct GalleryClipboard {
    downloaded: Vec<PathBuf>,
    directory: tempfile::TempDir,
    paths: Vec<PathBuf>,
    image: Option<Vec<u8>>,
}

#[cfg(windows)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct ClipboardTransfer {
    phone: DeviceId,
    ids: Vec<String>,
    downloaded: Vec<PathBuf>,
    rotation_quarter_turns: u8,
}

#[cfg(windows)]
impl ClipboardTransfer {
    fn next_batch(&self) -> &[String] {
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
fn complete_clipboard_batch(mut transfer: ClipboardTransfer, device: DeviceId, saved: &[PathBuf]) {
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
fn stage_clipboard_files(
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

/// Sets the preferred destination folder for saving gallery items (`None`
/// resets to `Downloads\Nectarlink`).
pub fn set_save_folder(folder: Option<PathBuf>) {
    gallery_state(|s| s.save_folder = folder);
    gallery_changed();
}

/// Moves photos and videos to the phone's trash.
pub fn delete_items(ids: Vec<String>) {
    let asked = ids.len();
    let Some(device) = gallery_state(|s| s.device) else { return };
    let Some(node) = core_host::node() else { return };
    // A phone from Google Play asks before anything goes (photos.delete.ask).
    let asks = node.peer_offers(device, nectarlink_protocol::messages::photos::DELETE_ASKS);
    core_host::spawn(async move {
        match node.photos_delete(device, ids.clone()).await {
            Ok(count) if count as usize >= asked => {
                // A refresh reads the first page again and keeps the older ones
                // loaded: what was deleted from those leaves the list here.
                remove_trashed_from_gallery(device, &ids);
            }
            Ok(0) if asks => show_message(tr!("Photos", "Confirm on your phone to move them to the trash.")),
            Ok(0) => show_message(tr!(
                "Photos",
                "The phone kept them. Deleting from the PC needs All files access on the phone (Android 11 or later)."
            )),
            Ok(count) => show_message(tr!("Photos", "Deleted %1 of %2.", count, asked)),
            Err(Error::Denied) => {
                show_message(tr!("Photos", "The phone doesn't share photos or files with this PC."))
            }
            Err(e) => show_message(describe(&e)),
        }
        reload_quiet();
    });
}

fn remove_trashed_from_gallery(phone: DeviceId, ids: &[String]) {
    let ids: HashSet<_> = ids.iter().collect();
    gallery_state(|s| {
        if s.device == Some(phone) {
            s.items.retain(|i| !ids.contains(&i.id));
        }
    });
    gallery_changed();
}

/// Saves to the chosen folder, the remembered folder, or the receive folder.
pub fn save_items(ids: Vec<String>, folder: Option<PathBuf>) {
    download_items(ids, folder, None, 0);
}

/// Saves a single photo viewed with a rotation (`quarter_turns` clockwise 90°
/// steps), applying the rotation losslessly via EXIF orientation on the saved
/// PC copy when possible (never modifying the phone original).
pub fn save_rotated(id: String, folder: Option<PathBuf>, quarter_turns: i32) {
    if id.is_empty() {
        return;
    }
    download_items(vec![id], folder, None, crate::photo_exif::normalize_quarter_turns(quarter_turns));
}

pub fn move_items(ids: Vec<String>, phone: DeviceId) -> bool {
    let Some(node) = core_host::node() else { return false };
    // A phone from Google Play asks before it moves them to the trash (photos.delete.ask):
    // the copies are saved first, then the phone asks.
    let asks = node.peer_offers(phone, nectarlink_protocol::messages::photos::DELETE_ASKS);
    if node.peer_offers(phone, "photos.trash-check") {
        if !node.peer_offers(phone, "photos.trash") && !asks {
            show_message(tr!(
                "Photos",
                "The phone kept them. Deleting from the PC needs All files access on the phone (Android 11 or later)."
            ));
            return false;
        }
    } else {
        show_message(tr!(
            "Photos",
            "Update NectarLink on the phone to move originals. You can still save a copy."
        ));
        return false;
    }
    download_items(ids, None, Some(phone), 0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GalleryDownload {
    phone: DeviceId,
    ids: Vec<String>,
    completed: usize,
    processed: usize,
    folder: Option<PathBuf>,
    moving: bool,
    saved_paths: Vec<PathBuf>,
    rotation_quarter_turns: u8,
}

impl GalleryDownload {
    fn next_batch(&self) -> &[String] {
        let limit = nectarlink_protocol::messages::photos::MAX_GET_ITEMS;
        &self.ids[self.processed..(self.processed + limit).min(self.ids.len())]
    }

    fn destination_folder(&self) -> PathBuf {
        self.folder.clone().unwrap_or_else(core_host::downloads_dir)
    }

    fn progress(&self, transfer: &str) -> Value {
        let limit = nectarlink_protocol::messages::photos::MAX_GET_ITEMS;
        let folder = self.destination_folder();
        json!({
            "device": self.phone.to_string(),
            "id": transfer,
            "folder": core_host::folder_label(&folder),
            "batch": (self.processed / limit + 1).min(self.ids.len().div_ceil(limit)),
            "batches": self.ids.len().div_ceil(limit),
            "completed": self.completed,
            "total": self.ids.len(),
            "moving": self.moving,
            "queued": self.ids.len() - self.processed - self.next_batch().len(),
            "done": false,
        })
    }

    fn finished(&self, stopped: bool, status_text: Option<&str>) -> Value {
        let limit = nectarlink_protocol::messages::photos::MAX_GET_ITEMS;
        let folder = self.destination_folder();
        let batches = self.ids.len().div_ceil(limit);
        let can_show_files = self.completed > 0 || !self.saved_paths.is_empty();
        json!({
            "device": self.phone.to_string(),
            "id": "",
            "folder": core_host::folder_label(&folder),
            "batch": batches,
            "batches": batches,
            "completed": self.completed,
            "total": self.ids.len(),
            "moving": self.moving,
            "queued": 0,
            "done": true,
            "stopped": stopped,
            "statusText": status_text.unwrap_or(""),
            "canShowFiles": can_show_files,
        })
    }
}

fn download_items(
    ids: Vec<String>,
    folder: Option<PathBuf>,
    move_from: Option<DeviceId>,
    rotation_quarter_turns: u8,
) -> bool {
    if ids.len() > GALLERY_SELECTION_LIMIT {
        show_message(tr!("Photos", "Select at most %1 items at once.", GALLERY_SELECTION_LIMIT));
        return false;
    }
    let mut unique = HashSet::new();
    if ids.is_empty()
        || !ids
            .iter()
            .all(|id| nectarlink_protocol::messages::is_valid_photo_id(id) && unique.insert(id.as_str()))
    {
        return false;
    }
    let Some(job) = gallery_state(|s| {
        let phone = s.device?;
        if s.saving || s.has_active_download() || move_from.is_some_and(|expected| expected != phone) {
            return None;
        }
        let job = GalleryDownload {
            phone,
            ids,
            completed: 0,
            processed: 0,
            folder: folder.or_else(|| s.save_folder.clone()),
            moving: move_from.is_some(),
            saved_paths: Vec::new(),
            rotation_quarter_turns: rotation_quarter_turns % 4,
        };
        s.finished_download = None;
        s.download = Some(job.progress(""));
        Some(job)
    }) else {
        return false;
    };
    request_gallery_batch(job);
    true
}

fn request_gallery_batch(job: GalleryDownload) {
    gallery_state(|s| s.download = Some(job.progress("")));
    gallery_changed();
    core_host::spawn(async move {
        let dest = job.destination_folder();
        let result = match core_host::node() {
            Some(node) => node.fetch_photos_to(job.phone, job.next_batch().to_vec(), dest).await,
            None => Err(Error::Offline),
        };
        match result {
            Ok(id) => {
                gallery_state(|s| s.download = Some(job.progress(&id)));
                gallery_changed();
                asked(id, Intent::GallerySave(job));
            }
            Err(_) => stop_gallery_download(&job),
        }
    });
}

fn stop_gallery_download(job: &GalleryDownload) {
    let message = if job.moving {
        tr!(
            "Photos",
            "Move stopped after saving %1 of %2 items. The phone originals were kept.",
            job.completed,
            job.ids.len()
        )
    } else {
        tr!(
            "Photos",
            "%1 saved · %2 failed to save · %3 not fetched",
            job.completed,
            job.processed - job.completed,
            job.ids.len() - job.processed
        )
    };
    finish_gallery_download(job, true, Some(&message), message.clone());
}

fn finish_gallery_download(job: &GalleryDownload, stopped: bool, status_text: Option<&str>, message: String) {
    let finished = job.finished(stopped, status_text);
    let destination = job.destination_folder();
    let saved_paths = job.saved_paths.clone();
    gallery_state(|s| {
        s.download = Some(finished);
        s.finished_download = Some((destination, saved_paths));
    });
    gallery_changed();
    show_message(message);
}

fn dismiss_finished_download(s: &mut GalleryState) -> bool {
    if s.download.as_ref().is_some_and(|d| d["done"].as_bool().unwrap_or(false)) {
        s.download = None;
        s.finished_download = None;
        true
    } else {
        false
    }
}

/// Closes a finished Photos copy/move progress card (#1342).
pub fn dismiss_download() {
    if gallery_state(dismiss_finished_download) {
        gallery_changed();
    }
}

/// Opens the folder the finished Photos batch was saved to, selecting the
/// copied files where the platform allows it (#1342).
pub fn show_downloaded_files() {
    let target = gallery_state(|s| s.finished_download.clone());
    if let Some((folder, files)) = target {
        crate::transfers::show_files_in_folder(&folder, &files);
    }
}

fn trash_after_save(job: GalleryDownload, folder: String) {
    core_host::spawn(async move {
        let phone = job.phone;
        let ids = job.ids.clone();
        let asked = ids.len();
        let asks = core_host::node()
            .is_some_and(|node| node.peer_offers(phone, nectarlink_protocol::messages::photos::DELETE_ASKS));
        let result = match core_host::node() {
            Some(node) => node.photos_delete(phone, ids.clone()).await,
            None => Err(Error::Offline),
        };
        let (status_text, message) = match result {
            Ok(0) if asks => {
                let msg = tr!(
                    "Photos",
                    "Saved to %1. Confirm on your phone to move the originals to the trash.",
                    folder
                );
                (Some(msg.clone()), msg)
            }
            Ok(count) if count as usize == asked => {
                remove_trashed_from_gallery(phone, &ids);
                let msg = if count == 1 {
                    tr!("Photos", "Moved 1 item to %1.", folder)
                } else {
                    tr!("Photos", "Moved %1 items to %2.", count, folder)
                };
                (None, msg)
            }
            Ok(count) => {
                let msg = tr!(
                    "Photos",
                    "Saved to %1. Moved %2 of %3 originals to the phone's trash.",
                    folder,
                    count,
                    asked
                );
                (Some(msg.clone()), msg)
            }
            Err(_) => {
                let msg = tr!(
                    "Photos",
                    "Saved to %1. Check the phone's trash to confirm which originals were moved.",
                    folder
                );
                (Some(msg.clone()), msg)
            }
        };
        finish_gallery_download(&job, false, status_text.as_deref(), message);
        if gallery_state(|s| s.device == Some(phone)) {
            reload_quiet();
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

fn file_name_of(path: &Path) -> String {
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

fn share_ready(files: Vec<PathBuf>) {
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

fn show_photo_error(error: &Error) {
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

fn stage_for_drag_in(id: &str, drag_dir: &Path) -> Option<PathBuf> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jpeg_made_to_show_a_photo_is_kept_apart_from_the_photo() {
        let windows: Vec<String> =
            ["bmp", "gif", "jpeg", "jpg", "png", "svg", "webp"].map(String::from).to_vec();
        let got = |name: &str| PathBuf::from(format!("C:/Users/me/Downloads/{name}"));
        // A HEIC the phone made a JPEG of: for the viewer only.
        assert_eq!(viewed_as(Some("IMG_1.HEIC"), &got("IMG_1.jpg"), &windows), ViewedAs::Shown);
        // From a phone app before 0.1.6, as it is.
        assert_eq!(viewed_as(Some("IMG_1.HEIC"), &got("IMG_1.HEIC"), &windows), ViewedAs::FullUnshown);
        // A JPEG is the photo itself, under a free name too.
        assert_eq!(viewed_as(Some("IMG_2.jpg"), &got("IMG_2 (1).JPG"), &windows), ViewedAs::Full);
        // A PC that reads HEIC (a Mac) keeps it as the photo.
        let mac: Vec<String> = windows.iter().cloned().chain(["heic".to_owned()]).collect();
        assert_eq!(viewed_as(Some("IMG_1.HEIC"), &got("IMG_1.HEIC"), &mac), ViewedAs::Full);
        // Formats not read yet: as before 0.1.6.
        assert_eq!(viewed_as(Some("IMG_1.heic"), &got("IMG_1.heic"), &[]), ViewedAs::Full);
        // No longer listed: never taken for the photo.
        assert_eq!(viewed_as(None, &got("IMG_1.jpg"), &windows), ViewedAs::Shown);
        assert!(can_show("Camera/b.JPG", &windows));
        assert!(
            !can_show("IMG.heic", &windows)
                && !can_show("no extension", &windows)
                && !can_show(".jpg", &windows)
        );

        // The viewer shows the JPEG; the photo stays what's opened or dragged out.
        let dir = tempfile::tempdir().unwrap();
        let (photo, shown) = (dir.path().join("full-1.heic"), dir.path().join("shown-1.jpg"));
        std::fs::write(&photo, b"heic").unwrap();
        let mut s = GalleryState::default();
        s.full_files.insert("media:1".into(), photo.clone());
        assert_eq!(full_url_of(&s, "media:1"), crate::icons::file_url(&photo));
        std::fs::write(&shown, b"jpeg").unwrap();
        s.shown_files.insert("media:1".into(), shown.clone());
        assert_eq!(full_url_of(&s, "media:1"), crate::icons::file_url(&shown));
        assert_eq!(s.full_files["media:1"], photo);
    }

    #[test]
    fn gallery_download_batches_all_items_without_truncation() {
        let mut job = GalleryDownload {
            phone: DeviceId([0; 32]),
            ids: (0..350).map(|index| format!("photo:{index}")).collect(),
            completed: 0,
            processed: 0,
            folder: None,
            moving: false,
            saved_paths: Vec::new(),
            rotation_quarter_turns: 0,
        };
        assert_eq!(job.next_batch(), &job.ids[..200]);
        // A failed placement does not change the next request's starting point.
        job.completed = 199;
        job.processed = 200;
        assert_eq!(job.next_batch(), &job.ids[200..]);
        assert_eq!(job.progress("")["completed"], 199);
        job.completed = 349;
        job.processed = 350;
        assert!(job.next_batch().is_empty());
    }

    #[test]
    fn interrupted_copy_leaves_no_partial_photo() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("photo.jpg");
        for existing in [false, true] {
            if existing {
                std::fs::write(&target, b"original").unwrap();
            }
            assert!(
                copy_into_place(&target, |part| {
                    std::fs::write(part, b"partial")?;
                    Err(std::io::Error::other("copy stopped"))
                })
                .is_err()
            );
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), usize::from(existing));
            if existing {
                assert_eq!(std::fs::read(&target).unwrap(), b"original");
            }
        }
    }

    #[test]
    fn move_save_preserves_source_and_existing_destination_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.jpg");
        let target = dir.path().join("target.jpg");
        std::fs::write(&source, b"photo").unwrap();
        std::fs::write(&target, b"existing").unwrap();

        assert!(save_for_move(&source, &target).is_err());
        assert_eq!(std::fs::read(&source).unwrap(), b"photo");
        assert_eq!(std::fs::read(&target).unwrap(), b"existing");

        let target = dir.path().join("target (2).jpg");
        assert!(save_for_move(&dir.path().join("missing.jpg"), &target).is_err());
        assert!(!target.exists());
        save_for_move(&source, &target).unwrap();
        assert_eq!(std::fs::read(target).unwrap(), b"photo");
        assert!(!source.exists());
    }

    fn all_rows(v: &View) -> &[ItemRow] {
        match &v.rows {
            Rows::All(rows) => rows,
            Rows::Patch { .. } => panic!("expected every row"),
        }
    }

    fn photo(i: usize) -> PhotoItem {
        PhotoItem {
            id: format!("media:{i}"),
            name: format!("IMG_{i:05}.jpg"),
            date: 1_728_000_000_000 - i as i64 * 60_000,
            size: 1_000,
            width: 4000,
            height: 3000,
            duration: None,
            album: None,
        }
    }

    /// A photo at `minute` past local noon on `day` days before a fixed day.
    fn photo_on(i: usize, day: i64, minute: i64) -> PhotoItem {
        let noon_utc = (20_000 - day) * DAY_MS + 12 * 3_600_000;
        let date = noon_utc - crate::platform::local_offset_ms(noon_utc) + minute * 60_000;
        PhotoItem { date, ..photo(i) }
    }

    fn kinds(rows: &[ItemRow]) -> String {
        rows.iter()
            .map(|r| match r.kind {
                CellKind::Photo => 'p',
                CellKind::Gap => '.',
            })
            .collect()
    }

    #[test]
    fn each_day_starts_a_row_of_its_own() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let day_a = (0..5).map(|i| photo_on(i, 0, 10 - i as i64));
        let day_b = (5..7).map(|i| photo_on(i, 2, 10 - i as i64));
        gallery_state(|s| {
            *s = GalleryState {
                status: Status::Ready,
                columns: 4,
                items: day_a.chain(day_b).collect(),
                ..Default::default()
            }
        });
        let shown = all_rows(&view()).to_vec();
        assert_eq!(kinds(&shown), "ppppp...pp");
        assert_eq!(view().photo_count, 7);

        // More of the same day only adds at the end.
        gallery_state(|s| s.items.extend((7..9).map(|i| photo_on(i, 2, 1 - i as i64))));
        let Rows::Patch { keep, changed, appended } = view_since(&shown).rows else {
            panic!("expected a patch")
        };
        assert_eq!((keep, changed.len(), kinds(&appended).as_str()), (shown.len(), 0, "pp"));

        // Day B fills its row exactly: a new day needs no gap.
        let shown = all_rows(&view()).to_vec();
        gallery_state(|s| s.items.push(photo_on(9, 5, 0)));
        let Rows::Patch { keep, appended, .. } = view_since(&shown).rows else { panic!("expected a patch") };
        assert_eq!((keep, kinds(&appended).as_str()), (shown.len(), "p"));

        // Without columns, just the photos.
        gallery_state(|s| s.columns = 0);
        assert_eq!(kinds(all_rows(&view())), "pppppppppp");
        gallery_state(|s| *s = GalleryState::default());
    }

    #[test]
    fn a_new_thumbnail_rebuilds_only_its_row() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        gallery_state(|s| {
            *s = GalleryState {
                status: Status::Ready,
                items: (0..5_000).map(photo).collect(),
                ..Default::default()
            }
        });
        let shown = all_rows(&view()).to_vec();

        assert_eq!(
            view_since(&shown).rows,
            Rows::Patch { keep: 5_000, changed: Vec::new(), appended: Vec::new() }
        );

        gallery_state(|s| {
            s.thumbs.insert("media:42".into(), PathBuf::from("C:/cache/thumb-42.jpg"));
            s.items.extend((5_000..5_080).map(photo));
        });
        let Rows::Patch { keep, changed, appended } = view_since(&shown).rows else {
            panic!("expected a patch")
        };
        assert_eq!(keep, 5_000);
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].0, 42);
        assert!(changed[0].1.thumb.ends_with("thumb-42.jpg"));
        assert_eq!(appended.len(), 80);
        assert_eq!(appended[0].id, "media:5000");
        assert_eq!(appended[0].prev_date, shown[4_999].date);

        // A list that changed order or lost rows is sent whole.
        gallery_state(|s| {
            s.items.remove(0);
        });
        assert!(matches!(view_since(&shown).rows, Rows::All(ref rows) if rows.len() == 5_079));
        gallery_state(|s| *s = GalleryState::default());
    }

    static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn gallery_view_formats_rows_and_prev_dates() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        gallery_state(|s| {
            *s = GalleryState {
                status: Status::Ready,
                album: "bucket:1".into(),
                albums: vec![PhotoAlbum {
                    id: "bucket:1".into(),
                    name: "Camera".into(),
                    count: 2,
                    cover: Some("media:2".into()),
                }],
                items: vec![
                    PhotoItem {
                        id: "media:2".into(),
                        name: "IMG_0002.jpg".into(),
                        date: 1_710_000_000_000,
                        size: 120_000,
                        width: 1920,
                        height: 1080,
                        duration: None,
                        album: Some("bucket:1".into()),
                    },
                    PhotoItem {
                        id: "video:1".into(),
                        name: "VID_0001.mp4".into(),
                        date: 1_709_900_000_000,
                        size: 4_500_000,
                        width: 1280,
                        height: 720,
                        duration: Some(14_500),
                        album: Some("bucket:1".into()),
                    },
                ],
                more: true,
                ..GalleryState::default()
            };
        });

        let v = view();
        assert_eq!(v.status, Status::Ready);
        assert_eq!(v.album, "bucket:1");
        assert!(v.more);
        assert_eq!(all_rows(&v).len(), 2);
        assert_eq!(all_rows(&v)[0].id, "media:2");
        assert_eq!(all_rows(&v)[0].prev_date, 0);
        assert!(!all_rows(&v)[0].is_video);
        assert_eq!(all_rows(&v)[1].id, "video:1");
        assert_eq!(all_rows(&v)[1].prev_date, 1_710_000_000_000);
        assert!(all_rows(&v)[1].is_video);
        assert_eq!(all_rows(&v)[1].duration, 14_500);
        gallery_state(|s| *s = GalleryState::default());
    }

    #[test]
    fn sharing_leaves_only_the_new_files_with_their_real_names() {
        let root = std::env::temp_dir().join(format!("nl-share-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("share");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("old.jpg"), b"old").unwrap();
        let cached = root.join("full-1234.jpg");
        std::fs::write(&cached, b"new").unwrap();
        let moved = root.join("moved.jpg");
        std::fs::write(&moved, b"two").unwrap();
        let missing = root.join("gone.jpg");

        let copied = stage_for_share(
            &dir,
            vec![(cached.clone(), "IMG_1.jpg".into()), (missing, "IMG_2.jpg".into())],
            true,
        );
        assert_eq!(copied, vec![dir.join("IMG_1.jpg")]);
        assert!(!dir.join("old.jpg").exists());
        assert!(cached.exists(), "the viewer's cached copy stays");

        let staged = stage_for_share(&dir, vec![(moved.clone(), "IMG_3.jpg".into())], false);
        assert_eq!(staged, vec![dir.join("IMG_3.jpg")]);
        assert_eq!(std::fs::read(&staged[0]).unwrap(), b"two");
        assert!(!moved.exists(), "a download isn't left behind in Downloads");
        assert!(!dir.join("IMG_1.jpg").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn free_path_picks_unused_numbered_name() {
        let dir = tempfile::tempdir().unwrap();
        let first = free_path(dir.path(), "IMG_1.jpg");
        assert_eq!(first, dir.path().join("IMG_1.jpg"));
        std::fs::write(&first, b"a").unwrap();

        let second = free_path(dir.path(), "IMG_1.jpg");
        assert_eq!(second, dir.path().join("IMG_1 (2).jpg"));
    }

    #[test]
    fn already_in_folder_recognises_direct_and_canonical_matches() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        let file = dir.path().join("video.mp4");
        std::fs::write(&file, b"v").unwrap();
        let canonical = dir.path().canonicalize().ok();
        assert!(already_in_folder(&file, dir.path(), canonical.as_deref()));
        assert!(already_in_folder(&file, dir.path(), None));

        // Lexically different parent (`dir/sub/..`) forces the canonical path branch.
        let via_parent = sub.join("..").join("video.mp4");
        assert!(!already_in_folder(&via_parent, dir.path(), None));
        assert!(already_in_folder(&via_parent, dir.path(), canonical.as_deref()));

        let other = tempfile::tempdir().unwrap();
        let other_canonical = other.path().canonicalize().ok();
        assert!(!already_in_folder(&file, other.path(), other_canonical.as_deref()));
    }

    #[test]
    fn drag_staging_uses_real_sanitized_filename() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(sanitize_drag_filename("IMG_20261009.jpg", "jpg"), "IMG_20261009.jpg");
        assert_eq!(sanitize_drag_filename("DCIM/Camera/shot:1?.png", "jpg"), "shot_1_.png");
        assert_eq!(sanitize_drag_filename("CON", "jpg"), "_CON.jpg");
        assert_eq!(sanitize_drag_filename("   ", "png"), "photo.png");

        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("full-deadbeef.jpg");
        std::fs::write(&src, b"full-res-bytes").unwrap();
        let thumb = dir.path().join("thumb-deadbeef.jpg");
        std::fs::write(&thumb, b"thumb-bytes").unwrap();

        gallery_state(|s| {
            *s = GalleryState {
                items: vec![
                    PhotoItem {
                        id: "media:10".into(),
                        name: "IMG_20261009_1422.jpg".into(),
                        date: 1_710_000_000_000,
                        size: 14,
                        width: 4000,
                        height: 3000,
                        duration: None,
                        album: None,
                    },
                    PhotoItem {
                        id: "media:11".into(),
                        name: "IMG_20261009_1423.jpg".into(),
                        date: 1_710_000_000_000,
                        size: 11,
                        width: 4000,
                        height: 3000,
                        duration: None,
                        album: None,
                    },
                ],
                ..GalleryState::default()
            };
            s.full_files.insert("media:10".into(), src.clone());
            s.thumbs.insert("media:11".into(), thumb.clone());
        });

        let drag_dir = dir.path().join("drag");
        let staged_full = stage_for_drag_in("media:10", &drag_dir).expect("staged full");
        assert_eq!(staged_full.file_name().unwrap().to_str().unwrap(), "IMG_20261009_1422.jpg");
        assert_eq!(std::fs::read(&staged_full).unwrap(), b"full-res-bytes");

        let staged_thumb = stage_for_drag_in("media:11", &drag_dir).expect("staged thumb fallback");
        assert_eq!(staged_thumb.file_name().unwrap().to_str().unwrap(), "IMG_20261009_1423 (preview).jpg");
        assert_eq!(std::fs::read(&staged_thumb).unwrap(), b"thumb-bytes");

        gallery_state(|s| *s = GalleryState::default());
    }

    #[test]
    fn scale_10000_photos_in_gallery_sorts_and_queries_smoothly() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let total = 10_000usize;
        let base_date = 1_728_000_000_000i64;
        let albums = vec![
            PhotoAlbum {
                id: "bucket:camera".into(),
                name: "Camera".into(),
                count: 5_000,
                cover: Some("media:0".into()),
            },
            PhotoAlbum {
                id: "bucket:screenshots".into(),
                name: "Screenshots".into(),
                count: 3_000,
                cover: Some("media:1".into()),
            },
            PhotoAlbum {
                id: "bucket:downloads".into(),
                name: "Downloads".into(),
                count: 2_000,
                cover: Some("media:2".into()),
            },
        ];

        let items: Vec<PhotoItem> = (0..total)
            .map(|i| {
                let day_offset = (i as i64 / 50) * 86_400_000;
                let within_day = (i as i64 % 50) * 60_000;
                let date = base_date - day_offset - within_day;
                let is_video = i % 20 == 0;
                let album_id = match i % 10 {
                    0..=4 => "bucket:camera",
                    5..=7 => "bucket:screenshots",
                    _ => "bucket:downloads",
                };
                PhotoItem {
                    id: if is_video { format!("video:{i}") } else { format!("media:{i}") },
                    name: if is_video { format!("VID_{i:05}.mp4") } else { format!("IMG_{i:05}.jpg") },
                    date,
                    size: 2_500_000 + (i as u64 * 128),
                    width: 4032,
                    height: 3024,
                    duration: is_video.then_some(15_000),
                    album: Some(album_id.into()),
                }
            })
            .collect();

        let start = Instant::now();
        gallery_state(|s| {
            *s = GalleryState {
                status: Status::Ready,
                album: String::new(),
                albums,
                items,
                more: false,
                ..GalleryState::default()
            };
        });

        let v = view();
        let camera_count = all_rows(&v).iter().filter(|r| r.album == "bucket:camera").count();
        let video_count = all_rows(&v).iter().filter(|r| r.is_video).count();
        let day_boundaries = all_rows(&v)
            .iter()
            .filter(|r| r.prev_date == 0 || (r.prev_date / 86_400_000) != (r.date / 86_400_000))
            .count();
        let elapsed = start.elapsed();

        assert_eq!(all_rows(&v).len(), total);
        assert_eq!(camera_count, 5_000);
        assert_eq!(video_count, 500);
        assert!(day_boundaries >= 200, "expected >= 200 day groups, got {day_boundaries}");
        assert!(
            elapsed < Duration::from_millis(150),
            "10,000-photo gallery view and query took {:?}, expected < 150ms",
            elapsed
        );

        // Clean up the static gallery state so tests stay bounded in memory.
        gallery_state(|s| *s = GalleryState::default());
    }

    #[test]
    fn grid_thumbs_drain_ahead_of_album_covers_and_pipeline_slots_scale() {
        let mut s =
            GalleryState { device: Some(DeviceId([1u8; 32])), generation: 7, ..GalleryState::default() };
        s.wanted_album_thumbs.push_back("album:1".into());
        s.wanted_album_thumbs.push_back("album:2".into());
        for i in 0..30 {
            s.wanted_thumbs.push_back(format!("media:{i}"));
        }

        // Total 32 items -> ceil(32/24) = 2 pipeline slots.
        assert_eq!(take_thumb_worker_slot(&mut s), Some((s.device.unwrap(), 7)));
        assert_eq!(take_thumb_worker_slot(&mut s), Some((s.device.unwrap(), 7)));
        assert_eq!(take_thumb_worker_slot(&mut s), None);

        // First batch of 24 comes strictly from visible grid tiles.
        let batch1 = drain_thumb_batch(&mut s, THUMB_BATCH);
        assert_eq!(batch1.len(), THUMB_BATCH);
        assert!(batch1.iter().all(|id| id.starts_with("media:")));

        // Next batch drains the remaining 6 grid tiles first, then the 2 album covers.
        let batch2 = drain_thumb_batch(&mut s, THUMB_BATCH);
        assert_eq!(batch2.len(), 8);
        assert!(batch2[..6].iter().all(|id| id.starts_with("media:")));
        assert_eq!(&batch2[6..], ["album:1", "album:2"]);
    }

    #[test]
    fn open_device_skips_reload_only_when_loaded_or_loading_for_same_device() {
        let dev = DeviceId([2u8; 32]);
        let other = DeviceId([3u8; 32]);

        let ready_with_items = GalleryState {
            device: Some(dev),
            status: Status::Ready,
            items: vec![photo(0)],
            ..Default::default()
        };
        assert!(should_skip_reload(&ready_with_items, dev));
        assert!(!should_skip_reload(&ready_with_items, other));

        let loading = GalleryState { device: Some(dev), status: Status::Loading, ..Default::default() };
        assert!(should_skip_reload(&loading, dev));

        let failed = GalleryState {
            device: Some(dev),
            status: Status::Failed,
            items: vec![photo(0)],
            ..Default::default()
        };
        assert!(!should_skip_reload(&failed, dev));

        let offline = GalleryState {
            device: Some(dev),
            status: Status::Offline,
            items: vec![photo(0)],
            ..Default::default()
        };
        assert!(!should_skip_reload(&offline, dev));

        let empty_ready = GalleryState { device: Some(dev), status: Status::Ready, ..Default::default() };
        assert!(!should_skip_reload(&empty_ready, dev));
    }

    #[test]
    fn open_item_deduplicates_in_flight_requests_and_reuses_cached_file() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dev = DeviceId([4u8; 32]);
        let dir = tempfile::tempdir().unwrap();
        let cached = dir.path().join("VID_0001.mp4");
        std::fs::write(&cached, b"video-bytes").unwrap();

        state(|s| *s = State::default());
        gallery_state(|s| {
            *s = GalleryState::default();
        });

        // No device selected: must not stick in `saving`.
        assert_eq!(prepare_open("video:1"), OpenAction::Busy);
        assert!(gallery_state(|s| !s.saving && s.busy_item.is_none()));

        gallery_state(|s| s.device = Some(dev));
        assert_eq!(prepare_open("video:1"), OpenAction::Fetch(dev));
        assert!(gallery_state(|s| s.saving && s.busy_item.as_deref() == Some("video:1")));

        // Repeated clicks while downloading are ignored.
        assert_eq!(prepare_open("video:1"), OpenAction::Busy);

        // Even if `saving` cleared (e.g. after switching devices), a still-pending
        // open transfer for the same item prevents starting a duplicate fetch.
        clear_open_busy("video:1");
        assert!(gallery_state(|s| !s.saving && s.busy_item.is_none()));
        state(|s| {
            s.pending.insert("tx-1".into(), Intent::Open { item_id: Some("video:1".into()) });
        });
        assert_eq!(prepare_open("video:1"), OpenAction::Busy);

        // Once the file is present locally, opening reuses it without fetching.
        state(|s| *s = State::default());
        gallery_state(|s| {
            s.full_files.insert("video:1".into(), cached.clone());
        });
        assert_eq!(prepare_open("video:1"), OpenAction::Cached(cached));

        state(|s| *s = State::default());
        gallery_state(|s| *s = GalleryState::default());
    }

    #[test]
    fn clear_device_cache_removes_only_target_device_and_resets_gallery() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dev_a = DeviceId([7u8; 32]);
        let dev_b = DeviceId([8u8; 32]);

        let tmp = tempfile::tempdir().unwrap();
        let cache_root = tmp.path().join("photos-thumbs");
        let images_dir = tmp.path().join("images");
        let drag_dir = tmp.path().join("drag");
        std::fs::create_dir_all(cache_root.join(dev_a.to_string())).unwrap();
        std::fs::create_dir_all(cache_root.join(dev_b.to_string())).unwrap();
        std::fs::create_dir_all(&images_dir).unwrap();
        std::fs::create_dir_all(&drag_dir).unwrap();

        std::fs::write(cache_root.join(dev_a.to_string()).join("thumb-1.jpg"), b"a").unwrap();
        std::fs::write(cache_root.join(dev_b.to_string()).join("thumb-2.jpg"), b"b").unwrap();
        let preview_a = images_dir.join(format!("photo-{dev_a}-0001.jpg"));
        let preview_b = images_dir.join(format!("photo-{dev_b}-0002.jpg"));
        std::fs::write(&preview_a, b"pa").unwrap();
        std::fs::write(&preview_b, b"pb").unwrap();
        std::fs::write(drag_dir.join("staged.jpg"), b"d").unwrap();

        gallery_state(|s| {
            *s = GalleryState {
                device: Some(dev_a),
                status: Status::Ready,
                items: vec![photo(1)],
                albums: vec![PhotoAlbum { id: "cam".into(), name: "Camera".into(), count: 1, cover: None }],
                thumbs: HashMap::from([("media:1".into(), PathBuf::from("thumb-1.jpg"))]),
                more: true,
                generation: 4,
                ..GalleryState::default()
            };
        });

        assert!(gallery_state(|s| reset_gallery_for_offline(s, dev_a)));
        assert!(gallery_state(|s| !reset_gallery_for_offline(s, dev_b)));
        gallery_state(|s| {
            assert_eq!(s.device, Some(dev_a));
            assert_eq!(s.status, Status::Offline);
            assert!(s.items.is_empty());
            assert!(s.albums.is_empty());
            assert!(s.thumbs.is_empty());
            assert!(!s.more);
            assert_eq!(s.generation, 5);
        });

        // While another device remains online, drag staging must stay untouched.
        clear_device_disk_cache_at(&cache_root, &images_dir, None, dev_a);
        assert!(!cache_root.join(dev_a.to_string()).exists());
        assert!(cache_root.join(dev_b.to_string()).join("thumb-2.jpg").exists());
        assert!(!preview_a.exists());
        assert!(preview_b.exists());
        assert!(drag_dir.join("staged.jpg").exists());

        // When no device remains online, drag staging is cleared too.
        clear_device_disk_cache_at(&cache_root, &images_dir, Some(&drag_dir), dev_b);
        assert!(!drag_dir.exists());

        // Generation changes alone must keep writing thumbnails to disk unless
        // clear-on-disconnect is on AND the device is offline.
        assert!(!should_skip_disk_thumb_write(false, false));
        assert!(!should_skip_disk_thumb_write(false, true));
        assert!(!should_skip_disk_thumb_write(true, false));
        assert!(should_skip_disk_thumb_write(true, true));

        // Startup cleanup clears leftover caches under data_dir before core_host starts.
        let startup_data = tmp.path().join("startup");
        std::fs::create_dir_all(startup_data.join("cache").join("photos-thumbs").join(dev_a.to_string()))
            .unwrap();
        std::fs::create_dir_all(startup_data.join("cache").join("photos").join("drag")).unwrap();
        std::fs::create_dir_all(startup_data.join("cache").join("images")).unwrap();
        std::fs::write(
            startup_data.join("cache").join("photos-thumbs").join(dev_a.to_string()).join("thumb-9.jpg"),
            b"t",
        )
        .unwrap();
        std::fs::write(startup_data.join("cache").join("photos").join("drag").join("x.jpg"), b"d").unwrap();
        std::fs::write(startup_data.join("cache").join("images").join("photo-stale.jpg"), b"p").unwrap();
        std::fs::write(startup_data.join("cache").join("images").join("app-icon.png"), b"a").unwrap();
        clear_cache_at(&startup_data);
        assert!(!startup_data.join("cache").join("photos-thumbs").exists());
        assert!(!startup_data.join("cache").join("photos").join("drag").exists());
        assert!(!startup_data.join("cache").join("images").join("photo-stale.jpg").exists());
        assert!(startup_data.join("cache").join("images").join("app-icon.png").exists());

        gallery_state(|s| *s = GalleryState::default());
    }

    #[test]
    fn finished_download_stays_visible_until_dismissed_and_never_blocks_new_work() {
        let phone = DeviceId([7; 32]);
        let dir = PathBuf::from("/tmp/nectarlink-photos-test");
        let saved = vec![dir.join("IMG_1.jpg"), dir.join("IMG_2.jpg")];
        let job = GalleryDownload {
            phone,
            ids: vec!["media:1".into(), "media:2".into()],
            completed: 2,
            processed: 2,
            folder: Some(dir.clone()),
            moving: false,
            saved_paths: saved.clone(),
            rotation_quarter_turns: 0,
        };

        // While running, the download is active and cannot be dismissed.
        let mut state = GalleryState { download: Some(job.progress("tx-1")), ..GalleryState::default() };
        assert!(state.has_active_download());
        assert_eq!(state.download.as_ref().unwrap()["done"], false);
        assert!(!dismiss_finished_download(&mut state));
        assert!(state.download.is_some());

        // When finished, the card payload remains populated with done=true and
        // canShowFiles=true, while has_active_download() becomes false so new
        // saves/copies aren't blocked.
        state.download = Some(job.finished(false, None));
        state.finished_download = Some((dir, saved));
        assert!(!state.has_active_download());
        let done = state.download.as_ref().unwrap();
        assert_eq!(done["done"], true);
        assert_eq!(done["stopped"], false);
        assert_eq!(done["completed"], 2);
        assert_eq!(done["total"], 2);
        assert_eq!(done["canShowFiles"], true);
        assert_eq!(done["statusText"], "");

        // Dismissing clears both the card payload and saved file paths.
        assert!(dismiss_finished_download(&mut state));
        assert!(state.download.is_none());
        assert!(state.finished_download.is_none());
        assert!(!dismiss_finished_download(&mut state));
    }

    #[cfg(windows)]
    #[test]
    fn rotated_clipboard_staging_leaves_source_intact_and_rotates_bitmap() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("wide.png");
        let wide = crate::platform::image::Bitmap { width: 4, height: 2, bgra: [255, 0, 0, 255].repeat(8) };
        let png = crate::platform::image::encode_png(&wide).unwrap();
        std::fs::write(&src, &png).unwrap();

        let (_tmp, paths, dib) = stage_clipboard_files(std::slice::from_ref(&src), 1).expect("staged");
        assert_eq!(paths.len(), 1);
        // Non-JPEG file bytes stay untouched.
        assert_eq!(std::fs::read(&paths[0]).unwrap(), png);
        assert_eq!(std::fs::read(&src).unwrap(), png);
        // Clipboard DIBv5 bitmap is rotated 90° CW: 4x2 -> 2x4.
        let dib = dib.expect("dibv5");
        let decoded =
            crate::platform::image::decode(&crate::platform::image::bmp_from_dib(&dib).unwrap()).unwrap();
        assert_eq!((decoded.width, decoded.height), (2, 4));
    }

    #[cfg(windows)]
    #[test]
    fn rotated_clipboard_staging_patches_jpeg_exif_without_touching_source() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("photo.jpg");
        // Minimal JPEG (SOI + SOS + dummy scan + EOI); WIC won't decode pixels,
        // but file staging still copies (not hard-links) and patches EXIF cleanly.
        let bare_jpeg =
            [0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0xAA, 0xBB, 0xFF, 0xD9];
        std::fs::write(&src, bare_jpeg).unwrap();

        let (_tmp, paths, _dib) = stage_clipboard_files(std::slice::from_ref(&src), 1).expect("staged");
        assert_eq!(paths.len(), 1);
        assert_eq!(std::fs::read(&src).unwrap(), bare_jpeg, "source file must remain untouched");
        assert_eq!(crate::photo_exif::read_jpeg_orientation(&std::fs::read(&paths[0]).unwrap()), Some(6));
    }
}
