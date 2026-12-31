// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A phone's shared storage.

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

/// Copies a phone's file (or a part of it) to `out` as it comes in, whatever
/// its size. Returns how many bytes that was.
async fn download(
    node: &Node,
    id: DeviceId,
    remote: &str,
    offset: u64,
    length: Option<u64>,
    out: &std::path::Path,
) -> Result<u64> {
    let failed = || format!("failed to read {remote:?}");
    let (meta, mut recv) = node.storage_read_stream(id, remote, offset, length).await.with_context(failed)?;
    let mut file = std::io::BufWriter::new(
        std::fs::File::create(out).with_context(|| format!("failed to write {}", out.display()))?,
    );
    let mut size = 0u64;
    while let Some(chunk) = recv.read_chunk(256 * 1024).await.with_context(failed)? {
        size += chunk.len() as u64;
        file.write_all(&chunk).with_context(|| format!("failed to write {}", out.display()))?;
    }
    file.flush().with_context(|| format!("failed to write {}", out.display()))?;
    if size != meta.length {
        bail!("{} of {} bytes of {remote:?} arrived", size, meta.length);
    }
    Ok(size)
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
}
