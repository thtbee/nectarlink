// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! New versions of files that are kept on this PC. Windows can't have two versions of one file,
//! so a new one comes to a file beside, in the app's own folder, while the old one stays as it is.
//! Only when all of it is here does the file change, and Windows then gets its data from there
//! ([`hand_over`]), also if the app or the PC stopped in between.

use std::hash::{Hash, Hasher};

use super::*;

fn folder(device: DeviceId) -> Option<PathBuf> {
    Some(core_host::try_data_dir()?.join("phone-folders").join(format!("new-{device}")))
}

fn place_of(rel: &str) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    rel.hash(&mut hasher);
    format!("{:016x}-", hasher.finish())
}

/// Where all of `version` of the phone's file `rel` is, once it came.
pub(super) fn file_for(device: DeviceId, rel: &str, version: PhoneVersion) -> Option<PathBuf> {
    Some(folder(device)?.join(format!("{}{}-{}", place_of(rel), version.size, version.modified)))
}

/// The same, if it's there.
pub(super) fn ready(device: DeviceId, rel: &str, version: PhoneVersion) -> Option<PathBuf> {
    let file = file_for(device, rel, version)?;
    std::fs::metadata(&file).is_ok_and(|data| data.is_file() && data.len() == version.size).then_some(file)
}

/// Removes what came of `rel`, but for `but`.
pub(super) fn clear(device: DeviceId, rel: &str, but: Option<&Path>) {
    let (Some(folder), place) = (folder(device), place_of(rel)) else { return };
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if file.file_name().to_string_lossy().starts_with(&place) && but != Some(file.path().as_path()) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// Removes all of it, when nothing is on its way.
pub(super) fn clear_all(device: DeviceId) {
    if let Some(folder) = folder(device) {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// Brings `version` of `rel` here from the phone, beside the file. Whether all of it is.
pub(super) async fn bring(root: &Arc<ActiveRoot>, rel: &str, version: PhoneVersion) -> bool {
    let (Some(node), Some(to)) = (core_host::node(), file_for(root.device, rel, version)) else {
        return false;
    };
    // Under a name of its own until it's whole.
    let part = to.with_extension("part");
    let brought = async {
        if let Some(folder) = to.parent() {
            tokio::fs::create_dir_all(folder).await?;
        }
        let file = tokio::fs::File::create(&part).await?;
        let going = root.clone();
        const WAIT: Duration = Duration::from_secs(60);
        let options =
            nectarlink_core::StorageFetchOptions::new(WAIT).may_go_on(move || space::may_download(&going));
        let fetched = node.storage_fetch(root.device, rel, file, part.clone(), options).await?;
        let came = PhoneVersion { size: fetched.version.size, modified: fetched.version.modified.max(0) };
        if came == version {
            tokio::fs::rename(&part, &to).await?;
        }
        Ok::<bool, nectarlink_core::Error>(came == version)
    };
    let brought = brought.await;
    if let Err(error) = &brought {
        tracing::debug!(%error, "a new version of a file that's kept here didn't come");
    }
    let whole = brought.unwrap_or(false);
    if !whole {
        let _ = tokio::fs::remove_file(&part).await;
    }
    whole
}

/// Gives Windows `length` bytes from `offset` of the file at `from`. Whether it got them all.
pub(super) fn hand_over(
    (connection, transfer, request): (CF_CONNECTION_KEY, i64, i64),
    from: &Path,
    offset: u64,
    length: u64,
) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(from) else { return false };
    if file.seek(SeekFrom::Start(offset)).is_err() {
        return false;
    }
    let (mut at, end) = (offset, offset + length);
    let mut piece = vec![0u8; HYDRATE_CHUNK_BYTES];
    while at < end {
        let want = usize::try_from(end - at).unwrap_or(usize::MAX).min(HYDRATE_CHUNK_BYTES);
        if file.read_exact(&mut piece[..want]).is_err()
            || !transfer_data_chunk(connection, transfer, request, &piece[..want], at as i64, STATUS_SUCCESS)
        {
            return false;
        }
        at += want as u64;
    }
    true
}
