// SPDX-License-Identifier: GPL-3.0-or-later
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
                println!("(empty)");
            }
            for e in entries {
                if e.is_dir {
                    println!("dir        {:>10}  {}/", "-", e.name);
                } else {
                    println!("file  {:>10} B  {}", e.size, e.name);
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
            let (_meta, bytes) = node
                .storage_read(id, remote.clone(), *offset, *length)
                .await
                .with_context(|| format!("failed to read {remote:?}"))?;
            std::fs::write(&out, &bytes).with_context(|| format!("failed to write {}", out.display()))?;
            println!("Saved {} ({} bytes).", out.display(), bytes.len());
        }
        StorageArg::Put { local, remote } => {
            let done = node
                .storage_write(id, remote.clone(), local)
                .await
                .with_context(|| format!("failed to upload {} -> {remote}", local.display()))?;
            println!("Uploaded {remote} ({} bytes).", done.size);
        }
        StorageArg::Mkdir { path } => {
            node.storage_mkdir(id, path.clone())
                .await
                .with_context(|| format!("failed to create folder {path:?}"))?;
            println!("Created {path}/");
        }
        StorageArg::Rm { path, unconfirmed } => {
            node.storage_delete(id, path.clone(), !*unconfirmed)
                .await
                .with_context(|| format!("failed to delete {path:?}"))?;
            println!("Deleted {path}");
        }
        StorageArg::Mv { from, to } => {
            node.storage_rename(id, from.clone(), to.clone(), false)
                .await
                .with_context(|| format!("failed to rename {from:?} -> {to:?}"))?;
            println!("Renamed {from} -> {to}");
        }
    }
    Ok(())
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
        };
        assert!(is_pc(&device(DeviceKind::Desktop, "windows")));
        assert!(is_pc(&device(DeviceKind::Laptop, "macos")));
        assert!(is_pc(&device(DeviceKind::Server, "linux")));
        assert!(is_pc(&device(DeviceKind::Unknown, "linux")));
        assert!(!is_pc(&device(DeviceKind::Phone, "android")));
        assert!(!is_pc(&device(DeviceKind::Tablet, "android")));
    }
}
