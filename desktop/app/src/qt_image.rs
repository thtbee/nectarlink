// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Pictures through Qt's own readers and writers, for Linux and the Mac
//! (Windows has WIC).

use crate::bridge::native::ffi;

/// The largest picture encoded or decoded here (400 MB of pixels). Pictures
/// come from paired devices, and a header alone can ask for far more.
pub const MAX_PIXELS: u64 = 100_000_000;

/// The file to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    /// At a quality from 0 to 100, without transparency.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Jpeg(u8),
}

/// `bytes` as `(width, height, pixels)`, the pixels B, G, R, A. `None` when Qt
/// can't read them.
pub fn decode(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let image = ffi::decode_image(bytes);
    let image = image.as_ref()?;
    let (width, height, bgra) = (image.width(), image.height(), image.bytes());
    if width == 0 || height == 0 || bgra.len() != width as usize * height as usize * 4 {
        return None;
    }
    Some((width, height, bgra.to_vec()))
}

/// `bgra`, `width` x `height` pixels without gaps, as a file of `format`.
/// `None` when the sizes don't match, it's too big, or Qt can't write it.
pub fn encode(width: u32, height: u32, bgra: &[u8], format: Format) -> Option<Vec<u8>> {
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || pixels > MAX_PIXELS || (bgra.len() as u64) < pixels * 4 {
        return None;
    }
    let (jpeg, quality) = match format {
        Format::Png => (false, 0),
        Format::Jpeg(quality) => (true, i32::from(quality.min(100))),
    };
    let file = ffi::encode_image(bgra, width, height, jpeg, quality);
    let file = file.as_ref()?.bytes();
    (!file.is_empty()).then(|| file.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_png_is_compressed_and_keeps_every_pixel() {
        let flat = [40u8, 120, 220, 255].repeat(1000 * 1000);
        let png = encode(1000, 1000, &flat, Format::Png).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(png.len() < 100_000, "{} bytes", png.len());
        assert_eq!(decode(&png), Some((1000, 1000, flat)));

        // Transparency stays, and the colour under it.
        let see_through = [10u8, 20, 30, 0, 200, 100, 50, 128];
        let png = encode(2, 1, &see_through, Format::Png).unwrap();
        assert_eq!(decode(&png), Some((2, 1, see_through.to_vec())));
    }

    #[test]
    fn sizes_that_dont_match_the_pixels_make_nothing() {
        assert_eq!(encode(0, 4, &[], Format::Png), None);
        assert_eq!(encode(2, 2, &[0; 15], Format::Png), None);
        assert_eq!(encode(u32::MAX, u32::MAX, &[0; 16], Format::Png), None);
        assert_eq!(decode(b""), None);
        assert_eq!(decode(b"not a picture"), None);
    }
}
