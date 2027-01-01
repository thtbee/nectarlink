// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
use nectarlink_protocol::capabilities as cap;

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

/// Saves to the save folder, then moves the originals to the phone's trash.
/// One photo turned in the viewer keeps its `quarter_turns` in the copy, as
/// [`save_rotated`] does.
pub fn move_items(ids: Vec<String>, phone: DeviceId, quarter_turns: i32) -> bool {
    let Some(node) = core_host::node() else { return false };
    if let Some(why) = why_not_move(|cap| node.peer_offers(phone, cap)) {
        show_message(why);
        return false;
    }
    let turns = if ids.len() == 1 { crate::photo_exif::normalize_quarter_turns(quarter_turns) } else { 0 };
    download_items(ids, None, Some(phone), turns)
}

/// Why a phone that offers these can't have its photos moved, said before anything is
/// copied; `None` when it can.
pub(super) fn why_not_move(offers: impl Fn(&str) -> bool) -> Option<String> {
    if !offers(cap::PHOTOS_TRASH_CHECK) {
        return Some(tr!(
            "Photos",
            "Update NectarLink on the phone to move originals. You can still save a copy."
        ));
    }
    // Android blanked the place in what it sends, and Move would trash the only whole one.
    // Phone apps before 0.1.8 never say they send it.
    if !offers(cap::PHOTOS_PLACE) {
        return Some(tr!(
            "Photos",
            "The phone kept them: the copies would lose the place they were taken. Update NectarLink on the phone and open it. If Photos in its settings shows Allow, tap that."
        ));
    }
    // A phone from Google Play asks before it moves them to the trash (photos.delete.ask):
    // the copies are saved first, then the phone asks.
    if !offers(cap::PHOTOS_TRASH) && !offers(cap::PHOTOS_DELETE_ASK) {
        return Some(tr!(
            "Photos",
            "The phone kept them. Deleting from the PC needs All files access on the phone (Android 11 or later)."
        ));
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GalleryDownload {
    pub(super) phone: DeviceId,
    pub(super) ids: Vec<String>,
    pub(super) completed: usize,
    pub(super) processed: usize,
    pub(super) folder: Option<PathBuf>,
    pub(super) moving: bool,
    pub(super) saved_paths: Vec<PathBuf>,
    pub(super) rotation_quarter_turns: u8,
}

impl GalleryDownload {
    pub(super) fn next_batch(&self) -> &[String] {
        let limit = nectarlink_protocol::messages::photos::MAX_GET_ITEMS;
        &self.ids[self.processed..(self.processed + limit).min(self.ids.len())]
    }

    pub(super) fn destination_folder(&self) -> PathBuf {
        self.folder.clone().unwrap_or_else(core_host::downloads_dir)
    }

    pub(super) fn progress(&self, transfer: &str) -> Value {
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

    pub(super) fn finished(&self, stopped: bool, status_text: Option<&str>) -> Value {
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

pub(super) fn request_gallery_batch(job: GalleryDownload) {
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

pub(super) fn stop_gallery_download(job: &GalleryDownload) {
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

pub(super) fn finish_gallery_download(
    job: &GalleryDownload,
    stopped: bool,
    status_text: Option<&str>,
    message: String,
) {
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

pub(super) fn dismiss_finished_download(s: &mut GalleryState) -> bool {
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

pub(super) fn trash_after_save(job: GalleryDownload, folder: String) {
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
