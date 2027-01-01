// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Image conversions for the clipboard, with WIC: what Windows apps copy
//! (PNG, or a device-independent bitmap) to PNG for sending, and a PNG or
//! JPEG from a phone to pixels for pasting.

#![allow(unsafe_code)]

use windows::{
    Win32::{
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_ContainerFormatPng,
            GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat32bppBGRA, IWICBitmapDecoder, IWICImagingFactory,
            IWICStream, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant,
            WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, STATFLAG_NONAME, STREAM_SEEK_SET},
        UI::{Shell::SHCreateMemStream, WindowsAndMessaging::HICON},
    },
    core::{Error, GUID, HRESULT, Result},
};

use super::with_com;

/// Straight-alpha BGRA pixels, top row first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

fn invalid(message: &str) -> Error {
    // E_INVALIDARG
    Error::new(HRESULT(0x8007_0057_u32 as i32), message)
}

fn factory() -> Result<IWICImagingFactory> {
    // SAFETY: creating the WIC factory; COM is initialized by the caller.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// The two kinds of picture a phone sends, told by their first bytes.
fn received_format(bytes: &[u8]) -> Result<GUID> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok(GUID_ContainerFormatPng)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Ok(GUID_ContainerFormatJpeg)
    } else {
        Err(invalid("not a PNG or JPEG"))
    }
}

/// The decoder for `stream`: Windows' own for `format`, or whichever knows
/// what's in it.
///
/// # Safety
/// COM is initialized on this thread, and what `stream` reads outlives the decoder.
unsafe fn decoder_for(
    factory: &IWICImagingFactory,
    stream: &IWICStream,
    format: Option<GUID>,
) -> Result<IWICBitmapDecoder> {
    // SAFETY: WIC calls on live objects.
    unsafe {
        let Some(format) = format else {
            return factory.CreateDecoderFromStream(stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand);
        };
        let decoder = factory.CreateDecoder(&format, std::ptr::null())?;
        decoder.Initialize(stream, WICDecodeMetadataCacheOnDemand)?;
        Ok(decoder)
    }
}

/// The most pixels of a picture for the clipboard. It's held several times
/// over while it's written there, at 4 bytes each.
const MAX_RECEIVED_PIXELS: u64 = 50_000_000;

/// Decodes a picture a phone sent: a PNG or JPEG, going by what it holds and
/// not by what the phone called it. Other formats this PC has a decoder for
/// aren't opened.
pub fn decode_received(bytes: &[u8]) -> Result<Bitmap> {
    decode_as(bytes, Some(received_format(bytes)?), MAX_RECEIVED_PIXELS)
}

/// Decodes an image file in memory (PNG, JPEG, BMP and the other formats
/// WIC knows).
pub fn decode(bytes: &[u8]) -> Result<Bitmap> {
    // A compressed image can describe far more pixels than its bytes
    // suggest; without a cap, allocating them can take the app down.
    // Linux uses the same 100 MP ceiling (400 MB of BGRA pixels).
    decode_as(bytes, None, 100_000_000)
}

fn decode_as(bytes: &[u8], format: Option<GUID>, max_pixels: u64) -> Result<Bitmap> {
    with_com(|| {
        // SAFETY: WIC calls on live objects; the memory stream reads from
        // `bytes`, which outlives the decoder, and the pixel buffer is sized
        // for the converter's stride and height.
        unsafe {
            let factory = factory()?;
            let stream = factory.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let decoder = decoder_for(&factory, &stream, format)?;
            let frame = decoder.GetFrame(0)?;
            let converter = factory.CreateFormatConverter()?;
            converter.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            let (mut width, mut height) = (0, 0);
            converter.GetSize(&mut width, &mut height)?;
            if u64::from(width) * u64::from(height) > max_pixels {
                return Err(invalid("image too large"));
            }
            let len = (width as usize).checked_mul(height as usize).and_then(|n| n.checked_mul(4));
            let mut bgra = vec![0u8; len.ok_or_else(|| invalid("image too large"))?];
            converter.CopyPixels(std::ptr::null(), width * 4, &mut bgra)?;
            Ok(Bitmap { width, height, bgra })
        }
    })
}

/// Target dimensions when scaling `(width, height)` down (never up) so neither
/// side exceeds `max`, keeping aspect ratio and at least 1 px per side.
pub fn scaled_dimensions(width: u32, height: u32, max: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 || max == 0 {
        return None;
    }
    let longest = width.max(height);
    if longest <= max {
        return Some((width, height));
    }
    let scale = f64::from(max) / f64::from(longest);
    let out_w = ((f64::from(width) * scale).round() as u32).max(1);
    let out_h = ((f64::from(height) * scale).round() as u32).max(1);
    Some((out_w, out_h))
}

/// Decodes a phone's picture (PNG or JPEG) in memory straight to at most
/// `max_output_dim` on its longest side (never scaling up) via WIC's bitmap scaler, refusing sources
/// whose dimensions exceed `max_source_dim` on either side before allocating
/// pixel memory.
pub fn decode_scaled(bytes: &[u8], max_output_dim: u32, max_source_dim: u32) -> Result<Bitmap> {
    if max_output_dim == 0 || max_source_dim == 0 {
        return Err(invalid("invalid image dimension limit"));
    }
    let format = received_format(bytes)?;
    with_com(|| {
        // SAFETY: WIC calls on live COM objects; `bytes` outlives the stream and
        // decoder, and the pixel buffer matches the converter's dimensions and stride.
        unsafe {
            let factory = factory()?;
            let stream = factory.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let decoder = decoder_for(&factory, &stream, Some(format))?;
            let frame = decoder.GetFrame(0)?;
            let (mut src_w, mut src_h) = (0, 0);
            frame.GetSize(&mut src_w, &mut src_h)?;
            if src_w == 0 || src_h == 0 || src_w > max_source_dim || src_h > max_source_dim {
                return Err(invalid("image too large"));
            }
            let (dst_w, dst_h) = scaled_dimensions(src_w, src_h, max_output_dim)
                .ok_or_else(|| invalid("invalid image size"))?;
            let converter = factory.CreateFormatConverter()?;
            if (dst_w, dst_h) != (src_w, src_h) {
                let scaler = factory.CreateBitmapScaler()?;
                scaler.Initialize(&frame, dst_w, dst_h, WICBitmapInterpolationModeFant)?;
                converter.Initialize(
                    &scaler,
                    &GUID_WICPixelFormat32bppBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )?;
            } else {
                converter.Initialize(
                    &frame,
                    &GUID_WICPixelFormat32bppBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )?;
            }
            let (mut width, mut height) = (0, 0);
            converter.GetSize(&mut width, &mut height)?;
            if width == 0 || height == 0 || width > max_output_dim || height > max_output_dim {
                return Err(invalid("image too large"));
            }
            let stride = width.checked_mul(4).ok_or_else(|| invalid("image too large"))?;
            let len =
                (stride as usize).checked_mul(height as usize).ok_or_else(|| invalid("image too large"))?;
            let mut bgra = vec![0u8; len];
            converter.CopyPixels(std::ptr::null(), stride, &mut bgra)?;
            Ok(Bitmap { width, height, bgra })
        }
    })
}

/// Encodes pixels as a PNG file.
pub fn encode_png(bitmap: &Bitmap) -> Result<Vec<u8>> {
    with_com(|| {
        // SAFETY: as in `decode`; the bitmap is created from (a copy of)
        // the pixels, and the memory stream is read back within its size.
        unsafe {
            let factory = factory()?;
            let source = factory.CreateBitmapFromMemory(
                bitmap.width,
                bitmap.height,
                &GUID_WICPixelFormat32bppBGRA,
                bitmap.width * 4,
                &bitmap.bgra,
            )?;
            let stream = SHCreateMemStream(None).ok_or_else(|| invalid("no memory stream"))?;
            let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.ok_or_else(|| invalid("no frame"))?;
            frame.Initialize(None)?;
            frame.WriteSource(&source, std::ptr::null())?;
            frame.Commit()?;
            encoder.Commit()?;

            let mut stat = Default::default();
            stream.Stat(&mut stat, STATFLAG_NONAME)?;
            let mut png = vec![0u8; usize::try_from(stat.cbSize).map_err(|_| invalid("too large"))?];
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            let mut read = 0;
            stream
                .Read(png.as_mut_ptr().cast(), u32::try_from(png.len()).unwrap_or(u32::MAX), Some(&mut read))
                .ok()?;
            png.truncate(read as usize);
            Ok(png)
        }
    })
}

/// Encodes a Windows `HICON` as a PNG file with alpha preserved.
pub fn encode_hicon_png(hicon: HICON) -> Result<Vec<u8>> {
    with_com(|| {
        // SAFETY: WIC calls on a live HICON and COM interfaces; the memory
        // stream is read back within its reported byte size.
        unsafe {
            let factory = factory()?;
            let source = factory.CreateBitmapFromHICON(hicon)?;
            let converter = factory.CreateFormatConverter()?;
            converter.Initialize(
                &source,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            let stream = SHCreateMemStream(None).ok_or_else(|| invalid("no memory stream"))?;
            let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.ok_or_else(|| invalid("no frame"))?;
            frame.Initialize(None)?;
            frame.WriteSource(&converter, std::ptr::null())?;
            frame.Commit()?;
            encoder.Commit()?;

            let mut stat = Default::default();
            stream.Stat(&mut stat, STATFLAG_NONAME)?;
            let mut png = vec![0u8; usize::try_from(stat.cbSize).map_err(|_| invalid("too large"))?];
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            let mut read = 0;
            stream
                .Read(png.as_mut_ptr().cast(), u32::try_from(png.len()).unwrap_or(u32::MAX), Some(&mut read))
                .ok()?;
            png.truncate(read as usize);
            Ok(png)
        }
    })
}

/// Encodes pixels as a JPEG file (used for authenticated secure-desktop snapshots).
pub fn encode_jpeg(bitmap: &Bitmap) -> Result<Vec<u8>> {
    with_com(|| {
        // SAFETY: WIC calls on live objects; pixels are copied into an owned
        // WIC bitmap, converted to 24bpp BGR for JPEG, and read back from the
        // memory stream within its reported size.
        unsafe {
            let factory = factory()?;
            let source = factory.CreateBitmapFromMemory(
                bitmap.width,
                bitmap.height,
                &GUID_WICPixelFormat32bppBGRA,
                bitmap.width * 4,
                &bitmap.bgra,
            )?;
            let stream = SHCreateMemStream(None).ok_or_else(|| invalid("no memory stream"))?;
            let encoder = factory.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.ok_or_else(|| invalid("no frame"))?;
            frame.Initialize(None)?;
            let mut pixel_format = GUID_WICPixelFormat24bppBGR;
            frame.SetPixelFormat(&mut pixel_format)?;
            let converter = factory.CreateFormatConverter()?;
            converter.Initialize(
                &source,
                &pixel_format,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            frame.WriteSource(&converter, std::ptr::null())?;
            frame.Commit()?;
            encoder.Commit()?;

            let mut stat = Default::default();
            stream.Stat(&mut stat, STATFLAG_NONAME)?;
            let mut jpeg = vec![0u8; usize::try_from(stat.cbSize).map_err(|_| invalid("too large"))?];
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            let mut read = 0;
            stream
                .Read(
                    jpeg.as_mut_ptr().cast(),
                    u32::try_from(jpeg.len()).unwrap_or(u32::MAX),
                    Some(&mut read),
                )
                .ok()?;
            jpeg.truncate(read as usize);
            Ok(jpeg)
        }
    })
}

/// Scaled down (never up) so neither side is longer than `max`, averaging
/// the pixels each new one covers.
pub fn scale_to(bitmap: &Bitmap, max: u32) -> Bitmap {
    let longest = bitmap.width.max(bitmap.height);
    if longest <= max || longest == 0 {
        return bitmap.clone();
    }
    let scale = f64::from(max) / f64::from(longest);
    let width = ((f64::from(bitmap.width) * scale).round() as u32).max(1);
    let height = ((f64::from(bitmap.height) * scale).round() as u32).max(1);
    let mut bgra = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let (y0, y1) = (
            y * bitmap.height / height,
            ((y + 1) * bitmap.height / height).max(y * bitmap.height / height + 1),
        );
        for x in 0..width {
            let (x0, x1) = (
                x * bitmap.width / width,
                ((x + 1) * bitmap.width / width).max(x * bitmap.width / width + 1),
            );
            let mut sum = [0u32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * bitmap.width + sx) * 4) as usize;
                    for (total, &value) in sum.iter_mut().zip(&bitmap.bgra[i..i + 4]) {
                        *total += u32::from(value);
                    }
                }
            }
            let n = (y1 - y0) * (x1 - x0);
            bgra.extend(sum.map(|s| (s / n) as u8));
        }
    }
    Bitmap { width, height, bgra }
}

/// A device-independent bitmap (`CF_DIB` / `CF_DIBV5`) as a BMP file, which
/// WIC can decode: the DIB with a file header in front.
pub fn bmp_from_dib(dib: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |at: usize| dib.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let header = u32_at(0)?;
    let bit_count = dib.get(14..16).map(|b| u16::from_le_bytes([b[0], b[1]]))?;
    let compression = u32_at(16)?;
    let colors_used = u32_at(32)?;
    if !(40..=124).contains(&header) {
        return None;
    }
    // Color masks follow a plain BITMAPINFOHEADER (later headers hold them).
    let masks = match (header, compression) {
        (40, 3) => 12, // BI_BITFIELDS
        (40, 6) => 16, // BI_ALPHABITFIELDS
        _ => 0,
    };
    let palette = match colors_used {
        0 if bit_count <= 8 => 4u32 << bit_count,
        n => n.checked_mul(4)?,
    };
    let offset = 14 + header.checked_add(masks)?.checked_add(palette)?;
    let size = u32::try_from(14 + dib.len()).ok()?;
    if offset > size {
        return None;
    }
    let mut bmp = Vec::with_capacity(size as usize);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&size.to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&offset.to_le_bytes());
    bmp.extend_from_slice(dib);
    Some(bmp)
}

/// Pixels as a `CF_DIBV5` block: a BITMAPV5HEADER (32-bit, straight alpha,
/// sRGB) and the rows bottom-up, which is what apps read most reliably.
pub fn dibv5(bitmap: &Bitmap) -> Vec<u8> {
    let (width, height) = (bitmap.width, bitmap.height);
    let mut dib = Vec::with_capacity(124 + bitmap.bgra.len());
    let mut put = |bytes: &[u8]| dib.extend_from_slice(bytes);
    put(&124u32.to_le_bytes());
    put(&(width as i32).to_le_bytes());
    put(&(height as i32).to_le_bytes());
    put(&1u16.to_le_bytes());
    put(&32u16.to_le_bytes());
    put(&3u32.to_le_bytes()); // BI_BITFIELDS
    put(&(width * height * 4).to_le_bytes());
    put(&2835i32.to_le_bytes()); // 72 dpi
    put(&2835i32.to_le_bytes());
    put(&[0; 8]); // colors used, important
    for mask in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000] {
        put(&mask.to_le_bytes());
    }
    put(&0x7352_4742u32.to_le_bytes()); // LCS_sRGB
    put(&[0; 36 + 12]); // endpoints, gamma
    put(&4u32.to_le_bytes()); // LCS_GM_IMAGES
    put(&[0; 12]); // profile data, size, reserved
    let row = width as usize * 4;
    for line in bitmap.bgra.chunks_exact(row.max(1)).rev() {
        dib.extend_from_slice(line);
    }
    dib
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checker(width: u32, height: u32) -> Bitmap {
        let bgra = (0..width * height)
            .flat_map(|i| {
                let (x, y) = (i % width, i / width);
                if (x + y) % 2 == 0 { [255, 0, 0, 255] } else { [0, 0, 255, 128] }
            })
            .collect();
        Bitmap { width, height, bgra }
    }

    #[test]
    fn png_round_trips_with_alpha() {
        let bitmap = checker(5, 3);
        let png = encode_png(&bitmap).unwrap();
        assert_eq!(&png[1..4], b"PNG");
        assert_eq!(decode(&png).unwrap(), bitmap);
    }

    #[test]
    fn large_pictures_scale_down_evenly() {
        let big = Bitmap { width: 400, height: 200, bgra: [10, 20, 30, 255].repeat(400 * 200) };
        let small = scale_to(&big, 100);
        assert_eq!((small.width, small.height), (100, 50));
        assert_eq!(&small.bgra[..4], &[10, 20, 30, 255]);
        assert_eq!(scale_to(&small, 100), small, "never scaled up");
        // A checkerboard averages to grey.
        let checker = checker(4, 4);
        let half = scale_to(&checker, 2);
        assert_eq!(half.bgra.len(), 2 * 2 * 4);
    }

    #[test]
    fn copied_bitmaps_decode() {
        let bitmap = checker(7, 4);
        let dib = dibv5(&bitmap);
        assert_eq!(dib.len(), 124 + 7 * 4 * 4);
        let decoded = decode(&bmp_from_dib(&dib).unwrap()).unwrap();
        assert_eq!((decoded.width, decoded.height), (7, 4));
        // Top-left stays top-left (rows are stored bottom-up).
        assert_eq!(&decoded.bgra[..4], &[255, 0, 0, 255]);

        // A plain 24-bit BITMAPINFOHEADER DIB, as older apps copy.
        let mut old = Vec::new();
        for field in [40u32, 2, 2] {
            old.extend_from_slice(&field.to_le_bytes());
        }
        old.extend_from_slice(&1u16.to_le_bytes());
        old.extend_from_slice(&24u16.to_le_bytes());
        old.extend_from_slice(&[0; 24]);
        // Bottom row: green, green; top row: white, black (rows padded to 4).
        old.extend_from_slice(&[0, 255, 0, 0, 255, 0, 0, 0]);
        old.extend_from_slice(&[255, 255, 255, 0, 0, 0, 0, 0]);
        let decoded = decode(&bmp_from_dib(&old).unwrap()).unwrap();
        assert_eq!(&decoded.bgra[..4], &[255, 255, 255, 255]);
        assert_eq!(&decoded.bgra[8..12], &[0, 255, 0, 255]);

        assert_eq!(bmp_from_dib(&[1, 2, 3]), None);
    }

    #[test]
    fn a_phones_picture_is_a_png_or_jpeg_whatever_it_is_called() {
        let bitmap = checker(5, 3);
        assert_eq!(decode_received(&encode_png(&bitmap).unwrap()).unwrap(), bitmap);
        // A format this PC opens, but that no phone sends.
        let bmp = bmp_from_dib(&dibv5(&bitmap)).unwrap();
        assert!(decode(&bmp).is_ok());
        assert!(decode_received(&bmp).is_err());
        assert!(decode_scaled(&bmp, 10, 100).is_err());
        assert!(decode_received(b"").is_err());
        assert!(decode_received(b"II*\0 a TIFF").is_err());
    }

    #[test]
    fn scaled_dimensions_preserves_aspect_and_never_upscales() {
        assert_eq!(scaled_dimensions(0, 10, 64), None);
        assert_eq!(scaled_dimensions(10, 0, 64), None);
        assert_eq!(scaled_dimensions(10, 10, 0), None);
        assert_eq!(scaled_dimensions(40, 20, 100), Some((40, 20)));
        assert_eq!(scaled_dimensions(400, 200, 100), Some((100, 50)));
        assert_eq!(scaled_dimensions(200, 400, 100), Some((50, 100)));
        assert_eq!(scaled_dimensions(1000, 1, 100), Some((100, 1)));
    }

    #[test]
    fn jpeg_encodes_and_decodes_dimensions() {
        let bitmap = checker(16, 12);
        let jpeg = encode_jpeg(&bitmap).unwrap();
        assert!(jpeg.starts_with(&[0xFF, 0xD8]));
        let decoded = decode(&jpeg).unwrap();
        assert_eq!((decoded.width, decoded.height), (16, 12));
    }

    #[test]
    fn decode_scaled_downscales_with_wic_and_enforces_source_cap() {
        let solid = Bitmap { width: 40, height: 20, bgra: [10, 20, 30, 255].repeat(40 * 20) };
        let png = encode_png(&solid).unwrap();

        let scaled = decode_scaled(&png, 10, 100).unwrap();
        assert_eq!((scaled.width, scaled.height), (10, 5));
        assert_eq!(scaled.bgra.len(), 10 * 5 * 4);
        assert_eq!(&scaled.bgra[..4], &[10, 20, 30, 255]);

        let unscaled = decode_scaled(&png, 100, 100).unwrap();
        assert_eq!((unscaled.width, unscaled.height), (40, 20));
        assert_eq!(unscaled, solid);

        // Source exceeds max_source_dim (40 > 32) -> rejected before decoding pixels.
        assert!(decode_scaled(&png, 10, 32).is_err());
        assert!(decode_scaled(&png, 0, 100).is_err());
        assert!(decode_scaled(&png, 10, 0).is_err());
    }
}
