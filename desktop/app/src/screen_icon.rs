// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The icon of a phone's screen, for its window's taskbar button, a pin of it
//! and its shortcut (#1829): a phone with a lit screen on a honey tile, the
//! app's colors the other way round, so it isn't taken for NectarLink's own
//! (`mark.rs`). Drawn in code like that one, sharp at every size.

/// The honey tile, the phone and its screen (docs/design/tokens.json).
const TILE: [f32; 3] = [255.0, 185.0, 95.0];
const PHONE: [f32; 3] = [44.0, 22.0, 0.0];
const SCREEN: [f32; 3] = [255.0, 248.0, 243.0];

/// Supersampling grid per pixel (SS×SS samples) for smooth edges.
const SS: usize = 4;

/// Whether a point of the 100×100 design grid is in the rectangle
/// `width`×`height` around (50, `middle`) with corners of radius `corner`.
fn inside((x, y): (f32, f32), middle: f32, width: f32, height: f32, corner: f32) -> bool {
    let dx = ((x - 50.0).abs() - (width / 2.0 - corner)).max(0.0);
    let dy = ((y - middle).abs() - (height / 2.0 - corner)).max(0.0);
    dx * dx + dy * dy <= corner * corner
}

/// Straight-alpha RGBA, row by row, `size`×`size`.
pub fn render(size: usize) -> Vec<u8> {
    let unit = 100.0 / size as f32;
    // Small ones are drawn bolder, as the app's own icon is, without the bar
    // under the screen.
    let small = size <= 32;
    let (tile, edge) = if small { (96.0, 7.0) } else { (92.0, 4.5) };
    let (width, height, corner) = (46.0, 76.0, 9.0);
    // The screen leaves more room below than above, as a phone's does.
    let chin = 14.0;
    let glass = (50.0 + (edge - chin) / 2.0, width - 2.0 * edge, height - edge - chin);
    let mut out = vec![0u8; size * size * 4];
    for (at, pixel) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (px, py) = (at % size, at / size);
        let mut color = [0f32; 3];
        let mut covered = 0usize;
        for sample in 0..SS * SS {
            let x = (px as f32 + ((sample % SS) as f32 + 0.5) / SS as f32) * unit;
            let y = (py as f32 + ((sample / SS) as f32 + 0.5) / SS as f32) * unit;
            if !inside((x, y), 50.0, tile, tile, 21.0) {
                continue;
            }
            covered += 1;
            let bar = !small && inside((x, y), 81.0, 14.0, 4.0, 2.0);
            let paint = if bar || inside((x, y), glass.0, glass.1, glass.2, 3.0) {
                SCREEN
            } else if inside((x, y), 50.0, width, height, corner) {
                PHONE
            } else {
                TILE
            };
            for (sum, part) in color.iter_mut().zip(paint) {
                *sum += part;
            }
        }
        if covered > 0 {
            for (channel, sum) in pixel.iter_mut().zip(color) {
                *channel = (sum / covered as f32).round() as u8;
            }
            pixel[3] = ((covered as f32 / (SS * SS) as f32) * 255.0).round() as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_a_phone_on_a_tile_and_not_the_apps_mark() {
        for size in [16, 32, 48, 256] {
            let icon = render(size);
            assert_eq!(icon.len(), size * size * 4);
            let at = |x: usize, y: usize| &icon[(y * size + x) * 4..][..4];
            assert_eq!(at(0, 0)[3], 0, "round corners at {size}");
            assert_eq!(at(size / 2, size / 2), [255, 248, 243, 255], "the screen at {size}");
            assert_eq!(at(size / 8, size / 2), [255, 185, 95, 255], "the tile at {size}");
            // The phone's dark edge between the two.
            let row = (0..size / 2).map(|x| at(x, size / 2)[0]).min().unwrap();
            assert!(row < 120, "{row} at {size}");
            assert_ne!(icon, crate::mark::render(size));
        }
    }
}
