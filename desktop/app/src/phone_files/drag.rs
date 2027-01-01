// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Dragging out ----

/// Where files brought over for a drag wait: a folder per drag.
fn drag_dir() -> PathBuf {
    drag_root_at(&core_host::host().data_dir)
}

/// [`drag_dir`] for the app's data folder `data_dir`.
pub(crate) fn drag_root_at(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("phone-drag")
}

/// A new drag's own folder name: never one an earlier run (or a crash) left
/// behind, so nothing of another drag is in it.
pub(super) fn drag_folder_name() -> String {
    format!("{:016x}", rand::random::<u64>())
}

/// Removes drags' folders in `root` older than [`KEEP_DRAGGED`].
pub(super) fn sweep_dragged(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().unwrap_or_default() > KEEP_DRAGGED);
        if old && entry.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Sweeps `root` once the files a drag just brought over are an hour old
/// (the rest go at quit, see [`clean_up`]).
fn sweep_later(root: PathBuf) {
    core_host::spawn(async move {
        tokio::time::sleep(KEEP_DRAGGED + Duration::from_secs(60)).await;
        let _ = tokio::task::spawn_blocking(move || sweep_dragged(&root)).await;
    });
}

/// Whether a drive with `free` bytes free (`None`: can't tell) takes `bytes`
/// more and keeps [`DRAG_SPACE_MARGIN`].
pub(crate) fn has_room(free: Option<u64>, bytes: u64) -> bool {
    free.is_none_or(|free| free >= bytes.saturating_add(DRAG_SPACE_MARGIN))
}

/// Whether the drive under `folder` has room for `bytes` more ([`has_room`]).
pub(super) async fn has_room_in(folder: &Path, bytes: u64) -> bool {
    let at = folder.to_path_buf();
    let free = tokio::task::spawn_blocking(move || crate::platform::free_space(&at)).await.ok().flatten();
    has_room(free, bytes)
}

/// What a drag carries: the files and folders it brought over to their place
/// in its folder (`top`, one for each picked), the ones that came.
pub(super) fn present(top: &[PathBuf], exists: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    top.iter().filter(|p| exists(p.as_path())).cloned().collect()
}

/// How bringing files over to drag went.
#[derive(Debug)]
enum Staged {
    /// What came, and the copies to drag.
    Done(SaveReport, Vec<PathBuf>),
    /// The drive under `root` hasn't room for these bytes.
    NoRoom(u64),
}

/// Brings `picked` over to `dest`, a new folder in `root`, once the drive has
/// room for all of it.
async fn stage_drag(
    node: &Node,
    device: DeviceId,
    token: u64,
    stop: &CancellationToken,
    picked: Vec<(String, StorageEntry)>,
    root: &Path,
    dest: &Path,
) -> Result<Staged, Failed> {
    tokio::fs::create_dir_all(dest).await?;
    let single = (picked.len() == 1 && !picked[0].1.is_dir).then(|| picked[0].1.name.clone());
    let plan = plan_download(node, device, stop, picked, dest).await?;
    let bytes = plan.bytes();
    if !has_room_in(root, bytes).await {
        return Ok(Staged::NoRoom(bytes));
    }
    let report = download_planned(node, device, token, stop, &plan, single).await?;
    Ok(Staged::Done(report, present(&plan.top, Path::exists)))
}

/// The copies to drag for `paths` (in the folder shown), when they're here.
pub fn drag_copies(paths: &[String]) -> Option<Vec<PathBuf>> {
    state(|s| s.drag_copies(paths, Path::exists))
}

/// Brings the files and folders at `paths` (in the folder shown) over, so
/// they can be dragged onto the PC; nothing when they're here already.
pub fn prepare_drag(paths: Vec<String>) {
    if drag_copies(&paths).is_some() {
        return;
    }
    let picked = state(|s| s.find_all(&paths));
    if picked.is_empty() {
        return;
    }
    let name = if picked.len() == 1 { picked[0].1.name.clone() } else { String::new() };
    let Some((device, node, token, stop)) = begin(JobKind::Drag, name) else { return };
    core_host::spawn(async move {
        let root = drag_dir();
        let dest = root.join(drag_folder_name());
        {
            let root = root.clone();
            let _ = tokio::task::spawn_blocking(move || sweep_dragged(&root)).await;
        }
        let mut sums: Vec<(String, u64, i64)> = picked
            .iter()
            .map(|(path, e)| (path.clone(), e.size, storage_thumbs::normalize_mtime(e.modified)))
            .collect();
        sums.sort_by(|a, b| a.0.cmp(&b.0));
        sums.dedup_by(|a, b| a.0 == b.0);
        let result = stage_drag(&node, device, token, &stop, picked, &root, &dest).await;
        let copies = match &result {
            Ok(Staged::Done(_, copies)) => copies.clone(),
            _ => Vec::new(),
        };
        if copies.is_empty() {
            let _ = tokio::fs::remove_dir_all(&dest).await;
        } else {
            state(|s| {
                if s.device == Some(device) {
                    s.dragged = Some(Dragged { device, picked: sums, copies });
                }
            });
            sweep_later(root);
        }
        finish(token);
        match result {
            Ok(Staged::Done(report, _)) => {
                if let Some(text) = drag_message(&report) {
                    show_message(text);
                }
            }
            Ok(Staged::NoRoom(bytes)) => show_message(tr!(
                "PhoneFiles",
                "Not enough room on this PC. They need %1. Free up some space, then drag again.",
                size_text(bytes)
            )),
            Err(Failed::Stopped) => {}
            Err(Failed::Error(e)) => {
                tracing::debug!(error = %e, "can't bring phone files over to drag them");
                show_message(why_not_here(&e));
            }
        }
    });
}

/// What to say when bringing files over to drag didn't all go well.
pub(super) fn drag_message(report: &SaveReport) -> Option<String> {
    let mut parts = Vec::new();
    if report.saved == 0 && report.failed > 0 {
        parts.push(tr!("PhoneFiles", "Nothing could be brought over to drag."));
    } else if report.failed > 0 {
        parts.push(tr!("PhoneFiles", "%1 couldn't be brought over.", report.failed));
    }
    if report.left_out {
        parts.push(tr!(
            "PhoneFiles",
            "Some were left out: one drag takes up to %1 files, %2 folders deep.",
            MOST_FILES,
            DEEPEST
        ));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}
