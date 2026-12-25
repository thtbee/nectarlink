// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Thumbnails ----

/// How long a thumbnail that didn't come is left alone.
const THUMB_AGAIN_AFTER: Duration = Duration::from_secs(20);

/// Returns the loaded `file:` URL for `path` in the current folder, or `""`.
pub fn thumb_for(path: &str) -> String {
    state(|s| s.thumbs.get(path).map(|(_, _, url)| url.clone()).unwrap_or_default())
}

/// Requests a thumbnail for a visible row at `path`. Returns its `file:` URL
/// immediately when already loaded; otherwise queues a coalesced fetch
/// (up to 4 in flight per phone, skipped while relayed/away or unsupported) and
/// bumps `thumb_revision` once ready.
pub fn need_thumb(path: String) -> String {
    enum Prep {
        Ready(String),
        Skip,
        Fetch(u64, u64, ThumbKey),
    }
    let prep = state(|s| {
        if let Some((_, _, url)) = s.thumbs.get(&path) {
            return Prep::Ready(url.clone());
        }
        let Some(device) = s.device else { return Prep::Skip };
        let Some(entry) = s.find(&path) else { return Prep::Skip };
        if !is_thumbnailable(&entry.name, entry.is_dir) {
            return Prep::Skip;
        }
        let key = ThumbKey::new(device, path.clone(), entry.size, entry.modified);
        if s.failed_thumbs.contains(&key)
            || s.late_thumbs.get(&key).is_some_and(|at| at.elapsed() < THUMB_AGAIN_AFTER)
        {
            return Prep::Skip;
        }
        s.wanted_thumbs.insert(path.clone(), key.clone());
        Prep::Fetch(s.generation, s.folder.visit, key)
    });
    let (generation, visit, key) = match prep {
        Prep::Ready(url) => return url,
        Prep::Skip => return String::new(),
        Prep::Fetch(g, v, k) => (g, v, k),
    };
    request_thumb(generation, visit, key);
    String::new()
}

fn request_thumb(generation: u64, visit: u64, key: ThumbKey) {
    // The disk index has one lock. Don't occupy the blocking pool waiting for it.
    static DISK: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    if !state(|s| {
        s.wants_thumb(generation, visit, &key)
            && s.active_thumb_keys.get(&key.path) != Some(&key)
            && s.checking_thumbs.insert((visit, key.clone()))
    }) {
        return;
    }
    core_host::spawn(async move {
        let _permit = DISK.acquire().await.expect("thumbnail lookup stays open");
        let _ = tokio::task::spawn_blocking(move || check_thumb(generation, visit, key)).await;
    });
}

fn check_thumb(generation: u64, visit: u64, key: ThumbKey) {
    let lookup = (visit, key.clone());
    if !state(|s| {
        if s.generation != generation {
            return false;
        }
        if !s.wants_thumb(generation, visit, &key) || !s.checking_thumbs.contains(&lookup) {
            s.checking_thumbs.remove(&lookup);
            return false;
        }
        true
    }) {
        return;
    }
    let on_done: storage_thumbs::ThumbCallback = Arc::new(move |done_key, saved| {
        thumb_arrived(generation, visit, done_key, saved);
    });
    let result = storage_thumbs::request(key.clone(), on_done);
    let current = state(|s| s.generation == generation && s.checking_thumbs.contains(&lookup));
    match result {
        storage_thumbs::RequestResult::Hit(path) if current => {
            thumb_arrived(generation, visit, key, storage_thumbs::Fetched::Saved(path))
        }
        storage_thumbs::RequestResult::Scheduled => {
            let (keep, old) = state(|s| {
                if !current || !s.wants_thumb(generation, visit, &key) {
                    return (false, None);
                }
                (true, s.active_thumb_keys.insert(key.path.clone(), key.clone()))
            });
            if !keep {
                storage_thumbs::cancel(&key);
            } else if let Some(old_key) = old
                && old_key != key
            {
                storage_thumbs::cancel(&old_key);
            }
        }
        _ => {}
    }
    state(|s| {
        if s.generation == generation {
            s.checking_thumbs.remove(&lookup);
        }
    });
}

/// Cancels any queued or in-flight thumbnail request for a row leaving the view.
pub fn drop_thumb(path: &str) {
    let cancel_key = state(|s| {
        s.wanted_thumbs.remove(path);
        s.active_thumb_keys.remove(path)
    });
    if let Some(key) = cancel_key {
        storage_thumbs::cancel(&key);
    }
}

pub fn clear_thumbnails(device: Option<DeviceId>) {
    if let Some(device) = device {
        storage_thumbs::clear_device_cache(device);
    } else {
        storage_thumbs::clear_all();
    }
    if state(|s| {
        if device.is_some() && device != s.device {
            return false;
        }
        s.active_thumb_keys.clear();
        s.checking_thumbs.clear();
        s.thumbs.clear();
        s.thumb_revision = s.thumb_revision.wrapping_add(1);
        true
    }) {
        changed();
    }
}

pub(super) fn cancel_active_thumbs() {
    let keys: Vec<ThumbKey> = state(|s| s.active_thumb_keys.drain().map(|(_, k)| k).collect());
    for key in keys {
        storage_thumbs::cancel(&key);
    }
}

pub(super) fn retry_wanted_thumbs() {
    let pending: Vec<(u64, u64, ThumbKey)> = state(|s| {
        let Some(device) = s.device else { return Vec::new() };
        if !s.shown {
            return Vec::new();
        }
        s.wanted_thumbs
            .iter()
            .filter(|(p, k)| {
                k.device == device
                    && !s.thumbs.contains_key(*p)
                    && !s.active_thumb_keys.contains_key(*p)
                    && !s.failed_thumbs.contains(*k)
            })
            .map(|(_, k)| (s.generation, s.folder.visit, k.clone()))
            .collect()
    });
    for (generation, visit, key) in pending {
        if !storage_thumbs::can_fetch_from(key.device) {
            break;
        }
        request_thumb(generation, visit, key);
    }
}

fn thumb_arrived(generation: u64, visit: u64, key: ThumbKey, saved: storage_thumbs::Fetched) {
    use storage_thumbs::Fetched;
    let updated = state(|s| {
        if !s.wants_thumb(generation, visit, &key) {
            return false;
        }
        if s.active_thumb_keys.get(&key.path) == Some(&key) {
            s.active_thumb_keys.remove(&key.path);
        }
        match saved {
            Fetched::Saved(disk_path) => {
                s.late_thumbs.remove(&key);
                s.wanted_thumbs.remove(&key.path);
                let url = crate::icons::file_url(&disk_path);
                s.thumbs.insert(key.path, (key.size, key.mtime, url));
                s.thumb_revision = s.thumb_revision.wrapping_add(1);
                true
            }
            Fetched::NoneThere => {
                s.wanted_thumbs.remove(&key.path);
                s.failed_thumbs.insert(key);
                false
            }
            Fetched::Failed => {
                s.wanted_thumbs.remove(&key.path);
                s.late_thumbs.retain(|_, at| at.elapsed() < THUMB_AGAIN_AFTER);
                s.late_thumbs.insert(key, Instant::now());
                false
            }
        }
    });
    if updated {
        changed();
    }
}
