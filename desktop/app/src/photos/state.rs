// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// What the user wants done with a transfer bringing one or more photos/videos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Intent {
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
pub(super) struct State {
    /// Transfers bringing photos the user asked for.
    pub(super) pending: HashMap<String, Intent>,
    /// Transfers whose completion is handled here (so `transfers.rs` suppresses
    /// its generic "saved in Downloads" toast).
    pub(super) handled: HashMap<String, Instant>,
    /// Transfers that bring a file the user doesn't keep (the viewer's, or
    /// one only for the clipboard): not listed with the others.
    private: HashMap<String, Instant>,
    /// Incoming transfers that finished lately, in case one finishes
    /// before the phone's answer says which it was.
    pub(super) finished: HashMap<String, (Instant, DeviceId, Ended)>,
}

/// How an incoming transfer ended.
#[derive(Debug, Clone)]
pub(super) enum Ended {
    Saved(Vec<PathBuf>),
    Failed,
    /// Cancelled on either side: a gallery save stops instead of going on.
    Cancelled,
}

impl Ended {
    pub(super) fn files(&self) -> Option<&[PathBuf]> {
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

pub(super) fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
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
        NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } => {
            resume_held_download(*device);
            if Some(*device) != page_device {
                return;
            }
            // What couldn't be fetched while it was away can be now.
            let ready = gallery_state(|s| {
                s.failed_thumbs.clear();
                let ready = s.status == Status::Ready;
                if !ready {
                    s.status = Status::Loading;
                }
                ready
            });
            if ready {
                spawn_thumb_workers();
            } else {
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
            if let Some(job) = gallery_state(|s| s.held.take_if(|job| job.phone == *device)) {
                stop_gallery_download(&job);
            }
            if Some(*device) == page_device {
                gallery_state(|g| {
                    let download = g.download.take();
                    let held = g.held.take();
                    let finished_download = g.finished_download.take();
                    let save_folder = g.save_folder.take();
                    let generation = g.generation.wrapping_add(1);
                    let in_flight_thumbs = g.in_flight_thumbs;
                    let active_thumb_rpcs = g.active_thumb_rpcs;
                    *g = GalleryState {
                        download,
                        held,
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

/// Whether this transfer brings a file the user doesn't keep, so it isn't
/// listed with the other transfers.
pub fn is_private(transfer_id: &str) -> bool {
    state(|s| s.private.contains_key(transfer_id))
}

/// Whether this transfer brings a photo the user asked to open, copy, view, or
/// save from the gallery, so the usual "saved" toast notification isn't wanted.
pub fn handles(transfer_id: &str) -> bool {
    state(|s| {
        s.handled.contains_key(transfer_id)
            || s.pending.get(transfer_id).is_some_and(|intent| *intent != Intent::ToastSave)
    })
}

pub(super) fn show(device: DeviceId, photo: &Photo) {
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
    if !crate::icons::is_picture(&photo.thumb) {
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

pub(super) fn asked(transfer: String, intent: Intent) {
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
        deliver(id, device, intent, ended);
    }
}

pub(super) fn finished(t: &Transfer) {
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
                s.finished.retain(|_, (at, _, _)| now.duration_since(*at) < KEEP_FINISHED);
                s.finished.insert(t.id.clone(), (now, t.device, ended.clone()));
                None
            }
        }
    });
    if let Some(intent) = intent {
        deliver(t.id.clone(), t.device, intent, ended);
    }
}
