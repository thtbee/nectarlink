// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

const MAX_ART_ATTEMPTS: u8 = 8;
/// How long after a track is first seen its cover may still be the last
/// track's: players that change the title first, browsers above all, take a
/// moment. Until then it's read again at each look, and not kept on disk.
const COVER_SETTLES: Duration = Duration::from_secs(3);

/// A cover's key and bytes.
type Cover = (String, Vec<u8>);

struct TrackArt {
    attempts: u8,
    cover: Option<Cover>,
    /// When the track was first seen; `None` once its cover is final.
    since: Option<Instant>,
}

/// What an app says it's playing.
pub(super) struct Playing<'a> {
    pub(super) id: &'a str,
    pub(super) title: &'a Option<String>,
    pub(super) artist: &'a Option<String>,
    pub(super) album: &'a Option<String>,
}

/// Artwork per track, read once: reading it takes a moment.
/// If a player updates its title before its thumbnail stream is ready, we retry
/// on subsequent snapshots instead of permanently locking out `None`, and also
/// persist resolved covers on disk by track hash and album hash.
#[derive(Default)]
pub(super) struct ArtCache {
    by_track: HashMap<String, TrackArt>,
    by_album: HashMap<String, Cover>,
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
        playing: Playing,
        has_smtc_thumb: bool,
        now: Instant,
        read: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Option<Cover> {
        let Playing { id, title, artist, album } = playing;
        let track = Self::track_key(id, title, artist, album);
        let known = self.by_track.get(&track);
        if let Some(TrackArt { cover: Some(cover), since, .. }) = known
            && (since.is_none() || !has_smtc_thumb)
        {
            return Some(cover.clone());
        }
        let since = known.map_or(Some(now), |k| k.since);
        let settled = since.is_none_or(|at| now.saturating_duration_since(at) >= COVER_SETTLES);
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
            self.by_track.insert(track, TrackArt { attempts: 1, cover: Some(entry.clone()), since: None });
            return Some(entry);
        }

        let (prev_attempts, last_cover) =
            self.by_track.get(&track).map_or((0, None), |k| (k.attempts, k.cover.clone()));
        if prev_attempts >= MAX_ART_ATTEMPTS && !has_smtc_thumb {
            return None;
        }
        let attempts = prev_attempts.saturating_add(1);
        let resolved = if has_smtc_thumb { read() } else { None };
        // Not readable just now: the last one stays until it is.
        if resolved.is_none() && last_cover.is_some() {
            return last_cover;
        }
        if let Some(bytes) = resolved {
            let entry = (format!("{:016x}", fnv(&bytes)), bytes);
            let art = TrackArt { attempts, cover: Some(entry.clone()), since: since.filter(|_| !settled) };
            self.by_track.insert(track, art);
            if !settled {
                return Some(entry);
            }
            let bytes = &entry.1;
            if let Some(path) = disk_path.as_ref() {
                let _ = std::fs::create_dir_all(path.parent().unwrap_or(std::path::Path::new(".")))
                    .and_then(|()| std::fs::write(path, bytes));
            }
            if let Some(ak) = alb_key.as_ref()
                && let Some(album_path) = Self::album_disk_path(ak)
            {
                let _ = std::fs::create_dir_all(album_path.parent().unwrap_or(std::path::Path::new(".")))
                    .and_then(|()| std::fs::write(album_path, bytes));
            }
            if let Some(ak) = alb_key {
                self.by_album.insert(ak, entry.clone());
            }
            return Some(entry);
        }

        // Fall back to cached album artwork if GSMTC reported no thumbnail or after initial read attempt.
        if (!has_smtc_thumb || attempts >= 2)
            && let Some(ak) = alb_key.as_ref()
        {
            if let Some(cached_album) = self.by_album.get(ak).cloned() {
                self.by_track.insert(track, TrackArt { attempts, cover: Some(cached_album.clone()), since });
                return Some(cached_album);
            }
            if let Some(album_path) = Self::album_disk_path(ak)
                && let Ok(bytes) = std::fs::read(&album_path)
                && !bytes.is_empty()
            {
                let entry = (format!("{:016x}", fnv(&bytes)), bytes);
                self.by_album.insert(ak.clone(), entry.clone());
                self.by_track.insert(track, TrackArt { attempts, cover: Some(entry.clone()), since });
                return Some(entry);
            }
        }

        self.by_track.insert(track, TrackArt { attempts, cover: None, since });
        None
    }

    pub(super) fn needs_retry(&self, players: &[MediaPlayer]) -> bool {
        players.iter().any(|p| {
            p.art.is_none()
                && self
                    .by_track
                    .get(&Self::track_key(strip_instance_suffix(&p.id), &p.title, &p.artist, &p.album))
                    .is_some_and(|k| k.cover.is_none() && k.attempts < MAX_ART_ATTEMPTS)
        })
    }
}

pub(super) fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// The most of a player's artwork that's read: no cover needs more.
const MAX_THUMBNAIL_BYTES: u64 = 16 * 1024 * 1024;

pub(super) fn thumbnail(
    properties: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<Vec<u8>> {
    let read = || -> windows::core::Result<Vec<u8>> {
        let stream = answer(|done| properties.Thumbnail()?.OpenReadAsync()?.when(done))?;
        // The size is the player's word.
        let to_load = match stream.Size()? {
            0 => 512 * 1024,
            size => u32::try_from(size.min(MAX_THUMBNAIL_BYTES)).unwrap_or(u32::MAX),
        };
        let reader = DataReader::CreateDataReader(&stream)?;
        let loaded = answer(|done| reader.LoadAsync(to_load)?.when(done))?;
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
