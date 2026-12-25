// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Lossless JPEG EXIF orientation rotation for saving or copying photos rotated
//! in the PC viewer, plus BGRA pixel orientation transforms for clipboard bitmaps.
//!
//! Only touches the EXIF Orientation tag (0x0112) in JPEG files — never re-encodes
//! pixel data and never modifies files on the phone. Non-JPEG or malformed files
//! are left completely untouched.

use std::io::Write;
use std::path::Path;

const EXIF_HEADER: &[u8; 6] = b"Exif\0\0";
const TAG_ORIENTATION: u16 = 0x0112;
const TYPE_SHORT: u16 = 3;
const MAX_PATCH_BYTES: u64 = 256 * 1024 * 1024;

/// Normalizes any signed quarter-turn count into `0..=3` clockwise 90° steps.
pub fn normalize_quarter_turns(turns: i32) -> u8 {
    turns.rem_euclid(4) as u8
}

/// Composes an EXIF orientation (`1..=8`, unknown treated as `1`) with
/// `quarter_turns` clockwise 90° rotations.
pub fn rotate_orientation_cw(orientation: u16, quarter_turns: u8) -> u16 {
    let mut current = if (1..=8).contains(&orientation) { orientation } else { 1 };
    for _ in 0..(quarter_turns % 4) {
        current = match current {
            1 => 6,
            6 => 3,
            3 => 8,
            8 => 1,
            2 => 7,
            7 => 4,
            4 => 5,
            5 => 2,
            _ => 6,
        };
    }
    current
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Endian {
    Little,
    Big,
}

impl Endian {
    fn read_u16(self, buf: &[u8], offset: usize) -> Option<u16> {
        let b: [u8; 2] = buf.get(offset..offset + 2)?.try_into().ok()?;
        Some(match self {
            Endian::Little => u16::from_le_bytes(b),
            Endian::Big => u16::from_be_bytes(b),
        })
    }

    fn read_u32(self, buf: &[u8], offset: usize) -> Option<u32> {
        let b: [u8; 4] = buf.get(offset..offset + 4)?.try_into().ok()?;
        Some(match self {
            Endian::Little => u32::from_le_bytes(b),
            Endian::Big => u32::from_be_bytes(b),
        })
    }

    fn write_u16(self, value: u16) -> [u8; 2] {
        match self {
            Endian::Little => value.to_le_bytes(),
            Endian::Big => value.to_be_bytes(),
        }
    }

    fn write_u32(self, value: u32) -> [u8; 4] {
        match self {
            Endian::Little => value.to_le_bytes(),
            Endian::Big => value.to_be_bytes(),
        }
    }
}

#[derive(Debug)]
struct ExifSegment {
    /// Offset of the 2-byte big-endian segment length field in the JPEG.
    len_pos: usize,
    /// Start of the TIFF header inside the APP1 payload (right after `Exif\0\0`).
    tiff_start: usize,
    /// Exclusive end of the APP1 segment in the JPEG.
    seg_end: usize,
}

#[derive(Debug)]
enum ScanOutcome {
    /// Found an APP1 segment starting with `Exif\0\0`.
    Exif(ExifSegment),
    /// Valid JPEG header up to SOS/EOI with no EXIF APP1; insert a new APP1 at `insert_at`.
    NoExif { insert_at: usize },
    /// Not a JPEG, or truncated/invalid marker stream.
    NotJpeg,
}

fn scan_jpeg_for_exif(bytes: &[u8]) -> ScanOutcome {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return ScanOutcome::NotJpeg;
    }
    let mut pos = 2usize;
    let mut insert_at = 2usize;
    let mut first_marker = true;

    while pos < bytes.len() {
        // Markers start with one or more 0xFF bytes.
        if bytes[pos] != 0xFF {
            return ScanOutcome::NotJpeg;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            return ScanOutcome::NotJpeg;
        }
        let marker = bytes[pos];
        pos += 1;

        match marker {
            // SOS or EOI: no APP1 metadata follows.
            0xDA | 0xD9 => return ScanOutcome::NoExif { insert_at },
            // Standalone markers with no payload length.
            0x01 | 0xD0..=0xD8 => {
                first_marker = false;
                continue;
            }
            0x00 => return ScanOutcome::NotJpeg,
            _ => {}
        }

        if pos + 2 > bytes.len() {
            return ScanOutcome::NotJpeg;
        }
        let len_pos = pos;
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            return ScanOutcome::NotJpeg;
        }
        let payload_start = pos + 2;
        let seg_end = pos + seg_len;

        // Per JFIF, keep APP0 immediately after SOI when inserting a new APP1.
        if first_marker && marker == 0xE0 {
            insert_at = seg_end;
        }
        first_marker = false;

        if marker == 0xE1
            && bytes.get(payload_start..seg_end).is_some_and(|payload| payload.starts_with(EXIF_HEADER))
        {
            return ScanOutcome::Exif(ExifSegment { len_pos, tiff_start: payload_start + 6, seg_end });
        }

        pos = seg_end;
    }

    ScanOutcome::NotJpeg
}

struct ParsedIfd0 {
    endian: Endian,
    ifd0_start: usize,
    entry_count: usize,
    /// Offset of the 2-byte SHORT value inside the TIFF slice if tag 0x0112 exists cleanly.
    orientation_value_pos: Option<usize>,
    /// True if tag 0x0112 exists with an unexpected type/count (do not touch).
    orientation_unusual: bool,
    next_ifd_offset: u32,
}

fn parse_ifd0(tiff: &[u8]) -> Option<ParsedIfd0> {
    let endian = match tiff.get(0..2)? {
        b"II" => Endian::Little,
        b"MM" => Endian::Big,
        _ => return None,
    };
    if endian.read_u16(tiff, 2)? != 42 {
        return None;
    }
    let ifd0_start = usize::try_from(endian.read_u32(tiff, 4)?).ok()?;
    let entry_count = usize::from(endian.read_u16(tiff, ifd0_start)?);
    let entries_start = ifd0_start.checked_add(2)?;
    let entries_bytes = entry_count.checked_mul(12)?;
    let next_ifd_pos = entries_start.checked_add(entries_bytes)?;
    let next_ifd_offset = endian.read_u32(tiff, next_ifd_pos)?;

    let mut orientation_value_pos = None;
    let mut orientation_unusual = false;

    for i in 0..entry_count {
        let entry = entries_start + i * 12;
        let tag = endian.read_u16(tiff, entry)?;
        if tag == TAG_ORIENTATION {
            let field_type = endian.read_u16(tiff, entry + 2)?;
            let count = endian.read_u32(tiff, entry + 4)?;
            if field_type == TYPE_SHORT && count == 1 {
                orientation_value_pos = Some(entry + 8);
            } else {
                orientation_unusual = true;
            }
            break;
        }
    }

    Some(ParsedIfd0 {
        endian,
        ifd0_start,
        entry_count,
        orientation_value_pos,
        orientation_unusual,
        next_ifd_offset,
    })
}

/// Reads the EXIF orientation (`1..=8`) from a JPEG byte slice, if present.
pub fn read_jpeg_orientation(bytes: &[u8]) -> Option<u16> {
    let ScanOutcome::Exif(seg) = scan_jpeg_for_exif(bytes) else {
        return None;
    };
    let tiff = bytes.get(seg.tiff_start..seg.seg_end)?;
    let ifd0 = parse_ifd0(tiff)?;
    let value_pos = ifd0.orientation_value_pos?;
    let value = ifd0.endian.read_u16(tiff, value_pos)?;
    (1..=8).contains(&value).then_some(value)
}

/// Builds a minimal big-endian APP1 EXIF segment containing only the Orientation tag.
fn build_minimal_exif_app1(orientation: u16) -> [u8; 36] {
    let mut seg = [0u8; 36];
    seg[0] = 0xFF;
    seg[1] = 0xE1;
    // Length excluding marker bytes = 34 (0x0022).
    seg[2..4].copy_from_slice(&34u16.to_be_bytes());
    seg[4..10].copy_from_slice(EXIF_HEADER);
    // TIFF header: big-endian ("MM"), magic 42, IFD0 at offset 8.
    seg[10..12].copy_from_slice(b"MM");
    seg[12..14].copy_from_slice(&42u16.to_be_bytes());
    seg[14..18].copy_from_slice(&8u32.to_be_bytes());
    // IFD0: 1 entry.
    seg[18..20].copy_from_slice(&1u16.to_be_bytes());
    seg[20..22].copy_from_slice(&TAG_ORIENTATION.to_be_bytes());
    seg[22..24].copy_from_slice(&TYPE_SHORT.to_be_bytes());
    seg[24..28].copy_from_slice(&1u32.to_be_bytes());
    seg[28..30].copy_from_slice(&orientation.to_be_bytes());
    // Remaining 6 bytes (2 padding + 4 next_ifd_offset) are already 0.
    seg
}

/// Returns a copy of `bytes` with its JPEG EXIF Orientation tag rotated by
/// `quarter_turns` clockwise 90° steps, without re-encoding image pixels.
///
/// Returns `None` if `quarter_turns % 4 == 0`, if `bytes` is not a valid JPEG,
/// or if updating EXIF safely is not possible (so callers leave the file untouched).
pub fn rotate_jpeg_bytes(bytes: &[u8], quarter_turns: u8) -> Option<Vec<u8>> {
    if quarter_turns.is_multiple_of(4) {
        return None;
    }
    let turns = quarter_turns % 4;
    match scan_jpeg_for_exif(bytes) {
        ScanOutcome::NotJpeg => None,
        ScanOutcome::NoExif { insert_at } => {
            let orientation = rotate_orientation_cw(1, turns);
            let app1 = build_minimal_exif_app1(orientation);
            let mut out = Vec::with_capacity(bytes.len() + app1.len());
            out.extend_from_slice(&bytes[..insert_at]);
            out.extend_from_slice(&app1);
            out.extend_from_slice(&bytes[insert_at..]);
            Some(out)
        }
        ScanOutcome::Exif(seg) => {
            let tiff = bytes.get(seg.tiff_start..seg.seg_end)?;
            let ifd0 = parse_ifd0(tiff)?;
            if ifd0.orientation_unusual {
                return None;
            }
            if let Some(value_pos) = ifd0.orientation_value_pos {
                // In-place 2-byte patch: zero offset shifts, zero metadata touched.
                let current = ifd0.endian.read_u16(tiff, value_pos)?;
                let next = rotate_orientation_cw(current, turns);
                let mut out = bytes.to_vec();
                let abs = seg.tiff_start + value_pos;
                out[abs..abs + 2].copy_from_slice(&ifd0.endian.write_u16(next));
                return Some(out);
            }
            // Existing EXIF APP1 has no Orientation tag. Append a new sorted IFD0
            // at the end of the TIFF payload and repoint the header's IFD0 offset,
            // preserving every existing offset (ExifIFD, GPS, MakerNotes, IFD1).
            let new_count = u16::try_from(ifd0.entry_count.checked_add(1)?).ok()?;
            let pad = tiff.len() % 2;
            let new_ifd0_offset = u32::try_from(tiff.len().checked_add(pad)?).ok()?;
            let new_ifd0_len = 2 + usize::from(new_count) * 12 + 4;
            let new_tiff_len = tiff.len().checked_add(pad)?.checked_add(new_ifd0_len)?;
            // APP1 segment length includes the 2-byte length field + 6-byte "Exif\0\0" + TIFF.
            let new_seg_len =
                u16::try_from(2usize.checked_add(EXIF_HEADER.len())?.checked_add(new_tiff_len)?).ok()?;

            let mut orientation_entry = [0u8; 12];
            orientation_entry[0..2].copy_from_slice(&ifd0.endian.write_u16(TAG_ORIENTATION));
            orientation_entry[2..4].copy_from_slice(&ifd0.endian.write_u16(TYPE_SHORT));
            orientation_entry[4..8].copy_from_slice(&ifd0.endian.write_u32(1));
            orientation_entry[8..10].copy_from_slice(&ifd0.endian.write_u16(rotate_orientation_cw(1, turns)));

            let mut appended = Vec::with_capacity(pad + new_ifd0_len);
            if pad == 1 {
                appended.push(0);
            }
            appended.extend_from_slice(&ifd0.endian.write_u16(new_count));
            let entries_start = ifd0.ifd0_start + 2;
            let mut inserted = false;
            for i in 0..ifd0.entry_count {
                let entry_slice = &tiff[entries_start + i * 12..entries_start + (i + 1) * 12];
                let tag = ifd0.endian.read_u16(entry_slice, 0)?;
                if !inserted && tag > TAG_ORIENTATION {
                    appended.extend_from_slice(&orientation_entry);
                    inserted = true;
                }
                appended.extend_from_slice(entry_slice);
            }
            if !inserted {
                appended.extend_from_slice(&orientation_entry);
            }
            appended.extend_from_slice(&ifd0.endian.write_u32(ifd0.next_ifd_offset));

            let mut out = Vec::with_capacity(bytes.len() + appended.len());
            out.extend_from_slice(&bytes[..seg.seg_end]);
            out[seg.len_pos..seg.len_pos + 2].copy_from_slice(&new_seg_len.to_be_bytes());
            out[seg.tiff_start + 4..seg.tiff_start + 8]
                .copy_from_slice(&ifd0.endian.write_u32(new_ifd0_offset));
            out.extend_from_slice(&appended);
            out.extend_from_slice(&bytes[seg.seg_end..]);
            Some(out)
        }
    }
}

/// Applies lossless JPEG EXIF orientation rotation to `path` on disk via an
/// atomic temp-file swap. Returns `true` if the file was updated, `false` if
/// left untouched (non-JPEG, zero turns, unsupported layout, or I/O error).
pub fn apply_jpeg_rotation_to_file(path: &Path, quarter_turns: u8) -> bool {
    if quarter_turns.is_multiple_of(4) {
        return false;
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() > MAX_PATCH_BYTES {
        return false;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let Some(patched) = rotate_jpeg_bytes(&bytes, quarter_turns) else {
        return false;
    };
    let dir = path.parent().unwrap_or(Path::new("."));
    let Ok(mut tmp) = tempfile::NamedTempFile::new_in(dir) else {
        return false;
    };
    if tmp.write_all(&patched).is_err() || tmp.flush().is_err() {
        return false;
    }
    // The temporary file is its owner's alone and new: the photo stays as
    // readable as it was, and as old.
    #[cfg(unix)]
    let _ = tmp.as_file().set_permissions(meta.permissions());
    if let Ok(modified) = meta.modified() {
        let _ = tmp.as_file().set_modified(modified);
    }
    tmp.persist(path).is_ok()
}

/// Applies an EXIF orientation (`1..=8`) to a tightly-packed 4-byte-per-pixel
/// BGRA buffer, returning `(new_width, new_height, new_bgra)`.
pub fn transform_bgra(width: u32, height: u32, bgra: &[u8], orientation: u16) -> Option<(u32, u32, Vec<u8>)> {
    let w = usize::try_from(width).ok()?;
    let h = usize::try_from(height).ok()?;
    let expected = w.checked_mul(h)?.checked_mul(4)?;
    if expected == 0 || bgra.len() != expected {
        return None;
    }
    if orientation == 1 || !(1..=8).contains(&orientation) {
        return Some((width, height, bgra.to_vec()));
    }
    let (out_w, out_h) = if orientation >= 5 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; expected];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = match orientation {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (h - 1 - y, x),
                7 => (h - 1 - y, w - 1 - x),
                8 => (y, w - 1 - x),
                _ => (x, y),
            };
            let src = (y * w + x) * 4;
            let dst = (dy * out_w + dx) * 4;
            out[dst..dst + 4].copy_from_slice(&bgra[src..src + 4]);
        }
    }
    Some((out_w as u32, out_h as u32, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_jpeg_body() -> Vec<u8> {
        // SOI + SOS + dummy scan + EOI
        vec![0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0xAA, 0xBB, 0xFF, 0xD9]
    }

    fn jpeg_with_jfif_and_no_exif() -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        v.extend_from_slice(b"JFIF\0\x01\x01\x00\x00\x01\x00\x01\x00\x00");
        v.extend_from_slice(&minimal_jpeg_body()[2..]);
        v
    }

    fn jpeg_with_exif(endian: Endian, orientation: Option<u16>, include_extra_tags: bool) -> Vec<u8> {
        let mut tiff = Vec::new();
        tiff.extend_from_slice(match endian {
            Endian::Little => b"II",
            Endian::Big => b"MM",
        });
        tiff.extend_from_slice(&endian.write_u16(42));
        tiff.extend_from_slice(&endian.write_u32(8));

        let mut entries: Vec<(u16, u16, u32, [u8; 4])> = Vec::new();
        if include_extra_tags {
            // Tag 0x010F (Make) before Orientation, and Tag 0x0131 (Software) after.
            entries.push((0x010F, 2, 4, *b"Cam\0"));
        }
        if let Some(orient) = orientation {
            let mut val = [0u8; 4];
            val[0..2].copy_from_slice(&endian.write_u16(orient));
            entries.push((TAG_ORIENTATION, TYPE_SHORT, 1, val));
        }
        if include_extra_tags {
            entries.push((0x0131, 2, 4, *b"App\0"));
        }

        tiff.extend_from_slice(&endian.write_u16(entries.len() as u16));
        for (tag, ftype, count, val) in entries {
            tiff.extend_from_slice(&endian.write_u16(tag));
            tiff.extend_from_slice(&endian.write_u16(ftype));
            tiff.extend_from_slice(&endian.write_u32(count));
            tiff.extend_from_slice(&val);
        }
        // next_ifd_offset sentinel
        tiff.extend_from_slice(&endian.write_u32(if include_extra_tags { 0x1234 } else { 0 }));

        let seg_len = (2 + EXIF_HEADER.len() + tiff.len()) as u16;
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
        out.extend_from_slice(&seg_len.to_be_bytes());
        out.extend_from_slice(EXIF_HEADER);
        out.extend_from_slice(&tiff);
        out.extend_from_slice(&minimal_jpeg_body()[2..]);
        out
    }

    #[test]
    fn a_turned_file_keeps_who_may_read_it_and_its_date() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        std::fs::write(&path, jpeg_with_exif(Endian::Little, Some(1), false)).unwrap();
        let taken = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(taken).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        assert!(apply_jpeg_rotation_to_file(&path, 1));
        let meta = std::fs::metadata(&path).unwrap();
        assert_eq!(meta.modified().unwrap(), taken);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(meta.permissions().mode() & 0o777, 0o644);
        }
    }

    #[test]
    fn orientation_composition_cycles_and_matches_pixel_rotation() {
        // Non-mirrored cycle: 1 -> 6 -> 3 -> 8 -> 1
        assert_eq!(rotate_orientation_cw(1, 0), 1);
        assert_eq!(rotate_orientation_cw(1, 1), 6);
        assert_eq!(rotate_orientation_cw(1, 2), 3);
        assert_eq!(rotate_orientation_cw(1, 3), 8);
        assert_eq!(rotate_orientation_cw(1, 4), 1);

        // Mirrored cycle: 2 -> 7 -> 4 -> 5 -> 2
        assert_eq!(rotate_orientation_cw(2, 1), 7);
        assert_eq!(rotate_orientation_cw(7, 1), 4);
        assert_eq!(rotate_orientation_cw(4, 1), 5);
        assert_eq!(rotate_orientation_cw(5, 1), 2);

        // Verify every orientation 1..=8 composed with 90° CW equals
        // transforming pixels by `orig` then rotating the visual image 90° CW.
        let src = vec![
            1, 0, 0, 255, 2, 0, 0, 255, 3, 0, 0, 255, // row 0 (3x2)
            4, 0, 0, 255, 5, 0, 0, 255, 6, 0, 0, 255, // row 1
        ];
        for orig in 1..=8u16 {
            let (vw, vh, visual) = transform_bgra(3, 2, &src, orig).unwrap();
            let step_visual = transform_bgra(vw, vh, &visual, 6).unwrap();
            let composed = transform_bgra(3, 2, &src, rotate_orientation_cw(orig, 1)).unwrap();
            assert_eq!(composed, step_visual, "mismatch for orientation {orig}");
        }
    }

    #[test]
    fn normalizes_negative_and_large_turns() {
        assert_eq!(normalize_quarter_turns(0), 0);
        assert_eq!(normalize_quarter_turns(1), 1);
        assert_eq!(normalize_quarter_turns(-1), 3);
        assert_eq!(normalize_quarter_turns(-2), 2);
        assert_eq!(normalize_quarter_turns(5), 1);
        assert_eq!(normalize_quarter_turns(-4), 0);
    }

    #[test]
    fn patches_existing_orientation_in_place_for_both_endians() {
        for endian in [Endian::Little, Endian::Big] {
            let orig = jpeg_with_exif(endian, Some(6), true);
            let rotated = rotate_jpeg_bytes(&orig, 1).unwrap();
            assert_eq!(rotated.len(), orig.len(), "in-place patch keeps exact length");
            assert_eq!(read_jpeg_orientation(&rotated), Some(3));
            // Rotating 3 more times returns to the exact original bytes!
            let back = rotate_jpeg_bytes(&rotated, 3).unwrap();
            assert_eq!(back, orig);
        }
    }

    #[test]
    fn appends_sorted_ifd0_when_exif_has_no_orientation_tag() {
        for endian in [Endian::Little, Endian::Big] {
            let orig = jpeg_with_exif(endian, None, true);
            assert_eq!(read_jpeg_orientation(&orig), None);
            let rotated = rotate_jpeg_bytes(&orig, 3).unwrap();
            assert_eq!(read_jpeg_orientation(&rotated), Some(8));

            // Verify all 3 tags are present in ascending order and next_ifd_offset is preserved.
            let ScanOutcome::Exif(seg) = scan_jpeg_for_exif(&rotated) else {
                panic!("expected EXIF segment");
            };
            let tiff = &rotated[seg.tiff_start..seg.seg_end];
            let ifd0 = parse_ifd0(tiff).unwrap();
            assert_eq!(ifd0.entry_count, 3);
            assert_eq!(ifd0.next_ifd_offset, 0x1234);
            let tags: Vec<u16> =
                (0..3).map(|i| ifd0.endian.read_u16(tiff, ifd0.ifd0_start + 2 + i * 12).unwrap()).collect();
            assert_eq!(tags, vec![0x010F, TAG_ORIENTATION, 0x0131]);

            // Rotating again now patches in place without growing the file further.
            let rotated_again = rotate_jpeg_bytes(&rotated, 1).unwrap();
            assert_eq!(rotated_again.len(), rotated.len());
            assert_eq!(read_jpeg_orientation(&rotated_again), Some(1));
        }
    }

    #[test]
    fn inserts_exif_when_jpeg_has_none_keeping_jfif_first() {
        let bare = minimal_jpeg_body();
        let rotated = rotate_jpeg_bytes(&bare, 1).unwrap();
        assert_eq!(read_jpeg_orientation(&rotated), Some(6));
        assert_eq!(&rotated[0..4], &[0xFF, 0xD8, 0xFF, 0xE1]);
        assert!(rotated.ends_with(&bare[2..]));

        let jfif = jpeg_with_jfif_and_no_exif();
        let rotated_jfif = rotate_jpeg_bytes(&jfif, 2).unwrap();
        assert_eq!(read_jpeg_orientation(&rotated_jfif), Some(3));
        // JFIF APP0 stays immediately after SOI; APP1 follows it.
        assert_eq!(&rotated_jfif[0..4], &[0xFF, 0xD8, 0xFF, 0xE0]);
        assert_eq!(&rotated_jfif[20..22], &[0xFF, 0xE1]);
    }

    #[test]
    fn leaves_non_jpeg_and_zero_turns_untouched() {
        let png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR";
        assert_eq!(rotate_jpeg_bytes(png, 1), None);
        assert_eq!(rotate_jpeg_bytes(&minimal_jpeg_body(), 0), None);
        assert_eq!(rotate_jpeg_bytes(&minimal_jpeg_body(), 4), None);
        assert_eq!(rotate_jpeg_bytes(&[0xFF, 0xD8, 0xFF], 1), None);
    }

    #[test]
    fn file_helper_updates_jpeg_atomically_and_skips_png() {
        let dir = tempfile::tempdir().unwrap();
        let jpg = dir.path().join("photo.jpg");
        std::fs::write(&jpg, jpeg_with_exif(Endian::Little, Some(1), false)).unwrap();
        assert!(apply_jpeg_rotation_to_file(&jpg, 1));
        assert_eq!(read_jpeg_orientation(&std::fs::read(&jpg).unwrap()), Some(6));

        let png = dir.path().join("shot.png");
        let png_bytes = b"\x89PNG\r\n\x1a\nhello";
        std::fs::write(&png, png_bytes).unwrap();
        assert!(!apply_jpeg_rotation_to_file(&png, 1));
        assert_eq!(std::fs::read(&png).unwrap(), png_bytes);
    }

    #[test]
    fn skips_xmp_app1_before_exif_and_ignores_short_or_unusual_segments() {
        // Non-EXIF APP1 (XMP) before the real EXIF APP1 is skipped cleanly.
        let exif_jpg = jpeg_with_exif(Endian::Little, Some(1), false);
        let xmp = b"http://ns.adobe.com/xap/1.0/\0<x/>";
        let xmp_len = (2 + xmp.len()) as u16;
        let mut with_xmp = vec![0xFF, 0xD8, 0xFF, 0xE1];
        with_xmp.extend_from_slice(&xmp_len.to_be_bytes());
        with_xmp.extend_from_slice(xmp);
        with_xmp.extend_from_slice(&exif_jpg[2..]);
        let rotated = rotate_jpeg_bytes(&with_xmp, 1).unwrap();
        assert_eq!(read_jpeg_orientation(&rotated), Some(6));
        assert_eq!(rotated.len(), with_xmp.len());

        // A short APP1 (< 6 payload bytes) followed by "Exif\0\0" in a later segment
        // must not read past seg_end to match the EXIF header.
        let mut short_app1 = vec![0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x04, b'E', b'x'];
        short_app1.extend_from_slice(&[0xFF, 0xFE, 0x00, 0x06, b'i', b'f', 0, 0]);
        short_app1.extend_from_slice(&minimal_jpeg_body()[2..]);
        assert_eq!(read_jpeg_orientation(&short_app1), None);
        let inserted = rotate_jpeg_bytes(&short_app1, 1).unwrap();
        assert_eq!(read_jpeg_orientation(&inserted), Some(6));

        // Unusual Orientation tag type (LONG instead of SHORT) is left untouched.
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II");
        tiff.extend_from_slice(&42u16.to_le_bytes());
        tiff.extend_from_slice(&8u32.to_le_bytes());
        tiff.extend_from_slice(&1u16.to_le_bytes());
        tiff.extend_from_slice(&TAG_ORIENTATION.to_le_bytes());
        tiff.extend_from_slice(&4u16.to_le_bytes()); // LONG
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());
        let seg_len = (2 + EXIF_HEADER.len() + tiff.len()) as u16;
        let mut unusual = vec![0xFF, 0xD8, 0xFF, 0xE1];
        unusual.extend_from_slice(&seg_len.to_be_bytes());
        unusual.extend_from_slice(EXIF_HEADER);
        unusual.extend_from_slice(&tiff);
        unusual.extend_from_slice(&minimal_jpeg_body()[2..]);
        assert_eq!(rotate_jpeg_bytes(&unusual, 1), None);
    }
}
