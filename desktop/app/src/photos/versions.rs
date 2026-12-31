// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which version of a photo a cached file shows. A photo that's edited or
//! cropped on the phone keeps its ID, and a phone can give an old ID to another
//! photo, so cached files are named after the ID with the size and date it was
//! last listed with.

use super::*;

/// The version of each listed photo, by its phone and its ID's fingerprint.
static VERSIONS: Mutex<Option<HashMap<(DeviceId, u64), u64>>> = Mutex::new(None);

fn versions<T>(f: impl FnOnce(&mut HashMap<(DeviceId, u64), u64>) -> T) -> T {
    f(VERSIONS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

fn version_of(item: &PhotoItem) -> u64 {
    let mut bytes = item.size.to_le_bytes().to_vec();
    bytes.extend(item.date.to_le_bytes());
    fingerprint_bytes(&bytes)
}

/// [`list_page`] without whether the user chose the photos.
pub(crate) async fn list(
    node: &nectarlink_core::Node,
    device: DeviceId,
    album: Option<String>,
    before: Option<(i64, String)>,
    limit: u32,
) -> nectarlink_core::Result<Vec<PhotoItem>> {
    Ok(list_page(node, device, album, before, limit).await?.items)
}

/// [`Node::photo_page`](nectarlink_core::Node::photo_page), noting which
/// version of each photo is on the phone now. Every list the app shows photos
/// from comes through here.
pub(super) async fn list_page(
    node: &nectarlink_core::Node,
    device: DeviceId,
    album: Option<String>,
    before: Option<(i64, String)>,
    limit: u32,
) -> nectarlink_core::Result<PhotoItems> {
    let page = node.photo_page(device, album, before, limit).await?;
    note_items(device, &page.items);
    Ok(page)
}

/// Notes the versions of `items`, and lets go of what's kept of another one.
pub(super) fn note_items(device: DeviceId, items: &[PhotoItem]) {
    note_items_in(|| thumbs_dir(device), device, items);
}

/// [`note_items`], with the folder the phone's cached files are in.
pub(super) fn note_items_in(dir: impl FnOnce() -> PathBuf, device: DeviceId, items: &[PhotoItem]) {
    let mut news = Vec::new();
    let mut replaced = Vec::new();
    versions(|versions| {
        for item in items {
            let (id, now) = (fingerprint(&item.id), version_of(item));
            match versions.insert((device, id), now) {
                Some(before) if before == now => {}
                before => {
                    news.push(item.id.as_str());
                    replaced.extend(before.map(|_| id));
                }
            }
        }
    });
    if news.is_empty() {
        return;
    }
    gallery_state(|s| {
        if s.device == Some(device) {
            for id in news {
                s.thumbs.remove(id);
                s.failed_thumbs.remove(id);
                s.full_files.remove(id);
                s.shown_files.remove(id);
                s.unshown.remove(id);
            }
        }
    });
    if !replaced.is_empty() {
        remove_other_versions(&dir(), device, &replaced);
    }
}

/// Removes the cached files of the photos `ids` (fingerprints) that show
/// another version than the one listed now. What was cropped away goes too.
fn remove_other_versions(dir: &Path, device: DeviceId, ids: &[u64]) {
    let current: HashMap<String, String> =
        ids.iter().map(|id| (format!("{id:016x}"), key_of(device, *id))).collect();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        // `<kind>-<id>-<version>.<ext>`, or without a version before 0.1.8.
        let Some((_, key)) = name.to_str().and_then(|n| n.split('.').next()).and_then(|n| n.split_once('-'))
        else {
            continue;
        };
        if current.get(key.split('-').next().unwrap_or_default()).is_some_and(|now| now != key) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn key_of(device: DeviceId, id: u64) -> String {
    // A photo not listed yet: its files are good for this run only, as nobody
    // can tell later which version they show.
    static THIS_RUN: OnceLock<u64> = OnceLock::new();
    let version = versions(|v| v.get(&(device, id)).copied())
        .unwrap_or_else(|| *THIS_RUN.get_or_init(rand::random::<u64>));
    format!("{id:016x}-{version:016x}")
}

/// What the cached files of the photo `id` are named after.
pub(super) fn cache_key(device: DeviceId, id: &str) -> String {
    key_of(device, fingerprint(id))
}
