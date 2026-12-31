// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Node {
    // ---- Photos (docs/protocol/photos.md) ----

    /// A photo or screenshot just appeared on this phone; announced to every
    /// connected PC the user allows. PCs then ask for it through
    /// [`Platform::open_photo`](crate::Platform::open_photo).
    pub async fn photo_taken(&self, photo: crate::Photo) -> Result<()> {
        self.shared.photo_taken(photo).await
    }

    /// This phone's photo or video library changed: connected PCs that show
    /// photos catch up.
    pub async fn photos_changed(&self) {
        self.shared.photos_changed().await;
    }

    /// Asks a PC to look for this phone's new photos and back them up now.
    /// It answers with [`NodeEvent::PhotoBackup`](crate::NodeEvent::PhotoBackup),
    /// and again whenever that changes. `Unsupported`: the PC's app doesn't
    /// tell how its backup goes.
    pub async fn photo_backup_now(&self, peer: DeviceId) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::photos::backup_now(&self.shared, &session).await
    }

    /// Tells a phone how the backup of its photos is going, if it shows that.
    pub async fn tell_photo_backup(&self, peer: DeviceId, state: crate::PhotoBackupState) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::photos::tell_backup(&self.shared, &session, &state).await
    }

    /// Lists a paired phone's photo and video albums.
    pub async fn photo_albums(&self, peer: DeviceId) -> Result<Vec<crate::PhotoAlbum>> {
        let session = self.connected(&peer)?;
        crate::photos::albums(&self.shared, &session).await
    }

    /// Lists a paired phone's photos and videos (in `album`, or all when
    /// `None`), newest first: from the latest, or after `before`, the
    /// previous page's last item (its date and ID).
    pub async fn photo_list(
        &self,
        peer: DeviceId,
        album: Option<String>,
        before: Option<(i64, String)>,
        limit: u32,
    ) -> Result<Vec<crate::PhotoItem>> {
        Ok(self.photo_page(peer, album, before, limit).await?.items)
    }

    /// [`photo_list`](Self::photo_list), and whether the phone's user chose
    /// which photos it shares, so that there are more on the phone.
    pub async fn photo_page(
        &self,
        peer: DeviceId,
        album: Option<String>,
        before: Option<(i64, String)>,
        limit: u32,
    ) -> Result<crate::PhotoItems> {
        let session = self.connected(&peer)?;
        crate::photos::list(&self.shared, &session, album, before, limit).await
    }

    /// Fetches small JPEG thumbnails for a batch of item IDs on a paired phone.
    pub async fn photo_thumbs(&self, peer: DeviceId, ids: Vec<String>) -> Result<Vec<crate::PhotoThumb>> {
        let session = self.connected(&peer)?;
        crate::photos::thumbs(&self.shared, &session, ids).await
    }

    /// Moves photos and videos to a phone's trash; returns how many went.
    pub async fn photos_delete(&self, peer: DeviceId, ids: Vec<String>) -> Result<u32> {
        let session = self.connected(&peer)?;
        crate::photos::delete(&self.shared, &session, ids).await
    }

    /// Asks a phone for a photo or video; returns the ID of the transfer
    /// that brings it (reported like any other).
    pub async fn fetch_photo(&self, peer: DeviceId, id: String) -> Result<String> {
        let session = self.connected(&peer)?;
        crate::photos::fetch(&self.shared, &session, id).await
    }

    /// Reads up to `length` bytes of the photo or video `id` on a phone, from
    /// `offset` (`photos.read`), at most
    /// [`PHOTO_MAX_READ`](crate::PHOTO_MAX_READ) at once. Dropping the future
    /// stops the phone reading. [`Error::Unsupported`] from a phone from
    /// before 0.1.8, which sends whole files only. [`Error::Busy`] while the
    /// phone has too many reads for this PC open.
    pub async fn photo_read(
        &self,
        peer: DeviceId,
        id: &str,
        offset: u64,
        length: u64,
    ) -> Result<crate::PhotoPart> {
        let session = self.connected(&peer)?;
        crate::photos::read(&self.shared, &session, id, offset, length).await
    }

    /// Asks a phone for a photo to show rather than keep; returns the
    /// transfer ID. `shows` lists the still image formats this PC can show
    /// (lowercase file extensions): a photo in another one (HEIC, say) comes
    /// as a JPEG from a phone from 0.1.6 on, and as it is from older ones.
    pub async fn fetch_photo_to_show(
        &self,
        peer: DeviceId,
        id: String,
        shows: Vec<String>,
    ) -> Result<String> {
        let session = self.connected(&peer)?;
        crate::photos::fetch_to_show(&self.shared, &session, id, shows).await
    }

    /// Asks a phone for one or more photos or videos in a single transfer;
    /// returns the transfer ID.
    pub async fn fetch_photos(&self, peer: DeviceId, ids: Vec<String>) -> Result<String> {
        let session = self.connected(&peer)?;
        crate::photos::fetch_many(&self.shared, &session, ids).await
    }

    /// Like [`fetch_photos`](Self::fetch_photos), saving directly into `save_to`
    /// so partial files are staged and space-checked on `save_to`'s drive.
    pub async fn fetch_photos_to(
        &self,
        peer: DeviceId,
        ids: Vec<String>,
        save_to: std::path::PathBuf,
    ) -> Result<String> {
        let session = self.connected(&peer)?;
        crate::photos::fetch_many_to(&self.shared, &session, ids, Some(save_to)).await
    }

    /// Like [`fetch_photos_to`](Self::fetch_photos_to), with HEIC and HEIF
    /// photos as JPEGs of the same size with their date and place, from a
    /// phone that can make them. Another sends them as they are: tell one by
    /// its file name.
    pub async fn fetch_photos_as_jpeg_to(
        &self,
        peer: DeviceId,
        ids: Vec<String>,
        save_to: std::path::PathBuf,
    ) -> Result<String> {
        let session = self.connected(&peer)?;
        crate::photos::fetch_many_as_jpeg_to(&self.shared, &session, ids, save_to).await
    }

    /// Like [`fetch_photos`](Self::fetch_photos), for the app itself: the files are
    /// saved as usual, but the transfer leaves nothing in the Timeline.
    pub async fn fetch_photos_quietly(&self, peer: DeviceId, ids: Vec<String>) -> Result<String> {
        let session = self.connected(&peer)?;
        crate::photos::fetch_quietly(&self.shared, &session, ids).await
    }

    /// Asks a phone for one item for a photo backup, saved directly into
    /// `save_to` so partial files stay on its drive. Quiet, as
    /// [`fetch_photos_quietly`](Self::fetch_photos_quietly), and on the phone too if that
    /// shows the backup itself. With `live`, a Live Photo's video comes as a second file.
    pub async fn fetch_photo_for_backup(
        &self,
        peer: DeviceId,
        id: String,
        live: bool,
        save_to: std::path::PathBuf,
    ) -> Result<String> {
        let session = self.connected(&peer)?;
        crate::photos::fetch_for_backup(&self.shared, &session, id, live, save_to).await
    }

    /// Keeps a transfer started by [`fetch_photos_quietly`](Self::fetch_photos_quietly)
    /// quiet after a restart, when it resumes.
    pub fn keep_transfer_quiet(&self, peer: DeviceId, transfer_id: &str) {
        crate::transfer::mark_quiet_transfer(&self.shared, peer, transfer_id);
    }
}
