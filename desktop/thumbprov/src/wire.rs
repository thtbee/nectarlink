// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Shared wire protocol, path validation, and registry constants for the
//! Windows File Explorer thumbnail provider (`nectarlink_thumbprov.dll`, #1333).
//!
//! One request/response exchange per pipe connection: the DLL sends a local
//! path inside a registered NectarLink sync root and the requested square size
//! (`cx`); the running desktop app resolves the phone file, fetches or hits the
//! existing `storage.thumb` disk cache, decodes and scales to at most `cx` px,
//! and answers with a status and (on `Ok`) validated 32-bit BGRA pixels.
//!
//! Pure `std` code so it compiles and tests on every platform. The desktop app
//! includes this file by `#[path]` without linking the DLL crate.

/// CLSID of the NectarLink Cloud Files thumbnail provider (matches
/// `CLSID_NECTARLINK_THUMB_PROVIDER` and `desktop/installer/nectarlink.nsi`).
pub const CLSID_TEXT: &str = "{256B36F7-F365-48E4-BF7D-070585F2E415}";

/// Registry path under `HKLM` where Windows Cloud Files sync roots live.
pub const SYNC_ROOT_MANAGER_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager";

/// Prefix for NectarLink sync root IDs (`Nectarlink!<device_id>`).
pub const PROVIDER_PREFIX: &str = "Nectarlink!";

/// `REG_SZ` value under `SyncRootManager\<sync_root_id>` naming our CLSID.
pub const THUMBNAIL_PROVIDER_VALUE: &str = "ThumbnailProvider";

/// Subkey under `SyncRootManager\<sync_root_id>` mapping user SIDs to local root paths.
pub const USER_SYNC_ROOTS_SUBKEY: &str = "UserSyncRoots";

/// Per-session named pipe served by `nectarlink-desktop.exe`.
pub fn pipe_name(session: u32) -> String {
    format!(r"\\.\pipe\NectarLink.Thumbs.{session}")
}

/// Request framing magic (`NLT1` = NectarLink Thumbnails v1).
pub const REQ_MAGIC: &[u8; 4] = b"NLT1";

/// Response framing magic (`NLA1` = NectarLink Answer v1).
pub const RESP_MAGIC: &[u8; 4] = b"NLA1";

/// Fixed request header length: `magic(4) + cx(4) + path_len(4)`.
pub const REQ_HEADER_LEN: usize = 12;

/// Fixed response header length: `magic(4) + status(1) + width(4) + height(4) + bytes_len(4)`.
pub const RESP_HEADER_LEN: usize = 17;

/// Minimum requested thumbnail dimension (pixels).
pub const MIN_DIM: u32 = 16;

/// Maximum thumbnail dimension (pixels), matching `storage.thumb`'s 256 px cap.
pub const MAX_DIM: u32 = 256;

/// Maximum UTF-8 byte length of a local Windows file path accepted over the pipe.
pub const MAX_PATH_BYTES: usize = 4096;

/// Maximum pixel payload size: 256 * 256 * 4 BGRA bytes (256 KiB).
pub const MAX_PIXELS_BYTES: usize = (MAX_DIM as usize) * (MAX_DIM as usize) * 4;

/// Longest Windows SID string accepted.
pub const MAX_USER_SID: usize = 184;

/// Maximum time the DLL waits to connect to the pipe (fail fast if app isn't running).
pub const CONNECT_TIMEOUT_MS: u32 = 250;

/// Maximum total time the DLL waits for a thumbnail reply from the app.
pub const READ_TIMEOUT_MS: u32 = 4_000;

/// Maximum time the app waits for a `storage.thumb` RPC before replying `Timeout`.
pub const SERVER_FETCH_TIMEOUT_MS: u64 = 3_500;

/// Photo and video extensions `storage.thumb` can produce thumbnails for.
/// Matches `THUMB_EXTENSIONS` in `desktop/app/src/phone_files.rs`.
pub const THUMB_EXTENSIONS: [&str; 19] = [
    "jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "bmp", "avif", "dng", "mp4", "mov", "mkv", "webm",
    "avi", "3gp", "m4v", "wmv", "ts",
];

/// Outcome of a thumbnail request over the pipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Status {
    /// 32-bit top-down BGRA pixels follow.
    Ok = 0,
    /// Path is outside an active sync root, not a supported media file, or missing.
    NotFound = 1,
    /// Phone is offline, away, on a relayed/Bluetooth link, or doesn't offer `storage.thumb`.
    Unavailable = 2,
    /// Fetch did not finish within the timeout.
    Timeout = 3,
    /// Any other failure (decode error, malformed request, internal error).
    Failed = 4,
}

impl Status {
    pub fn from_byte(b: u8) -> Option<Status> {
        Some(match b {
            0 => Status::Ok,
            1 => Status::NotFound,
            2 => Status::Unavailable,
            3 => Status::Timeout,
            4 => Status::Failed,
            _ => return None,
        })
    }
}

/// Decoded request header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestHeader {
    pub cx: u32,
    pub path_len: usize,
}

/// Decoded thumbnail request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThumbRequest {
    pub cx: u32,
    pub path: String,
}

/// Decoded response header (validated before allocating pixel memory).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResponseHeader {
    pub status: Status,
    pub width: u32,
    pub height: u32,
    pub data_len: usize,
}

/// Decoded thumbnail response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThumbResponse {
    pub status: Status,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// Clamps a positive Explorer thumbnail size `cx` into `[MIN_DIM, MAX_DIM]`.
/// Returns `None` for `cx == 0`.
pub fn clamp_size(cx: u32) -> Option<u32> {
    if cx == 0 { None } else { Some(cx.clamp(MIN_DIM, MAX_DIM)) }
}

/// Whether `sid` looks like a Windows security identifier (safe for SDDL / registry lookup).
pub fn sid_ok(sid: &str) -> bool {
    !sid.is_empty()
        && sid.len() <= MAX_USER_SID
        && sid.starts_with("S-")
        && sid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Extracts the lower-cased file extension of a Windows or POSIX file path.
/// A dotfile like `.nomedia` has no extension.
pub fn extension_of_path(path: &str) -> Option<String> {
    // A trailing separator names a folder, never a file.
    let name = path.rsplit(['\\', '/']).next()?;
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.is_empty() || ext.is_empty() {
        return None;
    }
    Some(ext.to_ascii_lowercase())
}

/// Whether `path` names a photo or video file `storage.thumb` handles.
pub fn is_thumbnailable_path(path: &str) -> bool {
    extension_of_path(path).is_some_and(|ext| THUMB_EXTENSIONS.contains(&ext.as_str()))
}

/// Basic syntactic validation of a local Windows file path before sending or resolving.
/// Rejects empty paths, oversized paths, control characters / NULs, and `.` or `..` segments.
pub fn validate_local_path(path: &str) -> bool {
    if path.is_empty() || path.len() > MAX_PATH_BYTES {
        return false;
    }
    if path.chars().any(char::is_control) {
        return false;
    }
    let stripped = strip_extended_prefix(path);
    if stripped.is_empty() {
        return false;
    }
    !stripped.split(['\\', '/']).any(|seg| seg == "." || seg == "..")
}

fn strip_extended_prefix(path: &str) -> &str {
    path.strip_prefix(r"\\?\").unwrap_or(path)
}

fn normalized_segments(path: &str) -> Option<Vec<&str>> {
    let stripped = strip_extended_prefix(path).trim_end_matches(['\\', '/']);
    if stripped.is_empty() {
        return None;
    }
    let parts: Vec<&str> = stripped.split(['\\', '/']).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() || parts.iter().any(|&p| p == "." || p == "..") {
        return None;
    }
    Some(parts)
}

/// Computes the slash-separated relative file path of `full_path` strictly inside
/// `root_path` (matching component-by-component without case sensitivity, as
/// Windows NTFS paths behave). Returns `None` if `full_path` is outside
/// `root_path`, equals `root_path` itself, or contains `.`/`..`.
pub fn relative_file_under_root(root_path: &str, full_path: &str) -> Option<String> {
    if !validate_local_path(full_path) {
        return None;
    }
    let root_parts = normalized_segments(root_path)?;
    let full_parts = normalized_segments(full_path)?;
    // Must be strictly inside the root (not the root directory itself).
    if full_parts.len() <= root_parts.len() {
        return None;
    }
    let same_prefix = root_parts.iter().zip(&full_parts).all(|(a, b)| a.to_lowercase() == b.to_lowercase());
    if !same_prefix {
        return None;
    }
    Some(full_parts[root_parts.len()..].join("/"))
}

/// Whether `full_path` is a file strictly inside at least one of `roots`.
pub fn is_under_any_root<S: AsRef<str>>(full_path: &str, roots: &[S]) -> bool {
    roots.iter().any(|r| relative_file_under_root(r.as_ref(), full_path).is_some())
}

/// Builds the HKLM subkey path for a given sync root ID (`Nectarlink!<device_id>`).
pub fn sync_root_registry_key(sync_root_id: &str) -> Option<String> {
    if !sync_root_id.starts_with(PROVIDER_PREFIX)
        || sync_root_id.len() <= PROVIDER_PREFIX.len()
        || sync_root_id.contains('\\')
        || sync_root_id.contains('\0')
    {
        return None;
    }
    Some(format!(r"{SYNC_ROOT_MANAGER_KEY}\{sync_root_id}"))
}

/// Encodes a thumbnail request message. Returns `None` if `cx == 0`, `path` is
/// invalid, or `path` is not a supported photo/video extension.
pub fn encode_request(path: &str, cx: u32) -> Option<Vec<u8>> {
    let cx = clamp_size(cx)?;
    if !validate_local_path(path) || !is_thumbnailable_path(path) {
        return None;
    }
    let path_bytes = path.as_bytes();
    let len = u32::try_from(path_bytes.len()).ok()?;
    let mut out = Vec::with_capacity(REQ_HEADER_LEN + path_bytes.len());
    out.extend_from_slice(REQ_MAGIC);
    out.extend_from_slice(&cx.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(path_bytes);
    Some(out)
}

/// Parses and validates the fixed 12-byte request header before allocating the
/// path buffer.
pub fn parse_request_header(header: &[u8; REQ_HEADER_LEN]) -> Option<RequestHeader> {
    if &header[..4] != REQ_MAGIC {
        return None;
    }
    let cx = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
    if !(MIN_DIM..=MAX_DIM).contains(&cx) {
        return None;
    }
    let path_len = u32::from_le_bytes([header[8], header[9], header[10], header[11]]) as usize;
    if path_len == 0 || path_len > MAX_PATH_BYTES {
        return None;
    }
    Some(RequestHeader { cx, path_len })
}

/// Parses and validates the UTF-8 path body of a request after [`parse_request_header`].
pub fn parse_request_body(header: RequestHeader, body: &[u8]) -> Option<ThumbRequest> {
    if body.len() != header.path_len {
        return None;
    }
    let path = std::str::from_utf8(body).ok()?;
    if !validate_local_path(path) || !is_thumbnailable_path(path) {
        return None;
    }
    Some(ThumbRequest { cx: header.cx, path: path.to_owned() })
}

/// Parses a complete encoded request frame.
pub fn parse_request(bytes: &[u8]) -> Option<ThumbRequest> {
    let head: &[u8; REQ_HEADER_LEN] = bytes.get(..REQ_HEADER_LEN)?.try_into().ok()?;
    let header = parse_request_header(head)?;
    parse_request_body(header, bytes.get(REQ_HEADER_LEN..)?)
}

/// Encodes a thumbnail response message.
///
/// For `Status::Ok`, `width` and `height` must be in `1..=MAX_DIM` and
/// `bgra.len()` must equal `width * height * 4`.
/// For non-`Ok` statuses, no pixel data is written and dimensions are zeroed.
pub fn encode_response(status: Status, width: u32, height: u32, bgra: &[u8]) -> Option<Vec<u8>> {
    if status == Status::Ok {
        if !(1..=MAX_DIM).contains(&width) || !(1..=MAX_DIM).contains(&height) {
            return None;
        }
        let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if bgra.len() != expected || expected > MAX_PIXELS_BYTES {
            return None;
        }
        let mut out = Vec::with_capacity(RESP_HEADER_LEN + bgra.len());
        out.extend_from_slice(RESP_MAGIC);
        out.push(status as u8);
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
        out.extend_from_slice(&(bgra.len() as u32).to_le_bytes());
        out.extend_from_slice(bgra);
        Some(out)
    } else {
        let mut out = Vec::with_capacity(RESP_HEADER_LEN);
        out.extend_from_slice(RESP_MAGIC);
        out.push(status as u8);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        Some(out)
    }
}

/// Parses and validates the fixed 17-byte response header before allocating
/// any pixel buffer.
pub fn parse_response_header(header: &[u8; RESP_HEADER_LEN]) -> Option<ResponseHeader> {
    if &header[..4] != RESP_MAGIC {
        return None;
    }
    let status = Status::from_byte(header[4])?;
    let width = u32::from_le_bytes([header[5], header[6], header[7], header[8]]);
    let height = u32::from_le_bytes([header[9], header[10], header[11], header[12]]);
    let data_len = u32::from_le_bytes([header[13], header[14], header[15], header[16]]) as usize;
    if status == Status::Ok {
        if !(1..=MAX_DIM).contains(&width) || !(1..=MAX_DIM).contains(&height) {
            return None;
        }
        let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if data_len != expected || data_len > MAX_PIXELS_BYTES {
            return None;
        }
    } else if width != 0 || height != 0 || data_len != 0 {
        return None;
    }
    Some(ResponseHeader { status, width, height, data_len })
}

/// Parses a complete response frame.
pub fn parse_response(bytes: &[u8]) -> Option<ThumbResponse> {
    let head: &[u8; RESP_HEADER_LEN] = bytes.get(..RESP_HEADER_LEN)?.try_into().ok()?;
    let header = parse_response_header(head)?;
    let body = bytes.get(RESP_HEADER_LEN..)?;
    if body.len() != header.data_len {
        return None;
    }
    Some(ThumbResponse {
        status: header.status,
        width: header.width,
        height: header.height,
        bgra: body.to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_clamping_bounds_positive_sizes_and_rejects_zero() {
        assert_eq!(clamp_size(0), None);
        assert_eq!(clamp_size(1), Some(MIN_DIM));
        assert_eq!(clamp_size(15), Some(MIN_DIM));
        assert_eq!(clamp_size(16), Some(16));
        assert_eq!(clamp_size(96), Some(96));
        assert_eq!(clamp_size(256), Some(256));
        assert_eq!(clamp_size(512), Some(MAX_DIM));
        assert_eq!(clamp_size(u32::MAX), Some(MAX_DIM));
    }

    #[test]
    fn only_photos_and_videos_are_thumbnailable() {
        for good in [
            r"C:\Users\me\Nectarlink\Pixel 9\DCIM\IMG_1.jpg",
            r"C:\Users\me\Nectarlink\Pixel 9\DCIM\IMG_1.JPEG",
            r"C:\Users\me\Nectarlink\Pixel 9\Pictures\shot.HeIc",
            r"C:\Users\me\Nectarlink\Pixel 9\Movies\clip.mp4",
            r"C:\Users\me\Nectarlink\Pixel 9\Movies\clip.MOV",
            r"C:\Users\me\Nectarlink\Pixel 9\Pictures\raw.dng",
            r"C:\Users\me\Nectarlink\Pixel 9\Pictures\anim.avif",
        ] {
            assert!(is_thumbnailable_path(good), "{good}");
        }
        for bad in [
            r"C:\Users\me\Nectarlink\Pixel 9\Download\report.pdf",
            r"C:\Users\me\Nectarlink\Pixel 9\Download\notes.txt",
            r"C:\Users\me\Nectarlink\Pixel 9\Music\song.mp3",
            r"C:\Users\me\Nectarlink\Pixel 9\Download\app.apk",
            r"C:\Users\me\Nectarlink\Pixel 9\DCIM\.jpg",
            r"C:\Users\me\Nectarlink\Pixel 9\DCIM\noext",
            r"C:\Users\me\Nectarlink\Pixel 9\DCIM\dir.jpg\",
            "",
        ] {
            assert!(!is_thumbnailable_path(bad), "{bad}");
        }
    }

    #[test]
    fn path_mapping_enforces_sync_root_boundaries() {
        let root = r"C:\Users\Alice\Nectarlink\Pixel 9";
        assert_eq!(
            relative_file_under_root(root, r"C:\Users\Alice\Nectarlink\Pixel 9\DCIM\Camera\IMG_1.jpg"),
            Some("DCIM/Camera/IMG_1.jpg".into())
        );
        // Case-insensitive and extended-path prefix.
        assert_eq!(
            relative_file_under_root(root, r"\\?\c:\users\ALICE\nectarlink\pixel 9\Pictures\a.png"),
            Some("Pictures/a.png".into())
        );
        // The sync root directory itself is not a file inside it.
        assert_eq!(relative_file_under_root(root, root), None);
        assert_eq!(relative_file_under_root(root, r"C:\Users\Alice\Nectarlink\Pixel 9\"), None);
        // Sibling with matching prefix must be refused.
        assert_eq!(relative_file_under_root(root, r"C:\Users\Alice\Nectarlink\Pixel 90\DCIM\a.jpg"), None);
        // Outside sync root or traversal attempts must be refused.
        assert_eq!(relative_file_under_root(root, r"C:\Users\Alice\Pictures\a.jpg"), None);
        assert_eq!(
            relative_file_under_root(root, r"C:\Users\Alice\Nectarlink\Pixel 9\DCIM\..\secret.jpg"),
            None
        );
        assert_eq!(relative_file_under_root(root, r"C:\Users\Alice\Nectarlink\Pixel 9\.\a.jpg"), None);

        let roots = [root, r"C:\Users\Alice\Nectarlink\Galaxy Tab"];
        assert!(is_under_any_root(r"C:\Users\Alice\Nectarlink\Galaxy Tab\Movies\v.mp4", &roots));
        assert!(!is_under_any_root(r"C:\Windows\System32\calc.jpg", &roots));
    }

    #[test]
    fn request_round_trip_and_rejections() {
        let path = r"C:\Users\me\Nectarlink\Pixel 9\DCIM\IMG_1.jpg";
        let encoded = encode_request(path, 512).unwrap();
        let decoded = parse_request(&encoded).unwrap();
        assert_eq!(decoded, ThumbRequest { cx: MAX_DIM, path: path.into() });

        // Clamped low.
        let small = encode_request(path, 4).unwrap();
        assert_eq!(parse_request(&small).unwrap().cx, MIN_DIM);

        // Zero size or non-media or traversal rejected at encode time.
        assert!(encode_request(path, 0).is_none());
        assert!(encode_request(r"C:\Users\me\Nectarlink\Pixel 9\a.txt", 128).is_none());
        assert!(encode_request(r"C:\Users\me\Nectarlink\Pixel 9\..\a.jpg", 128).is_none());
        assert!(encode_request("C:\\a\0.jpg", 128).is_none());

        // Truncated, trailing, bad magic, out-of-range cx rejected at parse time.
        assert!(parse_request(&encoded[..encoded.len() - 1]).is_none());
        let mut trailing = encoded.clone();
        trailing.push(0);
        assert!(parse_request(&trailing).is_none());
        let mut bad_magic = encoded.clone();
        bad_magic[0] = b'X';
        assert!(parse_request(&bad_magic).is_none());
        let mut bad_cx = encoded.clone();
        bad_cx[4..8].copy_from_slice(&500u32.to_le_bytes());
        assert!(parse_request(&bad_cx).is_none());
    }

    #[test]
    fn response_round_trip_and_bounds() {
        let pixels = vec![0xAAu8; 4 * 3 * 4];
        let ok = encode_response(Status::Ok, 4, 3, &pixels).unwrap();
        let parsed = parse_response(&ok).unwrap();
        assert_eq!(parsed, ThumbResponse { status: Status::Ok, width: 4, height: 3, bgra: pixels });

        // Error responses carry no pixels even if a slice is passed.
        for status in [Status::NotFound, Status::Unavailable, Status::Timeout, Status::Failed] {
            let err = encode_response(status, 10, 10, &[1, 2, 3, 4]).unwrap();
            assert_eq!(err.len(), RESP_HEADER_LEN);
            assert_eq!(
                parse_response(&err).unwrap(),
                ThumbResponse { status, width: 0, height: 0, bgra: Vec::new() }
            );
        }

        // Reject invalid dimensions, mismatched length, oversized payload, unknown status.
        assert!(encode_response(Status::Ok, 0, 10, &[]).is_none());
        assert!(encode_response(Status::Ok, MAX_DIM + 1, 1, &vec![0; (MAX_DIM as usize + 1) * 4]).is_none());
        assert!(encode_response(Status::Ok, 2, 2, &[0; 12]).is_none());

        let mut bad_status = ok.clone();
        bad_status[4] = 99;
        assert!(parse_response(&bad_status).is_none());

        let mut err_with_dims = encode_response(Status::NotFound, 0, 0, &[]).unwrap();
        err_with_dims[5..9].copy_from_slice(&1u32.to_le_bytes());
        assert!(parse_response(&err_with_dims).is_none());

        // Header-only validation rejects overflow/oversize before allocation.
        let mut huge = [0u8; RESP_HEADER_LEN];
        huge[..4].copy_from_slice(RESP_MAGIC);
        huge[4] = Status::Ok as u8;
        huge[5..9].copy_from_slice(&1024u32.to_le_bytes());
        huge[9..13].copy_from_slice(&1024u32.to_le_bytes());
        huge[13..17].copy_from_slice(&(1024u32 * 1024 * 4).to_le_bytes());
        assert!(parse_response_header(&huge).is_none());
    }

    #[test]
    fn registry_and_pipe_names_are_well_formed() {
        assert_eq!(pipe_name(1), r"\\.\pipe\NectarLink.Thumbs.1");
        assert_ne!(pipe_name(1), pipe_name(2));
        assert_eq!(
            sync_root_registry_key("Nectarlink!abc123").as_deref(),
            Some(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager\Nectarlink!abc123")
        );
        assert_eq!(sync_root_registry_key("Nectarlink!"), None);
        assert_eq!(sync_root_registry_key("Other!abc"), None);
        assert_eq!(sync_root_registry_key(r"Nectarlink!a\b"), None);
        assert!(sid_ok("S-1-5-21-100-200-300-1001"));
        assert!(!sid_ok(""));
        assert!(!sid_ok("not-a-sid"));
        assert!(!sid_ok("S-1-5;evil"));
    }
}
