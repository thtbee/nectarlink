// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- The tray ----

/// Opens the tray in mirror window `key`: its phone's latest photos and
/// files are listed (the ones it allows), and what's on its way for
/// another window is cancelled.
pub fn open(key: &str) {
    let Some(window) = Window::parse(key) else { return };
    let stopped = state(|s| {
        let stopped =
            if s.tray.as_ref().is_some_and(|t| t.window != window) { s.stop(None) } else { Vec::new() };
        s.generation = s.generation.wrapping_add(1);
        s.tray = Some(Tray {
            window,
            generation: s.generation,
            photos: Listing::default(),
            files: Listing::default(),
            thumbs: HashSet::new(),
        });
        s.problem.clear();
        stopped
    });
    cancel(stopped);
    prune_soon();
    load();
    changed();
}

/// The tray in window `key` closed (or its window did): what's on its way
/// is cancelled; what's here stays for a while, ready for the next drag.
pub fn close(key: &str) {
    let stopped = state(|s| {
        if s.tray.as_ref().is_none_or(|t| t.window.key() != key) {
            return None;
        }
        s.tray = None;
        s.generation = s.generation.wrapping_add(1);
        s.problem.clear();
        Some(s.stop(None))
    });
    if let Some(stopped) = stopped {
        cancel(stopped);
        changed();
    }
}

/// Lists what isn't listed yet (or failed to), as the phone allows.
pub fn load() {
    let Some(device) = state(|s| s.tray.as_ref().map(|t| t.window.device)) else { return };
    let (online, photos_gate, files_gate) = gates(device);
    if !online {
        return;
    }
    if photos_gate.is_none() {
        load_photos();
    }
    if files_gate.is_none() {
        load_files();
    }
}

fn photos_of(tray: &mut Tray) -> &mut Listing {
    &mut tray.photos
}

fn files_of(tray: &mut Tray) -> &mut Listing {
    &mut tray.files
}

/// The tray's phone and generation, if `listing` should be (re)loaded; it's
/// marked loading.
fn begin_listing(pick: fn(&mut Tray) -> &mut Listing) -> Option<(DeviceId, u64)> {
    state(|s| {
        let tray = s.tray.as_mut()?;
        let (device, generation) = (tray.window.device, tray.generation);
        let listing = pick(tray);
        if matches!(listing.status, Status::Loading | Status::Ready) {
            return None;
        }
        listing.status = Status::Loading;
        Some((device, generation))
    })
}

fn load_photos() {
    let Some((device, generation)) = begin_listing(photos_of) else { return };
    let Some(node) = core_host::node() else {
        listed(generation, photos_of, Err(Error::Offline));
        return;
    };
    core_host::spawn(async move {
        let result = photos::list(&node, device, None, None, PHOTOS_LISTED).await;
        let ids: Vec<String> =
            result.as_ref().map(|page| page.iter().map(|p| p.id.clone()).collect()).unwrap_or_default();
        if !listed(generation, photos_of, result.map(|page| photo_items(&page))) {
            return;
        }
        fetch_thumbs(&node, device, generation, ids).await;
    });
}

pub(super) fn photo_items(page: &[PhotoItem]) -> Vec<Item> {
    page.iter()
        .map(|p| Item {
            key: key_of(Kind::Photo, &p.id),
            name: p.name.clone(),
            size: p.size,
            video: p.duration.is_some(),
        })
        .collect()
}

fn load_files() {
    let Some((device, generation)) = begin_listing(files_of) else { return };
    let Some(node) = core_host::node() else {
        listed(generation, files_of, Err(Error::Offline));
        return;
    };
    core_host::spawn(async move {
        let result = match node.storage_list(device, DOWNLOADS).await {
            // A phone without a Download folder has nothing in it.
            Err(Error::NotFound) => Ok(Vec::new()),
            other => other,
        };
        listed(generation, files_of, result.map(|entries| file_items(DOWNLOADS, entries)));
    });
}

/// The newest files of `folder` (not its folders, nor hidden or unfinished
/// ones), newest first.
pub(super) fn file_items(folder: &str, mut entries: Vec<StorageEntry>) -> Vec<Item> {
    entries.retain(|e| !e.is_dir && !e.name.starts_with('.'));
    entries.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
    entries
        .into_iter()
        .take(FILES_LISTED)
        .map(|e| Item {
            key: key_of(Kind::File, &format!("{folder}/{}", e.name)),
            name: e.name,
            size: e.size,
            video: false,
        })
        .collect()
}

/// A listing came: whether it's still the tray's.
pub(super) fn listed(
    generation: u64,
    pick: fn(&mut Tray) -> &mut Listing,
    result: Result<Vec<Item>, Error>,
) -> bool {
    let applied = state(|s| {
        let Some(tray) = s.tray.as_mut().filter(|t| t.generation == generation) else { return false };
        let listing = pick(tray);
        match result {
            Ok(items) => {
                listing.items = items;
                listing.status = Status::Ready;
            }
            Err(e) => {
                tracing::debug!(error = %e, "can't list the phone's files for the mirror tray");
                listing.status = Status::of(&e);
            }
        }
        true
    });
    if applied {
        changed();
    }
    applied
}

/// Brings the thumbnails not on disk yet, a batch at a time.
async fn fetch_thumbs(node: &Node, device: DeviceId, generation: u64, ids: Vec<String>) {
    let (here, missing): (Vec<String>, Vec<String>) =
        ids.into_iter().partition(|id| photos::thumb_path(device, id).exists());
    let current = state(|s| match s.tray.as_mut().filter(|t| t.generation == generation) {
        Some(tray) => {
            tray.thumbs.extend(here);
            true
        }
        None => false,
    });
    if !current {
        return;
    }
    changed();
    for batch in missing.chunks(THUMB_BATCH) {
        if state(|s| s.tray.as_ref().is_none_or(|t| t.generation != generation)) {
            return;
        }
        let thumbs = match node.photo_thumbs(device, batch.to_vec()).await {
            Ok(thumbs) => thumbs,
            Err(e) => {
                tracing::debug!(error = %e, "can't fetch thumbnails for the mirror tray");
                return;
            }
        };
        let saved: Vec<String> = thumbs
            .into_iter()
            .filter(|t| photos::write_thumb(device, &t.id, &t.data).is_some())
            .map(|t| t.id)
            .collect();
        state(|s| {
            if let Some(tray) = s.tray.as_mut().filter(|t| t.generation == generation) {
                tray.thumbs.extend(saved);
            }
        });
        changed();
    }
}
