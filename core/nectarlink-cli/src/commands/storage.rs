// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A phone's shared storage.

use std::{
    hash::{BuildHasher, Hasher, RandomState},
    path::Path,
};

use nectarlink_core::{CancellationToken, StorageFetchOptions, StorageFetchProgress};

use crate::*;

/// Whether a paired device is a computer: its folders can only be read.
fn is_pc(info: &DeviceInfo) -> bool {
    match info.kind {
        DeviceKind::Desktop | DeviceKind::Laptop | DeviceKind::Server => true,
        DeviceKind::Phone | DeviceKind::Tablet => false,
        DeviceKind::Unknown => matches!(info.os.as_str(), "windows" | "macos" | "linux"),
    }
}

/// `nectarlink storage`: browses and edits a paired phone's shared storage.
pub(crate) async fn storage(node: &Node, device: &str, at: &[SocketAddr], action: &StorageArg) -> Result<()> {
    let id = resolve(node, device)?;
    if !at.is_empty() {
        node.add_known_addrs(id, at);
    }
    let changes = !matches!(action, StorageArg::Ls { .. } | StorageArg::Get { .. });
    if changes && node.paired_devices()?.iter().any(|d| d.id == id && is_pc(&d.info)) {
        bail!("a PC's folders are read only: files can be listed and downloaded, not changed");
    }
    wait_until_online(node, id).await?;
    match action {
        StorageArg::Ls { path } => {
            let entries = node
                .storage_list(id, path.clone())
                .await
                .with_context(|| format!("failed to list {path:?}"))?;
            if entries.is_empty() {
                say!("(empty)");
            }
            for e in entries {
                if e.is_dir {
                    say!("dir        {:>10}  {}/", "-", e.name);
                } else {
                    say!("file  {:>10} B  {}", e.size, e.name);
                }
            }
        }
        StorageArg::Get { remote, local, offset, length } => {
            let out = match local {
                Some(p) => p.clone(),
                None => {
                    let file_name = remote.rsplit('/').next().unwrap_or(remote.as_str());
                    if file_name.is_empty() {
                        bail!("specify a file path on the phone");
                    }
                    PathBuf::from(file_name)
                }
            };
            let size = download(node, id, remote, *offset, *length, &out).await?;
            say!("Saved {} ({size} bytes).", out.display());
        }
        StorageArg::Put { local, remote, force } => {
            let failed = || format!("failed to upload {} -> {remote}", local.display());
            let there = match node.storage_read_stream(id, remote.clone(), 0, Some(0)).await {
                Ok((meta, _)) => {
                    Some(nectarlink_core::StorageVersion { size: meta.size, modified: meta.modified })
                }
                Err(nectarlink_core::Error::NotFound) => None,
                Err(e) => return Err(e).with_context(failed),
            };
            if there.is_some() && !*force {
                bail!("{remote} is there already; --force replaces it");
            }
            // The phone looks again before it puts the file there.
            let replaces = Vec::from_iter(there);
            let done =
                node.storage_write_over(id, remote.clone(), local, replaces).await.with_context(failed)?;
            say!("Uploaded {remote} ({} bytes).", done.size);
        }
        StorageArg::Mkdir { path } => {
            node.storage_mkdir(id, path.clone())
                .await
                .with_context(|| format!("failed to create folder {path:?}"))?;
            say!("Created {path}/");
        }
        StorageArg::Rm { path, unconfirmed } => {
            node.storage_delete(id, path.clone(), !*unconfirmed)
                .await
                .with_context(|| format!("failed to delete {path:?}"))?;
            say!("Deleted {path}");
        }
        StorageArg::Mv { from, to } => {
            node.storage_rename(id, from.clone(), to.clone(), false)
                .await
                .with_context(|| format!("failed to rename {from:?} -> {to:?}"))?;
            say!("Renamed {from} -> {to}");
        }
    }
    Ok(())
}

/// How long `storage get` waits for a device that went away in the middle.
const BACK_WITHIN: Duration = Duration::from_secs(2 * 60);

/// Copies a phone's file (or a part of it) to `out`, whatever its size. Returns how many
/// bytes that was. A whole file takes `out`'s place only once all of it is here.
async fn download(
    node: &Node,
    id: DeviceId,
    remote: &str,
    offset: u64,
    length: Option<u64>,
    out: &Path,
) -> Result<u64> {
    let not_written = || format!("failed to write {}", out.display());
    let whole = offset == 0 && length.is_none();
    if whole && let Some(target) = replaceable(out).with_context(not_written)? {
        return download_whole(node, id, remote, &target).await;
    }
    let failed = || format!("failed to read {remote:?}");
    let (meta, mut recv) = node.storage_read_stream(id, remote, offset, length).await.with_context(failed)?;
    let mut file = std::io::BufWriter::new(std::fs::File::create(out).with_context(not_written)?);
    let mut size = 0u64;
    while let Some(chunk) = recv.read_chunk(256 * 1024).await.with_context(failed)? {
        size += chunk.len() as u64;
        file.write_all(&chunk).with_context(not_written)?;
    }
    file.flush().with_context(not_written)?;
    if size != meta.length {
        bail!("{} of {} bytes of {remote:?} arrived", size, meta.length);
    }
    Ok(size)
}

/// Copies a phone's file beside `target`, over connections that drop, and puts it in its place.
async fn download_whole(node: &Node, id: DeviceId, remote: &str, target: &Path) -> Result<u64> {
    let not_written = || format!("failed to write {}", target.display());
    let part = Part::beside(target);
    let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&part.0);
    let file = tokio::fs::File::from_std(file.with_context(not_written)?);
    let cancel = CancellationToken::new();
    let mut waiting = false;
    let options =
        StorageFetchOptions::new(BACK_WITHIN).cancel(cancel.clone()).progress(|at: StorageFetchProgress| {
            if at.waiting && !waiting {
                eprintln!("The connection dropped. Waiting for the device to come back.");
            }
            waiting = at.waiting;
        });
    let fetched = {
        let fetch = node.storage_fetch(id, remote, file, part.0.clone(), options);
        tokio::pin!(fetch);
        tokio::select! {
            fetched = &mut fetch => fetched,
            // Its part goes too.
            Ok(()) = tokio::signal::ctrl_c() => {
                cancel.cancel();
                fetch.await
            }
        }
    };
    let fetched = match fetched {
        Err(nectarlink_core::Error::NoSpace) => {
            bail!("not enough room for {remote:?} beside {}", target.display())
        }
        Err(nectarlink_core::Error::Cancelled) => bail!("stopped"),
        fetched => fetched.with_context(|| format!("failed to read {remote:?}"))?,
    };
    if let Ok(there) = std::fs::metadata(target) {
        // Who may read and write it stays as it was.
        std::fs::set_permissions(&part.0, there.permissions()).with_context(not_written)?;
    }
    std::fs::rename(&part.0, target).with_context(not_written)?;
    Ok(fetched.version.size)
}

/// Where a file goes that takes `out`'s place, or `None` when nothing can take it: a pipe,
/// `/dev/null`, a link to nowhere. Fails when `out` may not be written.
fn replaceable(out: &Path) -> std::io::Result<Option<PathBuf>> {
    match std::fs::metadata(out) {
        Ok(there) if there.is_file() => {
            std::fs::OpenOptions::new().write(true).open(out)?;
            // The file a link leads to, not the link.
            std::fs::canonicalize(out).map(Some)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && std::fs::symlink_metadata(out).is_err() => {
            std::path::absolute(out).map(Some)
        }
        _ => Ok(None),
    }
}

/// What came of a file so far. It goes when it's dropped, unless it was renamed.
struct Part(PathBuf);

impl Part {
    fn beside(target: &Path) -> Self {
        let id = RandomState::new().build_hasher().finish();
        Self(target.with_file_name(format!(".{id:016x}.nectarlink-part")))
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_phones_take_changes_to_their_files() {
        let device = |kind, os: &str| DeviceInfo {
            name: "Test".into(),
            kind,
            os: os.into(),
            os_ver: String::new(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
            app: None,
        };
        assert!(is_pc(&device(DeviceKind::Desktop, "windows")));
        assert!(is_pc(&device(DeviceKind::Laptop, "macos")));
        assert!(is_pc(&device(DeviceKind::Server, "linux")));
        assert!(is_pc(&device(DeviceKind::Unknown, "linux")));
        assert!(!is_pc(&device(DeviceKind::Phone, "android")));
        assert!(!is_pc(&device(DeviceKind::Tablet, "android")));
    }

    #[test]
    fn a_whole_file_takes_only_a_files_place() {
        let dir = tempfile::tempdir().unwrap();
        let there = dir.path().join("there.txt");
        std::fs::write(&there, b"old").unwrap();
        let real = std::fs::canonicalize(&there).unwrap();
        assert_eq!(replaceable(&there).unwrap(), Some(real.clone()));
        assert_eq!(std::fs::read(&there).unwrap(), b"old", "looking changes nothing");
        let new = dir.path().join("new.txt");
        assert_eq!(replaceable(&new).unwrap(), Some(new));
        assert_eq!(replaceable(dir.path()).unwrap(), None);
        #[cfg(unix)]
        {
            assert_eq!(replaceable(Path::new("/dev/null")).unwrap(), None);
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(&there, &link).unwrap();
            assert_eq!(replaceable(&link).unwrap(), Some(real), "through the link");
            let nowhere = dir.path().join("nowhere");
            std::os::unix::fs::symlink(dir.path().join("missing"), &nowhere).unwrap();
            assert_eq!(replaceable(&nowhere).unwrap(), None);
        }
    }

    #[test]
    fn a_part_is_beside_its_file_and_goes_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("film.mp4");
        let part = Part::beside(&target);
        assert_eq!(part.0.parent(), Some(dir.path()));
        assert_ne!(part.0, Part::beside(&target).0, "two at once don't share one");
        std::fs::write(&part.0, b"half").unwrap();
        drop(part);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
