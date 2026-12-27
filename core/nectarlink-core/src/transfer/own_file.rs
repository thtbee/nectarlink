// SPDX-License-Identifier: MPL-2.0
//! Opening the very file that was agreed to. A file waits to be sent, for a paused transfer or
//! a device that's away, and is opened again by its path then: what's there may be a link to
//! another file by now.

use std::{fs::File, io, path::Path};

/// Opens the file at `path`, a path without links in it (as `canonicalize` gives), and refuses
/// when a link has taken the place of the file or of a folder on the way to it.
pub(crate) fn open_resolved(path: &Path) -> io::Result<File> {
    let file = File::open(path)?;
    // Looked at once it's open: what's put there after that doesn't matter.
    if is_at(&file, path)? {
        Ok(file)
    } else {
        Err(io::Error::new(io::ErrorKind::PermissionDenied, "the file was replaced by a link"))
    }
}

/// Whether the open `file` is the one at `path` itself.
#[cfg(unix)]
fn is_at(file: &File, path: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    if std::fs::canonicalize(path)? != path {
        return Ok(false);
    }
    let (there, open) = (std::fs::symlink_metadata(path)?, file.metadata()?);
    Ok(there.is_file() && (there.dev(), there.ino()) == (open.dev(), open.ino()))
}

/// Whether the open `file` is the one at `path` itself: Windows says where it really is.
#[cfg(windows)]
#[allow(unsafe_code)]
fn is_at(file: &File, path: &Path) -> io::Result<bool> {
    use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{GETFINALPATHNAMEBYHANDLE_FLAGS, GetFinalPathNameByHandleW},
    };
    let mut real = vec![0u16; 32 * 1024];
    // SAFETY: `file` owns a live HANDLE, and the slice's length goes with it. No flags: the
    // name with its drive letter, as `canonicalize` gives it.
    let len = unsafe {
        GetFinalPathNameByHandleW(HANDLE(file.as_raw_handle()), &mut real, GETFINALPATHNAMEBYHANDLE_FLAGS(0))
    };
    let len = usize::try_from(len).unwrap_or(usize::MAX);
    if len == 0 || len > real.len() {
        return Err(io::Error::last_os_error());
    }
    let real = std::ffi::OsString::from_wide(&real[..len]);
    Ok(real.to_string_lossy().to_lowercase() == path.to_string_lossy().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_file_itself_opens() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().canonicalize().unwrap();
        let (chosen, other) = (dir.join("chosen.txt"), dir.join("other.txt"));
        std::fs::write(&chosen, "chosen").unwrap();
        std::fs::write(&other, "other").unwrap();
        assert!(open_resolved(&chosen).is_ok());
        // Changed in place is still that file: its size and time are checked elsewhere.
        std::fs::write(&chosen, "chosen again").unwrap();
        assert!(open_resolved(&chosen).is_ok());
        std::fs::remove_file(&chosen).unwrap();
        assert_eq!(open_resolved(&chosen).unwrap_err().kind(), io::ErrorKind::NotFound);

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&other, &chosen).unwrap();
            assert_eq!(open_resolved(&chosen).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
            // A folder on the way.
            let (inside, elsewhere) = (dir.join("in"), dir.join("elsewhere"));
            std::fs::create_dir_all(&elsewhere).unwrap();
            std::fs::write(elsewhere.join("a.txt"), "a").unwrap();
            symlink(&elsewhere, &inside).unwrap();
            assert!(open_resolved(&inside.join("a.txt")).is_err());
        }
    }
}
