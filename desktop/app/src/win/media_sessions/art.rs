// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const MAX_ART_ATTEMPTS: u8 = 8;

type CachedArtEntry = (u8, Option<(String, Vec<u8>)>);

/// Artwork per track, read once: reading it takes a moment.
/// If a player updates its title before its thumbnail stream is ready, we retry
/// on subsequent snapshots instead of permanently locking out `None`, and also
/// persist resolved covers on disk by track hash and album hash.
#[derive(Default)]
pub(super) struct ArtCache {
    by_track: HashMap<String, CachedArtEntry>,
    by_album: HashMap<String, (String, Vec<u8>)>,
}

impl ArtCache {
    fn track_key(
        id: &str,
        title: &Option<String>,
        artist: &Option<String>,
        album: &Option<String>,
    ) -> String {
        format!("{id}\u{1}{title:?}\u{1}{artist:?}\u{1}{album:?}")
    }

    fn album_key(id: &str, artist: &Option<String>, album: &Option<String>) -> Option<String> {
        let album_str = album.as_deref().map(str::trim).filter(|s| !s.is_empty())?;
        let artist_str = artist.as_deref().map(str::trim).unwrap_or("");
        Some(format!("{id}\u{1}{artist_str}\u{1}{album_str}"))
    }

    fn track_disk_path(track: &str) -> Option<std::path::PathBuf> {
        Some(
            crate::core_host::try_data_dir()?
                .join("cache")
                .join("art")
                .join(format!("pc-track-{:016x}.img", fnv(track.as_bytes()))),
        )
    }

    fn album_disk_path(album: &str) -> Option<std::path::PathBuf> {
        Some(
            crate::core_host::try_data_dir()?
                .join("cache")
                .join("art")
                .join(format!("pc-album-{:016x}.img", fnv(album.as_bytes()))),
        )
    }

    pub(super) fn get(
        &mut self,
        id: &str,
        title: &Option<String>,
        artist: &Option<String>,
        album: &Option<String>,
        has_smtc_thumb: bool,
        read: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Option<(String, Vec<u8>)> {
        let track = Self::track_key(id, title, artist, album);
        if let Some((_, Some(cached))) = self.by_track.get(&track) {
            return Some(cached.clone());
        }
        let alb_key = Self::album_key(id, artist, album);
        let disk_path = Self::track_disk_path(&track);
        // Bounded on every path in: covers read back from disk used to skip this.
        if self.by_track.len() > 32 {
            self.by_track.clear();
        }
        if self.by_album.len() > 32 {
            self.by_album.clear();
        }
        if !self.by_track.contains_key(&track)
            && let Some(path) = disk_path.as_ref()
            && let Ok(bytes) = std::fs::read(path)
            && !bytes.is_empty()
        {
            let entry = (format!("{:016x}", fnv(&bytes)), bytes);
            if let Some(ak) = alb_key.as_ref() {
                self.by_album.insert(ak.clone(), entry.clone());
            }
            self.by_track.insert(track, (1, Some(entry.clone())));
            return Some(entry);
        }

        let prev_attempts = self.by_track.get(&track).map_or(0, |(a, _)| *a);
        if prev_attempts >= MAX_ART_ATTEMPTS && !has_smtc_thumb {
            return None;
        }
        let attempts = prev_attempts.saturating_add(1);
        let resolved = if has_smtc_thumb { read() } else { None };
        if let Some(bytes) = resolved {
            if let Some(path) = disk_path.as_ref() {
                let _ = std::fs::create_dir_all(path.parent().unwrap_or(std::path::Path::new(".")))
                    .and_then(|()| std::fs::write(path, &bytes));
            }
            if let Some(ak) = alb_key.as_ref()
                && let Some(album_path) = Self::album_disk_path(ak)
            {
                let _ = std::fs::create_dir_all(album_path.parent().unwrap_or(std::path::Path::new(".")))
                    .and_then(|()| std::fs::write(album_path, &bytes));
            }
            let entry = (format!("{:016x}", fnv(&bytes)), bytes);
            if let Some(ak) = alb_key {
                self.by_album.insert(ak, entry.clone());
            }
            self.by_track.insert(track, (attempts, Some(entry.clone())));
            return Some(entry);
        }

        // Fall back to cached album artwork if GSMTC reported no thumbnail or after initial read attempt.
        if (!has_smtc_thumb || attempts >= 2)
            && let Some(ak) = alb_key.as_ref()
        {
            if let Some(cached_album) = self.by_album.get(ak).cloned() {
                self.by_track.insert(track, (attempts, Some(cached_album.clone())));
                return Some(cached_album);
            }
            if let Some(album_path) = Self::album_disk_path(ak)
                && let Ok(bytes) = std::fs::read(&album_path)
                && !bytes.is_empty()
            {
                let entry = (format!("{:016x}", fnv(&bytes)), bytes);
                self.by_album.insert(ak.clone(), entry.clone());
                self.by_track.insert(track, (attempts, Some(entry.clone())));
                return Some(entry);
            }
        }

        self.by_track.insert(track, (attempts, None));
        None
    }

    pub(super) fn needs_retry(&self, players: &[MediaPlayer]) -> bool {
        players.iter().any(|p| {
            p.art.is_none()
                && self
                    .by_track
                    .get(&Self::track_key(strip_instance_suffix(&p.id), &p.title, &p.artist, &p.album))
                    .is_some_and(|(attempts, cached)| cached.is_none() && *attempts < MAX_ART_ATTEMPTS)
        })
    }
}

pub(super) fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

pub(super) fn thumbnail(
    properties: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<Vec<u8>> {
    let read = || -> windows::core::Result<Vec<u8>> {
        let stream = properties.Thumbnail()?.OpenReadAsync()?.join()?;
        let size = stream.Size()?;
        let to_load = u32::try_from(size).ok().filter(|&n| n > 0).unwrap_or(512 * 1024);
        let reader = DataReader::CreateDataReader(&stream)?;
        let loaded = reader.LoadAsync(to_load)?.join()?;
        let mut bytes = vec![0u8; loaded as usize];
        reader.ReadBytes(&mut bytes)?;
        Ok(bytes)
    };
    let bytes = read().ok().filter(|b| !b.is_empty())?;
    let is_png_or_jpeg = bytes.starts_with(b"\x89PNG") || bytes.starts_with(b"\xFF\xD8\xFF");
    if is_png_or_jpeg && bytes.len() as u64 <= ART_BYTES {
        return Some(bytes);
    }
    // Either non-PNG/JPEG (e.g. WebP/BMP from browser SMTC) or larger than ART_BYTES:
    // transcode/scale to PNG so Qt and Android always receive standard PNG/JPEG bytes.
    let bitmap = super::image::decode(&bytes).ok()?;
    if (bytes.len() as u64) <= ART_BYTES
        && let Ok(png) = super::image::encode_png(&bitmap)
        && (png.len() as u64) <= ART_BYTES
    {
        return Some(png);
    }
    for max_side in [360, 280, 220, 160] {
        if let Ok(small) = super::image::encode_png(&super::image::scale_to(&bitmap, max_side))
            && (small.len() as u64) <= ART_BYTES
        {
            return Some(small);
        }
    }
    None
}
