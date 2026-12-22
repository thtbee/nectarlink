// SPDX-License-Identifier: GPL-3.0-or-later
//! App icons that phones send with their notifications, kept as PNG files
//! (`<data>\cache\icons`) so QML and Windows toasts can show them, and the
//! `file:` URLs of every picture QML draws.

use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

pub fn icons_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("icons")
}

/// A file name for a package: package names are already safe
/// (`[A-Za-z0-9._]`); anything else is replaced.
fn file_name(app: &str) -> String {
    let safe: String = app
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' { c } else { '_' })
        .collect();
    let safe = safe.trim_matches('.');
    format!("{}.png", if safe.is_empty() { "_" } else { safe })
}

/// Stores an app's icon and returns its path. Only PNG data is accepted.
pub fn save(data_dir: &Path, app: &str, png: &[u8]) -> std::io::Result<PathBuf> {
    if !png.starts_with(PNG_SIGNATURE) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "not a PNG"));
    }
    let dir = icons_dir(data_dir);
    fs::create_dir_all(&dir)?;
    let path = dir.join(file_name(app));
    if fs::read(&path).is_ok_and(|existing| existing == png) {
        return Ok(path);
    }
    let tmp = path.with_extension("png.tmp");
    fs::write(&tmp, png)?;
    fs::rename(&tmp, &path)?;
    Ok(path)
}

/// A `file:///` URL for QML and toasts. What would end the path in a URL, or
/// read as another character, is encoded: `Invoice #12.png` is a whole name.
/// The rest stays as it is, which both read.
pub fn file_url(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let s = s.replace('%', "%25").replace('#', "%23").replace('?', "%3F");
    if let Some(unc) = s.strip_prefix("//") {
        format!("file://{}", unc.trim_start_matches('/'))
    } else {
        format!("file:///{}", s.trim_start_matches('/'))
    }
}

/// How much of a file [`is_picture`] needs.
const HEAD: usize = 12;

/// Whether `bytes` start like a picture the app shows: PNG, JPEG, GIF, WebP
/// or BMP. A name or a type sent along can say anything, and Qt goes by what's
/// inside, so this does too.
pub fn is_picture(bytes: &[u8]) -> bool {
    bytes.starts_with(PNG_SIGNATURE)
        || bytes.starts_with(b"\xff\xd8\xff")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || bytes.starts_with(b"BM")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()))
}

/// The [`file_url`] of the picture at `path`, or "" when the file is gone or
/// isn't a picture ([`is_picture`]). For every file QML draws that came from
/// somewhere else.
pub fn picture_url(path: &Path) -> String {
    if starts_like(path, is_picture) { file_url(path) } else { String::new() }
}

/// [`picture_url`] for a phone's photo at full size, which may also be in a
/// camera format only some systems show: HEIC, AVIF or TIFF.
pub fn photo_url(path: &Path) -> String {
    let camera = |head: &[u8]| {
        head.get(4..8) == Some(b"ftyp".as_slice()) || head.starts_with(b"II*\0") || head.starts_with(b"MM\0*")
    };
    if starts_like(path, |head| is_picture(head) || camera(head)) { file_url(path) } else { String::new() }
}

/// A file's size and time when its start was read, and that start.
type Seen = (u64, Option<SystemTime>, Vec<u8>);

/// Whether the file at `path` starts the way `accept` wants. Lists ask again
/// on every change, so a start is read once for as long as the file stays the same.
fn starts_like(path: &Path, accept: impl Fn(&[u8]) -> bool) -> bool {
    const REMEMBERED: usize = 2048;
    static SEEN: Mutex<Option<HashMap<PathBuf, Seen>>> = Mutex::new(None);
    let Ok(meta) = fs::metadata(path) else { return false };
    if !meta.is_file() {
        return false;
    }
    // Reading a file OneDrive keeps online downloads it, and this can run on
    // the window's thread. QML loads pictures in the background, and the Qt
    // that ships for Windows reads no other formats.
    if kept_online(&meta) {
        return true;
    }
    let (len, modified) = (meta.len(), meta.modified().ok());
    let seen = || SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((l, m, head)) = seen().get_or_insert_default().get(path)
        && (*l, *m) == (len, modified)
    {
        return accept(head);
    }
    let mut head = Vec::with_capacity(HEAD);
    let read = fs::File::open(path).and_then(|file| file.take(HEAD as u64).read_to_end(&mut head));
    if read.is_err() {
        return false;
    }
    let accepted = accept(&head);
    let mut seen = seen();
    let map = seen.get_or_insert_default();
    if map.len() >= REMEMBERED {
        map.clear();
    }
    map.insert(path.to_path_buf(), (len, modified, head));
    accepted
}

/// Whether the file's contents aren't on this PC (`FILE_ATTRIBUTE_OFFLINE` or
/// `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`).
#[cfg(windows)]
fn kept_online(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & (0x0000_1000 | 0x0040_0000) != 0
}

#[cfg(not(windows))]
fn kept_online(_meta: &fs::Metadata) -> bool {
    false
}

/// Returns the cached PNG icon path for `app` if it exists on disk.
pub fn existing(data_dir: &Path, app: &str) -> Option<PathBuf> {
    let path = icons_dir(data_dir).join(file_name(app));
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_png_icons_under_safe_names() {
        let dir = tempfile::tempdir().unwrap();
        let png = [PNG_SIGNATURE, b"rest"].concat();
        let path = save(dir.path(), "com.whatsapp", &png).unwrap();
        assert_eq!(path.file_name().unwrap(), "com.whatsapp.png");
        assert_eq!(fs::read(&path).unwrap(), png);
        // Saving the same icon again is a no-op; a new one replaces it.
        assert_eq!(save(dir.path(), "com.whatsapp", &png).unwrap(), path);

        assert_eq!(file_name("../../evil\\x"), "_.._evil_x.png");
        assert!(save(dir.path(), "com.bad", b"GIF89a").is_err(), "only PNG");
        assert!(file_url(Path::new(r"C:\a\b.png")).starts_with("file:///C:/a/b.png"));
        assert_eq!(file_url(Path::new(r"\\server\share\a.png")), "file://server/share/a.png");
        assert_eq!(file_url(Path::new("/home/user/a.png")), "file:///home/user/a.png");
        assert_eq!(file_url(Path::new("/p/Invoice #12.png")), "file:///p/Invoice %2312.png");
        assert_eq!(file_url(Path::new("/p/50%25.png")), "file:///p/50%2525.png");
        assert_eq!(file_url(Path::new("/p/why?.png")), "file:///p/why%3F.png");
    }

    #[test]
    fn a_picture_is_known_by_what_it_starts_with() {
        let pictures: [&[u8]; 6] = [
            b"\x89PNG\r\n\x1a\nrest",
            b"\xff\xd8\xff\xe0rest",
            b"GIF87a",
            b"GIF89a",
            b"RIFF\x10\0\0\0WEBPVP8 ",
            b"BM\x36\0\0\0",
        ];
        for bytes in pictures {
            assert!(is_picture(bytes), "{bytes:?}");
        }
        let others: [&[u8]; 9] = [
            b"",
            b"\x89PNG",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
            b"<?xml version=\"1.0\"?><svg/>",
            b" \n<svg/>",
            b"\x1f\x8b\x08\0\0\0\0\0\0\0\0\0",
            b"RIFF\x10\0\0\0WAVEfmt ",
            b"RIFF",
            b"\0\0\0\x18ftypheic",
        ];
        for bytes in others {
            assert!(!is_picture(bytes), "{bytes:?}");
        }
    }

    #[test]
    fn only_a_picture_gets_a_url_whatever_it_is_called() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("holiday.jpg");
        assert_eq!(picture_url(&path), "", "not there");
        fs::write(&path, b"<svg/>").unwrap();
        assert_eq!(picture_url(&path), "");
        assert_eq!(photo_url(&path), "");
        // The file changed: looked at again.
        fs::write(&path, b"\xff\xd8\xff\xe0 a photo").unwrap();
        assert_eq!(picture_url(&path), file_url(&path));
        assert_eq!(photo_url(&path), file_url(&path));
        // Asked again, unchanged.
        assert_eq!(picture_url(&path), file_url(&path));

        let heic = dir.path().join("IMG_1.heic");
        fs::write(&heic, b"\0\0\0\x18ftypheic\0\0").unwrap();
        assert_eq!(picture_url(&heic), "");
        assert_eq!(photo_url(&heic), file_url(&heic), "the viewer shows it where the system can");
        assert_eq!(picture_url(dir.path()), "", "a folder");
    }

    #[test]
    fn a_picture_is_known_by_what_it_starts_with() {
        let pictures: [&[u8]; 6] = [
            b"\x89PNG\r\n\x1a\nrest",
            b"\xff\xd8\xff\xe0rest",
            b"GIF87a",
            b"GIF89a",
            b"RIFF\x10\0\0\0WEBPVP8 ",
            b"BM\x36\0\0\0",
        ];
        for bytes in pictures {
            assert!(is_picture(bytes), "{bytes:?}");
        }
        let others: [&[u8]; 9] = [
            b"",
            b"\x89PNG",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
            b"<?xml version=\"1.0\"?><svg/>",
            b" \n<svg/>",
            b"\x1f\x8b\x08\0\0\0\0\0\0\0\0\0",
            b"RIFF\x10\0\0\0WAVEfmt ",
            b"RIFF",
            b"\0\0\0\x18ftypheic",
        ];
        for bytes in others {
            assert!(!is_picture(bytes), "{bytes:?}");
        }
    }

    #[test]
    fn only_a_picture_gets_a_url_whatever_it_is_called() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("holiday.jpg");
        assert_eq!(picture_url(&path), "", "not there");
        fs::write(&path, b"<svg/>").unwrap();
        assert_eq!(picture_url(&path), "");
        assert_eq!(photo_url(&path), "");
        // The file changed: looked at again.
        fs::write(&path, b"\xff\xd8\xff\xe0 a photo").unwrap();
        assert_eq!(picture_url(&path), file_url(&path));
        assert_eq!(photo_url(&path), file_url(&path));
        // Asked again, unchanged.
        assert_eq!(picture_url(&path), file_url(&path));

        let heic = dir.path().join("IMG_1.heic");
        fs::write(&heic, b"\0\0\0\x18ftypheic\0\0").unwrap();
        assert_eq!(picture_url(&heic), "");
        assert_eq!(photo_url(&heic), file_url(&heic), "the viewer shows it where the system can");
        assert_eq!(picture_url(dir.path()), "", "a folder");
    }
}
