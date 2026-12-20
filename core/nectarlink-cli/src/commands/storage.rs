// SPDX-License-Identifier: GPL-3.0-or-later
//! A phone's shared storage.

use crate::*;

/// `nectarlink storage`: browses and edits a paired phone's shared storage.
pub(crate) async fn storage(node: &Node, device: &str, at: &[SocketAddr], action: &StorageArg) -> Result<()> {
    let id = resolve(node, device)?;
    if !at.is_empty() {
        node.add_known_addrs(id, at);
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
