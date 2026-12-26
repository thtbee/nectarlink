// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! macOS image conversion and scaling.

use crate::qt_image;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

pub fn decode(bytes: &[u8]) -> Result<Bitmap, String> {
    if bytes.is_empty() {
        return Err("empty image data".into());
    }
    let (width, height, bgra) = qt_image::decode(bytes).ok_or("failed to decode image")?;
    Ok(Bitmap { width, height, bgra })
}

pub fn encode_png(bitmap: &Bitmap) -> Result<Vec<u8>, String> {
    qt_image::encode(bitmap.width, bitmap.height, &bitmap.bgra, qt_image::Format::Png)
        .ok_or_else(|| "failed to encode image".into())
}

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
                    if i + 4 <= bitmap.bgra.len() {
                        for (total, &value) in sum.iter_mut().zip(&bitmap.bgra[i..i + 4]) {
                            *total += u32::from(value);
                        }
                    }
                }
            }
            let count = (y1 - y0) * (x1 - x0);
            if count > 0 {
                for total in sum {
                    bgra.push(total.checked_div(count).unwrap_or(0) as u8);
                }
            } else {
                bgra.extend_from_slice(&[0, 0, 0, 255]);
            }
        }
    }
    Bitmap { width, height, bgra }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_rejects_empty_data() {
        assert!(decode(&[]).is_err());
    }

    #[test]
    fn encode_and_decode_roundtrip_preserves_pixels() {
        let original = Bitmap {
            width: 2,
            height: 2,
            bgra: vec![
                255, 0, 0, 255, // blue
                0, 255, 0, 255, // green
                0, 0, 255, 255, // red
                255, 255, 255, 255, // white
            ],
        };
        let png = encode_png(&original).expect("encode_png failed");
        let decoded = decode(&png).expect("decode failed");
        assert_eq!(decoded.width, 2);
        assert_eq!(decoded.height, 2);
        assert_eq!(decoded.bgra.len(), 16);
        assert_eq!(decoded.bgra, original.bgra);
    }
}
