// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Save ----

/// A file to bring over.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Download {
    pub(super) remote: String,
    local: PathBuf,
    pub(super) size: u64,
}

#[derive(Debug, Default)]
pub(super) struct DownloadPlan {
    /// Destination folder all planned paths stay inside.
    pub(super) root: PathBuf,
    /// Where each picked file or folder goes, in the order picked.
    pub(super) top: Vec<PathBuf>,
    pub(super) dirs: Vec<PathBuf>,
    pub(super) files: Vec<Download>,
    /// Files left out past [`MOST_FILES`] or [`DEEPEST`].
    pub(super) left_out: bool,
}

impl DownloadPlan {
    pub(super) fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).fold(0, u64::saturating_add)
    }
}

/// A free name in `dir` for `name`, not one already planned.
pub(super) fn reserve(dir: &Path, name: &str, taken: &mut HashSet<(PathBuf, String)>) -> PathBuf {
    let free = free_name(&local_name(name), |n| {
        if taken.contains(&(dir.to_path_buf(), name_key(n))) {
            return true;
        }
        // `symlink_metadata` sees broken symlinks too, unlike `Path::exists`.
        std::fs::symlink_metadata(dir.join(n)).is_ok()
    });
    let path = dir.join(&free);
    taken.insert((dir.to_path_buf(), name_key(&free)));
    path
}

/// What saving `picked` (paths in the folder shown, with their entries) to
/// `dest` brings over, walking the folders on the phone.
pub(super) async fn plan_download(
    node: &Node,
    device: DeviceId,
    stop: &CancellationToken,
    picked: Vec<(String, StorageEntry)>,
    dest: &Path,
) -> Result<DownloadPlan, Failed> {
    let mut plan = DownloadPlan { root: dest.to_path_buf(), ..DownloadPlan::default() };
    let mut taken = HashSet::new();
    for (path, entry) in picked {
        let local = reserve(dest, &entry.name, &mut taken);
        plan.top.push(local.clone());
        if !entry.is_dir {
            plan.files.push(Download { remote: path, local, size: entry.size });
            continue;
        }
        plan.dirs.push(local.clone());
        let mut pending = vec![(path, local, 0usize)];
        while let Some((remote, local, depth)) = pending.pop() {
            if stop.is_cancelled() {
                return Err(Failed::Stopped);
            }
            for child in node.storage_list(device, remote.clone()).await? {
                let child_remote = join(&remote, &child.name);
                // Two names the phone tells apart can be one name here (`a?` and `a_`).
                let child_local = reserve(&local, &child.name, &mut taken);
                if child.is_dir {
                    if depth + 1 >= DEEPEST {
                        plan.left_out = true;
                        continue;
                    }
                    plan.dirs.push(child_local.clone());
                    pending.push((child_remote, child_local, depth + 1));
                } else if plan.files.len() >= MOST_FILES {
                    plan.left_out = true;
                } else {
                    plan.files.push(Download { remote: child_remote, local: child_local, size: child.size });
                }
            }
        }
    }
    Ok(plan)
}

/// Saves the files and folders at `paths` (in the folder shown) to `folder`,
/// or the folder received files go to.
pub fn save_items(paths: Vec<String>, folder: Option<PathBuf>) {
    let picked = state(|s| s.find_all(&paths));
    if picked.is_empty() {
        return;
    }
    let dest = folder.unwrap_or_else(core_host::downloads_dir);
    let name = if picked.len() == 1 { picked[0].1.name.clone() } else { String::new() };
    let Some((device, node, token, stop)) = begin(JobKind::Save, name) else { return };
    core_host::spawn(async move {
        let result = save(&node, device, token, &stop, picked, &dest).await;
        finish(token);
        let place = core_host::folder_label(&dest);
        match result {
            Ok(report) => show_message(report.message(&place)),
            Err(Failed::Stopped) => {}
            Err(Failed::Error(e)) => {
                tracing::debug!(error = %e, "can't save files from the phone");
                show_message(why_not_here(&e));
            }
        }
    });
}

/// What a Save did.
#[derive(Debug, Default)]
pub(super) struct SaveReport {
    pub(super) saved: usize,
    pub(super) failed: usize,
    pub(super) left_out: bool,
    /// The file's name when it was one file.
    pub(super) single: Option<String>,
}

impl SaveReport {
    pub(super) fn message(&self, place: &str) -> String {
        let done = match (&self.single, self.saved) {
            (Some(name), 1) => tr!("PhoneFiles", "Saved %1 to %2.", name, place),
            (None, 1) => tr!("PhoneFiles", "Saved 1 file to %1.", place),
            (_, 0) => tr!("PhoneFiles", "Nothing was saved."),
            (_, n) => tr!("PhoneFiles", "Saved %1 files to %2.", n, place),
        };
        let mut out = done;
        if self.failed > 0 {
            out.push(' ');
            out.push_str(&tr!("PhoneFiles", "%1 couldn't be brought over.", self.failed));
        }
        if self.left_out {
            out.push(' ');
            out.push_str(&tr!(
                "PhoneFiles",
                "Some were left out: one Save takes up to %1 files, %2 folders deep.",
                MOST_FILES,
                DEEPEST
            ));
        }
        out
    }
}

pub(super) async fn save(
    node: &Node,
    device: DeviceId,
    token: u64,
    stop: &CancellationToken,
    picked: Vec<(String, StorageEntry)>,
    dest: &Path,
) -> Result<SaveReport, Failed> {
    tokio::fs::create_dir_all(dest).await?;
    let single = (picked.len() == 1 && !picked[0].1.is_dir).then(|| picked[0].1.name.clone());
    let plan = plan_download(node, device, stop, picked, dest).await?;
    if !has_room_in(dest, plan.bytes()).await {
        return Err(Error::NoSpace.into());
    }
    download_planned(node, device, token, stop, &plan, single).await
}

/// Brings over what `plan` lists; `single` is the file's name when it's one.
pub(super) async fn download_planned(
    node: &Node,
    device: DeviceId,
    token: u64,
    stop: &CancellationToken,
    plan: &DownloadPlan,
    single: Option<String>,
) -> Result<SaveReport, Failed> {
    set_totals(token, plan.files.len(), plan.bytes());
    for dir in &plan.dirs {
        ensure_dir_under(&plan.root, dir).await?;
    }
    let mut report = SaveReport { left_out: plan.left_out, single, ..SaveReport::default() };
    for file in &plan.files {
        if stop.is_cancelled() {
            return Err(Failed::Stopped);
        }
        match read_to_file(node, device, file.remote.clone(), &plan.root, &file.local, token, stop).await {
            Ok(()) => report.saved += 1,
            // The next ones wouldn't fit either.
            Err(Failed::Error(e)) if !lost(&e) && !matches!(e, Error::NoSpace) => {
                tracing::debug!(error = %e, "can't save a file from the phone");
                report.failed += 1;
            }
            Err(failed) => return Err(failed),
        }
        advance(token, 1, 0);
    }
    Ok(report)
}

// ---- Upload ----

/// A file to send.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Upload {
    pub local: PathBuf,
    pub remote: String,
    pub size: u64,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct UploadPlan {
    /// Folders to make on the phone, each after the one it's in.
    pub dirs: Vec<String>,
    pub files: Vec<Upload>,
    /// Entries left out: past the limits, links, or names the phone can't take.
    pub left_out: usize,
}

/// What sending `sources` (files and folders on this PC) to `folder` on the
/// phone, which has `existing` in it, sends. Names already in the folder get a
/// number, and links inside folders are skipped.
pub(crate) fn plan_upload(sources: &[PathBuf], folder: &str, existing: &[String]) -> UploadPlan {
    let mut plan = UploadPlan::default();
    // As the phone tells names apart: it puts a file in place of one it takes for the same.
    let mut taken: HashSet<String> = existing.iter().map(|n| name_key(n)).collect();
    for source in sources {
        let Ok(meta) = std::fs::metadata(source) else {
            plan.left_out += 1;
            continue;
        };
        let Some(name) = source.file_name().and_then(|n| n.to_str()) else {
            plan.left_out += 1;
            continue;
        };
        let name = free_name(name, |n| taken.contains(&name_key(n)));
        taken.insert(name_key(&name));
        let remote = join(folder, &name);
        if !nectarlink_core::is_valid_storage_path(&remote) {
            plan.left_out += 1;
            continue;
        }
        if meta.is_dir() {
            plan.dirs.push(remote.clone());
            walk_local(source, &remote, 0, &mut plan);
        } else if plan.files.len() < MOST_FILES {
            plan.files.push(Upload { local: source.clone(), remote, size: meta.len() });
        } else {
            plan.left_out += 1;
        }
    }
    plan
}

fn walk_local(dir: &Path, remote: &str, depth: usize, plan: &mut UploadPlan) {
    let Ok(read) = std::fs::read_dir(dir) else {
        plan.left_out += 1;
        return;
    };
    let mut children: Vec<_> = read.filter_map(Result::ok).collect();
    children.sort_by_key(|e| e.file_name());
    // Two files here can be one name to the phone, where the second would replace the first.
    let mut taken = HashSet::new();
    for child in children {
        let Ok(kind) = child.file_type() else { continue };
        let path = child.path();
        let name = child.file_name();
        let child_remote = name.to_str().map(|n| {
            let free = free_name(n, |n| taken.contains(&name_key(n)));
            let child_remote = join(remote, &free);
            taken.insert(name_key(&free));
            child_remote
        });
        let Some(child_remote) = child_remote.filter(|r| nectarlink_core::is_valid_storage_path(r)) else {
            plan.left_out += 1;
            continue;
        };
        if kind.is_symlink() {
            plan.left_out += 1;
        } else if kind.is_dir() {
            if depth + 1 >= DEEPEST {
                plan.left_out += 1;
                continue;
            }
            plan.dirs.push(child_remote.clone());
            walk_local(&path, &child_remote, depth + 1, plan);
        } else if plan.files.len() >= MOST_FILES {
            plan.left_out += 1;
        } else {
            let size = child.metadata().map(|m| m.len()).unwrap_or(0);
            plan.files.push(Upload { local: path, remote: child_remote, size });
        }
    }
}

/// Sends files and folders on this PC to the folder shown.
pub fn upload(sources: Vec<PathBuf>) {
    let sources: Vec<PathBuf> = sources.into_iter().filter(|p| !p.as_os_str().is_empty()).collect();
    if sources.is_empty() {
        return;
    }
    let Some((folder, existing)) = state(|s| {
        (s.folder.status == Status::Ready).then(|| {
            (s.folder.path.clone(), s.folder.entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>())
        })
    }) else {
        return;
    };
    let name = match sources.as_slice() {
        [one] => one.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        _ => String::new(),
    };
    let Some((device, node, token, stop)) = begin(JobKind::Upload, name) else { return };
    core_host::spawn(async move {
        let plan = tokio::task::spawn_blocking(move || plan_upload(&sources, &folder, &existing)).await;
        let result = match plan {
            Ok(plan) => send(&node, device, token, &stop, plan).await,
            Err(e) => Err(Failed::Error(Error::Internal(e.to_string()))),
        };
        finish(token);
        match result {
            Ok((sent, failed, single)) => {
                let mut text = match (single, sent) {
                    (Some(name), 1) => tr!("PhoneFiles", "Sent %1 to the phone.", name),
                    (None, 1) => tr!("PhoneFiles", "Sent 1 file to the phone."),
                    (_, 0) => tr!("PhoneFiles", "Nothing was sent."),
                    (_, n) => tr!("PhoneFiles", "Sent %1 files to the phone.", n),
                };
                if failed > 0 {
                    text.push(' ');
                    text.push_str(&tr!("PhoneFiles", "%1 couldn't be sent.", failed));
                }
                show_message(text);
            }
            Err(Failed::Stopped) => {}
            Err(Failed::Error(e)) => {
                tracing::debug!(error = %e, "can't send files to the phone");
                show_message(why(&e));
            }
        }
        reload();
    });
}

/// How many names are tried for a file.
const MOST_NAMES: usize = 20;

/// Sends `file` under its name, or the next free one when the phone got a file of that name
/// since the folder was listed.
async fn send_new(node: &Node, device: DeviceId, file: &Upload) -> Result<(), Error> {
    let (folder, name) = file.remote.rsplit_once('/').unwrap_or(("", &file.remote));
    let mut taken = HashSet::new();
    loop {
        let free = free_name(name, |n| taken.contains(n));
        let remote = join(folder, &free);
        // The phone looks again before it puts the file there. One from before 0.1.8 doesn't.
        let refused = match node.storage_read_stream(device, remote.clone(), 0, Some(0)).await {
            Err(Error::NotFound) => {
                match node.storage_write_over(device, remote, &file.local, Vec::new()).await {
                    Ok(_) => return Ok(()),
                    Err(e) if e.is_another_version() => e,
                    Err(e) => return Err(e),
                }
            }
            Ok(_) => Error::Internal("the name is taken".into()),
            Err(e) => return Err(e),
        };
        taken.insert(free);
        if taken.len() >= MOST_NAMES {
            return Err(refused);
        }
    }
}

/// Sends what `plan` holds: (sent, not sent, the one file's name).
async fn send(
    node: &Node,
    device: DeviceId,
    token: u64,
    stop: &CancellationToken,
    plan: UploadPlan,
) -> Result<(usize, usize, Option<String>), Failed> {
    // How far a big file is, only the core knows. An automatic update waits for it.
    let _under_way = moving::FOLDER.begin();
    set_totals(token, plan.files.len(), plan.files.iter().map(|f| f.size).sum());
    for dir in &plan.dirs {
        if stop.is_cancelled() {
            return Err(Failed::Stopped);
        }
        node.storage_mkdir(device, dir.clone()).await?;
    }
    let single = match (plan.dirs.is_empty(), plan.files.as_slice()) {
        (true, [one]) => one.local.file_name().map(|n| n.to_string_lossy().into_owned()),
        _ => None,
    };
    // What was left out counts as not sent.
    let (mut sent, mut failed) = (0usize, plan.left_out);
    for file in &plan.files {
        let written = tokio::select! {
            written = send_new(node, device, file) => written,
            () = stop.cancelled() => return Err(Failed::Stopped),
        };
        match written {
            Ok(()) => sent += 1,
            Err(e) if !lost(&e) && !matches!(e, Error::Denied | Error::Unsupported) => {
                tracing::debug!(error = %e, "can't send a file to the phone");
                failed += 1;
            }
            Err(e) => return Err(e.into()),
        }
        advance(token, 1, file.size);
    }
    Ok((sent, failed, single))
}
