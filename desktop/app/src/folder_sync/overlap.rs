// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Two rules that share a folder pass each other's files on: what one phone
//! folder brings to the PC looks new to the other rule, which copies it to its
//! own phone folder, and deletes it there when it's deleted here. So no two
//! rules share one unless both only copy from the phone to the PC.

use super::*;

/// The folder two rules share, on which side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shared {
    /// The very same pair of folders.
    Both,
    OnPc,
    OnPhone,
}

/// A rule's folders, ready to compare.
struct Folders<'a> {
    rule: &'a FolderSyncRule,
    /// The PC folder as it's written, and where it really is: a link or a
    /// mapped drive can lead to the same place.
    pc: [Vec<String>; 2],
    phone: Option<Vec<String>>,
}

impl<'a> Folders<'a> {
    /// `follow_links` looks at the disk, which can take a while: not for the
    /// window's thread.
    fn of(rule: &'a FolderSyncRule, follow_links: bool) -> Self {
        let path = Path::new(&rule.pc_folder);
        let written = parts(path);
        let real = if follow_links { parts(&real_path(path)) } else { written.clone() };
        Folders {
            rule,
            pc: [written, real],
            phone: phone_storage_relative(&rule.phone_folder).map(|folder| {
                sync_key(&folder).split('/').filter(|p| !p.is_empty()).map(Into::into).collect()
            }),
        }
    }

    fn shares(&self, other: &Folders<'_>) -> Option<Shared> {
        let on_pc = self.pc.iter().zip(&other.pc).any(|(a, b)| nested(a, b));
        let same_phone = self.rule.phone_id.trim().eq_ignore_ascii_case(other.rule.phone_id.trim());
        let phones = self.phone.as_ref().zip(other.phone.as_ref()).filter(|_| same_phone);
        let on_phone = phones.is_some_and(|(a, b)| nested(a, b));
        let same_pc = self.pc.iter().zip(&other.pc).any(|(a, b)| a == b);
        if same_pc && phones.is_some_and(|(a, b)| a == b) {
            return Some(Shared::Both);
        }
        if self.rule.mode == MODE_PHONE_TO_PC && other.rule.mode == MODE_PHONE_TO_PC {
            return None;
        }
        if on_pc {
            Some(Shared::OnPc)
        } else if on_phone {
            Some(Shared::OnPhone)
        } else {
            None
        }
    }
}

/// Whether one path is the other, or is inside it.
fn nested(a: &[String], b: &[String]) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// A path on this PC as parts that compare equal when they name one folder.
fn parts(path: &Path) -> Vec<String> {
    use std::path::Prefix;
    let name = |text: &std::ffi::OsStr| {
        let text = text.to_string_lossy();
        // Linux tells case apart.
        if cfg!(any(windows, target_os = "macos")) { sync_key(&text) } else { text.into_owned() }
    };
    let mut out = Vec::new();
    for component in path.components() {
        match component {
            // `\\?\D:` is `D:`.
            Component::Prefix(prefix) => out.push(match prefix.kind() {
                Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => {
                    format!("{}:", char::from(drive.to_ascii_lowercase()))
                }
                Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                    format!("//{}/{}", name(server), name(share))
                }
                _ => name(prefix.as_os_str()),
            }),
            Component::RootDir => out.push("/".into()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(part) => out.push(name(part)),
        }
    }
    out
}

/// `path` with links and mapped drives followed as far as it exists.
fn real_path(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut there = path;
    loop {
        if let Ok(real) = std::fs::canonicalize(there) {
            return missing.into_iter().rev().fold(real, |path, name| path.join(name));
        }
        match (there.parent(), there.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                there = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// Which of `rules` can't run, by ID, with the first rule each shares a folder
/// with. Neither of a pair runs: the user says which one to keep. Rules that
/// are off don't count.
pub fn paused_rules(rules: &[FolderSyncRule]) -> HashMap<String, (Shared, FolderSyncRule)> {
    let folders: Vec<Folders<'_>> =
        rules.iter().filter(|r| r.enabled).map(|r| Folders::of(r, true)).collect();
    let mut paused = HashMap::new();
    for (i, one) in folders.iter().enumerate() {
        for (j, other) in folders.iter().enumerate() {
            if i != j
                && let Some(shared) = one.shares(other)
            {
                paused.insert(one.rule.id.clone(), (shared, other.rule.clone()));
                break;
            }
        }
    }
    paused
}

/// The first of the `wanted` rules that would share a folder with another
/// wanted one, or with one of `others` that's on, and that rule. Goes by the
/// paths as they're written: a link to a synced folder is found by
/// [`paused_rules`], which looks at the disk.
pub fn first_clash(
    wanted: &[FolderSyncRule],
    others: &[FolderSyncRule],
) -> Option<(Shared, FolderSyncRule, FolderSyncRule)> {
    let others: Vec<Folders<'_>> =
        others.iter().filter(|r| r.enabled).map(|r| Folders::of(r, false)).collect();
    let wanted: Vec<Folders<'_>> = wanted.iter().map(|r| Folders::of(r, false)).collect();
    wanted.iter().enumerate().find_map(|(i, one)| {
        wanted[..i]
            .iter()
            .chain(&others)
            .find_map(|other| one.shares(other).map(|shared| (shared, one.rule.clone(), other.rule.clone())))
    })
}

/// `rules` without those whose phone isn't paired any more: they don't run,
/// so they stand in nobody's way.
pub fn rules_with_a_phone(mut rules: Vec<FolderSyncRule>) -> Vec<FolderSyncRule> {
    let paired: HashSet<DeviceId> = core_host::host().hub.read(|s| s.devices.iter().map(|d| d.id).collect());
    rules.retain(|r| r.phone_id.parse().is_ok_and(|phone: DeviceId| paired.contains(&phone)));
    rules
}

/// Why `first_clash` said no, for the sheet.
pub fn clash_text((shared, wanted, other): &(Shared, FolderSyncRule, FolderSyncRule)) -> String {
    match shared {
        Shared::Both => tr!("FolderSync", "These folders are synced already."),
        Shared::OnPc => tr!(
            "FolderSync",
            "%1 and %2 would share a folder on this PC, and their files would mix. Give each its own folder, or use Phone to PC for both.",
            wanted.phone_folder,
            other.phone_folder
        ),
        Shared::OnPhone => tr!(
            "FolderSync",
            "Two folders on this PC would sync with %1 on the phone, and their files would mix. Use Phone to PC for both, or keep only one.",
            wanted.phone_folder
        ),
    }
}

/// Why a rule is paused, for its row.
pub fn paused_text(shared: Shared, other: &FolderSyncRule) -> String {
    match shared {
        Shared::Both => tr!("FolderSync", "Paused: these folders are synced twice. Remove one of the two."),
        Shared::OnPc => tr!(
            "FolderSync",
            "Paused: it shares a folder on this PC with %1, and their files would mix. Give each its own folder, or use Phone to PC for both.",
            other.phone_folder
        ),
        Shared::OnPhone => tr!(
            "FolderSync",
            "Paused: it shares a folder on the phone with %1, and their files would mix. Use Phone to PC for both, or turn one off.",
            other.pc_folder
        ),
    }
}

/// Where each of `folders` on the phone goes in the PC folder `base`, in
/// order: a folder of its own name, or `base` itself without `keep_names`.
/// With no `base`, each gets its [`suggested_pc_folder`]. Two folders with the
/// same name don't get the same one: `WhatsApp/Media` and `Telegram/Media`
/// become `WhatsApp Media` and `Telegram Media`. Nor does one take the folder
/// of a rule that's there already (`taken`). An empty string where none fits.
pub fn pc_folders_for(folders: &[String], base: &str, keep_names: bool, taken: &[String]) -> Vec<String> {
    let place = |folder: &str| {
        if base.trim().is_empty() {
            suggested_pc_folder(folder).map(|p| p.to_string_lossy().into_owned())
        } else if keep_names {
            pc_folder_keeping_name(base, folder)
        } else {
            Some(base.to_owned())
        }
        .unwrap_or_default()
    };
    let plain: Vec<String> = folders.iter().map(|f| place(f)).collect();
    if !base.trim().is_empty() && !keep_names {
        return plain;
    }
    let same = |a: &str, b: &str| parts(Path::new(a)) == parts(Path::new(b));
    folders
        .iter()
        .zip(&plain)
        .enumerate()
        .map(|(i, (folder, path))| {
            let shared = plain.iter().enumerate().any(|(j, other)| j != i && same(path, other))
                || taken.iter().any(|other| same(path, other));
            let longer = phone_folder_path(folder).and_then(|f| {
                let (parent, name) = f.rsplit_once('/')?;
                Some(format!("{} {name}", parent.rsplit('/').next().unwrap_or(parent)))
            });
            match longer.filter(|_| shared && !path.is_empty()) {
                Some(longer) => place(&longer),
                None => path.clone(),
            }
        })
        .collect()
}
