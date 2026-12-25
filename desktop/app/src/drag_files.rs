// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Copies made for a drag out of NectarLink: a photo from Photos or the Shelf,
//! a picture from the clipboard history. The app they're dropped on may read
//! them later, so they stay for an hour, each in a folder of its own. They're
//! plain files, also of what's kept sealed elsewhere, so none outlives the
//! app: the folder goes at quit, at the next start, and when history or
//! everything is cleared.

use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use crate::core_host;

/// How long an app has to read what was dropped on it.
const KEEP: Duration = Duration::from_secs(60 * 60);

fn root_at(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("dragged")
}

/// Puts `src` in a new folder under `name`, for a drag to carry.
pub fn stage(src: &Path, name: &str) -> io::Result<PathBuf> {
    let to = new_folder(&root_at(&core_host::host().data_dir))?.join(name);
    // A link where the drive allows it: a video needn't be copied.
    if std::fs::hard_link(src, &to).is_err() {
        std::fs::copy(src, &to)?;
    }
    Ok(to)
}

/// [`stage`] for bytes that aren't in a file.
pub fn stage_bytes(bytes: &[u8], name: &str) -> io::Result<PathBuf> {
    let to = new_folder(&root_at(&core_host::host().data_dir))?.join(name);
    std::fs::write(&to, bytes)?;
    Ok(to)
}

fn new_folder(root: &Path) -> io::Result<PathBuf> {
    sweep(root, KEEP);
    let folder = root.join(format!("{:016x}", rand::random::<u64>()));
    std::fs::create_dir_all(&folder)?;
    let root = root.to_path_buf();
    core_host::spawn(async move {
        tokio::time::sleep(KEEP + Duration::from_secs(60)).await;
        let _ = tokio::task::spawn_blocking(move || sweep(&root, KEEP)).await;
    });
    Ok(folder)
}

/// Removes the folders in `root` older than `keep`.
fn sweep(root: &Path, keep: Duration) {
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|at| at.elapsed().unwrap_or_default() > keep);
        if old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Removes every copy.
pub fn clean_up() {
    if let Some(data_dir) = core_host::try_data_dir() {
        clean_up_at(data_dir);
    }
}

/// [`clean_up`] in `data_dir`, with what versions before 0.1.8 left behind.
pub fn clean_up_at(data_dir: &Path) {
    let cache = data_dir.join("cache");
    let _ = std::fs::remove_dir_all(root_at(data_dir));
    let _ = std::fs::remove_dir_all(cache.join("photos").join("drag"));
    for entry in std::fs::read_dir(cache).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with("shelf-clip") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_go_after_a_while_and_all_at_a_clean_up() {
        let dir = tempfile::tempdir().unwrap();
        let root = root_at(dir.path());
        std::fs::create_dir_all(root.join("one")).unwrap();
        std::fs::write(root.join("one").join("photo.jpg"), b"x").unwrap();
        sweep(&root, KEEP);
        assert!(root.join("one").join("photo.jpg").exists(), "an app may still read it");
        std::thread::sleep(Duration::from_millis(20));
        sweep(&root, Duration::from_millis(1));
        assert!(!root.join("one").exists());

        std::fs::create_dir_all(root.join("two")).unwrap();
        let cache = dir.path().join("cache");
        std::fs::create_dir_all(cache.join("photos").join("drag")).unwrap();
        for name in ["shelf-clip-1.png", "nectarlink.png"] {
            std::fs::write(cache.join(name), b"x").unwrap();
        }
        clean_up_at(dir.path());
        let mut left: Vec<_> = std::fs::read_dir(&cache)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["nectarlink.png", "photos"], "nothing that was dragged");
    }
}
