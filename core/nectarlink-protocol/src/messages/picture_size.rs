// SPDX-License-Identifier: MPL-2.0
//! How large a picture says it is, from its header alone. Whoever shows one
//! makes room for that many pixels, however few bytes it came as.

use std::io::{BufReader, Read, Seek};

/// Parts looked at before the size, at most: a picture has a few dozen.
const MAX_PARTS: usize = 16_384;
/// Bytes skipped between two parts of a JPEG, in all.
const MAX_STRAY: usize = 65_536;

/// Width and height of a PNG, JPEG, GIF, WebP or BMP, as the libraries that
/// draw it read them. `None` for anything else, and when they can't be read.
pub fn picture_size(from: impl Read + Seek) -> Option<(u32, u32)> {
    let mut from = BufReader::with_capacity(4096, from);
    let start: [u8; 2] = take(&mut from)?;
    let size = match &start {
        b"\xff\xd8" => jpeg(&mut from),
        b"\x89P" => png(&mut from),
        b"GI" => gif(&mut from),
        b"RI" => webp(&mut from),
        b"BM" => bmp(&mut from),
        _ => None,
    };
    size.filter(|&(width, height)| width > 0 && height > 0)
}

fn take<const N: usize>(from: &mut impl Read) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    from.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn byte(from: &mut impl Read) -> Option<u8> {
    take::<1>(from).map(|[b]| b)
}

/// Two little-endian bytes of `bytes`.
fn le16(bytes: &[u8], at: usize) -> u32 {
    u32::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

/// Three little-endian bytes of `bytes`.
fn le24(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], 0])
}

/// The next marker, past any bytes that belong to none, as libjpeg finds it.
fn jpeg_marker(from: &mut impl Read, stray: &mut usize) -> Option<u8> {
    loop {
        while byte(from)? != 0xFF {
            *stray += 1;
            if *stray > MAX_STRAY {
                return None;
            }
        }
        let mut marker = 0xFF;
        while marker == 0xFF {
            marker = byte(from)?;
            *stray += 1;
            if *stray > MAX_STRAY {
                return None;
            }
        }
        if marker != 0 {
            return Some(marker);
        }
    }
}

fn jpeg<R: Read + Seek>(from: &mut BufReader<R>) -> Option<(u32, u32)> {
    let mut stray = 0;
    for _ in 0..MAX_PARTS {
        match jpeg_marker(from, &mut stray)? {
            // These carry no length.
            0x01 | 0xD0..=0xD7 => {}
            // A second start, the end, or the pixels before any size.
            0xD8..=0xDA => return None,
            // Start of frame; C4, C8 and CC are other things.
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                let [_, _, _, h0, h1, w0, w1]: [u8; 7] = take(from)?;
                return Some((
                    u32::from(u16::from_be_bytes([w0, w1])),
                    u32::from(u16::from_be_bytes([h0, h1])),
                ));
            }
            _ => {
                let len = u16::from_be_bytes(take(from)?).checked_sub(2)?;
                from.seek_relative(i64::from(len)).ok()?;
            }
        }
    }
    None
}

fn png(from: &mut impl Read) -> Option<(u32, u32)> {
    let head: [u8; 22] = take(from)?;
    if !head.starts_with(b"NG\r\n\x1a\n") || &head[10..14] != b"IHDR" {
        return None;
    }
    let side = |at: usize| u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    Some((side(14), side(18)))
}

/// The size of a GIF's first picture. Qt doesn't believe a screen far larger
/// than the picture on it, and neither does this.
fn gif<R: Read + Seek>(from: &mut BufReader<R>) -> Option<(u32, u32)> {
    let head: [u8; 11] = take(from)?;
    if !matches!(&head[..4], b"F87a" | b"F89a") {
        return None;
    }
    let (mut width, mut height) = (le16(&head, 4), le16(&head, 6));
    if head[8] & 0x80 != 0 {
        from.seek_relative(3 * (2_i64 << (head[8] & 7))).ok()?;
    }
    let mut parts = 0;
    loop {
        match byte(from)? {
            b',' => {
                let at: [u8; 8] = take(from)?;
                let (left, top, w, h) = (le16(&at, 0), le16(&at, 2), le16(&at, 4), le16(&at, 6));
                if width == 0 || width / 10 > w.max(200) {
                    width = left + w;
                }
                if height == 0 || height / 10 > h.max(200) {
                    height = top + h;
                }
                return Some((width, height));
            }
            b'!' => {
                // The first part of these two is there even when it's empty.
                if matches!(byte(from)?, 0xF9 | 0xFF) {
                    let len = byte(from)?;
                    from.seek_relative(i64::from(len)).ok()?;
                }
                loop {
                    parts += 1;
                    let len = byte(from)?;
                    if len == 0 {
                        break;
                    }
                    if parts > MAX_PARTS {
                        return None;
                    }
                    from.seek_relative(i64::from(len)).ok()?;
                }
                if parts > MAX_PARTS {
                    return None;
                }
            }
            _ => return None,
        }
    }
}

fn webp(from: &mut impl Read) -> Option<(u32, u32)> {
    let head: [u8; 18] = take(from)?;
    if !head.starts_with(b"FF") || &head[6..10] != b"WEBP" {
        return None;
    }
    match &head[10..14] {
        b"VP8X" => {
            let body: [u8; 10] = take(from)?;
            Some((le24(&body, 4) + 1, le24(&body, 7) + 1))
        }
        b"VP8 " => {
            let body: [u8; 10] = take(from)?;
            (body[3..6] == [0x9D, 0x01, 0x2A]).then(|| (le16(&body, 6) & 0x3FFF, le16(&body, 8) & 0x3FFF))
        }
        b"VP8L" => {
            let [mark, a, b, c, d]: [u8; 5] = take(from)?;
            let bits = u32::from_le_bytes([a, b, c, d]);
            (mark == 0x2F).then_some(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1))
        }
        _ => None,
    }
}

fn bmp(from: &mut impl Read) -> Option<(u32, u32)> {
    let head: [u8; 16] = take(from)?;
    if matches!(u32::from_le_bytes([head[12], head[13], head[14], head[15]]), 40 | 64 | 108 | 124) {
        // A negative height only says which row comes first.
        let width = u32::try_from(i32::from_le_bytes(take(from)?)).ok()?;
        return Some((width, i32::from_le_bytes(take(from)?).unsigned_abs()));
    }
    let width = u32::try_from(i16::from_le_bytes(take(from)?)).ok()?;
    Some((width, u32::from(i16::from_le_bytes(take(from)?).unsigned_abs())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn size(bytes: &[u8]) -> Option<(u32, u32)> {
        picture_size(Cursor::new(bytes))
    }

    /// A start-of-frame part.
    fn frame(width: u16, height: u16) -> Vec<u8> {
        let mut part = vec![0xFF, 0xC2, 0, 17, 8];
        part.extend(height.to_be_bytes());
        part.extend(width.to_be_bytes());
        part.extend([3; 10]);
        part
    }

    #[test]
    fn a_jpegs_size_is_found_behind_whatever_comes_first() {
        let start = b"\xff\xd8".to_vec();
        assert_eq!(size(&[start.clone(), frame(10, 16_000)].concat()), Some((10, 16_000)));
        // Two full parts, a table, fill bytes and strays before it.
        let mut exif = vec![0xFF, 0xE1, 0xFF, 0xFF];
        exif.resize(2 + 0xFFFF, 0xFF);
        let table = [0xFF, 0xC4, 0, 4, 1, 2];
        let long =
            [&start[..], &exif, &exif, &table, b"\0stray\xff\0\xff\xff", &frame(640, 480)[1..]].concat();
        assert_eq!(size(&long), Some((640, 480)));

        for bad in [
            start.clone(),
            [&start[..], b"\xff\xda\0\x08", &frame(1, 1)].concat(),
            [&start[..], b"\xff\xe0\0\x01", &frame(1, 1)].concat(),
            [&start[..], &[0; MAX_STRAY + 1], &frame(1, 1)].concat(),
            [&start[..], &frame(0, 9)].concat(),
            [&start[..], &frame(9, 9)[..6]].concat(),
        ] {
            assert_eq!(size(&bad), None);
        }
    }

    #[test]
    fn a_pngs_size() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\x08\0\x08\x02\0\0\0";
        assert_eq!(size(png), Some((1, 2048)));
        assert_eq!(size(&png[..20]), None);
        assert_eq!(size(b"\x89PNG\r\n\x1a\n\0\0\0\rIDAT\0\0\0\x01\0\0\x08\0"), None);
    }

    /// A GIF with a table of two colours, `extra`, and a first picture.
    fn gif_of(screen: (u16, u16), extra: &[u8], picture: (u16, u16)) -> Vec<u8> {
        let mut gif = b"GIF89a".to_vec();
        gif.extend(screen.0.to_le_bytes());
        gif.extend(screen.1.to_le_bytes());
        gif.extend([0x80, 0, 0, 1, 1, 1, 2, 2, 2]);
        gif.extend(extra);
        gif.extend(b",\0\0\0\0");
        gif.extend(picture.0.to_le_bytes());
        gif.extend(picture.1.to_le_bytes());
        gif
    }

    #[test]
    fn a_gifs_size_is_the_one_qt_draws() {
        let timing = b"!\xf9\x04\0\0\0\0\0";
        let looped = b"!\xff\x0bNETSCAPE2.0\x03\x01\0\0\0";
        assert_eq!(size(&gif_of((320, 200), timing, (300, 100))), Some((320, 200)));
        assert_eq!(size(&gif_of((320, 200), &[&looped[..], timing].concat(), (1, 1))), Some((320, 200)));
        assert_eq!(size(&gif_of((0, 0), b"", (1, 65_000))), Some((1, 65_000)));
        // A screen that would hide how narrow the picture is.
        assert_eq!(size(&gif_of((2020, 60_000), timing, (1, 60_000))), Some((1, 60_000)));
        // An empty first part doesn't end these.
        assert_eq!(size(&gif_of((9, 9), b"!\xf9\0\x01,\0", (9, 9))), Some((9, 9)));
        let endless = [&b"!\xfe"[..], &b"\x01x".repeat(MAX_PARTS + 1), b"\0"].concat();
        assert_eq!(size(&gif_of((9, 9), &endless, (9, 9))), None);
        assert_eq!(size(b"GIF89a"), None);
    }

    #[test]
    fn a_webps_size_in_each_of_its_kinds() {
        let webp = |kind: &[u8], body: &[u8]| [b"RIFF\x40\0\0\0WEBP", kind, b"\x0a\0\0\0", body].concat();
        assert_eq!(size(&webp(b"VP8X", b"\0\0\0\0\x09\0\0\x7f\x3e\0")), Some((10, 16_000)));
        assert_eq!(size(&webp(b"VP8 ", b"\0\0\0\x9d\x01\x2a\x0a\0\x80\x3e")), Some((10, 16_000)));
        let bits: u32 = 9 | (15_999 << 14);
        let lossless = [&[0x2F][..], &bits.to_le_bytes()].concat();
        assert_eq!(size(&webp(b"VP8L", &lossless)), Some((10, 16_000)));
        assert_eq!(size(&webp(b"ALPH", &[0; 10])), None);
        assert_eq!(size(b"RIFF\x40\0\0\0WAVEfmt \x10\0\0\0\0\0\0\0\0\0\0\0\0\0"), None);
    }

    #[test]
    fn a_bmps_size_whichever_row_comes_first() {
        let bmp = |kind: u32, sides: &[u8]| [&b"BM"[..], &[0; 12], &kind.to_le_bytes(), sides].concat();
        let sides = |w: i32, h: i32| [w.to_le_bytes(), h.to_le_bytes()].concat();
        assert_eq!(size(&bmp(40, &sides(7, 900))), Some((7, 900)));
        assert_eq!(size(&bmp(124, &sides(7, -900))), Some((7, 900)));
        assert_eq!(size(&bmp(40, &sides(-7, 900))), None);
        assert_eq!(size(&bmp(12, b"\x07\0\x84\x03")), Some((7, 900)));
    }

    #[test]
    fn anything_else_has_no_size() {
        for other in
            [&b""[..], b"\xff", b"<svg width=\"1\" height=\"9000\"/>", b"\0\0\0\x18ftypheic", b"BM\x36"]
        {
            assert_eq!(size(other), None, "{other:?}");
        }
    }
}
