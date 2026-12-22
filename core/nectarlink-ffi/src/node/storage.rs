// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

#[uniffi::export]
impl NectarlinkNode {
    /// This phone's photo library changed: PCs that show it catch up.
    pub async fn photos_changed(&self) {
        let node = self.node.clone();
        self.run(async move { node.photos_changed().await }).await;
    }

    /// A folder on this phone changed (`""` for root): PCs that have it open
    /// in File Explorer refresh it (`storage.changed`, debounced).
    pub async fn storage_changed(&self, path: String) {
        let node = self.node.clone();
        self.run(async move { node.storage_changed(path).await }).await;
    }

    /// Directory paths currently watched by any connected PC (most recently
    /// listed folders).
    pub fn storage_open_folders(&self) -> Vec<String> {
        self.node.storage_open_folders()
    }

    /// A photo or screenshot just appeared on this phone: tells the PCs
    /// that show photos (and are allowed them).
    pub async fn photo_taken(&self, photo: Photo) -> Result<()> {
        let node = self.node.clone();
        let photo = core::Photo {
            id: photo.id,
            name: photo.name,
            size: photo.size,
            taken: photo.taken,
            screenshot: photo.screenshot,
            thumb: photo.thumb,
        };
        self.run(async move { Ok(node.photo_taken(photo).await?) }).await
    }

    /// Play on phone: reads up to `length` bytes (at most 4 MiB) from
    /// `offset` of the video file the PC `peer` offered. Blocks; call off the
    /// main thread (a player's data source does).
    pub fn watch_file_read(
        &self,
        peer: String,
        offset: u64,
        length: u64,
    ) -> Result<WatchFileChunk, NectarlinkError> {
        let peer_id = parse_id(&peer)?;
        let node = self.node.clone();
        let (size, data) =
            self.block_on_rt(async move { node.watch_file_read(peer_id, offset, length).await })?;
        Ok(WatchFileChunk { size, data })
    }

    /// Lists entries in a directory on a connected paired device (`storage.list`).
    /// `Denied` from a PC: it doesn't share its folders.
    pub fn list_remote_storage(
        &self,
        peer: String,
        path: String,
    ) -> Result<Vec<RemoteStorageEntry>, NectarlinkError> {
        let peer_id = parse_id(&peer)?;
        let node = self.node.clone();
        let req_path = path.clone();
        let entries = self.block_on_rt(async move { node.list_storage(&peer_id, &req_path).await })?;
        let prefix = path.trim_matches('/');
        Ok(entries
            .into_iter()
            .map(|e| RemoteStorageEntry {
                path: if prefix.is_empty() { e.name.clone() } else { format!("{prefix}/{}", e.name) },
                name: e.name,
                kind: if e.is_dir { "dir".into() } else { "file".into() },
                size: e.size,
                modified: e.modified,
            })
            .collect())
    }

    /// Starts copying a file from a connected PC into `save_dir` in the
    /// background; returns the transfer's ID. It arrives as `Event::Transfer`
    /// like files the PC sends, with the same pause, resume and cancel.
    pub async fn save_remote_storage(
        &self,
        peer: String,
        remote_path: String,
        save_dir: String,
    ) -> Result<String> {
        let peer = parse_id(&peer)?;
        let node = self.node.clone();
        self.run(async move {
            Ok(node.storage_save(peer, remote_path, save_dir.into(), u64::MAX).await?.transfer_id)
        })
        .await
    }

    /// Downloads a remote file from a connected paired device (`storage.read`) in
    /// 128 KiB chunks into `local_dest`.
    pub fn download_remote_storage(&self, peer: String, remote_path: String, local_dest: String) -> bool {
        let Ok(peer_id) = parse_id(&peer) else {
            return false;
        };
        let node = self.node.clone();
        self.block_on_rt(async move {
            use tokio::io::AsyncWriteExt;
            // tokio's file I/O keeps the runtime's two worker threads free.
            if let Some(parent) = std::path::Path::new(&local_dest).parent()
                && !parent.as_os_str().is_empty()
            {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            let Ok(mut f) = tokio::fs::File::create(&local_dest).await else {
                return false;
            };
            let mut offset = 0u64;
            let chunk_len = 128 * 1024u64;
            // Complete only once every byte the peer says the file has is
            // here: a read that comes back short or empty before then (the
            // file shrank, the peer stopped) is a failed download, not a
            // smaller file.
            let complete = loop {
                let Ok((meta, chunk)) =
                    node.storage_read(peer_id, remote_path.clone(), offset, Some(chunk_len)).await
                else {
                    break false;
                };
                if meta.size == 0 {
                    break true;
                }
                if chunk.is_empty() || f.write_all(&chunk).await.is_err() {
                    break false;
                }
                offset += chunk.len() as u64;
                if offset >= meta.size {
                    break true;
                }
            };
            if complete && f.flush().await.is_ok() {
                return true;
            }
            drop(f);
            let _ = tokio::fs::remove_file(&local_dest).await;
            false
        })
    }
}
