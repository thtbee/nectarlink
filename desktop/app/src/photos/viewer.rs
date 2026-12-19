// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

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
pub(super) fn known_formats() -> &'static [String] {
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
pub(super) fn can_show(name: &str, formats: &[String]) -> bool {
    formats.is_empty() || formats.contains(&extension_of(name))
}

/// How a file that came for the viewer is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ViewedAs {
    /// The photo as it is, which this PC shows.
    Full,
    /// The photo as it is, in a format this PC can't show.
    FullUnshown,
    /// A JPEG the phone made of it to show here (#559), never taken for the photo.
    Shown,
}

/// What `received` is, for the photo called `name` (`None`: no longer listed).
/// A phone only renames a photo when it makes a JPEG of it to show.
pub(super) fn viewed_as(name: Option<&str>, received: &Path, formats: &[String]) -> ViewedAs {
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
pub(super) enum OpenAction {
    Cached(PathBuf),
    Fetch(DeviceId),
    Busy,
}

pub(super) fn prepare_open(id: &str) -> OpenAction {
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

pub(super) fn clear_open_busy(id: &str) {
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
