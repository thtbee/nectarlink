// SPDX-License-Identifier: MPL-2.0
//! Message bodies for protocol v0 (protocol §5, §7, §9).

mod bridge_bodies;
mod calls_bodies;
mod camera_bodies;
mod chat_bodies;
mod clip_bodies;
mod core_types;
mod deck_bodies;
mod diag_bodies;
mod doorbell_bodies;
mod elevated_bodies;
mod file_bodies;
mod input_bodies;
mod media_bodies;
mod mirror_bodies;
mod notify_bodies;
mod photos_bodies;
mod power_bodies;
mod sms_bodies;
mod storage_bodies;
mod tasks_bodies;
mod toggles_bodies;
mod unlock_bodies;
mod wallpaper_bodies;

pub use bridge_bodies::*;
pub use calls_bodies::*;
pub use camera_bodies::*;
pub use chat_bodies::*;
pub use clip_bodies::*;
pub use core_types::*;
pub use deck_bodies::*;
pub use diag_bodies::*;
pub use doorbell_bodies::*;
pub use elevated_bodies::*;
pub use file_bodies::*;
pub use input_bodies::*;
pub use media_bodies::*;
pub use mirror_bodies::*;
pub use notify_bodies::*;
pub use photos_bodies::*;
pub use power_bodies::*;
pub use sms_bodies::*;
pub use storage_bodies::*;
pub use tasks_bodies::*;
pub use toggles_bodies::*;
pub use unlock_bodies::*;
pub use wallpaper_bodies::*;

/// Width and height from a JPEG's first start-of-frame header, without decoding
/// its pixels. Compressed size alone does not bound what a decoder allocates.
fn jpeg_dimensions(jpeg: &[u8]) -> Option<(u32, u32)> {
    if !jpeg.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2usize;
    while at + 2 <= jpeg.len() {
        if jpeg[at] != 0xFF {
            return None;
        }
        while at < jpeg.len() && jpeg[at] == 0xFF {
            at += 1;
        }
        if at >= jpeg.len() {
            return None;
        }
        let marker = jpeg[at];
        at += 1;
        // Standalone markers carry no length.
        if marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if marker == 0xDA || marker == 0xD9 || at + 2 > jpeg.len() {
            return None;
        }
        let len = usize::from(u16::from_be_bytes([jpeg[at], jpeg[at + 1]]));
        let end = at.checked_add(len)?;
        if len < 2 || end > jpeg.len() {
            return None;
        }
        // Start-of-frame markers, apart from DHT (C4), JPG (C8) and DAC (CC).
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let components = usize::from(*jpeg.get(at + 7)?);
            if len != 8 + 3 * components || components == 0 {
                return None;
            }
            let height = u32::from(u16::from_be_bytes([jpeg[at + 3], jpeg[at + 4]]));
            let width = u32::from(u16::from_be_bytes([jpeg[at + 5], jpeg[at + 6]]));
            return (width > 0 && height > 0).then_some((width, height));
        }
        at = end;
    }
    None
}

/// Width and height from a PNG's header.
fn png_dimensions(png: &[u8]) -> Option<(u32, u32)> {
    let header = png.strip_prefix(b"\x89PNG\r\n\x1a\n")?.get(4..16)?;
    let size = header.strip_prefix(b"IHDR")?;
    let side = |at: usize| Some(u32::from_be_bytes(size.get(at..at + 4)?.try_into().ok()?));
    Some((side(0)?, side(4)?))
}

/// The longest side of a small picture sent with something else: an avatar, an icon, a
/// contact's photo, a cover.
pub const SMALL_PICTURE_SIDE: u32 = 1024;

/// Whether `picture` says it's far larger than the small one it was sent as. A few KB can
/// describe thousands of pixels a side, and whoever shows it makes room for all of them.
/// Such a picture is left out; what it came with stays.
pub fn is_oversized_picture(picture: &[u8]) -> bool {
    jpeg_dimensions(picture)
        .or_else(|| png_dimensions(picture))
        .is_some_and(|(width, height)| width.max(height) > SMALL_PICTURE_SIDE)
}

fn valid_jpeg_within(jpeg: &[u8], max_bytes: usize, max_side: u32) -> bool {
    jpeg.len() <= max_bytes
        && jpeg_dimensions(jpeg).is_some_and(|(width, height)| width <= max_side && height <= max_side)
}

#[cfg(test)]
mod tests;
