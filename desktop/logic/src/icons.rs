// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! App icons that phones send with their notifications, kept as PNG files
//! (`<data>\cache\icons`) so QML and Windows toasts can show them, and the
//! `file:` URLs of every picture QML draws.

use nectarlink_protocol::messages::picture_size;
use std::{
    collections::HashMap,
    fs,
    io::{Cursor, Read, Seek},
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

pub(crate) const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

pub fn icons_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("icons")
}

/// A package name as part of a file name: package names are already safe
/// (`[A-Za-z0-9._]`); anything else is replaced.
pub(crate) fn safe_name(app: &str) -> String {
    let safe: String = app
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' { c } else { '_' })
        .collect();
    let safe = safe.trim_matches('.');
    if safe.is_empty() { "_".to_owned() } else { safe.to_owned() }
}

/// The file name of a package's icon.
fn file_name(app: &str) -> String {
    format!("{}.png", safe_name(app))
}

/// Stores an app's icon and returns its path. Only a PNG the app shows
/// ([`is_picture`]) is accepted.
pub fn save(data_dir: &Path, app: &str, png: &[u8]) -> std::io::Result<PathBuf> {
    if !png.starts_with(PNG_SIGNATURE) || !is_picture(png) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "not a PNG to show"));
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

/// How much of a file its format takes to know.
const HEAD: usize = 12;

/// How many times its short side a picture's long side may be. QML's `Image`
/// scales a picture until it covers the space it's for, so a narrow one grows
/// along its long side. Real long screenshots stay well within this, 1,080 by
/// 20,000 for one.
const LONGEST_SHAPE: u32 = 40;

/// Whether a picture of this size stays a sane one when it's scaled to cover
/// a space in the app.
fn is_sane_shape((width, height): (u32, u32)) -> bool {
    width.max(height) <= width.min(height).saturating_mul(LONGEST_SHAPE)
}

/// What a file is, by its contents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Contents {
    /// A picture any part of the app may show.
    Picture,
    /// A picture whose size can't be read, or too long and narrow to scale.
    Unshowable,
    /// A phone's photo in a format only some systems show: HEIC, AVIF or TIFF.
    Camera,
    Other,
}

/// PNG, JPEG, GIF, WebP or BMP, by its first bytes.
fn starts_like_picture(head: &[u8]) -> bool {
    head.starts_with(PNG_SIGNATURE)
        || head.starts_with(b"\xff\xd8\xff")
        || head.starts_with(b"GIF87a")
        || head.starts_with(b"GIF89a")
        || head.starts_with(b"BM")
        || (head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP".as_slice()))
}

/// Looks at the start of `from`, and in a picture as far as its size.
fn contents(mut from: impl Read + Seek) -> std::io::Result<Contents> {
    let mut head = Vec::with_capacity(HEAD);
    from.by_ref().take(HEAD as u64).read_to_end(&mut head)?;
    if starts_like_picture(&head) {
        from.rewind()?;
        let sane = picture_size(from).is_some_and(is_sane_shape);
        return Ok(if sane { Contents::Picture } else { Contents::Unshowable });
    }
    let camera = head.get(4..8) == Some(b"ftyp".as_slice())
        || head.starts_with(b"II*\0")
        || head.starts_with(b"MM\0*");
    Ok(if camera { Contents::Camera } else { Contents::Other })
}

/// Whether `bytes` are a picture the app shows: PNG, JPEG, GIF, WebP or BMP, of
/// a sane shape. A name or a type sent along can say anything, and Qt goes by
/// what's inside, so this does too. Everything QML draws that came from
/// somewhere else passes here or through [`picture_url`].
pub fn is_picture(bytes: &[u8]) -> bool {
    contents(Cursor::new(bytes)).is_ok_and(|c| c == Contents::Picture)
}

/// The [`file_url`] of the picture at `path`, or "" when the file is gone or
/// isn't a picture the app shows ([`is_picture`]). For every file QML draws
/// that came from somewhere else.
pub fn picture_url(path: &Path) -> String {
    if file_is(path, |c| c == Contents::Picture) { file_url(path) } else { String::new() }
}

/// [`picture_url`] for a phone's photo at full size, which may also be in a
/// camera format. Only for the viewer (`ZoomImage`), which never scales a
/// picture up as it's read: there it may have any shape.
pub fn photo_url(path: &Path) -> String {
    if file_is(path, |c| c != Contents::Other) { file_url(path) } else { String::new() }
}

/// A file's size and time when it was looked at, and what it is.
type Seen = (u64, Option<SystemTime>, Contents);

/// Whether the file at `path` is what `accept` wants. Lists ask again on every
/// change, so a file is read once for as long as it stays the same.
fn file_is(path: &Path, accept: impl Fn(Contents) -> bool) -> bool {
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
    if let Some((l, m, contents)) = seen().get_or_insert_default().get(path)
        && (*l, *m) == (len, modified)
    {
        return accept(*contents);
    }
    let Ok(contents) = fs::File::open(path).and_then(contents) else { return false };
    let mut seen = seen();
    let map = seen.get_or_insert_default();
    if map.len() >= REMEMBERED {
        map.clear();
    }
    map.insert(path.to_path_buf(), (len, modified, contents));
    accept(contents)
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
        let (png, narrow) = (png(48, 48), png(1, 1024));
        let path = save(dir.path(), "com.whatsapp", &png).unwrap();
        assert_eq!(path.file_name().unwrap(), "com.whatsapp.png");
        assert_eq!(fs::read(&path).unwrap(), png);
        // Saving the same icon again is a no-op; a new one replaces it.
        assert_eq!(save(dir.path(), "com.whatsapp", &png).unwrap(), path);

        assert_eq!(file_name("../../evil\\x"), "_.._evil_x.png");
        assert!(save(dir.path(), "com.bad", &gif(48, 48)).is_err(), "only PNG");
        assert!(save(dir.path(), "com.bad", &narrow).is_err(), "too narrow to scale");
        assert!(file_url(Path::new(r"C:\a\b.png")).starts_with("file:///C:/a/b.png"));
        assert_eq!(file_url(Path::new(r"\\server\share\a.png")), "file://server/share/a.png");
        assert_eq!(file_url(Path::new("/home/user/a.png")), "file:///home/user/a.png");
        assert_eq!(file_url(Path::new("/p/Invoice #12.png")), "file:///p/Invoice %2312.png");
        assert_eq!(file_url(Path::new("/p/50%25.png")), "file:///p/50%2525.png");
        assert_eq!(file_url(Path::new("/p/why?.png")), "file:///p/why%3F.png");
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        [PNG_SIGNATURE, b"\0\0\0\rIHDR", &width.to_be_bytes(), &height.to_be_bytes(), b"rest"].concat()
    }

    fn jpeg(width: u16, height: u16) -> Vec<u8> {
        let mut jpeg = b"\xff\xd8\xff\xe0\0\x04ab\xff\xc0\0\x11\x08".to_vec();
        jpeg.extend(height.to_be_bytes());
        jpeg.extend(width.to_be_bytes());
        jpeg
    }

    fn gif(width: u16, height: u16) -> Vec<u8> {
        let size = [width.to_le_bytes(), height.to_le_bytes()].concat();
        [&b"GIF89a"[..], &size, b"\0\0\0,\0\0\0\0", &size].concat()
    }

    fn webp(width: u32, height: u32) -> Vec<u8> {
        let side = |n: u32| (n - 1).to_le_bytes()[..3].to_vec();
        [&b"RIFF\x10\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0"[..], &side(width), &side(height)].concat()
    }

    fn bmp(width: i32, height: i32) -> Vec<u8> {
        [&b"BM"[..], &[0; 12], &40u32.to_le_bytes(), &width.to_le_bytes(), &height.to_le_bytes()].concat()
    }

    #[test]
    fn a_picture_is_known_by_what_is_in_it() {
        for bytes in [png(4, 3), jpeg(4, 3), gif(4, 3), webp(4, 3), bmp(4, 3), bmp(4, -3)] {
            assert!(is_picture(&bytes), "{bytes:?}");
            assert!(!is_picture(&bytes[..12]), "its size can't be read: {bytes:?}");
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
    fn a_long_narrow_picture_is_shown_only_as_far_as_it_scales_sanely() {
        // Long screenshots, a panorama and a tiny mark, whole or on their side.
        for (long, short) in [(20_000, 1080), (43_200, 1080), (16_000, 720), (12_000, 1500), (40, 1)] {
            for (w, h) in [(short, long), (long, short)] {
                assert!(is_picture(&png(w, h)), "{w} x {h}");
                assert!(is_picture(&jpeg(w as u16, h as u16)), "{w} x {h}");
            }
        }
        for (long, short) in [(16_000, 10), (2_000, 1), (512, 1), (401, 10), (30_000, 700)] {
            for (w, h) in [(short, long), (long, short)] {
                let every = [
                    png(w, h),
                    jpeg(w as u16, h as u16),
                    gif(w as u16, h as u16),
                    webp(w, h),
                    bmp(w as i32, h as i32),
                    bmp(w as i32, -(h as i32)),
                ];
                for bytes in every {
                    assert!(!is_picture(&bytes), "{w} x {h}: {bytes:?}");
                }
            }
        }
        assert!(!is_picture(&png(0, 9)) && !is_picture(&png(u32::MAX, 1)));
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
        fs::write(&path, jpeg(1080, 20_000)).unwrap();
        assert_eq!(picture_url(&path), file_url(&path));
        assert_eq!(photo_url(&path), file_url(&path));
        // Asked again, unchanged.
        assert_eq!(picture_url(&path), file_url(&path));

        let narrow = dir.path().join("narrow.png");
        fs::write(&narrow, png(10, 16_000)).unwrap();
        assert_eq!(picture_url(&narrow), "");
        assert_eq!(photo_url(&narrow), file_url(&narrow), "the viewer doesn't scale it up");

        let heic = dir.path().join("IMG_1.heic");
        fs::write(&heic, b"\0\0\0\x18ftypheic\0\0").unwrap();
        assert_eq!(picture_url(&heic), "");
        assert_eq!(photo_url(&heic), file_url(&heic), "the viewer shows it where the system can");
        assert_eq!(picture_url(dir.path()), "", "a folder");
    }
}
