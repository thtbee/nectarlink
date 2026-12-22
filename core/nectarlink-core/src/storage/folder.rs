// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- FolderStorage: filesystem-backed phone storage provider ----

/// Filesystem-backed storage root that enforces relative path validation,
/// blocks `/data` and private directories, and rejects symlinks resolving
/// outside the canonical root.
#[derive(Debug, Clone)]
pub struct FolderStorage {
    root: PathBuf,
    pub(super) blocked_prefixes: Vec<PathBuf>,
    trash_dir: Option<PathBuf>,
}

impl FolderStorage {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            blocked_prefixes: vec![
                PathBuf::from("/data/data"),
                PathBuf::from("/data/user"),
                PathBuf::from("/data/system"),
                PathBuf::from("/data/app"),
                PathBuf::from("/data/misc"),
            ],
            trash_dir: None,
        }
    }

    /// Configures an optional trash directory where unconfirmed deletes of
    /// media files (`.jpg`, `.jpeg`, `.png`, `.webp`, `.gif`, `.mp4`, `.mov`,
    /// `.mp3`, `.m4a`, `.wav`, `.flac`) are moved, matching Android's
    /// `MediaStore` trash behavior.
    pub fn with_trash_dir(mut self, trash: impl Into<PathBuf>) -> Self {
        self.trash_dir = Some(trash.into());
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn canonical_root(&self) -> std::result::Result<PathBuf, StorageError> {
        let canon = std::fs::canonicalize(&self.root).map_err(|_| StorageError::NotFound)?;
        if self.is_blocked(&canon) {
            return Err(StorageError::Denied);
        }
        Ok(canon)
    }

    fn is_blocked(&self, canon: &Path) -> bool {
        if canon == Path::new("/data") {
            return true;
        }
        self.blocked_prefixes.iter().any(|p| canon.starts_with(p))
    }

    fn ensure_inside(&self, canon_root: &Path, candidate: &Path) -> std::result::Result<(), StorageError> {
        if !candidate.starts_with(canon_root) || self.is_blocked(candidate) {
            return Err(StorageError::Denied);
        }
        Ok(())
    }

    /// Resolves an existing directory or file relative to `root`, rejecting
    /// `..`, absolute paths, and any symlink pointing outside `canonical_root`.
    pub fn resolve_existing(
        &self,
        rel: &str,
        allow_root: bool,
    ) -> std::result::Result<PathBuf, StorageError> {
        let valid = if allow_root { is_valid_storage_dir_path(rel) } else { is_valid_storage_path(rel) };
        if !valid {
            return Err(StorageError::Invalid("invalid storage path".into()));
        }
        let canon_root = self.canonical_root()?;
        if rel.is_empty() {
            return Ok(canon_root);
        }
        let mut cur = canon_root.clone();
        for seg in rel.split('/') {
            cur.push(seg);
            if self.is_blocked(&cur) {
                return Err(StorageError::Denied);
            }
            let meta = std::fs::symlink_metadata(&cur).map_err(|_| StorageError::NotFound)?;
            if meta.file_type().is_symlink() {
                let target = std::fs::canonicalize(&cur).map_err(|_| StorageError::Denied)?;
                self.ensure_inside(&canon_root, &target)?;
            }
        }
        let canon = std::fs::canonicalize(&cur).map_err(|_| StorageError::NotFound)?;
        self.ensure_inside(&canon_root, &canon)?;
        Ok(canon)
    }

    /// Resolves an existing entry relative to `root` without following a
    /// symlink at the final path segment. Intermediate symlinks must still
    /// resolve inside `canonical_root`, and the returned path is never
    /// `canonical_root` itself.
    fn resolve_entry(&self, rel: &str) -> std::result::Result<(PathBuf, std::fs::Metadata), StorageError> {
        if !is_valid_storage_path(rel) {
            return Err(StorageError::Invalid("invalid storage path".into()));
        }
        let canon_root = self.canonical_root()?;
        let (parent_rel, name) = match rel.rsplit_once('/') {
            Some((parent, name)) => (parent, name),
            None => ("", rel),
        };
        let parent = self.resolve_existing(parent_rel, true)?;
        let entry = parent.join(name);
        if self.is_blocked(&entry) {
            return Err(StorageError::Denied);
        }
        let meta = std::fs::symlink_metadata(&entry).map_err(|_| StorageError::NotFound)?;
        if entry == canon_root {
            return Err(StorageError::Denied);
        }
        Ok((entry, meta))
    }

    /// Resolves a destination path (whose final segment or parent directories
    /// might not exist yet) inside `root`, rejecting any symlink along the
    /// existing prefix that points outside `canonical_root`.
    pub fn resolve_target(&self, rel: &str) -> std::result::Result<PathBuf, StorageError> {
        if !is_valid_storage_path(rel) {
            return Err(StorageError::Invalid("invalid storage path".into()));
        }
        let canon_root = self.canonical_root()?;
        let mut cur = canon_root.clone();
        for seg in rel.split('/') {
            cur.push(seg);
            if self.is_blocked(&cur) {
                return Err(StorageError::Denied);
            }
            if let Ok(meta) = std::fs::symlink_metadata(&cur)
                && meta.file_type().is_symlink()
            {
                let target = std::fs::canonicalize(&cur).map_err(|_| StorageError::Denied)?;
                self.ensure_inside(&canon_root, &target)?;
            }
        }
        Ok(cur)
    }

    pub fn list(&self, path: &str) -> std::result::Result<Vec<StorageEntry>, StorageError> {
        let dir = self.resolve_existing(path, true)?;
        let canon_root = self.canonical_root()?;
        let meta = std::fs::metadata(&dir).map_err(|_| StorageError::NotFound)?;
        if !meta.is_dir() {
            return Err(StorageError::NotFound);
        }
        let read_dir = std::fs::read_dir(&dir).map_err(|_| StorageError::Denied)?;
        let mut entries = Vec::new();
        for item in read_dir.flatten() {
            let Ok(name) = item.file_name().into_string() else {
                continue;
            };
            if !is_valid_storage_name(&name)
                || name.starts_with(".nectarlink")
                || name.ends_with(".nectarlink-part")
            {
                continue;
            }
            let item_path = item.path();
            if self.is_blocked(&item_path) {
                continue;
            }
            let Ok(ft) = item.file_type() else {
                continue;
            };
            let md = if ft.is_symlink() {
                let Ok(canon) = std::fs::canonicalize(&item_path) else {
                    continue;
                };
                if self.ensure_inside(&canon_root, &canon).is_err() {
                    continue;
                }
                let Ok(md) = std::fs::metadata(&canon) else {
                    continue;
                };
                md
            } else {
                let Ok(md) = item.metadata() else {
                    continue;
                };
                md
            };
            let is_dir = md.is_dir();
            if !is_dir && !md.is_file() {
                continue;
            }
            let modified = system_time_ms(md.modified().ok());
            entries.push(StorageEntry { name, size: if is_dir { 0 } else { md.len() }, modified, is_dir });
        }
        Ok(entries)
    }

    pub fn open_read(&self, path: &str) -> std::result::Result<StorageReadFile, StorageError> {
        let resolved = self.resolve_existing(path, false)?;
        let md = std::fs::metadata(&resolved).map_err(|_| StorageError::NotFound)?;
        if !md.is_file() {
            return Err(StorageError::NotFound);
        }
        Ok(StorageReadFile {
            source: FileSource::Path(resolved),
            size: md.len(),
            modified: system_time_ms(md.modified().ok()),
        })
    }

    pub fn write(
        &self,
        path: &str,
        staged: &Path,
        modified: Option<i64>,
    ) -> std::result::Result<StorageWriteDone, StorageError> {
        let dest = self.resolve_target(path)?;
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| StorageError::Failed(e.to_string()))?;
        }
        let canon_root = self.canonical_root()?;
        if let Some(parent) = dest.parent() {
            let canon_parent = std::fs::canonicalize(parent).map_err(|_| StorageError::Denied)?;
            self.ensure_inside(&canon_root, &canon_parent)?;
        }
        if std::fs::rename(staged, &dest).is_err() {
            // Another volume: copy beside the file, then swap it in, so a
            // failed copy leaves the file that was there untouched.
            // A name of its own, so two writes to one file can't share it,
            // and on disk before it takes the file's place.
            let name = dest.file_name().unwrap_or_default().to_string_lossy();
            let temp = dest.with_file_name(format!(".nectarlink-part-{:016x}-{name}", rand::random::<u64>()));
            let swapped = std::fs::copy(staged, &temp)
                .and_then(|_| std::fs::OpenOptions::new().write(true).open(&temp)?.sync_all())
                .and_then(|()| std::fs::rename(&temp, &dest));
            if let Err(e) = swapped {
                let _ = std::fs::remove_file(&temp);
                return Err(StorageError::Failed(e.to_string()));
            }
        }
        if let Some(ms) = modified.filter(|m| *m >= 0)
            && let Some(st) = UNIX_EPOCH.checked_add(Duration::from_millis(ms as u64))
            && let Ok(f) = std::fs::OpenOptions::new().write(true).open(&dest)
        {
            let _ = f.set_modified(st);
        }
        let md = std::fs::metadata(&dest).map_err(|e| StorageError::Failed(e.to_string()))?;
        // The date the file really has, which is the one later listings show.
        Ok(StorageWriteDone { size: md.len(), modified: system_time_ms(md.modified().ok()), actual: true })
    }

    pub fn mkdir(&self, path: &str) -> std::result::Result<(), StorageError> {
        let dest = self.resolve_target(path)?;
        std::fs::create_dir_all(&dest).map_err(|e| StorageError::Failed(e.to_string()))?;
        let canon_root = self.canonical_root()?;
        let canon = std::fs::canonicalize(&dest).map_err(|_| StorageError::Denied)?;
        self.ensure_inside(&canon_root, &canon)
    }

    pub fn rename(&self, from: &str, to: &str, replace: bool) -> std::result::Result<(), StorageError> {
        let (src, src_meta) = self.resolve_entry(from)?;
        let dst = self.resolve_target(to)?;
        // A rename replaces another file only when asked to, and only a file
        // with a file, never a folder or a link (a case-only rename on a
        // case-insensitive disk finds itself, which is fine).
        if let Ok(existing) = std::fs::symlink_metadata(&dst) {
            let same_entry = !src_meta.file_type().is_symlink()
                && !existing.file_type().is_symlink()
                && matches!(
                    (std::fs::canonicalize(&src), std::fs::canonicalize(&dst)),
                    (Ok(cs), Ok(cd)) if cs == cd
                );
            if !same_entry {
                let file_over_file = existing.file_type().is_file() && src_meta.file_type().is_file();
                if !(replace && file_over_file) {
                    return Err(StorageError::Failed(
                        "a file or folder with that name already exists".into(),
                    ));
                }
            }
        }
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).map_err(|e| StorageError::Failed(e.to_string()))?;
            let canon_root = self.canonical_root()?;
            let canon_parent = std::fs::canonicalize(parent).map_err(|_| StorageError::Denied)?;
            self.ensure_inside(&canon_root, &canon_parent)?;
        }
        std::fs::rename(&src, &dst).map_err(|e| StorageError::Failed(e.to_string()))
    }

    /// Deletes a folder only if nothing at all is in it.
    pub fn remove_empty_folder(&self, path: &str) -> std::result::Result<(), StorageError> {
        let (target, meta) = self.resolve_entry(path)?;
        if !meta.is_dir() {
            return Err(StorageError::NotFound);
        }
        std::fs::remove_dir(&target).map_err(|e| StorageError::Failed(e.to_string()))
    }

    pub fn delete(&self, path: &str, confirmed: bool) -> std::result::Result<(), StorageError> {
        let (target, meta) = self.resolve_entry(path)?;
        if meta.file_type().is_symlink() {
            if !confirmed {
                return Err(StorageError::Denied);
            }
            return remove_symlink(&target).map_err(|e| StorageError::Failed(e.to_string()));
        }
        if let Some(trash_dir) = &self.trash_dir
            && meta.is_file()
            && is_media_extension(&target)
        {
            std::fs::create_dir_all(trash_dir).map_err(|e| StorageError::Failed(e.to_string()))?;
            let name = target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "trashed".into());
            // Never over an earlier trashed file of the same name.
            let dest = crate::transfer::unique_path(trash_dir, &name);
            if std::fs::rename(&target, &dest).is_err() {
                std::fs::copy(&target, &dest).map_err(|e| StorageError::Failed(e.to_string()))?;
                std::fs::remove_file(&target).map_err(|e| StorageError::Failed(e.to_string()))?;
            }
            return Ok(());
        }
        if !confirmed {
            return Err(StorageError::Denied);
        }
        if meta.is_dir() {
            std::fs::remove_dir_all(&target).map_err(|e| StorageError::Failed(e.to_string()))
        } else {
            std::fs::remove_file(&target).map_err(|e| StorageError::Failed(e.to_string()))
        }
    }
}

fn remove_symlink(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path))
    }
    #[cfg(not(windows))]
    {
        std::fs::remove_file(path)
    }
}

fn is_media_extension(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "jpg"
                | "jpeg"
                | "png"
                | "webp"
                | "gif"
                | "heic"
                | "mp4"
                | "mov"
                | "mkv"
                | "mp3"
                | "m4a"
                | "wav"
                | "flac"
                | "ogg"
        )
    })
}

fn system_time_ms(t: Option<SystemTime>) -> i64 {
    t.and_then(|st| st.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}
