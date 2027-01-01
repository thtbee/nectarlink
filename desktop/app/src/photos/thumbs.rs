// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(crate) fn thumb_path(device: DeviceId, id: &str) -> PathBuf {
    thumbs_dir(device).join(format!("thumb-{}.jpg", cache_key(device, id)))
}

pub(crate) fn write_thumb(device: DeviceId, id: &str, jpeg: &[u8]) -> Option<PathBuf> {
    if !crate::icons::is_picture(jpeg) {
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

pub(super) fn populate_disk_thumbs(device: DeviceId, ids: impl IntoIterator<Item = String>) {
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

/// Requests a thumbnail for `id` (called by visible tiles in `GridView`).
pub fn need_thumb(id: String) {
    enqueue_thumb(id, false);
}

pub(super) fn need_album_thumb(id: String) {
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

pub(super) fn take_thumb_worker_slot(s: &mut GalleryState) -> Option<(DeviceId, u64)> {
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

pub(super) fn spawn_thumb_workers() {
    while let Some((device, generation)) = gallery_state(take_thumb_worker_slot) {
        pump_thumbs(device, generation);
    }
}

pub(super) fn drain_thumb_batch(s: &mut GalleryState, max: usize) -> Vec<String> {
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
                    // Gone in the middle of it: wanted still, once it's back.
                    let gone = matches!(e, Error::Offline | Error::Timeout);
                    gallery_state(|s| {
                        if s.device == Some(device) && s.generation == generation {
                            give_back_thumbs(s, batch, gone);
                        }
                        s.active_thumb_rpcs = s.active_thumb_rpcs.saturating_sub(1);
                        s.in_flight_thumbs = s.in_flight_thumbs.saturating_sub(1);
                    });
                    if !gone {
                        spawn_thumb_workers();
                    }
                    return;
                }
            }
        }
    });
}

/// Thumbnails that didn't come: asked for again first when the phone is back,
/// or not at all when it answered that it can't.
pub(super) fn give_back_thumbs(s: &mut GalleryState, batch: Vec<String>, gone: bool) {
    if gone {
        for id in batch.into_iter().rev() {
            if !s.wanted_thumbs.contains(&id) {
                s.wanted_thumbs.push_front(id);
            }
        }
    } else {
        s.failed_thumbs.extend(batch);
    }
}

pub(super) fn should_skip_disk_thumb_write(clear_on_disconnect: bool, is_offline: bool) -> bool {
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
        if let Some(cached) = cached_full(s.device?, &id) {
            s.full_files.insert(id.clone(), cached);
            return None;
        }
        s.busy_item = Some(id.clone());
        s.device
    }) else {
        gallery_changed();
        return;
    };
    gallery_changed();
    core_host::spawn(async move {
        if let Err(e) = bring_full(device, id).await {
            tracing::debug!(error = %e, "can't fetch full photo for viewer");
        }
    });
}

/// Asks `device` for the photo or video `id` as it is, for the cache.
pub(super) async fn bring_full(device: DeviceId, id: String) -> Result<(), Error> {
    let fetched = match core_host::node() {
        Some(node) => node.fetch_photo(device, id.clone()).await,
        None => Err(Error::Offline),
    };
    match fetched {
        Ok(transfer) => {
            asked(transfer, Intent::View { device, item_id: id, to_show: false });
            Ok(())
        }
        Err(e) => {
            gallery_state(|s| {
                if s.busy_item.as_deref() == Some(id.as_str()) {
                    s.busy_item = None;
                }
            });
            gallery_changed();
            Err(e)
        }
    }
}
