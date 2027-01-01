// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Node {
    // ---- Phone storage (PC File Explorer) ----

    /// Lists a directory on a connected phone (`storage.list`).
    pub async fn storage_list(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
    ) -> Result<Vec<crate::StorageEntry>> {
        self.storage_list_folder(peer, path).await.map(|folder| folder.entries)
    }

    /// [`Node::storage_list`], with whether the folder was listed to its end.
    pub async fn storage_list_folder(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
    ) -> Result<crate::StorageFolder> {
        let session = self.connected(&peer)?;
        crate::storage::list(&self.shared, &session, path.into()).await
    }

    /// Convenience alias for [`Node::storage_list`] taking `&DeviceId` and `&str`.
    pub async fn list_storage(&self, peer: &DeviceId, path: &str) -> Result<Vec<crate::StorageEntry>> {
        self.storage_list(*peer, path).await
    }

    /// Fetches a small JPEG thumbnail (<= 32 KiB, ~256 px) for a photo or video
    /// at `path` on a connected phone (`storage.thumb`). Returns
    /// [`Error::Unsupported`] when the phone does not offer `storage.thumb`.
    pub async fn storage_thumb(&self, peer: DeviceId, path: impl Into<String>) -> Result<Vec<u8>> {
        let session = self.connected(&peer)?;
        crate::storage::thumb(&self.shared, &session, path.into()).await
    }

    /// Reads a byte range `[offset, offset + length)` (or to end of file if
    /// `length` is `None`) from `path` on a connected phone (`storage.read`).
    pub async fn storage_read(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        offset: u64,
        length: Option<u64>,
    ) -> Result<(crate::StorageReadMeta, Vec<u8>)> {
        let (meta, mut recv) = self.storage_read_stream(peer, path, offset, length).await?;
        let mut buf = Vec::with_capacity((meta.length.min(16 * 1024 * 1024)) as usize);
        while let Some(chunk) = recv.read_chunk(64 * 1024).await.map_err(|_| crate::Error::Offline)? {
            if (buf.len() + chunk.len()) as u64 > meta.length {
                return Err(crate::Error::Protocol("phone sent more bytes than length".into()));
            }
            buf.extend_from_slice(&chunk);
        }
        if buf.len() as u64 != meta.length {
            return Err(crate::Error::Offline);
        }
        Ok((meta, buf))
    }

    /// Opens a ranged read stream from `path` on a connected phone
    /// (`storage.read`), returning the metadata and raw QUIC receive stream.
    pub async fn storage_read_stream(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        offset: u64,
        length: Option<u64>,
    ) -> Result<(crate::StorageReadMeta, iroh::endpoint::RecvStream)> {
        let session = self.connected(&peer)?;
        crate::storage::open_read_stream(&self.shared, &session, path.into(), offset, length).await
    }

    /// Starts copying `path` from a connected phone's shared storage into
    /// `save_dir` in the background, emitting [`NodeEvent::Transfer`] updates
    /// and allowing pause, resume, and cancel through the normal transfer
    /// controls.
    pub async fn storage_save(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        save_dir: std::path::PathBuf,
        max_size: u64,
    ) -> Result<crate::StorageSaveStarted> {
        let session = self.connected(&peer)?;
        crate::storage::start_save(&self.shared, &session, path.into(), save_dir, max_size).await
    }

    /// Copies the file `path` on a connected device into `file`, a new one at `part`, and
    /// goes on where it was when the connection drops, as `options` say. `part` stays, also
    /// when this fails. One this device has no room for is [`Error::NoSpace`] before any of
    /// it came. A file that changes there meanwhile is an error, unless it only got longer:
    /// then it arrives as it was.
    pub async fn storage_fetch(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        file: tokio::fs::File,
        part: std::path::PathBuf,
        options: crate::StorageFetchOptions<impl Fn() -> bool, impl FnMut(crate::StorageFetchProgress)>,
    ) -> Result<crate::StorageFetched> {
        if !self.shared.store.is_paired(&peer)? {
            return Err(Error::NotPaired);
        }
        crate::storage::fetch_to(&self.shared, peer, path.into(), (file, part), options).await
    }

    /// Copies the file `path` on a connected device into the local file `dest`,
    /// which is there only when all of it arrived. When the connection drops, it waits up
    /// to a minute for the device and goes on where it was.
    pub async fn storage_download(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        dest: std::path::PathBuf,
    ) -> Result<crate::StorageReadMeta> {
        self.connected(&peer)?;
        crate::storage::download(&self.shared, peer, path.into(), dest).await
    }

    /// Starts copying the local file `source` to `path` on a connected phone in
    /// the background, reported and controlled like [`Node::storage_save`].
    /// `source` is a path without links in it (as `canonicalize` gives): it's opened
    /// again after a pause, and refused if a link has taken its place.
    /// Without `replace` it ends where the phone has a file by then; one from before 0.1.8
    /// doesn't look, so ask it first ([`Node::storage_read_stream`]).
    pub async fn storage_upload(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        source: std::path::PathBuf,
        replace: bool,
    ) -> Result<crate::StorageSaveStarted> {
        let session = self.connected(&peer)?;
        crate::storage::start_upload(&self.shared, &session, path.into(), source, replace).await
    }

    /// Active and recent background storage copies, both ways, newest first.
    pub fn storage_save_transfers(&self) -> Vec<crate::Transfer> {
        self.shared.storage.lock().unwrap_or_else(|e| e.into_inner()).saves()
    }

    /// One active or recent background storage copy by ID.
    pub fn storage_save_transfer(&self, id: &str) -> Option<crate::Transfer> {
        self.shared.storage.lock().unwrap_or_else(|e| e.into_inner()).save(id)
    }

    /// Uploads a local file to `path` on a connected phone (`storage.write`).
    pub async fn storage_write(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        source: &std::path::Path,
    ) -> Result<crate::StorageWriteDone> {
        self.storage_write_with_id(peer, path, source, None, None).await
    }

    /// [`Node::storage_write`], but only over one of the versions in `replaces`,
    /// or where nothing is. A phone from before 0.1.8 doesn't look and replaces
    /// whatever is there, so ask it first ([`Node::storage_read_stream`]).
    pub async fn storage_write_over(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        source: &std::path::Path,
        replaces: Vec<crate::StorageVersion>,
    ) -> Result<crate::StorageWriteDone> {
        let session = self.connected(&peer)?;
        crate::storage::write_with_id(
            &self.shared,
            &session,
            crate::storage::new_upload_id(),
            path.into(),
            crate::FileSource::Path(source.to_path_buf()),
            None,
            Some(replaces),
            None,
            None,
        )
        .await
    }

    /// Whether the file `path` on a connected device holds the same bytes as
    /// the local file `source`: its version there if it does. It's read across
    /// only when both are the same size.
    pub async fn storage_same_content(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        source: &std::path::Path,
    ) -> Result<Option<crate::StorageVersion>> {
        let session = self.connected(&peer)?;
        crate::storage::same_content(&self.shared, &session, path.into(), source.to_path_buf()).await
    }

    /// Uploads `size` bytes to `path` on a connected phone (`storage.write`) as
    /// they arrive on `pieces`. Closing `pieces` early stops it, with nothing
    /// changed on the phone. `replaces`: as in [`Node::storage_write_over`].
    pub async fn storage_write_pieces(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        size: u64,
        replaces: Vec<crate::StorageVersion>,
        pieces: tokio::sync::mpsc::Receiver<Vec<u8>>,
    ) -> Result<crate::StorageWriteDone> {
        let session = self.connected(&peer)?;
        crate::storage::write_pieces(&self.shared, &session, path.into(), size, replaces, pieces).await
    }

    /// Uploads a local file to `path` on a connected phone (`storage.write`),
    /// reusing `id` when resuming an interrupted upload.
    pub async fn storage_write_with_id(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        source: &std::path::Path,
        id: Option<String>,
        stop_after: Option<u64>,
    ) -> Result<crate::StorageWriteDone> {
        let session = self.connected(&peer)?;
        let id = id.unwrap_or_else(crate::storage::new_upload_id);
        crate::storage::write_with_id(
            &self.shared,
            &session,
            id,
            path.into(),
            crate::FileSource::Path(source.to_path_buf()),
            None,
            None,
            stop_after,
            None,
        )
        .await
    }

    /// When part of a file last went across in [`Node::storage_fetch`], [`Node::storage_save`],
    /// [`Node::storage_write_over`] and the other uploads of a file, or
    /// [`Node::storage_same_content`]: one that hangs moves nothing. What's read from
    /// [`Node::storage_read_stream`] isn't counted.
    pub fn storage_moved_at(&self) -> Option<std::time::Instant> {
        self.shared.storage.lock().unwrap_or_else(|e| e.into_inner()).moved
    }

    /// Creates a directory at `path` on a connected phone (`storage.mkdir`).
    pub async fn storage_mkdir(&self, peer: DeviceId, path: impl Into<String>) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::storage::mkdir(&self.shared, &session, path.into()).await
    }

    /// Renames or moves `from` to `to` on a connected phone (`storage.rename`).
    /// With `replace`, a file already at `to` is replaced, as a rename on a
    /// disk does; a phone from before 0.1.7 refuses that rename instead.
    pub async fn storage_rename(
        &self,
        peer: DeviceId,
        from: impl Into<String>,
        to: impl Into<String>,
        replace: bool,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::storage::rename(&self.shared, &session, from.into(), to.into(), replace).await
    }

    /// Deletes `path` on a connected phone (`storage.delete`).
    pub async fn storage_delete(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        confirmed: bool,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::storage::delete(&self.shared, &session, path.into(), confirmed, false).await
    }

    /// Deletes the folder at `path` on a connected phone, only if nothing at
    /// all is in it. List it first: a phone from before 0.1.8 doesn't check.
    pub async fn storage_remove_empty_folder(&self, peer: DeviceId, path: impl Into<String>) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::storage::delete(&self.shared, &session, path.into(), true, true).await
    }

    /// Notifies connected PCs that have `path` open in File Explorer that its
    /// contents changed (`storage.changed`, debounced to at most once per second).
    pub async fn storage_changed(&self, path: impl Into<String>) {
        crate::storage::notify_changed(&self.shared, path.into()).await;
    }

    /// Directory paths currently watched by any connected PC (most recently
    /// listed folders).
    pub fn storage_open_folders(&self) -> Vec<String> {
        self.shared.storage.lock().unwrap_or_else(|e| e.into_inner()).open_folders_all()
    }
}
