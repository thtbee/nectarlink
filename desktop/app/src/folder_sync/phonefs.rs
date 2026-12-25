// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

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

/// What's in the phone's folder of a rule. An error only when that folder
/// itself can't be read: folders in it that can't are noted in the listing.
pub(super) async fn list_phone_entries(
    node: &Node,
    peer: DeviceId,
    base_folder: &str,
    matcher: &IgnoreMatcher,
) -> nectarlink_core::Result<Listing> {
    let mut out = Listing::default();
    let mut queue = std::collections::VecDeque::new();
    queue.push_back((String::new(), 0usize));

    while let Some((rel_dir, depth)) = queue.pop_front() {
        let remote_dir = join_phone_path(base_folder, &rel_dir);
        let listed = match node.storage_list_folder(peer, &remote_dir).await {
            Ok(listed) => listed,
            Err(err) if rel_dir.is_empty() => return Err(err),
            Err(err) => {
                tracing::debug!(%err, "folder sync can't read a folder on the phone");
                out.unreadable.insert(sync_key(&rel_dir));
                continue;
            }
        };
        if !listed.complete {
            out.unreadable.insert(sync_key(&rel_dir));
        }
        for entry in listed.entries {
            if is_internal_sync_name(&entry.name) {
                out.conflicts += usize::from(is_conflict_copy(&entry.name));
                continue;
            }
            if !storable_here(&entry.name) {
                out.unstorable += 1;
                continue;
            }
            let rel_path =
                if rel_dir.is_empty() { entry.name.clone() } else { format!("{rel_dir}/{}", entry.name) };
            if entry.is_dir {
                if !matcher.should_descend_dir(&rel_path) {
                    out.ignored.dirs.insert(sync_key(&rel_path));
                } else if depth < MAX_SUBFOLDER_DEPTH {
                    queue.push_back((rel_path, depth + 1));
                } else {
                    out.too_deep.insert(sync_key(&rel_path));
                }
            } else if matcher.is_ignored(&rel_path, false) {
                out.ignored.files.insert(sync_key(&rel_path));
            } else {
                out.files.push(SyncEntry { rel_path, size: entry.size, modified_ms: entry.modified });
            }
        }
    }

    out.finish();
    Ok(out)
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

/// What [`place_pull`] did with the phone's copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pulled {
    Placed,
    /// The PC's file changed since it was listed, and was kept beside it.
    KeptBoth,
    /// Something that isn't a file is in the way: nothing was done.
    Refused,
}

/// Puts the phone's copy at `dest`, where the pass listed `listed`.
pub(super) fn place_pull(
    part: &Path,
    dest: &Path,
    listed: Option<(u64, i64)>,
    conflict: impl FnOnce() -> PathBuf,
) -> std::io::Result<Pulled> {
    let placed = still_as_listed(dest, listed).and_then(|unchanged| {
        if unchanged {
            std::fs::rename(part, dest)?;
            Ok(Pulled::Placed)
        } else if std::fs::symlink_metadata(dest).is_ok_and(|m| m.is_file()) {
            keep_both(part, dest, &conflict())?;
            Ok(Pulled::KeptBoth)
        } else {
            Ok(Pulled::Refused)
        }
    });
    if !matches!(placed, Ok(Pulled::Placed | Pulled::KeptBoth)) {
        let _ = std::fs::remove_file(part);
    }
    placed
}

/// The phone's folders looked at again right before a file there is replaced
/// or removed. The pass listed everything at its start, and copying can take
/// hours: what changed on the phone since is left for the next pass.
pub(super) struct PhoneNow<'a> {
    node: &'a Node,
    peer: DeviceId,
    folder: &'a str,
    /// Each folder's entries by [`sync_key`] of their name, and until when
    /// they're good enough.
    seen: HashMap<String, (HashMap<String, PhoneEntry>, Instant)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PhoneEntry {
    File(u64, i64),
    /// A folder, or several entries sharing the name.
    Other,
}

impl<'a> PhoneNow<'a> {
    pub(super) fn new(node: &'a Node, peer: DeviceId, folder: &'a str) -> Self {
        Self { node, peer, folder, seen: HashMap::new() }
    }

    /// The entries of `rel_dir`. A folder that isn't there has none.
    async fn entries(&mut self, rel_dir: &str) -> Result<&mut HashMap<String, PhoneEntry>, String> {
        let key = sync_key(rel_dir);
        if !self.seen.get(&key).is_some_and(|(_, until)| Instant::now() < *until) {
            let started = Instant::now();
            let listed =
                match self.node.storage_list_folder(self.peer, join_phone_path(self.folder, rel_dir)).await {
                    Ok(listed) if listed.complete => listed.entries,
                    Ok(_) => return Err("the phone's folder is too big to check".into()),
                    Err(nectarlink_core::Error::NotFound) => Vec::new(),
                    Err(error) => return Err(error.to_string()),
                };
            let mut entries = HashMap::with_capacity(listed.len());
            for entry in listed {
                let now = if entry.is_dir {
                    PhoneEntry::Other
                } else {
                    PhoneEntry::File(entry.size, entry.modified)
                };
                entries.entry(sync_key(&entry.name)).and_modify(|e| *e = PhoneEntry::Other).or_insert(now);
            }
            // A few seconds, or longer for a folder that takes long to list:
            // looking mustn't take more time than copying.
            let good_for = (started.elapsed() * 4).clamp(Duration::from_secs(3), Duration::from_secs(30));
            self.seen.insert(key.clone(), (entries, Instant::now() + good_for));
        }
        self.seen.get_mut(&key).map(|(entries, _)| entries).ok_or_else(|| "not listed".into())
    }

    /// Whether the phone's `rel_path` is still what the pass listed: that
    /// size and date, or nothing.
    pub(super) async fn is_still(
        &mut self,
        rel_path: &str,
        listed: Option<(u64, i64)>,
    ) -> Result<bool, String> {
        let (dir, name) = rel_path.rsplit_once('/').unwrap_or(("", rel_path));
        let now = self.entries(dir).await?.get(&sync_key(name)).copied();
        Ok(now == listed.map(|(size, ms)| PhoneEntry::File(size, ms)))
    }

    /// `rel_path`, or the first numbered name beside it that's free on the phone.
    pub(super) async fn free_name(&mut self, rel_path: &str) -> Result<String, String> {
        let (dir, name) = rel_path.rsplit_once('/').unwrap_or(("", rel_path));
        let entries = self.entries(dir).await?;
        let free = (1..=1_000)
            .map(|n| if n == 1 { name.to_owned() } else { numbered_name(name, n) })
            .find(|name| !entries.contains_key(&sync_key(name)))
            .ok_or("no free name for a conflict copy on the phone")?;
        // Taken from here on, for the next one in this folder.
        entries.insert(sync_key(&free), PhoneEntry::Other);
        Ok(if dir.is_empty() { free } else { format!("{dir}/{free}") })
    }
}

/// The size, date and BLAKE3 hash of a file on the phone, read across without
/// keeping it.
pub(super) async fn hash_phone_file(
    node: &Node,
    peer: DeviceId,
    remote: String,
) -> Result<(u64, i64, blake3::Hash), String> {
    let (meta, mut recv) =
        node.storage_read_stream(peer, remote, 0, None).await.map_err(|e| e.to_string())?;
    let mut hasher = blake3::Hasher::new();
    let mut read = 0u64;
    while let Some(chunk) = recv.read_chunk(STREAM_CHUNK_SIZE).await.map_err(|e| e.to_string())? {
        read = read.saturating_add(chunk.len() as u64);
        hasher.update(&chunk);
    }
    if meta.length != meta.size || read != meta.size {
        return Err("the phone sent part of the file".into());
    }
    Ok((meta.size, meta.modified, hasher.finalize()))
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
