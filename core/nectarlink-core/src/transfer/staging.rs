// SPDX-License-Identifier: MPL-2.0

use super::*;

/// A part file written on a blocking thread, a piece at a time, while the
/// next piece arrives; the file's digest is worked out there too, over whole
/// pieces. At most one piece is being written at a time, in order.
pub(super) struct PartWriter {
    /// The file and its hasher, while no piece is being written.
    idle: Option<(std::fs::File, Option<blake3::Hasher>)>,
    writing: Option<tokio::task::JoinHandle<PieceWritten>>,
    /// A buffer the piece being written gives back, for the one after next,
    /// and passed on to the next file's writer when this file is done.
    pub(super) spare: Option<Vec<u8>>,
}

type PieceWritten = (std::fs::File, Option<blake3::Hasher>, Vec<u8>, std::io::Result<u64>);

impl PartWriter {
    /// Opens a part file to go on from `have` bytes (a longer one, which
    /// changed or failed a check, is cut back to it). `spare` is a buffer to
    /// fill again (the one the previous file's writer finished with).
    pub(super) async fn open(
        path: PathBuf,
        have: u64,
        hasher: Option<blake3::Hasher>,
        spare: Option<Vec<u8>>,
    ) -> std::io::Result<PartWriter> {
        let file = tokio::task::spawn_blocking(move || {
            use std::io::{Seek, SeekFrom};
            let mut file = open_safe_part_file(&path, false)?;
            if have < file.metadata()?.len() {
                file.set_len(have)?;
            }
            file.seek(SeekFrom::Start(have))?;
            Ok::<_, std::io::Error>(file)
        })
        .await
        .map_err(std::io::Error::other)??;
        Ok(PartWriter { idle: Some((file, hasher)), writing: None, spare })
    }

    /// Waits for the piece being written; returns how many bytes it put on disk.
    pub(super) async fn settle(&mut self) -> std::io::Result<u64> {
        let Some(writing) = self.writing.take() else { return Ok(0) };
        let (file, hasher, buf, written) = writing.await.map_err(std::io::Error::other)?;
        self.idle = Some((file, hasher));
        self.spare = Some(buf);
        written
    }

    /// Starts writing `piece` once the one before it is done; returns what the
    /// one before put on disk.
    pub(super) async fn write(&mut self, piece: Vec<u8>) -> std::io::Result<u64> {
        let before = self.settle().await?;
        let Some((mut file, mut hasher)) = self.idle.take() else {
            return Err(std::io::Error::other("part file closed"));
        };
        self.writing = Some(tokio::task::spawn_blocking(move || {
            use std::io::Write;
            if let Some(h) = hasher.as_mut() {
                h.update(&piece);
            }
            let written = file.write_all(&piece).map(|()| piece.len() as u64);
            (file, hasher, piece, written)
        }));
        Ok(before)
    }

    /// A buffer of `len` bytes to fill next: the spare one when it has the
    /// room, so a transfer of many files doesn't allocate a buffer per file.
    pub(super) fn buffer(&mut self, len: usize) -> Vec<u8> {
        match self.spare.take() {
            Some(mut buf) if buf.capacity() >= len => {
                buf.resize(len, 0);
                buf
            }
            _ => vec![0u8; len],
        }
    }
}

/// Whether a write failed for lack of room: the drive is full, or what this
/// user may keep on it is used up.
pub(crate) fn is_full(e: &std::io::Error) -> bool {
    matches!(e.kind(), std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded)
}

/// What the sender is told when complete files can't be saved, and what the
/// transfer ends as here.
pub(super) fn save_failure(e: &std::io::Error) -> (ErrorCode, &'static str, TransferFailure) {
    if is_full(e) {
        (ErrorCode::Busy, crate::error::NO_SPACE, TransferFailure::NoSpace)
    } else {
        let failure = TransferFailure::Other(format!("can't save: {}", e.kind()));
        (ErrorCode::Internal, "can't save files", failure)
    }
}

/// What a failed write means for the transfer; it stops the stream.
fn write_failed(e: &std::io::Error, recv: &mut RecvStream) -> TransferState {
    let no_space = is_full(e);
    let code = if no_space { ErrorCode::Busy } else { ErrorCode::Internal };
    let _ = recv.stop(VarInt::from_u32(code.close_code()));
    TransferState::Failed(if no_space {
        TransferFailure::NoSpace
    } else {
        TransferFailure::Other(format!("can't write: {}", e.kind()))
    })
}

#[allow(clippy::too_many_arguments)]
/// Reads each file's remaining bytes, from where the receiver is, in large
/// pieces written while the next arrive; stops early when the sending side is gone.
pub(super) async fn receive_bytes(
    reporter: &mut Reporter,
    offer: &FilesOffer,
    have: &[u64],
    part: &impl Fn(usize) -> PathBuf,
    send: &mut SendStream,
    recv: &mut RecvStream,
    cancel: &CancellationToken,
    pause_rx: &mut tokio::sync::watch::Receiver<bool>,
    superseded: &CancellationToken,
) -> std::result::Result<(), TransferState> {
    // Progress counts what's on disk, which is also where a resumed transfer continues.
    let mut on_disk: u64 = have.iter().sum();
    // The last file's buffer, filled again for the next one.
    let mut spare: Option<Vec<u8>> = None;
    for (i, (file, have)) in offer.files.iter().zip(have).enumerate() {
        // Here already, and checked before the offer was answered.
        if *have == file.size && file.size > 0 {
            continue;
        }
        let part_path = part(i);
        // One that goes on from what's here is read once, whole, when it's complete.
        let hasher = (file.blake3.is_some() && *have == 0).then(blake3::Hasher::new);
        let mut out =
            PartWriter::open(part_path.clone(), *have, hasher, spare.take()).await.map_err(|e| {
                TransferState::Failed(TransferFailure::Other(format!("can't write: {}", e.kind())))
            })?;
        let mut left = file.size - have;
        let piece_len = |left: u64| WRITE_BUFFER.min(usize::try_from(left).unwrap_or(usize::MAX));
        let mut piece = out.buffer(piece_len(left));
        let mut filled = 0usize;
        // Writes what's gathered and waits for it: before stopping, the bytes
        // that arrived are kept, and nothing is still writing to the part file.
        macro_rules! keep_what_arrived {
            () => {{
                let mut kept = out.settle().await;
                if kept.is_ok() && filled > 0 {
                    piece.truncate(filled);
                    kept = match out.write(std::mem::take(&mut piece)).await {
                        Ok(before) => out.settle().await.map(|last| before + last),
                        Err(e) => Err(e),
                    };
                }
                if let Ok(n) = kept {
                    on_disk += n;
                    reporter.progress(on_disk);
                }
            }};
        }
        while left > 0 {
            if *pause_rx.borrow_and_update() {
                keep_what_arrived!();
                let _ = recv.stop(VarInt::from_u32(files::PAUSED));
                let _ = send.reset(VarInt::from_u32(files::PAUSED));
                return Err(TransferState::Paused);
            }
            let room = (piece.len() - filled).min(usize::try_from(left).unwrap_or(usize::MAX));
            let read = tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = out.settle().await;
                    let _ = recv.stop(VarInt::from_u32(files::CANCELLED));
                    let _ = send.reset(VarInt::from_u32(files::CANCELLED));
                    return Err(TransferState::Cancelled);
                }
                // A newer attempt at this transfer is waiting for the part file.
                _ = superseded.cancelled() => {
                    keep_what_arrived!();
                    return Err(TransferState::Waiting);
                }
                _ = wait_paused(pause_rx) => {
                    keep_what_arrived!();
                    let _ = recv.stop(VarInt::from_u32(files::PAUSED));
                    let _ = send.reset(VarInt::from_u32(files::PAUSED));
                    return Err(TransferState::Paused);
                }
                // Everything that has arrived, up to the room left: many packets at once.
                read = recv.read(&mut piece[filled..filled + room]) => read,
            };
            let n = match read {
                Ok(Some(n)) => n,
                Err(ReadError::Reset(code)) if code.into_inner() == u64::from(files::CANCELLED) => {
                    let _ = out.settle().await;
                    return Err(TransferState::Cancelled);
                }
                Err(ReadError::Reset(code)) if code.into_inner() == u64::from(files::PAUSED) => {
                    keep_what_arrived!();
                    return Err(TransferState::Paused);
                }
                // The stream or connection ended early: keep what arrived;
                // the sender resumes from there when it's back.
                Ok(None) | Err(_) => {
                    keep_what_arrived!();
                    return Err(TransferState::Waiting);
                }
            };
            filled += n;
            left -= n as u64;
            if filled == piece.len() {
                let full = std::mem::take(&mut piece);
                let before = out.write(full).await.map_err(|e| write_failed(&e, recv))?;
                on_disk += before;
                reporter.progress(on_disk);
                filled = 0;
                if left > 0 {
                    piece = out.buffer(piece_len(left));
                }
            }
        }
        let last = out.settle().await.map_err(|e| write_failed(&e, recv))?;
        on_disk += last;
        reporter.progress(on_disk);
        // What the last write gave back, or the unused buffer of an empty file.
        spare = out.spare.take().or(Some(piece)).filter(|buf| buf.capacity() > 0);
        // Closed here, so the part's time stays what the note says.
        let hasher = match out.idle.take() {
            Some((part, hasher)) => {
                on_disk_for_sure(part).await.map_err(|e| write_failed(&e, recv))?;
                hasher
            }
            None => None,
        };
        let Some(expected) = file.blake3.clone() else { continue };
        let arrived = hasher.map(|h| h.finalize().to_hex());
        let checked = tokio::task::spawn_blocking(move || {
            let matches = match arrived {
                Some(actual) => actual.as_str().eq_ignore_ascii_case(&expected),
                None => hash_path(&part_path, hash_threads())
                    .is_ok_and(|(_, actual)| actual.eq_ignore_ascii_case(&expected)),
            };
            if matches {
                note_checked(&part_path, &expected);
            }
            matches
        })
        .await
        .unwrap_or(false);
        if !checked {
            refuse(send, ErrorCode::BadMessage, "blake3 integrity check failed").await;
            return Err(TransferState::Failed(TransferFailure::Integrity));
        }
    }
    Ok(())
}

/// Waits until what was written to `file` is on the disk. Android keeps writes to
/// Downloads back, and says that the phone is full only then. Elsewhere a write says so.
async fn on_disk_for_sure(file: std::fs::File) -> std::io::Result<()> {
    if !cfg!(target_os = "android") {
        return Ok(());
    }
    tokio::task::spawn_blocking(move || file.sync_all()).await.map_err(std::io::Error::other)?
}

/// Moves complete files where the user finds them; returns their paths.
pub(super) async fn store(
    shared: &Arc<Shared>,
    target: PathBuf,
    offer: &FilesOffer,
    part: &impl Fn(usize) -> PathBuf,
    dir: &Path,
) -> std::io::Result<Vec<PathBuf>> {
    let entries = offer.files.clone();
    let parts: Vec<PathBuf> = (0..entries.len()).map(part).collect();
    let dir = dir.to_owned();
    let shared = shared.clone();
    tokio::task::spawn_blocking(move || {
        // The folder the user picked may have gone while the files came.
        let target = shared.folder_to_save_in(target);
        let saved = save_files(&target, &entries, parts)?;
        remove_incoming_staging(&dir);
        Ok(saved)
    })
    .await
    .map_err(std::io::Error::other)?
}

/// Creates the directory `folder` (the sender's `/`-joined names) under
/// `target`, and remembers it by its original path. Names that the receiving
/// system can't store are made storable one folder at a time, so two distinct
/// sent folders that clean up to the same name get distinct directories
/// instead of being merged.
fn place_folder(
    target: &Path,
    folder: &str,
    placed: &mut HashMap<String, PathBuf>,
) -> std::io::Result<PathBuf> {
    if let Some(path) = placed.get(folder) {
        return Ok(path.clone());
    }
    let (parent_folder, leaf) = match folder.rsplit_once('/') {
        Some((parent, leaf)) => (Some(parent), leaf),
        None => (None, folder),
    };
    let parent = match parent_folder {
        Some(parent) => place_folder(target, parent, placed)?,
        None => target.to_path_buf(),
    };
    let (path, ()) = at_free_name(&parent, &storable_name(leaf), |path| {
        std::fs::create_dir(path)?;
        Ok(())
    })?;
    placed.insert(folder.to_owned(), path.clone());
    Ok(path)
}

/// Moves the received part files into `target`, under their own names.
/// When one can't be saved, the ones already moved go back to their part
/// files: the sender hears it failed, and a retry resumes instead of leaving
/// a second copy of each.
pub(super) fn save_files(
    target: &Path,
    entries: &[FileEntry],
    parts: Vec<PathBuf>,
) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(target)?;
    // A sent folder lands under a name of its own: `Trip`, or
    // `Trip (2)` when there already is one.
    let mut folders: HashMap<String, PathBuf> = HashMap::new();
    let mut saved_tops: HashSet<String> = HashSet::new();
    let mut saved = Vec::with_capacity(entries.len());
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    // The number to go on with for each name: an offer may hold thousands of one.
    let mut next: HashMap<PathBuf, u32> = HashMap::new();
    let result = (|| {
        for (entry, part) in entries.iter().zip(parts) {
            let at = match entry.folder.as_deref() {
                None => target.to_path_buf(),
                Some(folder) => {
                    let at = {
                        let _saving = saving();
                        place_folder(target, folder, &mut folders)?
                    };
                    let top = folder.split('/').next().unwrap_or(folder);
                    if saved_tops.insert(top.to_owned())
                        && let Some(path) = folders.get(top)
                    {
                        saved.push(path.clone());
                    }
                    at
                }
            };
            let name = storable_name(&entry.name);
            let number = next.entry(at.join(&name)).or_insert(1);
            let to = put_under_free_name_from(&at, &name, number, &part)?;
            mark_from_elsewhere(&to);
            moved.push((to.clone(), part));
            if entry.folder.is_none() {
                saved.push(to);
            }
        }
        Ok(())
    })();
    if let Err(e) = result {
        for (to, part) in moved.iter().rev() {
            if let Err(e) = move_file(to, part) {
                tracing::warn!(error = %e, "can't put a received file back");
            }
        }
        // Folders made here hold nothing of anyone else's.
        for folder in folders.values() {
            let _ = std::fs::remove_dir_all(folder);
        }
        return Err(e);
    }
    Ok(saved)
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn quarantine_value(unix_secs: u64) -> String {
    format!("0081;{unix_secs:08x};NectarLink;")
}

/// Marks a received file as coming from another device, the way a browser
/// marks a download: on Windows that's the Internet zone (Mark of the Web),
/// and on macOS that's the `com.apple.quarantine` extended attribute, so the
/// OS checks a program before it runs and Office opens a document in Protected
/// View. Best effort: a volume without alternate data streams or extended
/// attributes (FAT32, say) takes no mark.
#[cfg_attr(target_os = "macos", allow(unsafe_code))]
pub fn mark_from_elsewhere(path: &Path) {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        if let Err(e) = std::fs::write(&stream, "[ZoneTransfer]\r\nZoneId=3\r\n") {
            tracing::debug!(error = %e, "can't mark a received file as from elsewhere");
        }
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(c_path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
            return;
        };
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let value = quarantine_value(secs);
        // SAFETY: `c_path` and the attribute name are NUL-terminated, and `value` is valid for `value.len()` bytes.
        let rc = unsafe {
            libc::setxattr(
                c_path.as_ptr(),
                c"com.apple.quarantine".as_ptr(),
                value.as_ptr().cast(),
                value.len(),
                0,
                libc::XATTR_NOFOLLOW,
            )
        };
        if rc != 0 {
            let e = std::io::Error::last_os_error();
            tracing::debug!(error = %e, "can't mark a received file as from elsewhere");
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = path;
}

/// Hidden folder inside the save directory where incoming partial transfers are
/// staged on the same volume as the destination.
pub const INCOMING_STAGING_DIR: &str = ".nectarlink-incoming";

/// Chosen staging location for an incoming transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IncomingStaging {
    /// Directory holding this transfer's `.part` files (`<root>/<bucket>/<id>`).
    pub dir: PathBuf,
    /// `true` when `dir` lives inside the destination directory (same volume),
    /// so only the destination drive's free space is checked and saving is a rename.
    pub on_destination: bool,
}

/// Marks a staging directory hidden on Windows (on Unix the leading `.` hides it).
#[cfg_attr(windows, allow(unsafe_code))]
pub(crate) fn mark_hidden_dir(path: &Path) {
    #[cfg(windows)]
    {
        use windows::{
            Win32::Storage::FileSystem::{
                FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_FLAGS_AND_ATTRIBUTES,
                SetFileAttributesW,
            },
            core::HSTRING,
        };
        // SAFETY: valid wide path string and Windows attribute bitmask.
        let _ = unsafe {
            SetFileAttributesW(
                &HSTRING::from(path.as_os_str()),
                FILE_FLAGS_AND_ATTRIBUTES(FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_DIRECTORY.0),
            )
        };
    }
    #[cfg(not(windows))]
    let _ = path;
}

/// Tells Android's galleries to leave out a folder and everything in it.
pub(super) const NO_MEDIA: &str = ".nomedia";

/// Half received pictures and videos in the staging folder `root` don't belong
/// in a gallery (Android; other systems don't know the file).
fn keep_out_of_galleries(root: &Path) {
    if cfg!(any(target_os = "android", test)) {
        let _ = std::fs::OpenOptions::new().write(true).create_new(true).open(root.join(NO_MEDIA));
    }
}

/// Removes the staging folder `root` when nothing but its [`NO_MEDIA`] is left in it.
fn remove_empty_root(root: &Path) {
    if !is_real_dir(root) {
        return;
    }
    let only_no_media = std::fs::read_dir(root)
        .is_ok_and(|mut entries| entries.all(|e| e.is_ok_and(|e| e.file_name() == NO_MEDIA)));
    if only_no_media {
        let _ = std::fs::remove_file(root.join(NO_MEDIA));
        let _ = std::fs::remove_dir(root);
    }
}

/// `FILE_ATTRIBUTE_REPARSE_POINT` (`winnt.h`).
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

/// Bit 29 of a Windows reparse tag (`IsReparseTagNameSurrogate`): set on
/// symlinks (`0xA000_000C`), NTFS junctions/mount points (`0xA000_0003`), and
/// other name-surrogate redirects; clear on filter-driver metadata tags like
/// OneDrive / Cloud Files (`IO_REPARSE_TAG_CLOUD_*`, `0x9000_xxxx`) and DEDUP.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
const REPARSE_TAG_NAME_SURROGATE_BIT: u32 = 0x2000_0000;
/// WSL symlink (`IO_REPARSE_TAG_LX_SYMLINK`).
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
const IO_REPARSE_TAG_LX_SYMLINK: u32 = 0xA000_001D;
/// UWP / MSIX app execution alias (`IO_REPARSE_TAG_APPEXECLINK`).
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
const IO_REPARSE_TAG_APPEXECLINK: u32 = 0x8000_001B;

/// Returns `true` for Windows reparse tags that redirect path resolution
/// (symlinks, NTFS directory junctions, volume mount points, WSL symlinks, and
/// AppExecLinks), while permitting benign filter-driver metadata tags such as
/// OneDrive / Cloud Files (`IO_REPARSE_TAG_CLOUD_*`) and `IO_REPARSE_TAG_DEDUP`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) fn is_redirecting_reparse_tag(tag: u32) -> bool {
    (tag & REPARSE_TAG_NAME_SURROGATE_BIT) != 0
        || tag == IO_REPARSE_TAG_LX_SYMLINK
        || tag == IO_REPARSE_TAG_APPEXECLINK
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn path_reparse_tag(path: &Path) -> Option<u32> {
    use windows::{
        Win32::{
            Foundation::INVALID_HANDLE_VALUE,
            Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW},
        },
        core::HSTRING,
    };
    let mut find_data = WIN32_FIND_DATAW::default();
    // SAFETY: `HSTRING` is NUL-terminated UTF-16 and `find_data` is a valid output struct.
    let handle = unsafe { FindFirstFileW(&HSTRING::from(path.as_os_str()), &mut find_data) }.ok()?;
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    // SAFETY: `handle` was returned by `FindFirstFileW`.
    let _ = unsafe { FindClose(handle) };
    Some(find_data.dwReserved0)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn file_reparse_tag(file: &std::fs::File) -> Option<u32> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{FILE_ATTRIBUTE_TAG_INFO, FileAttributeTagInfo, GetFileInformationByHandleEx},
    };
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: `file` owns a live HANDLE and `info` is a properly sized, aligned output struct.
    let res = unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileAttributeTagInfo,
            std::ptr::from_mut(&mut info).cast(),
            std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    res.ok().map(|()| info.ReparseTag)
}

/// Returns `true` when `path`/`meta` is a symlink or (on Windows) a
/// path-redirecting reparse point (junction, mount point, WSL symlink,
/// AppExecLink), while allowing benign OneDrive / Cloud Files placeholders.
pub(crate) fn is_symlink_or_redirect_path(path: &Path, meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return path_reparse_tag(path).is_none_or(is_redirecting_reparse_tag);
        }
    }
    #[cfg(not(windows))]
    let _ = path;
    false
}

/// Returns `true` when an already-opened `file` handle is a symlink or (on
/// Windows) a path-redirecting reparse point, failing closed if the tag cannot
/// be queried.
fn is_symlink_or_redirect_file(file: &std::fs::File, meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return file_reparse_tag(file).is_none_or(is_redirecting_reparse_tag);
        }
    }
    #[cfg(not(windows))]
    let _ = file;
    false
}

/// Opens a `.part` file safely without following symlinks or Windows
/// redirecting reparse points, verifying that the parent staging directory
/// chain and the opened handle itself are real (non-redirecting).
pub(crate) fn open_safe_part_file(path: &Path, create_new: bool) -> std::io::Result<std::fs::File> {
    if !path.parent().is_some_and(is_safe_staging_dir) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "staging directory is not a real directory",
        ));
    }
    if !create_new {
        match std::fs::symlink_metadata(path) {
            Ok(meta) if is_symlink_or_redirect_path(path, &meta) || !meta.is_file() => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "part path is a symlink, redirecting reparse point, or not a regular file",
                ));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    let mut opts = std::fs::OpenOptions::new();
    if create_new {
        opts.write(true).create_new(true);
    } else {
        opts.write(true).create(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
    }
    let file = opts.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || is_symlink_or_redirect_file(&file, &meta) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "part file is a symlink, redirecting reparse point, or not a regular file",
        ));
    }
    Ok(file)
}

/// Returns `true` only when `path` exists as a real directory (never a symlink
/// or Windows redirecting reparse point).
pub(crate) fn is_real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !is_symlink_or_redirect_path(path, &m))
}

/// Returns `true` only when every staging component under `base` exists as a
/// real directory (no symlinks or Windows redirecting reparse points).
pub(crate) fn is_real_staging_chain(base: &Path, components: &[&str]) -> bool {
    let mut cur = base.to_path_buf();
    for comp in components {
        cur.push(comp);
        if !is_real_dir(&cur) {
            return false;
        }
    }
    true
}

/// Verifies that an existing staging directory and its `.nectarlink-incoming`
/// staging parent components (if any) are real directories, never symlinks or
/// Windows redirecting reparse points.
pub(crate) fn is_safe_staging_dir(dir: &Path) -> bool {
    if !is_real_dir(dir) {
        return false;
    }
    if let Some(parent) = dir.parent() {
        if parent.file_name().is_some_and(|n| n == INCOMING_STAGING_DIR) {
            return is_real_dir(parent);
        }
        if let Some(grandparent) = parent.parent()
            && grandparent.file_name().is_some_and(|n| n == INCOMING_STAGING_DIR)
        {
            return is_real_dir(parent) && is_real_dir(grandparent);
        }
    }
    true
}

/// Serializes directory creation, ancestor pruning, and stale sweeps for a
/// single staging root (`<save_to>/.nectarlink-incoming` or `data_dir/incoming`)
/// so concurrent transfers never remove a parent dir being set up by another,
/// while an unresponsive drive never blocks transfers targeting another drive.
fn staging_lock_for(root: &Path) -> Arc<std::sync::Mutex<()>> {
    static LOCKS: std::sync::OnceLock<std::sync::Mutex<HashMap<PathBuf, Arc<std::sync::Mutex<()>>>>> =
        std::sync::OnceLock::new();
    let table = LOCKS.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    let mut map = table.lock().unwrap_or_else(|e| e.into_inner());
    if map.len() > 128 {
        map.retain(|_, v| Arc::strong_count(v) > 1);
    }
    map.entry(root.to_path_buf()).or_insert_with(|| Arc::new(std::sync::Mutex::new(()))).clone()
}

/// Derives the staging root for a `<root>/<bucket>/<id>` directory.
fn staging_root_of_transfer_dir(dir: &Path) -> PathBuf {
    dir.parent().and_then(Path::parent).map(Path::to_path_buf).unwrap_or_else(|| dir.to_path_buf())
}

/// Derives the staging root for a `<root>/<bucket>` directory (e.g. `web-share`).
fn staging_root_of_sub_dir(dir: &Path) -> PathBuf {
    dir.parent().map(Path::to_path_buf).unwrap_or_else(|| dir.to_path_buf())
}

/// Creates a single directory component if absent and rejects any existing
/// non-directory, symlink, or Windows redirecting reparse point.
fn ensure_real_dir(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.is_dir() && !is_symlink_or_redirect_path(path, &meta) {
                return Ok(());
            }
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "staging path is a symlink, redirecting reparse point, or not a directory",
            ));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    match std::fs::create_dir(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() && !is_symlink_or_redirect_path(path, &meta) {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "staging path is a symlink, redirecting reparse point, or not a directory",
        ))
    }
}

/// Creates each component in `components` under `base`, rejecting symlinks and
/// Windows redirecting reparse points at every step.
fn ensure_real_staging_chain(base: &Path, components: &[&str]) -> std::io::Result<PathBuf> {
    let mut cur = base.to_path_buf();
    for comp in components {
        cur.push(comp);
        ensure_real_dir(&cur)?;
    }
    Ok(cur)
}

/// Atomically creates the Web Share staging directory and opens a fresh `.part`
/// file inside it under `staging_lock_for`, preventing concurrent `Partial::drop`
/// or `WebShare::stop` pruning from deleting the directory before the file is created.
pub(crate) fn create_web_share_part(
    staging_dir: &Path,
    file_name: &str,
) -> std::io::Result<(PathBuf, std::fs::File)> {
    let lock_root = staging_root_of_sub_dir(staging_dir);
    let root_lock = staging_lock_for(&lock_root);
    let _guard = root_lock.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = staging_dir.parent() {
        if parent.file_name().is_some_and(|n| n == INCOMING_STAGING_DIR) {
            ensure_real_dir(parent)?;
            mark_hidden_dir(parent);
        } else {
            std::fs::create_dir_all(parent)?;
        }
    }
    ensure_real_dir(staging_dir)?;
    let part_path = staging_dir.join(file_name);
    let file = open_safe_part_file(&part_path, true)?;
    Ok((part_path, file))
}

/// Pure helper for Linux removable-mount detection so all mount layouts
/// (`/run/media/<user>/<label>`, `/media/<user>/<label>`, `/media/<label>`,
/// `/mnt/<label>`) can be unit tested deterministically without touching system
/// mount directories.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(super) fn is_missing_linux_mount_with(
    save_to: &Path,
    exists: impl Fn(&Path) -> bool,
    dev_of: impl Fn(&Path) -> Option<u64>,
) -> bool {
    for prefix_str in ["/run/media", "/media"] {
        let prefix = Path::new(prefix_str);
        if let Ok(rel) = save_to.strip_prefix(prefix) {
            let mut comps = rel.components().filter_map(|c| match c {
                std::path::Component::Normal(s) => Some(s),
                _ => None,
            });
            let Some(first_name) = comps.next() else { return false };
            let first = prefix.join(first_name);
            if !exists(&first) {
                return true;
            }
            if let Some(second_name) = comps.next() {
                // When `first` shares the same device ID as `prefix`, `first` is
                // the udisks2 per-user container (`/media/$USER` or `/run/media/$USER`)
                // and `second` is the actual removable-drive mount point.
                let first_is_container = match (dev_of(prefix), dev_of(&first)) {
                    (Some(p_dev), Some(f_dev)) => p_dev == f_dev,
                    _ => prefix_str == "/run/media",
                };
                if first_is_container {
                    let second = first.join(second_name);
                    if !exists(&second) {
                        return true;
                    }
                }
            }
            return false;
        }
    }
    let mnt = Path::new("/mnt");
    if let Ok(rel) = save_to.strip_prefix(mnt)
        && let Some(std::path::Component::Normal(first_name)) = rel.components().next()
        && !exists(&mnt.join(first_name))
    {
        return true;
    }
    false
}

/// Checks whether `save_to` points under a removable-media mount point that is
/// currently not mounted, *before* calling `create_dir_all` (so Unix never
/// creates a fake directory shadowing an unmounted volume on `/`).
pub(crate) fn missing_mount_point(save_to: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        let mut comps = save_to.components();
        if comps.next() == Some(std::path::Component::RootDir)
            && comps.next() == Some(std::path::Component::Normal(std::ffi::OsStr::new("Volumes")))
            && let Some(std::path::Component::Normal(vol)) = comps.next()
            && !Path::new("/Volumes").join(vol).exists()
        {
            return true;
        }
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        is_missing_linux_mount_with(save_to, Path::exists, |p| std::fs::metadata(p).ok().map(|m| m.dev()))
    }
    #[cfg(not(target_os = "linux"))]
    {
        #[cfg(not(target_os = "macos"))]
        let _ = save_to;
        false
    }
}

/// Whether `err` indicates that `save_to`'s volume, drive, or mount point is
/// missing or unreachable (e.g. an unplugged removable drive or offline share).
pub(crate) fn is_missing_volume_error(save_to: &Path, err: &std::io::Error) -> bool {
    if err.kind() == std::io::ErrorKind::NotFound || missing_mount_point(save_to) {
        return true;
    }
    #[cfg(windows)]
    {
        // ERROR_PATH_NOT_FOUND (3), ERROR_INVALID_DRIVE (15), ERROR_NOT_READY (21),
        // ERROR_BAD_NETPATH (53), ERROR_DEV_NOT_EXIST (55), ERROR_NETNAME_DELETED (64),
        // ERROR_BAD_NET_NAME (67), ERROR_NETWORK_UNREACHABLE (1231).
        if matches!(err.raw_os_error(), Some(3 | 15 | 21 | 53 | 55 | 64 | 67 | 1231)) {
            return true;
        }
    }
    false
}

/// Verifies that `dir` is a real directory that accepts new files without
/// leaving anything behind.
fn dir_is_writable(dir: &Path) -> bool {
    is_real_dir(dir) && takes_a_file(dir)
}

/// Whether a new file can be made in `dir`. Leaves nothing behind.
pub(super) fn takes_a_file(dir: &Path) -> bool {
    let probe = dir.join(format!(".nl-probe-{}", new_id()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
    }
    let created = opts.open(&probe);
    if created.is_ok() {
        drop(created);
        let _ = std::fs::remove_file(&probe);
        true
    } else {
        false
    }
}

/// Chooses and creates a staging directory for an incoming transfer targeting
/// `save_to`, preferring `<save_to>/.nectarlink-incoming/<bucket>/<id>` so only
/// the destination drive needs free space and the final save is a rename. Falls
/// back to `<fallback_incoming>/<bucket>/<id>` when `save_to` isn't writable or
/// a staging component is a symlink/junction. Fails immediately with `NotFound`
/// when `save_to`'s volume or mount point is missing.
pub(crate) fn choose_incoming_staging(
    save_to: &Path,
    fallback_incoming: &Path,
    bucket: &str,
    id: &str,
) -> std::io::Result<IncomingStaging> {
    if missing_mount_point(save_to) {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "destination folder is unavailable"));
    }
    match std::fs::metadata(save_to) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Err(create_err) = std::fs::create_dir_all(save_to)
                && is_missing_volume_error(save_to, &create_err)
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("destination folder is unavailable: {create_err}"),
                ));
            }
        }
        Err(e) if is_missing_volume_error(save_to, &e) => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("destination folder is unavailable: {e}"),
            ));
        }
        Err(_) => {}
    }

    let preferred_root = save_to.join(INCOMING_STAGING_DIR);
    {
        let root_lock = staging_lock_for(&preferred_root);
        let _guard = root_lock.lock().unwrap_or_else(|e| e.into_inner());
        let preferred_dir = preferred_root.join(bucket).join(id);
        if ensure_real_staging_chain(save_to, &[INCOMING_STAGING_DIR, bucket, id]).is_ok()
            && dir_is_writable(&preferred_dir)
        {
            mark_hidden_dir(&preferred_root);
            keep_out_of_galleries(&preferred_root);
            return Ok(IncomingStaging { dir: preferred_dir, on_destination: true });
        }
        remove_empty_staging_ancestors_locked(&preferred_dir);
    }

    let fallback_lock = staging_lock_for(fallback_incoming);
    let _guard = fallback_lock.lock().unwrap_or_else(|e| e.into_inner());
    std::fs::create_dir_all(fallback_incoming)?;
    let fallback_dir = ensure_real_staging_chain(fallback_incoming, &[bucket, id])?;
    Ok(IncomingStaging { dir: fallback_dir, on_destination: false })
}

/// Returns a writable staging subfolder `<save_to>/.nectarlink-incoming/<bucket>`
/// on the same volume as `save_to`, falling back to `<fallback_incoming>/<bucket>`
/// when `save_to` isn't writable or a staging component is a symlink/junction
/// (used by QR-code Web Share). Empty probe folders are removed right away so
/// starting Web Share without receiving uploads leaves no hidden folder behind.
pub fn incoming_staging_sub_dir(save_to: &Path, fallback_incoming: &Path, bucket: &str) -> PathBuf {
    if missing_mount_point(save_to) {
        return fallback_incoming.join(bucket);
    }
    if let Err(e) = std::fs::metadata(save_to)
        && e.kind() == std::io::ErrorKind::NotFound
        && std::fs::create_dir_all(save_to).is_err()
    {
        return fallback_incoming.join(bucket);
    }
    let preferred_root = save_to.join(INCOMING_STAGING_DIR);
    let root_lock = staging_lock_for(&preferred_root);
    let _guard = root_lock.lock().unwrap_or_else(|e| e.into_inner());
    let preferred = preferred_root.join(bucket);
    let ok = ensure_real_staging_chain(save_to, &[INCOMING_STAGING_DIR, bucket]).is_ok()
        && dir_is_writable(&preferred);
    remove_empty_staging_sub_dir_locked(&preferred);
    if ok { preferred } else { fallback_incoming.join(bucket) }
}

/// Removes an incoming transfer's staging directory and any empty `<bucket>` /
/// `.nectarlink-incoming` parents left behind, aborting if any component is a
/// symlink or Windows reparse point.
pub(crate) fn remove_incoming_staging(dir: &Path) {
    let root = staging_root_of_transfer_dir(dir);
    let root_lock = staging_lock_for(&root);
    let _guard = root_lock.lock().unwrap_or_else(|e| e.into_inner());
    if !is_safe_staging_dir(dir) {
        return;
    }
    let _ = std::fs::remove_dir_all(dir);
    remove_empty_staging_ancestors_locked(dir);
}

/// Removes an empty `<root>/<bucket>` staging folder (such as `web-share`) and
/// its empty `.nectarlink-incoming` parent, never following symlinks/junctions.
pub(crate) fn remove_empty_staging_sub_dir(dir: &Path) {
    let root = staging_root_of_sub_dir(dir);
    let root_lock = staging_lock_for(&root);
    let _guard = root_lock.lock().unwrap_or_else(|e| e.into_inner());
    remove_empty_staging_sub_dir_locked(dir);
}

fn remove_empty_staging_sub_dir_locked(dir: &Path) {
    let Some(parent) = dir.parent() else { return };
    if !parent.file_name().is_some_and(|n| n == INCOMING_STAGING_DIR) || !is_real_dir(parent) {
        return;
    }
    if is_real_dir(dir) {
        let _ = std::fs::remove_dir(dir);
    }
    remove_empty_root(parent);
}

fn remove_empty_staging_ancestors_locked(dir: &Path) {
    let Some(parent) = dir.parent() else { return };
    let root = parent.parent().filter(|r| r.file_name().is_some_and(|n| n == INCOMING_STAGING_DIR));
    if let Some(root) = root
        && !is_real_dir(root)
    {
        return;
    }
    if is_real_dir(parent) {
        if is_real_dir(dir) {
            let _ = std::fs::remove_dir(dir);
        }
        let _ = std::fs::remove_dir(parent);
    }
    if let Some(root) = root {
        remove_empty_root(root);
    }
}

/// Whether the drive(s) actually holding an incoming transfer have enough room
/// for `to_come` bytes plus [`SPACE_MARGIN`]. When `on_destination` is `true`,
/// staging and saving share one volume so only `staging_free` matters.
pub(crate) fn has_space_for_incoming(
    staging_free: Option<u64>,
    dest_free: Option<u64>,
    on_destination: bool,
    to_come: u64,
) -> bool {
    let need = to_come.saturating_add(SPACE_MARGIN);
    let fits = |free: Option<u64>| free.is_none_or(|f| f >= need);
    if on_destination { fits(staging_free) } else { fits(staging_free) && fits(dest_free) }
}

/// [`has_space_for_incoming`] once `more` bytes are freed where transfers are staged.
/// Drives with exactly as much free are taken as one, which gains for both.
pub(crate) fn has_space_once_freed(
    staging_free: Option<u64>,
    dest_free: Option<u64>,
    on_destination: bool,
    to_come: u64,
    more: u64,
) -> bool {
    let staging = staging_free.map(|f| f.saturating_add(more));
    let dest = if dest_free == staging_free { staging } else { dest_free };
    has_space_for_incoming(staging, dest, on_destination, to_come)
}

/// Transfers coming in right now, for what they still need of a drive.
static ARRIVING: std::sync::Mutex<Vec<std::sync::Arc<Coming>>> = std::sync::Mutex::new(Vec::new());

/// What one incoming transfer needs room for.
#[derive(Debug)]
pub(super) struct Coming {
    /// Its [`IncomingStaging::dir`], and where it's saved if that may be another drive.
    dir: PathBuf,
    save_to: Option<PathBuf>,
    /// The sizes of its files, in the order of their part files.
    sizes: Vec<u64>,
    /// Room for a copy of a file ([`room_to_copy_out`]).
    extra: u64,
}

impl Coming {
    pub(super) fn new(staging: &IncomingStaging, save_to: &Path, files: &[FileEntry], extra: u64) -> Self {
        Self {
            dir: staging.dir.clone(),
            save_to: (!staging.on_destination).then(|| save_to.to_path_buf()),
            sizes: files.iter().map(|f| f.size).collect(),
            extra,
        }
    }

    /// Bytes it still brings to the drive `path` is on. What's written already
    /// is gone from the drive's free space.
    pub(super) fn still_needs(&self, path: &Path) -> u64 {
        let on_staging = same_drive(path, &self.dir);
        if !on_staging && !self.save_to.as_deref().is_some_and(|to| same_drive(path, to)) {
            return 0;
        }
        let left = self.sizes.iter().enumerate().map(|(i, size)| {
            let here = if on_staging {
                std::fs::symlink_metadata(self.dir.join(format!("{i}.part"))).map_or(0, |m| m.len())
            } else {
                0
            };
            size.saturating_sub(here)
        });
        left.fold(self.extra, u64::saturating_add)
    }
}

/// Room set aside for an incoming transfer until this is dropped.
#[derive(Debug)]
pub(super) struct SetAside(pub(super) std::sync::Arc<Coming>);

impl Drop for SetAside {
    fn drop(&mut self) {
        let mut arriving = ARRIVING.lock().unwrap_or_else(|e| e.into_inner());
        arriving.retain(|c| !std::sync::Arc::ptr_eq(c, &self.0));
    }
}

/// Sets room aside for `coming` if `fits` says so, told how many bytes the other
/// transfers coming in still bring to the drive of a path. Two that would only fit
/// one by one can't both get a yes.
pub(super) fn set_room_aside(
    coming: Coming,
    fits: impl Fn(&dyn Fn(&Path) -> u64) -> bool,
) -> Result<SetAside, Coming> {
    loop {
        let others = arriving_now();
        // Looking at the drives can take long, on a network folder that's gone: nobody waits for
        // it to give room back.
        if !fits(&|path| needed_by(&others, path)) {
            return Err(coming);
        }
        let mut arriving = ARRIVING.lock().unwrap_or_else(|e| e.into_inner());
        // One that came meanwhile wasn't counted.
        let counted = |c: &std::sync::Arc<Coming>| others.iter().any(|o| std::sync::Arc::ptr_eq(o, c));
        if arriving.iter().all(counted) {
            let coming = std::sync::Arc::new(coming);
            arriving.push(coming.clone());
            return Ok(SetAside(coming));
        }
    }
}

pub(super) fn arriving_now() -> Vec<std::sync::Arc<Coming>> {
    ARRIVING.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn needed_by(arriving: &[std::sync::Arc<Coming>], path: &Path) -> u64 {
    arriving.iter().map(|c| c.still_needs(path)).fold(0, u64::saturating_add)
}

/// Bytes the transfers coming in now still bring to the drive `path` is on.
pub(super) fn needed_by_others(path: &Path) -> u64 {
    needed_by(&arriving_now(), path)
}

/// Whether two folders are on one drive, as far as their paths or the system tell.
fn same_drive(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let device = |path| std::fs::metadata(existing_ancestor(path)).map(|m| m.dev()).ok();
        device(a).is_some_and(|dev| Some(dev) == device(b))
    }
    #[cfg(not(unix))]
    {
        let drive = |path: &Path| path.components().next().map(|c| c.as_os_str().to_ascii_lowercase());
        drive(a) == drive(b)
    }
}

/// Extra room for an app that copies each received file on to its final place
/// before it deletes the first copy, as the Android app does from its cache to
/// Downloads where it can't receive straight into it: as much as the largest file.
pub(super) fn room_to_copy_out(files: &[FileEntry], copies_out: bool) -> u64 {
    if copies_out { files.iter().map(|f| f.size).max().unwrap_or(0) } else { 0 }
}

/// Room kept free beyond an incoming transfer's size.
pub(crate) const SPACE_MARGIN: u64 = 64 * 1024 * 1024;

/// Nearest existing ancestor of `path` (or `path` itself), so volume space
/// checks still work when a destination subfolder hasn't been created yet.
pub(super) fn existing_ancestor(path: &Path) -> &Path {
    path.ancestors().find(|p| !p.as_os_str().is_empty() && p.exists()).unwrap_or(path)
}

/// Bytes free for this user on the drive holding `path` (`None` when it
/// can't tell, which never blocks a transfer).
#[allow(unsafe_code)]
pub(crate) fn free_space(path: &Path) -> Option<u64> {
    let probe = existing_ancestor(path);
    #[cfg(windows)]
    {
        use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};
        let mut free = 0u64;
        // SAFETY: a valid path string and an out pointer to a local.
        unsafe { GetDiskFreeSpaceExW(&HSTRING::from(probe.as_os_str()), Some(&mut free), None, None) }
            .ok()
            .map(|()| free)
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let c_path = std::ffi::CString::new(probe.as_os_str().as_bytes()).ok()?;
        // SAFETY: statvfs is plain data; zeroed is a valid value for it.
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: `c_path` is NUL-terminated and `stat` is writable.
        if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
            return None;
        }
        let block = if stat.f_frsize > 0 { stat.f_frsize as u64 } else { stat.f_bsize as u64 };
        Some((stat.f_bavail as u64).saturating_mul(block))
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = probe;
        None
    }
}

/// Moves `from` into `dir` as `name`, or as `name (2)` and so on when that's taken,
/// and returns where it went. Only finding the name happens under [`saving`]: the copy
/// to another volume, minutes for a large file, holds up nobody else's save.
pub(crate) fn put_under_free_name(dir: &Path, name: &str, from: &Path) -> std::io::Result<PathBuf> {
    put_under_free_name_from(dir, name, &mut 1, from)
}

/// [`put_under_free_name`] from number `next` on ([`at_free_name_from`]).
fn put_under_free_name_from(dir: &Path, name: &str, next: &mut u32, from: &Path) -> std::io::Result<PathBuf> {
    let (to, moved) = {
        let _saving = saving();
        at_free_name_from(dir, name, next, |to| move_or_hold(from, to))?
    };
    if !moved {
        copy_over(from, &to)?;
    }
    Ok(to)
}

/// Moves `from` to `to`, where nothing was seen (`true`), or else holds the name with
/// an empty file until a copy fills it (`false`).
///
/// A rename replaces a file that's there, on every system. What keeps it from one that
/// exists is the look at the name just before, under [`saving`]: that sees every file,
/// also one the app can't open. Android checks again, and refuses a rename onto a file
/// of another app. Making the empty file never replaces anything.
pub(super) fn move_or_hold(from: &Path, to: &Path) -> std::io::Result<bool> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(true);
    }
    std::fs::OpenOptions::new().write(true).create_new(true).open(to)?;
    Ok(false)
}

/// Moves `from` to `to`, copying when they're on different volumes.
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_err() {
        copy_over(from, to)?;
    }
    Ok(())
}

/// Copies `from` over `to` and removes it. The copy is on disk before the original
/// goes, and nothing is left of it if it fails.
fn copy_over(from: &Path, to: &Path) -> std::io::Result<()> {
    let copied =
        std::fs::copy(from, to).and_then(|_| std::fs::OpenOptions::new().write(true).open(to)?.sync_all());
    if let Err(e) = copied {
        let _ = std::fs::remove_file(to);
        return Err(e);
    }
    std::fs::remove_file(from)
}

/// Makes room in the staging folder `root` for a transfer from `sender` by removing
/// ones nobody goes on with right now: `sender`'s own first, then other devices', each
/// time the ones untouched for longest first, until it fits. `fits` says whether it
/// does with that many more bytes free. If it wouldn't with all of them gone, none
/// goes. `in_use` tells the device's and the transfer's ID that stay.
pub(crate) fn make_room(
    root: &Path,
    sender: &DeviceId,
    in_use: impl Fn(&str, &str) -> bool,
    fits: impl Fn(u64) -> bool,
) {
    let root_lock = staging_lock_for(root);
    let _guard = root_lock.lock().unwrap_or_else(|e| e.into_inner());
    if !is_real_dir(root) {
        return;
    }
    let dirs = |dir: &Path| -> Vec<(PathBuf, String)> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Some((e.path(), e.file_name().into_string().ok()?)))
            .filter(|(path, _)| is_real_dir(path))
            .collect()
    };
    let mut left: Vec<(bool, std::time::SystemTime, PathBuf)> = Vec::new();
    let mut size = 0u64;
    for (peer_dir, peer) in dirs(root) {
        let Ok(owner) = peer.parse::<DeviceId>() else { continue };
        for (dir, id) in dirs(&peer_dir) {
            if in_use(&peer, &id) {
                continue;
            }
            let mut touched = std::time::UNIX_EPOCH;
            let parts = std::fs::read_dir(&dir).into_iter().flatten().flatten();
            for part in parts.filter_map(|e| e.metadata().ok()) {
                size = size.saturating_add(part.len());
                touched = part.modified().map_or(touched, |at| at.max(touched));
            }
            left.push((owner != *sender, touched, dir));
        }
    }
    if !fits(size) {
        return;
    }
    left.sort();
    for (_, _, dir) in left {
        if fits(0) {
            return;
        }
        tracing::info!("removing an old unfinished transfer to make room for a new one");
        let _ = std::fs::remove_dir_all(&dir);
        if let Some(peer_dir) = dir.parent() {
            let _ = std::fs::remove_dir(peer_dir);
        }
    }
}

/// Whether a staged entry, or for a folder everything directly in it, is
/// older than `keep`. Never follows symlinks or Windows reparse points.
fn is_stale_incoming(entry: &std::fs::DirEntry, keep: Duration) -> bool {
    let is_stale_path = |path: &Path| {
        std::fs::symlink_metadata(path)
            .ok()
            .filter(|m| !is_symlink_or_redirect_path(path, m))
            .and_then(|m| m.modified().ok())
            .is_some_and(|t| t.elapsed().unwrap_or_default() > keep)
    };
    let path = entry.path();
    let Ok(meta) = std::fs::symlink_metadata(&path) else { return false };
    if is_symlink_or_redirect_path(&path, &meta) {
        return false;
    }
    if !meta.modified().is_ok_and(|t| t.elapsed().unwrap_or_default() > keep) {
        return false;
    }
    if !meta.is_dir() {
        return true;
    }
    // Writing more bytes to a `.part` file does not change its folder's
    // modification time. A resumed transfer is recent when its parts are.
    std::fs::read_dir(&path).is_ok_and(|entries| entries.flatten().all(|e| is_stale_path(&e.path())))
}

/// Removes a stale staged file or directory without ever following symlinks or
/// Windows redirecting reparse points.
fn remove_stale_entry(path: &Path) {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return };
    if is_symlink_or_redirect_path(path, &meta) {
        return;
    }
    if meta.is_dir() {
        let _ = std::fs::remove_dir_all(path);
    } else {
        let _ = std::fs::remove_file(path);
    }
}

/// Deletes partly received files nobody resumed in time. Serializes against
/// concurrent staging operations on the same root and refuses to follow
/// symlinks or Windows redirecting reparse points.
pub(crate) fn clean_incoming(dir: &Path) {
    clean_incoming_then(dir, || {});
}

/// Like [`clean_incoming`], and runs `after` while still holding
/// `staging_lock_for(dir)` so callers can atomically re-check `!dir.exists()`
/// before forgetting a remembered staging root.
pub(crate) fn clean_incoming_then(dir: &Path, after: impl FnOnce()) {
    let root_lock = staging_lock_for(dir);
    let _guard = root_lock.lock().unwrap_or_else(|e| e.into_inner());
    clean_incoming_locked(dir);
    after();
}

fn clean_incoming_locked(dir: &Path) {
    if !is_real_dir(dir) {
        return;
    }
    let Ok(peers) = std::fs::read_dir(dir) else { return };
    for peer in peers.flatten() {
        let path = peer.path();
        if peer.file_name() == NO_MEDIA {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if is_symlink_or_redirect_path(&path, &meta) {
            continue;
        }
        // Writes to the phone's storage from a PC: `incoming/storage/<peer>/<id>.part`,
        // each resumable on its own (the folder's own age says nothing about them).
        if peer.file_name() == "storage" {
            if !meta.is_dir() {
                continue;
            }
            for sub_peer in std::fs::read_dir(&path).into_iter().flatten().flatten() {
                let sp = sub_peer.path();
                if !is_real_dir(&sp) {
                    continue;
                }
                for part in std::fs::read_dir(&sp).into_iter().flatten().flatten() {
                    if is_stale_incoming(&part, KEEP_OTHER_PARTIAL) {
                        remove_stale_entry(&part.path());
                    }
                }
                let _ = std::fs::remove_dir(&sp);
            }
            let _ = std::fs::remove_dir(&path);
            continue;
        }
        if peer.file_name() == "localsend" || peer.file_name() == "web-share" {
            if !meta.is_dir() {
                continue;
            }
            for session in std::fs::read_dir(&path).into_iter().flatten().flatten() {
                if is_stale_incoming(&session, KEEP_OTHER_PARTIAL) {
                    remove_stale_entry(&session.path());
                }
            }
            let _ = std::fs::remove_dir(&path);
            continue;
        }
        // Transfers from before they were kept per peer: `incoming/<offer>`.
        if peer.file_name().to_str().and_then(|n| n.parse::<DeviceId>().ok()).is_none() {
            if is_stale_incoming(&peer, KEEP_OTHER_PARTIAL) {
                remove_stale_entry(&path);
            }
            continue;
        }
        if !meta.is_dir() {
            continue;
        }
        if let Ok(offers) = std::fs::read_dir(&path) {
            for offer in offers.flatten() {
                if is_stale_incoming(&offer, KEEP_PARTIAL) {
                    remove_stale_entry(&offer.path());
                }
            }
        }
        let _ = std::fs::remove_dir(&path);
    }
    if dir.file_name().is_some_and(|n| n == INCOMING_STAGING_DIR) && is_real_dir(dir) {
        remove_empty_root(dir);
    }
}
