// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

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

pub(super) fn thumbs_dir(device: DeviceId) -> PathBuf {
    photos_cache_root().join(device.to_string())
}

/// How much the gallery keeps on disk per phone: thumbnails, and full
/// photos opened in the viewer. The least recently written go first.
const THUMBS_BUDGET: u64 = 64 << 20;
const FULL_BUDGET: u64 = 512 << 20;

/// Retention limits for cached photos: 30 days, and a number of files that
/// thumbnails (small, thousands of them) and full photos each have.
pub const MAX_PHOTO_CACHE_AGE_SECS: u64 = 30 * 86_400;
const MAX_THUMB_FILES: usize = 4_000;
const MAX_FULL_FILES: usize = 500;

/// Whether a cached file is a thumbnail, not a photo opened in the viewer.
fn is_thumb(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("thumb-"))
}

/// The files of `newest_first` past what's kept of each kind.
pub(super) fn over_the_limit(newest_first: &[PathBuf], thumbs: usize, full: usize) -> Vec<PathBuf> {
    let (mut thumbs, mut full) = (thumbs, full);
    newest_first
        .iter()
        .filter(|path| {
            let left = if is_thumb(path) { &mut thumbs } else { &mut full };
            let over = *left == 0;
            *left = left.saturating_sub(1);
            over
        })
        .cloned()
        .collect()
}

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
/// file caps, and per-phone byte budgets.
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

    // 2. Enforce the file caps across all phones (newest first).
    all_files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let paths: Vec<PathBuf> = all_files.into_iter().map(|(_, _, path)| path).collect();
    for path in over_the_limit(&paths, MAX_THUMB_FILES, MAX_FULL_FILES) {
        let _ = std::fs::remove_file(path);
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
            .partition(|(_, _, path)| is_thumb(path));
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

/// Deletes all cached photo thumbnails, copies made for a drag, and toast previews
/// under `data_dir` on disk (used both by [`clear_cache`] and at startup before
/// `core_host::start` runs).
pub fn clear_cache_at(data_dir: &Path) {
    let cache = data_dir.join("cache");
    let _ = std::fs::remove_dir_all(cache.join("photos-thumbs"));
    crate::drag_files::clean_up_at(data_dir);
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

pub(super) fn reset_gallery_for_offline(s: &mut GalleryState, device: DeviceId) -> bool {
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

pub(super) fn clear_device_disk_cache_at(cache_root: &Path, images_dir: &Path, device: DeviceId) {
    let _ = std::fs::remove_dir_all(cache_root.join(device.to_string()));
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
    let any_online =
        core_host::host().hub.read(|s| s.devices.iter().any(|d| matches!(d.link, LinkState::Online { .. })));
    let _ = std::thread::Builder::new().name("photos-clear-device".into()).spawn(move || {
        clear_device_disk_cache_at(&cache_root, &images_dir, device);
        if !any_online {
            crate::drag_files::clean_up();
        }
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
    let _ = std::thread::Builder::new().name("photos-clear-offline".into()).spawn(move || {
        if !any_online {
            crate::drag_files::clean_up();
        }
        for device in offline {
            crate::phone_files::clear_thumbnails(Some(device));
            clear_device_disk_cache_at(&cache_root, &images_dir, device);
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
