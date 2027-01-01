// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the gallery last showed of a phone that sleeps. An iPhone answers only
//! while its app is open, so most times Photos opens it can't be asked: the
//! newest photos stay listed, with the thumbnails already here. Kept beside
//! those, and cleared with them.

use serde::{Deserialize, Serialize};

use super::*;

/// How many photos are kept listed: some screens full.
const SEEN_ITEMS: usize = 400;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Seen {
    albums: Vec<PhotoAlbum>,
    items: Vec<PhotoItem>,
    limited: bool,
}

impl Seen {
    /// Puts it in the gallery: of the album shown, if one is.
    pub(super) fn show(self, s: &mut GalleryState) {
        let album = s.album.clone();
        s.items = self
            .items
            .into_iter()
            .filter(|i| album.is_empty() || i.album.as_deref() == Some(album.as_str()))
            .collect();
        if s.albums.is_empty() {
            s.albums = self.albums;
        }
        s.limited = self.limited;
        s.more = false;
    }

    /// The gallery as it is, when it shows every album's photos.
    pub(super) fn of(s: &GalleryState) -> Option<Seen> {
        (s.album.is_empty() && s.status == Status::Ready).then(|| Seen {
            albums: s.albums.clone(),
            items: s.items.iter().take(SEEN_ITEMS).cloned().collect(),
            limited: s.limited,
        })
    }

    pub(super) fn write(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let json = serde_json::to_vec(self)?;
        super::deliver::copy_into_place(&dir.join(SEEN_FILE), |part| std::fs::write(part, &json))
    }

    pub(super) fn read(dir: &Path) -> Option<Seen> {
        serde_json::from_slice(&std::fs::read(dir.join(SEEN_FILE)).ok()?).ok()
    }
}

const SEEN_FILE: &str = "seen.json";

/// Keeps what the gallery shows of `device`, if it's a phone that sleeps.
/// Blocking: on the core's threads, as the thumbnails are.
pub(super) fn remember_seen(device: DeviceId) {
    if crate::settings::clear_photo_thumbnails_on_disconnect() || !crate::sleepers::sleeps(&device) {
        return;
    }
    let seen = gallery_state(|s| if s.device == Some(device) { Seen::of(s) } else { None });
    if let Some(seen) = seen
        && let Err(e) = seen.write(&thumbs_dir(device))
    {
        tracing::debug!(error = %e, "can't keep the photo list");
    }
}

/// What was last seen of `device`'s photos, with the thumbnails kept of them.
pub(super) fn seen_before(device: DeviceId) -> Option<Seen> {
    let seen = Seen::read(&thumbs_dir(device))?;
    // Cached files are found by the version of the photo they show.
    note_items(device, &seen.items);
    let covers = seen.albums.iter().filter_map(|a| a.cover.clone());
    populate_disk_thumbs(device, seen.items.iter().map(|i| i.id.clone()).chain(covers));
    Some(seen)
}
