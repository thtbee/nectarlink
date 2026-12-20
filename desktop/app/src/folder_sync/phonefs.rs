// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// `rel_path` inside a rule's `folder`. Sync never gets this far for a folder
/// [`phone_storage_relative`] turns down.
pub(super) fn join_phone_path(folder: &str, rel_path: &str) -> String {
    let trimmed = phone_storage_relative(folder).unwrap_or_default();
    if trimmed.is_empty() {
        rel_path.to_owned()
    } else if rel_path.is_empty() {
        trimmed
    } else {
        format!("{trimmed}/{rel_path}")
    }
}

/// Whether a phone file can be saved here under the same name. Windows
/// refuses `:`, reserved names such as `CON`, and trailing dots or spaces, and
/// `C:x` would even resolve to a path on drive C outside the sync folder.
pub(super) fn storable_here(name: &str) -> bool {
    !cfg!(windows) || nectarlink_core::storable_name(name) == name
}

/// A phone folder's files, whether all non-ignored subfolders could be read,
/// and the sync keys skipped by `matcher`.
pub(super) async fn list_phone_entries(
    node: &Node,
    peer: DeviceId,
    base_folder: &str,
    matcher: &IgnoreMatcher,
) -> nectarlink_core::Result<(Vec<SyncEntry>, bool, IgnoredEntries)> {
    let mut complete = true;
    let mut out = Vec::new();
    let mut ignored = IgnoredEntries::default();
    let mut queue = std::collections::VecDeque::new();
    queue.push_back((String::new(), 0usize));

    while let Some((rel_dir, depth)) = queue.pop_front() {
        let remote_dir = join_phone_path(base_folder, &rel_dir);
        let entries = match node.storage_list(peer, &remote_dir).await {
            Ok(list) => list,
            Err(err) if rel_dir.is_empty() => return Err(err),
            Err(_) => {
                complete = false;
                continue;
            }
        };
        for entry in entries {
            if is_internal_sync_name(&entry.name) || !storable_here(&entry.name) {
                continue;
            }
            let rel_path =
                if rel_dir.is_empty() { entry.name.clone() } else { format!("{rel_dir}/{}", entry.name) };
            if entry.is_dir {
                if matcher.should_descend_dir(&rel_path) {
                    if depth < MAX_SUBFOLDER_DEPTH {
                        queue.push_back((rel_path, depth + 1));
                    }
                } else {
                    ignored.dirs.insert(sync_key(&rel_path));
                }
            } else if matcher.is_ignored(&rel_path, false) {
                ignored.files.insert(sync_key(&rel_path));
            } else {
                out.push(SyncEntry { rel_path, size: entry.size, modified_ms: entry.modified });
            }
        }
    }

    out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok((out, complete, ignored))
}

pub(super) fn temp_part_path(dest: &Path) -> Option<PathBuf> {
    let file_name = dest.file_name()?.to_string_lossy();
    Some(dest.with_file_name(format!(".{file_name}.nectarlink.part")))
}

/// Streams a chunked reader to a `.nectarlink.part` temporary file, verifies
/// that the byte count and BLAKE3 digest match the written file on disk, and
/// atomically renames the temporary file to `dest`.
#[cfg(test)]
pub async fn write_verified_part_file<R>(
    mut reader: R,
    expected_len: u64,
    dest: &Path,
) -> std::io::Result<blake3::Hash>
where
    R: tokio::io::AsyncRead + Unpin,
{
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let part_path = temp_part_path(dest)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "missing file name"))?;
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    let mut file = tokio::fs::File::create(&part_path).await?;
    let mut stream_hasher = blake3::Hasher::new();
    let mut written = 0u64;
    let mut buf = vec![0u8; STREAM_CHUNK_SIZE];

    let write_res: std::io::Result<()> = async {
        loop {
            let n = reader.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            written = written.saturating_add(n as u64);
            if written > expected_len {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "stream exceeded expected length",
                ));
            }
            stream_hasher.update(&buf[..n]);
            file.write_all(&buf[..n]).await?;
        }
        if written != expected_len {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "stream ended before expected length",
            ));
        }
        file.flush().await?;
        file.sync_all().await?;
        Ok(())
    }
    .await;

    drop(file);
    if let Err(err) = write_res {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(err);
    }

    let streamed_hash = stream_hasher.finalize();
    let part_clone = part_path.clone();
    let verified = tokio::task::spawn_blocking(move || -> std::io::Result<(u64, blake3::Hash)> {
        let mut f = std::fs::File::open(&part_clone)?;
        let len = f.metadata()?.len();
        let mut disk_hasher = blake3::Hasher::new();
        std::io::copy(&mut f, &mut disk_hasher)?;
        Ok((len, disk_hasher.finalize()))
    })
    .await
    .map_err(std::io::Error::other)??;

    if verified.0 != expected_len || verified.1 != streamed_hash {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "staged file size or BLAKE3 hash mismatch",
        ));
    }

    if let Err(err) = tokio::fs::rename(&part_path, dest).await {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(err);
    }

    Ok(streamed_hash)
}

/// A phone file read into its `.nectarlink.part` file beside `dest`, checked.
pub(super) struct Fetched {
    pub(super) part: PathBuf,
    pub(super) size: u64,
    pub(super) phone_ms: i64,
    pub(super) hash: blake3::Hash,
}

pub(super) fn still_as_listed(path: &Path, listed: Option<(u64, i64)>) -> std::io::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(m) => Ok(m.is_file() && listed == Some((m.len(), mtime_ms(&m)))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(listed.is_none()),
        Err(e) => Err(e),
    }
}

pub(super) fn place_pull(
    part: &Path,
    dest: &Path,
    listed: Option<(u64, i64)>,
    conflict: impl FnOnce() -> PathBuf,
) -> std::io::Result<bool> {
    let placed = still_as_listed(dest, listed).and_then(|unchanged| {
        if unchanged {
            std::fs::rename(part, dest)?;
        } else if std::fs::symlink_metadata(dest).is_ok_and(|m| m.is_file()) {
            // In phone-to-PC mode even the next pass may replace the edit.
            keep_both(part, dest, &conflict())?;
        } else {
            return Ok(false);
        }
        Ok(true)
    });
    if !matches!(placed, Ok(true)) {
        let _ = std::fs::remove_file(part);
    }
    placed
}

/// Reads a phone file into a `.nectarlink.part` file beside `dest` and checks
/// what landed on disk against what the phone sent. `dest` isn't touched.
pub(super) async fn fetch_phone_file(
    node: &Node,
    peer: DeviceId,
    remote: String,
    pc_dir: &Path,
    pc_path: &str,
) -> Result<Fetched, String> {
    use tokio::io::AsyncWriteExt;

    let (check_dir, check_path) = (pc_dir.to_path_buf(), pc_path.to_owned());
    tokio::task::spawn_blocking(move || resolve_inside_pc_dir(&check_dir, &check_path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let (meta, mut recv) =
        node.storage_read_stream(peer, remote, 0, None).await.map_err(|e| e.to_string())?;
    if meta.length != meta.size {
        return Err("the phone sent part of the file".into());
    }
    let pc_dir_owned = pc_dir.to_path_buf();
    let pc_path_owned = pc_path.to_owned();
    // The folder walk and the leftover part file are plain file calls, so they
    // run off the async runtime.
    let part_path = tokio::task::spawn_blocking(move || -> Result<PathBuf, String> {
        let dest =
            ensure_parent_dirs_inside_pc_dir(&pc_dir_owned, &pc_path_owned).map_err(|e| e.to_string())?;
        let part_path = temp_part_path(&dest).ok_or("no file name")?;
        match std::fs::symlink_metadata(&part_path) {
            Ok(m) if m.is_file() => {
                let _ = std::fs::remove_file(&part_path);
            }
            Ok(_) => return Err("refusing to follow symlink or non-file for part file".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        Ok(part_path)
    })
    .await
    .map_err(|e| e.to_string())??;

    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&part_path)
        .await
        .map_err(|e| e.to_string())?;
    let mut stream_hasher = blake3::Hasher::new();
    let mut written = 0u64;

    let ok = async {
        while let Some(chunk) = recv.read_chunk(STREAM_CHUNK_SIZE).await.ok()? {
            if chunk.is_empty() {
                break;
            }
            written = written.saturating_add(chunk.len() as u64);
            if written > meta.length {
                return None;
            }
            stream_hasher.update(&chunk);
            file.write_all(&chunk).await.ok()?;
        }
        if written != meta.length {
            return None;
        }
        file.flush().await.ok()?;
        file.sync_all().await.ok()?;
        Some(())
    }
    .await;

    drop(file);
    if ok.is_none() {
        safe_remove_part(pc_dir, pc_path, &part_path);
        return Err("the copy from the phone didn't finish".into());
    }

    let streamed_hash = stream_hasher.finalize();
    let part_clone = part_path.clone();
    let verified = tokio::task::spawn_blocking(move || -> Option<(u64, blake3::Hash)> {
        let mut f = std::fs::File::open(&part_clone).ok()?;
        let len = f.metadata().ok()?.len();
        let mut disk_hasher = blake3::Hasher::new();
        std::io::copy(&mut f, &mut disk_hasher).ok()?;
        Some((len, disk_hasher.finalize()))
    })
    .await
    .ok()
    .flatten();

    let Some((disk_len, disk_hash)) = verified else {
        safe_remove_part(pc_dir, pc_path, &part_path);
        return Err("can't read the copy back".into());
    };
    if disk_len != meta.length || disk_hash != streamed_hash {
        safe_remove_part(pc_dir, pc_path, &part_path);
        return Err("the copy on disk doesn't match what the phone sent".into());
    }
    Ok(Fetched { part: part_path, size: meta.size, phone_ms: meta.modified, hash: disk_hash })
}
