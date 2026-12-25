// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- What a file is ----

/// What a file is, for its icon and the Kind sort.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    Folder,
    Document,
    Image,
    Video,
    Audio,
    Archive,
    Package,
    Other,
}

impl Kind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Kind::Folder => "folder",
            Kind::Document => "document",
            Kind::Image => "image",
            Kind::Video => "video",
            Kind::Audio => "audio",
            Kind::Archive => "archive",
            Kind::Package => "package",
            Kind::Other => "other",
        }
    }
}

/// The name's extension in lower case ("" for none; a name that only starts
/// with a dot, such as `.nomedia`, has none).
pub(crate) fn extension(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => ext.to_lowercase(),
        _ => String::new(),
    }
}

pub(crate) fn kind_of(name: &str, is_dir: bool) -> Kind {
    if is_dir {
        return Kind::Folder;
    }
    match extension(name).as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "heic" | "heif" | "bmp" | "svg" | "tif" | "tiff"
        | "dng" | "avif" => Kind::Image,
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "3gp" | "m4v" | "wmv" | "ts" => Kind::Video,
        "mp3" | "m4a" | "aac" | "wav" | "flac" | "ogg" | "opus" | "amr" | "wma" | "mid" | "midi" => {
            Kind::Audio
        }
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "txt" | "rtf"
        | "csv" | "md" | "epub" | "json" | "xml" | "html" | "htm" | "log" => Kind::Document,
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" => Kind::Archive,
        "apk" | "apks" | "xapk" | "apkm" | "aab" => Kind::Package,
        _ => Kind::Other,
    }
}

/// Whether the phone moves the file to its trash rather than deleting it.
pub(crate) fn is_media(name: &str) -> bool {
    MEDIA.contains(&extension(name).as_str())
}

/// Whether `storage.thumb` can produce a thumbnail for this entry (photos and videos only).
pub(crate) fn is_thumbnailable(name: &str, is_dir: bool) -> bool {
    !is_dir && THUMB_EXTENSIONS.contains(&extension(name).as_str())
}

/// Whether opening the file would run code on this PC. Goes by the name it
/// gets here: a dot or a space at the end of the phone's isn't part of it.
pub(crate) fn runs_code(name: &str) -> bool {
    RUNS_CODE.contains(&extension(&local_name(name)).as_str())
}

/// Whether the file opens straight from the phone: a document, picture, song
/// or video. Anything else is saved first.
pub(crate) fn opens_here(name: &str) -> bool {
    let name = local_name(name);
    !runs_code(&name)
        && (nectarlink_core::is_safe_handoff_document(&name)
            || OPENS_TOO.contains(&extension(&name).as_str()))
}

/// Whether a file the phone sent as a photo or video is one, by its name here.
pub(crate) fn is_picture_or_video(name: &str) -> bool {
    /// What cameras make beyond what the Files view shows as pictures.
    const RAW: &[&str] = &[
        "raw", "arw", "cr2", "cr3", "nef", "orf", "raf", "rw2", "srw", "jxl", "hif", "mpg", "mpeg", "mts",
        "m2ts",
    ];
    let name = local_name(name);
    let ext = extension(&name);
    // Not SVG: it's a page more than a picture, and can carry script.
    ext != "svg"
        && (matches!(kind_of(&name, false), Kind::Image | Kind::Video) || RAW.contains(&ext.as_str()))
}

/// A size as people read it ("" for a folder, which has none).
pub(crate) fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        crate::i18n::size(&bytes.to_string(), "B")
    } else if b < KB * KB {
        crate::i18n::size(&((b / KB).round() as u64).max(1).to_string(), "KB")
    } else if b < KB * KB * KB {
        crate::i18n::size(&format!("{:.1}", b / (KB * KB)), "MB")
    } else {
        crate::i18n::size(&format!("{:.1}", b / (KB * KB * KB)), "GB")
    }
}
