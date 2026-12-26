// SPDX-License-Identifier: MPL-2.0

use super::*;
use serde::{Deserialize, Serialize};

// ---- Photos (docs/protocol/photos.md) ----

pub mod photos {
    /// Offered by phones that announce new photos (and can read them).
    pub const READ: &str = "photos.read";
    /// Offered by PCs that show announced photos and the phone's gallery.
    pub const SHOW: &str = "photos.show";
    /// Offered by phones that move photos a PC deletes to the trash only after
    /// the user confirms on the phone (the Google Play build): `photos.delete`
    /// then answers `0` at once, and the PC says to look at the phone.
    pub const DELETE_ASKS: &str = "photos.delete.ask";
    /// Offered by PCs that say how the phone's photo backup is going and look
    /// for new photos when asked, and by phones that show it.
    pub const BACKUP: &str = "photos.backup";
    /// Offered by phones that send a byte range of a photo or video, so a PC
    /// plays a video without copying it first.
    pub const STREAM: &str = "photos.stream";
    /// Stream service and operation for reading a range.
    pub const SERVICE: &str = "photos";
    pub const OP_READ: &str = "read";
    pub const VERSION: u32 = 1;
    /// The most one `photos.read` returns.
    pub const MAX_READ: u64 = 4 * 1024 * 1024;
    /// A photo's ID: at most this many bytes.
    pub const MAX_ID_BYTES: usize = 64;
    /// A preview or thumbnail: a JPEG of at most this many bytes.
    pub const MAX_THUMB_BYTES: usize = 96 * 1024;
    /// A new-photo preview is at most 512 pixels a side. Batch thumbnails are
    /// documented as about 256.
    pub const MAX_THUMB_SIDE: u32 = 512;
    /// The most pixels a side a receiver takes before decoding either kind.
    /// Larger than [`MAX_THUMB_SIDE`] because phones before 0.1.7 sent
    /// Android's thumbnails as they came: `loadThumbnail` samples down by whole
    /// steps, so a tall screenshot comes back 270x600 and a 4:3 photo 1000x750.
    pub const MAX_RECEIVED_THUMB_SIDE: u32 = 2048;

    /// Whether `jpeg` is a photo preview/thumbnail within the protocol's byte
    /// bound and the pixel bound receivers take.
    pub fn is_valid_thumb(jpeg: &[u8]) -> bool {
        super::valid_jpeg_within(jpeg, MAX_THUMB_BYTES, MAX_RECEIVED_THUMB_SIDE)
    }
    /// Most items in one `photos.list` answer.
    pub const MAX_PAGE: u32 = 200;
    /// Most thumbnails requested in one `photos.thumbs` batch.
    pub const MAX_THUMB_BATCH: usize = 24;
    /// Most full items requested in one `photos.get` transfer.
    pub const MAX_GET_ITEMS: usize = 200;
    /// Most formats a `photos.get` lists in `shows`, and the longest one.
    pub const MAX_SHOWS: usize = 64;
    pub const MAX_SHOW_BYTES: usize = 16;
}

/// Body of `photos.new`: a photo or screenshot just appeared on the phone.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoNew {
    /// The phone's ID for it; asks for the photo with `photos.get`.
    pub id: String,
    pub name: String,
    pub size: u64,
    /// When it was taken, in Unix seconds.
    pub taken: i64,
    /// A screenshot rather than a photo.
    #[serde(default)]
    pub screenshot: bool,
    /// A small JPEG preview.
    #[serde(with = "serde_bytes")]
    pub thumb: Vec<u8>,
}

/// Never prints the name or picture (protocol v0 §11).
impl std::fmt::Debug for PhotoNew {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhotoNew")
            .field("id", &self.id)
            .field("size", &self.size)
            .field("screenshot", &self.screenshot)
            .field("thumb", &self.thumb.len())
            .finish_non_exhaustive()
    }
}

impl PhotoNew {
    pub fn is_valid(&self) -> bool {
        is_valid_photo_id(&self.id)
            && is_valid_file_name(&self.name)
            // Empty is deliberate on phones that can't make a preview; a
            // preview that is present must still be the bounded JPEG the
            // protocol describes.
            && (self.thumb.is_empty() || photos::is_valid_thumb(&self.thumb))
    }

    /// The photo with a preview that breaks the bounds dropped rather than the
    /// whole photo: phones before 0.1.7 sent previews as Android made them,
    /// which can be larger than [`photos::MAX_THUMB_SIDE`] (kept up to
    /// [`photos::MAX_RECEIVED_THUMB_SIDE`]). `None` when the ID or name itself
    /// is invalid.
    pub fn with_valid_thumb(mut self) -> Option<Self> {
        if !self.thumb.is_empty() && !photos::is_valid_thumb(&self.thumb) {
            self.thumb = Vec::new();
        }
        self.is_valid().then_some(self)
    }
}

/// Whether a photo ID is 1-64 printable ASCII characters without path separators or `..`.
pub fn is_valid_photo_id(id: &str) -> bool {
    (1..=photos::MAX_ID_BYTES).contains(&id.len())
        && !id.contains("..")
        && id.bytes().all(|b| b.is_ascii_graphic() && b != b'/' && b != b'\\')
}

/// One album on the phone (`photos.albums.list`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoAlbum {
    /// Album bucket identifier on the phone.
    pub id: String,
    /// Display name, e.g. `"Camera"`, `"Screenshots"`.
    pub name: String,
    /// Number of photos and videos in the album.
    pub count: u32,
    /// Newest item's ID, for its cover thumbnail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
}

/// Never prints the album's name (protocol v0 §11).
impl std::fmt::Debug for PhotoAlbum {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhotoAlbum").field("id", &self.id).field("count", &self.count).finish_non_exhaustive()
    }
}

/// Body of `photos.albums` request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoAlbumsGet {}

/// Answer to `photos.albums` (`photos.albums.list`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoAlbumsList {
    #[serde(default)]
    pub albums: Vec<PhotoAlbum>,
}

/// Body of `photos.list`: photos and videos on the phone (or in `album`),
/// newest first, after the item at (`before`, `before_id`) when given (the
/// last item of the previous page), else from the latest.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoListGet {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// The previous page's last `date` (Unix milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<i64>,
    /// The previous page's last `id`, so items sharing its date aren't
    /// skipped or repeated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_id: Option<String>,
    pub limit: u32,
}

impl std::fmt::Debug for PhotoListGet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhotoListGet")
            .field("has_album", &self.album.is_some())
            .field("before", &self.before)
            .field("before_id", &self.before_id)
            .field("limit", &self.limit)
            .finish()
    }
}

/// One photo or video in `photos.items`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoItem {
    pub id: String,
    pub name: String,
    /// When it was taken (Unix milliseconds), or else when it was saved.
    pub date: i64,
    pub size: u64,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    /// Video duration in milliseconds (`None` for photos).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u32>,
    /// Album bucket identifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// When it was last edited (Unix milliseconds), if it was. A phone whose
    /// `size` doesn't always tell an edited photo from the one before says so
    /// here. Left out by apps before 0.1.8.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited: Option<i64>,
    /// A Live Photo: a photo with a short video of its own, which comes when
    /// asked for with [`PhotoGet::live`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub live: bool,
}

/// Never prints the file name (protocol v0 §11).
impl std::fmt::Debug for PhotoItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhotoItem")
            .field("id", &self.id)
            .field("date", &self.date)
            .field("size", &self.size)
            .field("video", &self.duration.is_some())
            .finish_non_exhaustive()
    }
}

/// Answer to `photos.list` (`photos.items`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoItems {
    #[serde(default)]
    pub items: Vec<PhotoItem>,
    /// The phone's user chose which photos the app may see, so there are more
    /// on the phone than it lists. Left out when it sees them all, and by
    /// apps before 0.1.8.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub limited: bool,
}

/// Body of `photos.thumbs`: ask for small JPEG thumbnails for these IDs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoThumbsGet {
    pub ids: Vec<String>,
}

/// Body of `photos.delete`: move these to the phone's trash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoDelete {
    pub ids: Vec<String>,
}

/// Body of `photos.deleted`: how many of them went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotosDeleted {
    pub count: u32,
}

/// One thumbnail in `photos.thumbs.list`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoThumb {
    pub id: String,
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
}

/// Never prints thumbnail bytes (protocol v0 §11).
impl std::fmt::Debug for PhotoThumb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhotoThumb").field("id", &self.id).field("bytes", &self.data.len()).finish()
    }
}

/// Answer to `photos.thumbs` (`photos.thumbs.list`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoThumbsList {
    #[serde(default)]
    pub thumbs: Vec<PhotoThumb>,
}

/// Body of `photos.get`: send one (`id`) or several (`ids`) photos or videos.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoGet {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    /// Asked to be shown, not kept: the still image formats the asker can
    /// show, as lowercase file extensions (`jpg`, `png`). A photo in another
    /// one comes as a JPEG of it, where the phone can make one. Empty (and
    /// from apps before 0.1.6): the files as they are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shows: Vec<String>,
    /// Asked to be kept as JPEG: a HEIC or HEIF photo comes as a JPEG of the
    /// same size with its date and place, where the phone can make one. Left
    /// out for the files as they are; apps before 0.1.8 send those anyway.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub jpeg: bool,
    /// Asked for by the PC's photo backup, not by its user. A phone that shows
    /// the backup (`photos.backup`) keeps it out of its transfers and Timeline.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub backup: bool,
    /// The video of each Live Photo too, as a file of its own right after the
    /// photo.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub live: bool,
}

impl PhotoGet {
    /// [`shows`](Self::shows) cleaned up: lowercase, without a leading dot,
    /// short ASCII words only, each once, at most [`photos::MAX_SHOWS`].
    pub fn shown_formats(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for format in &self.shows {
            let format = format.trim().trim_start_matches('.').to_ascii_lowercase();
            let fine = !format.is_empty()
                && format.len() <= photos::MAX_SHOW_BYTES
                && format.bytes().all(|b| b.is_ascii_alphanumeric());
            if fine && !out.contains(&format) {
                out.push(format);
            }
            if out.len() == photos::MAX_SHOWS {
                break;
            }
        }
        out
    }

    /// Requested item IDs in order: `id` (when set), then `ids`, each once, and
    /// no more than [`photos::MAX_GET_ITEMS`].
    pub fn requested_ids(&self) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        std::iter::once(&self.id)
            .chain(&self.ids)
            .filter(|id| !id.is_empty() && seen.insert(id.as_str()))
            .take(photos::MAX_GET_ITEMS)
            .cloned()
            .collect()
    }
}

/// Body of `photos.sending`, the answer to `photos.get`: the files
/// transfer that brings it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoSending {
    pub transfer: String,
}

/// Body of `photos.changed`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotosChanged {}

/// Body of `photos.backup.now`: look for new photos to back up.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoBackupNow {}

/// What the PC's backup of the phone's photos is doing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhotoBackupStep {
    /// Turned off on the PC.
    #[default]
    Off,
    /// It starts, or goes on, as soon as it can.
    Waiting,
    /// Held back until the phone is near: the PC syncs on Wi-Fi only.
    Wifi,
    /// Looking for photos it doesn't have yet.
    Looking,
    Copying,
    /// Everything it can copy now is copied.
    Done,
    /// The phone doesn't let this PC have its photos.
    Denied,
    /// The drive of the backup's folder is full.
    Full,
    /// The backup's folder can't be written.
    Folder,
    /// It stopped for another reason, and tries again by itself.
    Failed,
    /// A step from a newer PC.
    #[serde(other)]
    Unknown,
}

/// Body of `photos.backup.state`: how the PC's backup of the phone's photos is
/// going. No folder and no file names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoBackupState {
    #[serde(default)]
    pub step: PhotoBackupStep,
    /// Whether videos are backed up too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub videos: bool,
    /// While copying: items still to copy, the one under way among them.
    #[serde(default)]
    pub left: u32,
    /// Items backed up so far.
    #[serde(default)]
    pub copied: u32,
    /// Items that couldn't be copied and are tried again later.
    #[serde(default)]
    pub held: u32,
    /// When everything there was had last been copied (Unix seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished: Option<i64>,
}

/// Body of `photos.read` on a `photos/read` stream: `length` bytes of the
/// photo or video `id`, from `offset`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoRead {
    pub id: String,
    pub offset: u64,
    pub length: u64,
}

impl PhotoRead {
    pub fn is_valid(&self) -> bool {
        is_valid_photo_id(&self.id)
    }
}

/// Body of `photos.read.meta`: the file's size and last change (Unix
/// milliseconds, 0 when unknown), and how many bytes follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoReadMeta {
    pub size: u64,
    pub modified: i64,
    pub length: u64,
}
