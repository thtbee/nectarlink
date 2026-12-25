// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Image decoding, scaling, square cropping, and PNG/JPEG encoding on Linux.

use std::io::{Error, ErrorKind, Result};

use crate::qt_image::{self, Format, MAX_PIXELS};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

const BITMAPFILEHEADER_SIZE: usize = 14;
const BI_BITFIELDS: u32 = 3;

fn fits(width: u32, height: u32) -> bool {
    u64::from(width) * u64::from(height) <= MAX_PIXELS
}

pub fn encode_png(bitmap: &Bitmap) -> Result<Vec<u8>> {
    encode(bitmap, Format::Png)
}

/// Encodes `bitmap` as a JPEG (`quality` 1..=100), without its transparency.
pub fn encode_jpeg(bitmap: &Bitmap, quality: u8) -> Result<Vec<u8>> {
    encode(bitmap, Format::Jpeg(quality))
}

fn encode(bitmap: &Bitmap, format: Format) -> Result<Vec<u8>> {
    qt_image::encode(bitmap.width, bitmap.height, &bitmap.bgra, format)
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "can't encode this bitmap"))
}

fn decode_bmp(bytes: &[u8]) -> Option<Bitmap> {
    if bytes.len() < 54 || &bytes[0..2] != b"BM" {
        return None;
    }
    let pixel_offset = u32::from_le_bytes(bytes[10..14].try_into().ok()?) as usize;
    let header_size = u32::from_le_bytes(bytes[14..18].try_into().ok()?) as usize;
    if header_size < 40 || bytes.len() < 14 + header_size {
        return None;
    }
    let width = i32::from_le_bytes(bytes[18..22].try_into().ok()?);
    let height_raw = i32::from_le_bytes(bytes[22..26].try_into().ok()?);
    let bpp = u16::from_le_bytes(bytes[28..30].try_into().ok()?);
    if width <= 0
        || height_raw == 0
        || (bpp != 24 && bpp != 32)
        || !fits(width as u32, height_raw.unsigned_abs())
    {
        return None;
    }
    let top_down = height_raw < 0;
    let width_u = width as u32;
    let height_u = height_raw.unsigned_abs();
    let bytes_per_px = (bpp / 8) as usize;
    let row_stride = (width_u as usize * bytes_per_px).div_ceil(4) * 4;
    if pixel_offset + row_stride * height_u as usize > bytes.len() {
        return None;
    }
    let mut bgra = vec![0u8; width_u as usize * height_u as usize * 4];
    for y in 0..height_u as usize {
        let src_row = if top_down { y } else { height_u as usize - 1 - y };
        let src = &bytes[pixel_offset + src_row * row_stride..];
        let dst = &mut bgra[y * width_u as usize * 4..(y + 1) * width_u as usize * 4];
        for x in 0..width_u as usize {
            let s = &src[x * bytes_per_px..];
            let d = &mut dst[x * 4..x * 4 + 4];
            d[0] = s[0];
            d[1] = s[1];
            d[2] = s[2];
            d[3] = if bytes_per_px == 4 { s[3] } else { 255 };
        }
    }
    Some(Bitmap { width: width_u, height: height_u, bgra })
}

fn decode_with_qt(bytes: &[u8]) -> Option<Bitmap> {
    let (width, height, bgra) = qt_image::decode(bytes)?;
    Some(Bitmap { width, height, bgra })
}

fn decode_with_ffmpeg(bytes: &[u8]) -> Option<Bitmap> {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let mut child = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            "pipe:0",
            "-frames:v",
            "1",
            "-f",
            "image2pipe",
            "-c:v",
            "bmp",
            "-pix_fmt",
            "bgra",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let input = bytes.to_vec();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }
    const MAX_BMP: u64 = MAX_PIXELS * 4 + 4096;
    let stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut data = Vec::new();
        stdout.take(MAX_BMP + 1).read_to_end(&mut data).ok()?;
        (data.len() as u64 <= MAX_BMP).then_some(data)
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return decode_bmp(&reader.join().ok()??),
            Ok(Some(_)) => return None,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

pub fn decode(bytes: &[u8]) -> Result<Bitmap> {
    if bytes.is_empty() {
        return Err(Error::new(ErrorKind::InvalidInput, "empty image"));
    }
    if let Some(bmp) = decode_bmp(bytes) {
        return Ok(bmp);
    }
    if let Some(dib_bmp) = bmp_from_dib(bytes).and_then(|b| decode_bmp(&b)) {
        return Ok(dib_bmp);
    }
    // PNG, JPEG, WebP and GIF: Qt's
    // decoders and the image format plugins every package ships. ffmpeg is
    // optional, so it's only the last resort.
    if let Some(bmp) = decode_with_qt(bytes) {
        return Ok(bmp);
    }
    if let Some(bmp) = decode_with_ffmpeg(bytes) {
        return Ok(bmp);
    }
    Err(Error::new(ErrorKind::InvalidData, "unsupported or corrupt image data"))
}

/// Scales down (never up) so neither side exceeds `max`, averaging covered pixels.
pub fn scale_to(bitmap: &Bitmap, max: u32) -> Bitmap {
    let longest = bitmap.width.max(bitmap.height);
    if longest <= max || max == 0 || bitmap.width == 0 || bitmap.height == 0 {
        return bitmap.clone();
    }
    let width = ((u64::from(bitmap.width) * u64::from(max)) / u64::from(longest)).max(1) as u32;
    let height = ((u64::from(bitmap.height) * u64::from(max)) / u64::from(longest)).max(1) as u32;
    let mut bgra = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let y0 = (u64::from(y) * u64::from(bitmap.height) / u64::from(height)) as u32;
        let y1 = ((u64::from(y + 1) * u64::from(bitmap.height) / u64::from(height)) as u32)
            .max(y0 + 1)
            .min(bitmap.height);
        for x in 0..width {
            let x0 = (u64::from(x) * u64::from(bitmap.width) / u64::from(width)) as u32;
            let x1 = ((u64::from(x + 1) * u64::from(bitmap.width) / u64::from(width)) as u32)
                .max(x0 + 1)
                .min(bitmap.width);
            // Each color counts by how solid it is: a clear pixel is usually
            // black underneath, which would darken the edges.
            let (mut sum, mut alpha) = ([0u64; 3], 0u64);
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = (sy as usize * bitmap.width as usize + sx as usize) * 4;
                    let a = u64::from(bitmap.bgra[i + 3]);
                    alpha += a;
                    for (total, &val) in sum.iter_mut().zip(&bitmap.bgra[i..i + 3]) {
                        *total += u64::from(val) * a;
                    }
                }
            }
            let n = u64::from((y1 - y0) * (x1 - x0)).max(1);
            bgra.extend(sum.map(|s| (s / alpha.max(1)) as u8));
            bgra.push((alpha / n) as u8);
        }
    }
    Bitmap { width, height, bgra }
}

pub fn bmp_from_dib(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 40 {
        return None;
    }
    let header_size = u32::from_le_bytes(dib[0..4].try_into().ok()?);
    if header_size < 40 || (header_size as usize) > dib.len() {
        return None;
    }
    let bit_count = u16::from_le_bytes(dib[14..16].try_into().ok()?);
    let compression = u32::from_le_bytes(dib[16..20].try_into().ok()?);
    let colors_used = u32::from_le_bytes(dib[32..36].try_into().ok()?);

    let palette_entries = if colors_used != 0 {
        colors_used
    } else if bit_count <= 8 {
        1u32 << bit_count
    } else {
        0
    };
    let masks_bytes: u32 = if compression == BI_BITFIELDS && header_size == 40 {
        if bit_count == 32 { 16 } else { 12 }
    } else {
        0
    };
    let pixel_offset = (BITMAPFILEHEADER_SIZE as u32)
        .checked_add(header_size)?
        .checked_add(palette_entries.checked_mul(4)?)?
        .checked_add(masks_bytes)?;
    let total_size = (BITMAPFILEHEADER_SIZE as u32).checked_add(u32::try_from(dib.len()).ok()?)?;

    let mut bmp = Vec::with_capacity(BITMAPFILEHEADER_SIZE + dib.len());
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&total_size.to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&pixel_offset.to_le_bytes());
    bmp.extend_from_slice(dib);
    Some(bmp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_pixels_dont_darken_a_shrunk_picture() {
        let half_clear = Bitmap { width: 2, height: 1, bgra: vec![200, 100, 50, 255, 0, 0, 0, 0] };
        assert_eq!(scale_to(&half_clear, 1).bgra, [200, 100, 50, 127]);
    }

    fn sample_bitmap(width: u32, height: u32) -> Bitmap {
        let mut bgra = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                bgra.push((x * 17) as u8);
                bgra.push((y * 31) as u8);
                bgra.push(((x + y) * 13) as u8);
                bgra.push(0xFF);
            }
        }
        Bitmap { width, height, bgra }
    }

    #[test]
    fn png_round_trip_preserves_dimensions_and_pixels() {
        let original = sample_bitmap(16, 12);
        let png = encode_png(&original).expect("encode_png");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

        let decoded = decode(&png).expect("decode png");
        assert_eq!(decoded, original);
    }

    #[test]
    fn jpeg_encode_and_decode_round_trips_solid_color() {
        let mut bgra = Vec::with_capacity(16 * 16 * 4);
        for _ in 0..(16 * 16) {
            bgra.extend_from_slice(&[40, 120, 220, 255]); // B=40, G=120, R=220
        }
        let original = Bitmap { width: 16, height: 16, bgra };
        let jpeg = encode_jpeg(&original, 90).expect("encode_jpeg");
        assert!(jpeg.starts_with(&[0xFF, 0xD8, 0xFF]));
        assert!(jpeg.ends_with(&[0xFF, 0xD9]));

        let decoded = decode(&jpeg).expect("decode jpeg");
        assert_eq!(decoded.width, 16);
        assert_eq!(decoded.height, 16);
        assert!(decoded.bgra[0].abs_diff(40) <= 8);
        assert!(decoded.bgra[1].abs_diff(120) <= 8);
        assert!(decoded.bgra[2].abs_diff(220) <= 8);
        assert_eq!(decoded.bgra[3], 255);
    }

    #[test]
    fn dibv5_through_bmp_round_trips_pixels() {
        let original = sample_bitmap(8, 6);
        let dib = dibv5(&original);
        let bmp = bmp_from_dib(&dib).expect("bmp_from_dib");
        let decoded = decode(&bmp).expect("decode bmp");
        assert_eq!(decoded, original);
    }

    #[test]
    fn scale_to_shrinks_oversized_and_keeps_small() {
        let small = sample_bitmap(32, 24);
        assert_eq!(scale_to(&small, 64), small);

        let large = sample_bitmap(200, 100);
        let scaled = scale_to(&large, 50);
        assert_eq!(scaled.width, 50);
        assert_eq!(scaled.height, 25);
    }

    #[test]
    fn a_jpeg_claiming_a_huge_size_is_refused_before_allocating() {
        assert!(fits(10_000, 10_000));
        assert!(!fits(10_001, 10_000));
        assert!(!fits(65_535, 65_535));
        // SOF0 claiming 65535 x 65535, three components, then SOS.
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08, 0xFF, 0xFF, 0xFF, 0xFF, 0x03];
        jpeg.extend_from_slice(&[1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0]);
        jpeg.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x0C, 0x03, 1, 0, 2, 0, 3, 0, 0, 63, 0]);
        assert!(decode_with_qt(&jpeg).is_none());
    }

    #[test]
    fn decode_rejects_empty_and_garbage_input() {
        assert!(decode(&[]).is_err());
        assert!(decode(b"not an image").is_err());
        assert!(bmp_from_dib(&[0u8; 12]).is_none());
    }

    #[test]
    fn decode_reads_a_compressed_png_without_ffmpeg() {
        // 3x2 RGBA.
        const PNG: [u8; 88] = [
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
            0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x02, 0x08, 0x06, 0x00, 0x00, 0x00, 0x9d, 0x74, 0x66,
            0x1a, 0x00, 0x00, 0x00, 0x1f, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
            0x1f, 0x0c, 0x19, 0xfe, 0x37, 0x30, 0x70, 0x89, 0xc8, 0xfd, 0x3f, 0x91, 0x62, 0xc4, 0xc0, 0xc8,
            0xc4, 0xfc, 0x1f, 0x00, 0x81, 0x64, 0x09, 0x1a, 0x94, 0x68, 0x16, 0x5b, 0x00, 0x00, 0x00, 0x00,
            0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ];
        let decoded = decode_with_qt(&PNG).expect("Qt decodes a compressed PNG");
        assert_eq!((decoded.width, decoded.height), (3, 2));
        // BGRA: red, then the half-transparent blue pixel.
        assert_eq!(&decoded.bgra[0..4], &[0, 0, 255, 255]);
        assert_eq!(&decoded.bgra[8..12], &[255, 0, 0, 128]);
    }

    #[test]
    fn decode_handles_420_subsampled_camera_jpeg() {
        let out = std::process::Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=0x2878dc:s=32x24:d=1",
                "-frames:v",
                "1",
                "-f",
                "image2pipe",
                "-c:v",
                "mjpeg",
                "-pix_fmt",
                "yuvj420p",
                "pipe:1",
            ])
            .output();
        let Ok(out) = out else { return };
        if !out.status.success() || out.stdout.is_empty() {
            return;
        }
        let decoded = decode(&out.stdout).expect("decode 4:2:0 camera jpeg");
        assert_eq!(decoded.width, 32);
        assert_eq!(decoded.height, 24);
        assert_eq!(decoded.bgra[3], 255);
    }

    const BITMAPV5HEADER_SIZE: u32 = 124;
    const LCS_SRGB: u32 = 0x7352_4742;

    /// A top-down 32-bit BGRA `BITMAPV5HEADER` DIB of `bitmap`, as Windows puts
    /// on the clipboard.
    fn dibv5(bitmap: &Bitmap) -> Vec<u8> {
        let row_bytes = (bitmap.width as usize) * 4;
        let image_bytes = row_bytes * (bitmap.height as usize);
        let mut out = Vec::with_capacity((BITMAPV5HEADER_SIZE as usize) + image_bytes);

        let neg_height = -i32::try_from(bitmap.height).unwrap_or(i32::MAX);
        out.extend_from_slice(&BITMAPV5HEADER_SIZE.to_le_bytes());
        out.extend_from_slice(&(bitmap.width as i32).to_le_bytes());
        out.extend_from_slice(&neg_height.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&BI_BITFIELDS.to_le_bytes());
        out.extend_from_slice(&(image_bytes as u32).to_le_bytes());
        out.extend_from_slice(&2835i32.to_le_bytes());
        out.extend_from_slice(&2835i32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0x00FF_0000u32.to_le_bytes());
        out.extend_from_slice(&0x0000_FF00u32.to_le_bytes());
        out.extend_from_slice(&0x0000_00FFu32.to_le_bytes());
        out.extend_from_slice(&0xFF00_0000u32.to_le_bytes());
        out.extend_from_slice(&LCS_SRGB.to_le_bytes());
        out.extend_from_slice(&[0u8; 36]);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        debug_assert_eq!(out.len(), BITMAPV5HEADER_SIZE as usize);

        out.extend_from_slice(&bitmap.bgra[..image_bytes]);
        out
    }
}
