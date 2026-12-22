// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// Maximum subfolder nesting depth traversed during folder synchronization.
pub const MAX_SUBFOLDER_DEPTH: usize = 3;

pub(super) const STREAM_CHUNK_SIZE: usize = 64 * 1024;

#[cfg(test)]
pub(super) fn read_pc_entries(dir: &Path) -> Vec<SyncEntry> {
    read_pc_entries_filtered(dir, &IgnoreMatcher::default())
}

pub(super) fn read_pc_entries_filtered(dir: &Path, matcher: &IgnoreMatcher) -> Vec<SyncEntry> {
    read_pc_entries_with_filter(dir, matcher).0
}

#[cfg(test)]
pub(super) fn read_pc_entries_with_symlinks(dir: &Path) -> (Vec<SyncEntry>, Vec<String>) {
    let (entries, symlinks, _) = read_pc_entries_with_filter(dir, &IgnoreMatcher::default());
    (entries, symlinks)
}

pub(super) fn read_pc_entries_with_filter(
    dir: &Path,
    matcher: &IgnoreMatcher,
) -> (Vec<SyncEntry>, Vec<String>, IgnoredEntries) {
    let mut out = Vec::new();
    let mut skipped_symlinks = Vec::new();
    let mut ignored = IgnoredEntries::default();
    read_pc_entries_inner(dir, "", 0, matcher, &mut out, &mut skipped_symlinks, &mut ignored);
    out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    (out, skipped_symlinks, ignored)
}

fn read_pc_entries_inner(
    dir: &Path,
    prefix: &str,
    depth: usize,
    matcher: &IgnoreMatcher,
    out: &mut Vec<SyncEntry>,
    skipped_symlinks: &mut Vec<String>,
    ignored: &mut IgnoredEntries,
) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for item in rd.flatten() {
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        if is_internal_sync_name(&name) {
            continue;
        }
        let Ok(ft) = item.file_type() else {
            continue;
        };
        let rel_path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
        if ft.is_symlink() {
            skipped_symlinks.push(sync_key(&rel_path));
            continue;
        }
        let Ok(meta) = item.metadata() else {
            continue;
        };
        if hidden_by_windows(&meta) {
            continue;
        }
        if ft.is_dir() {
            if matcher.should_descend_dir(&rel_path) {
                if depth < MAX_SUBFOLDER_DEPTH {
                    read_pc_entries_inner(
                        &item.path(),
                        &rel_path,
                        depth + 1,
                        matcher,
                        out,
                        skipped_symlinks,
                        ignored,
                    );
                }
            } else {
                ignored.dirs.insert(sync_key(&rel_path));
            }
            continue;
        }
        if !ft.is_file() {
            continue;
        }
        if matcher.is_ignored(&rel_path, false) {
            ignored.files.insert(sync_key(&rel_path));
            continue;
        }
        out.push(SyncEntry { rel_path, size: meta.len(), modified_ms: mtime_ms(&meta) });
    }
}

/// Resolves `rel_path` inside `pc_dir`, refusing path traversal, any symlink or
/// junction component along the path, non-directory parents, and any existing
/// ancestor whose canonical path escapes `pc_dir`.
pub(super) fn resolve_inside_pc_dir(pc_dir: &Path, rel_path: &str) -> std::io::Result<PathBuf> {
    let canon_root = std::fs::canonicalize(pc_dir).ok();
    let mut parts = Vec::new();
    for component in Path::new(rel_path).components() {
        match component {
            Component::Normal(part) => parts.push(part),
            _ => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "path must stay relative inside the synced folder",
                ));
            }
        }
    }
    if parts.is_empty() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "empty relative path"));
    }

    let mut cur = pc_dir.to_path_buf();
    let mut deepest_existing = pc_dir.to_path_buf();
    let mut missing_seen = false;
    for (idx, part) in parts.iter().enumerate() {
        let is_last = idx + 1 == parts.len();
        cur.push(part);
        if missing_seen {
            continue;
        }
        match std::fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "refusing to follow symlink inside synced folder",
                    ));
                }
                if !is_last && !meta.is_dir() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "parent inside synced folder is not a directory",
                    ));
                }
                deepest_existing = cur.clone();
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                missing_seen = true;
            }
            Err(e) => return Err(e),
        }
    }

    if canonical_escape(canon_root.as_deref(), &deepest_existing) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "path escapes synced folder"));
    }
    Ok(cur)
}

/// A second check after the walk above, which already refuses every link along
/// the path. Some virtual drives (RAM disks and the like) can't be canonicalized
/// at all, so a failed canonicalize doesn't stop the sync; only a canonical path
/// that lands outside the synced folder does.
fn canonical_escape(canon_root: Option<&Path>, path: &Path) -> bool {
    match (canon_root, std::fs::canonicalize(path)) {
        (Some(root), Ok(canon)) => !canon.starts_with(root),
        _ => false,
    }
}

/// Ensures every parent directory of `rel_path` exists inside `pc_dir` without
/// traversing or creating through any symlink/junction, and verifies the final
/// path is not a symlink.
pub(super) fn ensure_parent_dirs_inside_pc_dir(pc_dir: &Path, rel_path: &str) -> std::io::Result<PathBuf> {
    let dest = resolve_inside_pc_dir(pc_dir, rel_path)?;
    let canon_root = std::fs::canonicalize(pc_dir).ok();
    let parts: Vec<_> = Path::new(rel_path)
        .components()
        .filter_map(|c| match c {
            Component::Normal(part) => Some(part),
            _ => None,
        })
        .collect();
    let mut cur = pc_dir.to_path_buf();
    for part in parts.iter().take(parts.len().saturating_sub(1)) {
        cur.push(part);
        match std::fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "parent inside synced folder is a symlink or non-directory",
                    ));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Err(create_err) = std::fs::create_dir(&cur)
                    && create_err.kind() != std::io::ErrorKind::AlreadyExists
                {
                    return Err(create_err);
                }
                let meta = std::fs::symlink_metadata(&cur)?;
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "parent inside synced folder is a symlink or non-directory",
                    ));
                }
            }
            Err(e) => return Err(e),
        }
    }
    if canonical_escape(canon_root.as_deref(), &cur) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "parent escapes synced folder"));
    }
    if let Ok(meta) = std::fs::symlink_metadata(&dest)
        && meta.file_type().is_symlink()
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "refusing to follow symlink inside synced folder",
        ));
    }
    Ok(dest)
}

/// Removes a `.nectarlink.part` file only if its parent directory still stays
/// inside `pc_dir` without symlinks and the part path itself is a regular file.
pub(super) fn safe_remove_part(pc_dir: &Path, pc_path: &str, part: &Path) {
    let parent_ok = match pc_path.rsplit_once('/') {
        Some((parent_rel, _)) => resolve_inside_pc_dir(pc_dir, parent_rel).is_ok(),
        None => pc_dir.is_dir(),
    };
    if parent_ok && std::fs::symlink_metadata(part).is_ok_and(|m| m.is_file()) {
        let _ = std::fs::remove_file(part);
    }
}

/// Windows' own files stay on the PC, like a dot file: `desktop.ini`,
/// `Thumbs.db`, and the album art a music player keeps beside the songs. So
/// does a drive's `$RECYCLE.BIN`. Windows marks these both hidden and system.
/// Only one of the two isn't enough: a folder with its own icon is marked
/// system, and a file someone hid is still theirs. Leaving those out would
/// make their synced files look removed.
#[cfg(windows)]
fn hidden_by_windows(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    meta.file_attributes() & (HIDDEN | SYSTEM) == HIDDEN | SYSTEM
}

#[cfg(not(windows))]
fn hidden_by_windows(_meta: &std::fs::Metadata) -> bool {
    false
}

/// The BLAKE3 hash of a file on this PC.
pub(super) fn hash_file(path: &Path) -> std::io::Result<blake3::Hash> {
    let mut hasher = blake3::Hasher::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut hasher)?;
    Ok(hasher.finalize())
}

/// `path` with ` (n)` before its extension, the way Windows numbers a copy.
fn numbered(path: &Path, n: u32) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let numbered = match name.rfind('.') {
        Some(dot) if dot > 0 => format!("{} ({n}){}", &name[..dot], &name[dot..]),
        _ => format!("{name} ({n})"),
    };
    path.with_file_name(numbered)
}

/// Claims `wanted`, or the first free numbered name beside it, by creating it
/// empty. A conflict copy made earlier the same day keeps its name.
fn claim_free_name(wanted: &Path) -> std::io::Result<PathBuf> {
    for n in 1..=1_000 {
        let path = if n == 1 { wanted.to_path_buf() } else { numbered(wanted, n) };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "no free name for a conflict copy"))
}

/// How [`settle_conflict`] left a file both sides may have changed.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Settled {
    /// The two held the same bytes. Nothing moved. The PC's date as it was
    /// while its bytes were read.
    Alike { pc_ms: i64 },
    /// The PC's copy changed while it was read. Nothing moved: the next pass
    /// looks at it again.
    Changed,
    /// The phone's copy is in place, and the PC's went here, if it was there.
    Placed(Option<PathBuf>),
}

/// A PC file's size and date, to tell whether it changed while it was read.
fn file_state(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    std::fs::symlink_metadata(path).ok().filter(|m| m.is_file()).map(|m| (m.len(), m.modified().ok()))
}

/// Puts the phone's copy (`part`, already read and checked) at `dest`. The
/// PC's copy there is kept beside it, named after `conflict_dst`, unless the
/// two hold the same bytes: then the phone's is dropped and nothing moves.
pub(super) fn settle_conflict(
    part: &Path,
    phone_hash: blake3::Hash,
    dest: &Path,
    conflict_dst: &Path,
) -> std::io::Result<Settled> {
    settle_conflict_hashing(part, phone_hash, dest, conflict_dst, hash_file)
}

/// [`settle_conflict`], reading the PC's bytes with `hash`.
pub(super) fn settle_conflict_hashing(
    part: &Path,
    phone_hash: blake3::Hash,
    dest: &Path,
    conflict_dst: &Path,
    hash: impl Fn(&Path) -> std::io::Result<blake3::Hash>,
) -> std::io::Result<Settled> {
    match std::fs::symlink_metadata(dest) {
        Ok(before) if !before.is_file() => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "refusing to replace non-file or symlink in synced folder",
            ));
        }
        Ok(before) if before.len() == std::fs::metadata(part)?.len() => {
            let alike = hash(dest)? == phone_hash;
            // An edit while it was read: neither these bytes nor this date
            // stand for the file now, and it may still be being written.
            if file_state(dest) != Some((before.len(), before.modified().ok())) {
                let _ = std::fs::remove_file(part);
                return Ok(Settled::Changed);
            }
            if alike {
                let _ = std::fs::remove_file(part);
                return Ok(Settled::Alike { pc_ms: mtime_ms(&before) });
            }
        }
        Ok(_) => {}
        // Gone since the pass looked: nothing of the PC's to keep.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::rename(part, dest)?;
            return Ok(Settled::Placed(None));
        }
        Err(error) => return Err(error),
    }
    keep_both(part, dest, conflict_dst)
}

pub(super) fn keep_both(part: &Path, dest: &Path, conflict_dst: &Path) -> std::io::Result<Settled> {
    if let Some(parent) = conflict_dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let kept = claim_free_name(conflict_dst)?;
    // The PC's copy has to be safe before the phone's takes its place.
    if let Err(error) = std::fs::rename(dest, &kept) {
        let _ = std::fs::remove_file(&kept);
        return Err(error);
    }
    if let Err(error) = std::fs::rename(part, dest) {
        let _ = std::fs::rename(&kept, dest);
        return Err(error);
    }
    Ok(Settled::Placed(Some(kept)))
}

/// Marks the copy as from elsewhere, as a download is, then gives it the
/// phone's date (in this order: the mark counts as a change). That's what later passes compare to tell
/// whether the file changed on the PC since it was synced.
pub(super) fn keep_phone_date(path: &Path, modified_ms: i64) {
    nectarlink_core::mark_from_elsewhere(path);
    let Ok(ms) = u64::try_from(modified_ms) else { return };
    let date = UNIX_EPOCH + Duration::from_millis(ms);
    let set = std::fs::OpenOptions::new().write(true).open(path).and_then(|f| f.set_modified(date));
    if let Err(error) = set {
        tracing::debug!(%error, "can't keep a synced file's date");
    }
}
