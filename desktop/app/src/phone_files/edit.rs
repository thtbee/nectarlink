// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Rename and New folder ----

fn name_problem(problem: NameProblem, name: &str) -> String {
    match problem {
        NameProblem::Empty => tr!("PhoneFiles", "Type a name."),
        NameProblem::Invalid => tr!("PhoneFiles", "A name can't have / or \\ in it, or be . or .."),
        NameProblem::Taken => tr!("PhoneFiles", "There's already something called %1 here.", name.trim()),
    }
}

/// Renames the entry at `path` (in the folder shown) to `name`: "" when it
/// goes ahead, or why it can't.
pub fn rename(path: String, name: String) -> String {
    let checked = state(|s| {
        let entry = s.find(&path)?.clone();
        Some(
            check_name(&name, &s.folder.entries, Some(&entry.name))
                .map(|n| (n, s.folder.path.clone(), entry)),
        )
    });
    let (new_name, folder, entry) = match checked {
        None => return String::new(),
        Some(Err(problem)) => return name_problem(problem, &name),
        Some(Ok(found)) => found,
    };
    if new_name == entry.name {
        return String::new();
    }
    let Some((device, node, token, _stop)) = begin(JobKind::Rename, entry.name.clone()) else {
        return String::new();
    };
    core_host::spawn(async move {
        let result = node.storage_rename(device, path, join(&folder, &new_name), false).await;
        finish(token);
        if let Err(e) = result {
            tracing::debug!(error = %e, "can't rename on the phone");
            show_message(why(&e));
        }
        reload();
    });
    String::new()
}

/// A name for a new folder that isn't taken in the folder shown.
pub fn new_folder_name() -> String {
    let base = tr!("PhoneFiles", "New folder");
    state(|s| free_name(&base, |n| s.folder.entries.iter().any(|e| e.name.eq_ignore_ascii_case(n))))
}

/// Makes a folder called `name` in the folder shown: "" when it goes ahead,
/// or why it can't.
pub fn new_folder(name: String) -> String {
    let checked = state(|s| {
        (s.folder.status == Status::Ready)
            .then(|| check_name(&name, &s.folder.entries, None).map(|n| (n, s.folder.path.clone())))
    });
    let (new_name, folder) = match checked {
        None => return String::new(),
        Some(Err(problem)) => return name_problem(problem, &name),
        Some(Ok(found)) => found,
    };
    let Some((device, node, token, _stop)) = begin(JobKind::NewFolder, new_name.clone()) else {
        return String::new();
    };
    core_host::spawn(async move {
        let result = node.storage_mkdir(device, join(&folder, &new_name)).await;
        finish(token);
        if let Err(e) = result {
            tracing::debug!(error = %e, "can't make a folder on the phone");
            show_message(why(&e));
        }
        reload();
    });
    String::new()
}

// ---- Move within the phone ----

/// Where each entry at `paths` goes in the folder `to`: beside what's there
/// (`existing`, its names), numbered when its name is taken. Left out: what's
/// already in `to`, `to` and the folders it's in (a folder can't go into
/// itself), the same path twice, and anything that isn't a path.
pub(crate) fn plan_move(paths: &[String], to: &str, existing: &[String]) -> Vec<(String, String)> {
    let mut taken: HashSet<String> = existing.iter().map(|n| n.to_lowercase()).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in paths {
        if !nectarlink_core::is_valid_storage_path(path) || !seen.insert(path.as_str()) {
            continue;
        }
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
        if parent == to || to == path || to.starts_with(&format!("{path}/")) {
            continue;
        }
        let name = free_name(name, |n| taken.contains(&n.to_lowercase()));
        taken.insert(name.to_lowercase());
        out.push((path.clone(), join(to, &name)));
    }
    out
}

/// What a Move did.
#[derive(Debug, Default, PartialEq)]
pub(super) struct MoveReport {
    pub(super) moved: usize,
    pub(super) failed: usize,
    /// The name, when it was one.
    pub(super) single: Option<String>,
    /// Where they went, as the path bar shows it.
    pub(super) to: String,
}

impl MoveReport {
    pub(super) fn message(&self) -> Option<String> {
        let done = match (self.moved, &self.single) {
            (0, _) => None,
            (1, Some(name)) => Some(tr!("PhoneFiles", "Moved %1 to %2.", name, self.to)),
            (1, None) => Some(tr!("PhoneFiles", "Moved 1 item to %1.", self.to)),
            (n, _) => Some(tr!("PhoneFiles", "Moved %1 items to %2.", n, self.to)),
        };
        let failed = (self.failed > 0).then(|| tr!("PhoneFiles", "%1 couldn't be moved.", self.failed));
        match (done, failed) {
            (Some(done), Some(failed)) => Some(format!("{done} {failed}")),
            (done, failed) => done.or(failed),
        }
    }
}

/// Moves the entries at `paths` (picked in another folder) to the folder
/// shown, on the phone. A name that's taken there gets a number.
pub fn move_items(paths: Vec<String>) {
    let planned = state(|s| {
        (s.folder.status == Status::Ready).then(|| {
            let existing: Vec<String> = s.folder.entries.iter().map(|e| e.name.clone()).collect();
            (plan_move(&paths, &s.folder.path, &existing), s.folder.path.clone())
        })
    });
    let Some((planned, to)) = planned else { return };
    if planned.is_empty() {
        return;
    }
    let single =
        (planned.len() == 1).then(|| planned[0].0.rsplit('/').next().unwrap_or(&planned[0].0).to_owned());
    let Some((device, node, token, stop)) = begin(JobKind::Move, single.clone().unwrap_or_default()) else {
        return;
    };
    set_totals(token, planned.len(), 0);
    core_host::spawn(async move {
        let mut report = MoveReport { single, to: shown_path(&to), ..MoveReport::default() };
        let mut ended = None;
        for (from, dest) in planned {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            match node.storage_rename(device, from, dest, false).await {
                Ok(()) => report.moved += 1,
                Err(e) if lost(&e) => {
                    ended = Some(e);
                    break;
                }
                Err(e) => {
                    tracing::debug!(error = %e, "can't move on the phone");
                    report.failed += 1;
                }
            }
            advance(token, 1, 0);
        }
        finish(token);
        if let Some(text) = report.message() {
            show_message(text);
        } else if let Some(e) = ended {
            show_message(why(&e));
        }
        reload();
    });
}

// ---- Delete ----

/// What a Delete did.
#[derive(Debug, Default, PartialEq)]
pub(super) struct DeleteReport {
    pub(super) trashed: usize,
    pub(super) deleted: usize,
    pub(super) failed: usize,
    /// Asked to go to the trash, but the phone has none for them.
    pub(super) untrashable: Vec<String>,
    /// The name, when it was one.
    pub(super) single: Option<String>,
}

impl DeleteReport {
    pub(super) fn message(&self) -> Option<String> {
        let name = self.single.as_deref().unwrap_or_default();
        let done = match (self.trashed, self.deleted) {
            (0, 0) => None,
            (1, 0) if self.single.is_some() => {
                Some(tr!("PhoneFiles", "Moved %1 to the phone's trash.", name))
            }
            (1, 0) => Some(tr!("PhoneFiles", "Moved 1 item to the phone's trash.")),
            (n, 0) => Some(tr!("PhoneFiles", "Moved %1 items to the phone's trash.", n)),
            (0, 1) if self.single.is_some() => Some(tr!("PhoneFiles", "Deleted %1.", name)),
            (0, 1) => Some(tr!("PhoneFiles", "Deleted 1 item.")),
            (0, n) => Some(tr!("PhoneFiles", "Deleted %1 items.", n)),
            (t, d) => Some(tr!("PhoneFiles", "Moved %1 items to the phone's trash and deleted %2.", t, d)),
        };
        let failed = (self.failed > 0).then(|| tr!("PhoneFiles", "%1 couldn't be deleted.", self.failed));
        match (done, failed) {
            (Some(done), Some(failed)) => Some(format!("{done} {failed}")),
            (done, failed) => done.or(failed),
        }
    }
}

/// Deletes the entries at `paths` (in the folder shown). Photos, videos and
/// music go to the phone's trash where it has one. With `for_good` (asked
/// as "Delete for good?"), the rest is deleted for good; without it, what
/// can't go to the trash waits for [`delete_untrashable`] or [`keep_untrashable`].
pub fn delete_items(paths: Vec<String>, for_good: bool) {
    let picked: Vec<(String, String)> =
        state(|s| s.find_all(&paths)).into_iter().map(|(path, entry)| (path, entry.name)).collect();
    run_delete(picked, for_good, false);
}

/// Deletes for good what couldn't go to the phone's trash.
pub fn delete_untrashable() {
    let picked: Vec<(String, String)> = state(|s| {
        std::mem::take(&mut s.untrashable)
            .into_iter()
            .map(|p| {
                let name = p.rsplit('/').next().unwrap_or(&p).to_owned();
                (p, name)
            })
            .collect()
    });
    run_delete(picked, true, true);
}

/// Keeps what couldn't go to the phone's trash.
pub fn keep_untrashable() {
    state(|s| s.untrashable.clear());
    changed();
}

fn run_delete(picked: Vec<(String, String)>, for_good: bool, skip_trash: bool) {
    if picked.is_empty() {
        changed();
        return;
    }
    let single = (picked.len() == 1).then(|| picked[0].1.clone());
    let Some((device, node, token, stop)) = begin(JobKind::Delete, single.clone().unwrap_or_default()) else {
        return;
    };
    set_totals(token, picked.len(), 0);
    core_host::spawn(async move {
        let mut report = DeleteReport { single, ..DeleteReport::default() };
        let mut ended = None;
        for (path, _) in picked {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            // The phone moves a photo, video or song to its trash, and says
            // DENIED for anything else unless deleting it was confirmed.
            let to_trash = if skip_trash {
                Err(Error::Denied)
            } else {
                node.storage_delete(device, path.clone(), false).await
            };
            match to_trash {
                Ok(()) => report.trashed += 1,
                Err(Error::Denied) if for_good => match node.storage_delete(device, path, true).await {
                    Ok(()) => report.deleted += 1,
                    Err(e) if lost(&e) => {
                        ended = Some(e);
                        break;
                    }
                    Err(e) => {
                        tracing::debug!(error = %e, "can't delete on the phone");
                        report.failed += 1;
                    }
                },
                Err(Error::Denied) => report.untrashable.push(path),
                Err(e) if lost(&e) => {
                    ended = Some(e);
                    break;
                }
                Err(e) => {
                    tracing::debug!(error = %e, "can't delete on the phone");
                    report.failed += 1;
                }
            }
            advance(token, 1, 0);
        }
        state(|s| {
            if s.device == Some(device) {
                s.untrashable = std::mem::take(&mut report.untrashable);
            }
        });
        finish(token);
        if let Some(text) = report.message() {
            show_message(text);
        } else if let Some(e) = ended {
            show_message(why(&e));
        }
        reload();
    });
}
