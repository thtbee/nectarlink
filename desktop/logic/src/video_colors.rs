// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Turns decoded video pictures into what a normal screen shows, at the size
//! it's shown: 8-bit NV12, and the 10-bit P010 HDR comes in. On Windows'
//! graphics card a shader does the same sums (`win/video.hlsl`), and a test
//! holds it to these.

use crate::video_file::Transfer;

/// The colors of a decoded picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PictureColors {
    pub transfer: Transfer,
    pub bt601: bool,
    pub bt2020: bool,
    pub full_range: bool,
}

impl PictureColors {
    /// Red from cr, green from cb and from cr, and blue from cb.
    pub fn weights(&self) -> [f32; 4] {
        if self.bt2020 {
            [1.4746, 0.164_55, 0.571_35, 1.8814]
        } else if self.bt601 {
            [1.402, 0.344_14, 0.714_14, 1.772]
        } else {
            [1.5748, 0.187_32, 0.468_12, 1.8556]
        }
    }

    /// Black as a 10-bit number, and what brightness and color are multiplied
    /// by to get signals.
    pub fn range(&self) -> [f32; 3] {
        if self.full_range { [0.0, 1.0 / 1020.0, 1.0 / 1020.0] } else { [64.0, 1.0 / 876.0, 1.0 / 896.0] }
    }
}

/// A decoded picture: rows of brightness, then rows of half-size color pairs.
#[derive(Debug, Clone, Copy)]
pub struct Planes<'a> {
    pub width: usize,
    pub height: usize,
    /// Bytes from one row to the next, in both planes.
    pub stride: usize,
    pub luma: &'a [u8],
    pub chroma: &'a [u8],
    /// Two bytes a sample, the 10 bits at the top (P010), instead of one (NV12).
    pub wide: bool,
}

impl Planes<'_> {
    /// Whether the planes hold every row they should.
    fn is_whole(&self) -> bool {
        let sample = if self.wide { 2 } else { 1 };
        let rows = |rows: usize, width: usize| {
            rows.checked_sub(1)
                .and_then(|before| before.checked_mul(self.stride))
                .and_then(|bytes| bytes.checked_add(width.checked_mul(sample)?))
        };
        let width = self.width.next_multiple_of(2);
        self.width > 0
            && self.height > 0
            && width * sample <= self.stride
            && rows(self.height, self.width).is_some_and(|need| need <= self.luma.len())
            && rows(self.height.div_ceil(2), width).is_some_and(|need| need <= self.chroma.len())
    }

    /// The sample at `at` in `row`, as a 10-bit number.
    fn sample(&self, row: &[u8], at: usize) -> f32 {
        if self.wide {
            f32::from(u16::from_le_bytes([row[2 * at], row[2 * at + 1]]) >> 6)
        } else {
            f32::from(row[at]) * 4.0
        }
    }
}

/// The brightness SDR white gets out of HDR (ITU-R BT.2408), in nits.
const WHITE_NITS: f32 = 203.0;
/// The screen HLG is made for here.
const HLG_PEAK_NITS: f32 = 1000.0;

/// An HLG signal, 0 to 1, as the light it stands for, 0 to 1.
fn hlg_light(signal: f32) -> f32 {
    const A: f32 = 0.178_832_77;
    const B: f32 = 0.284_668_92;
    const C: f32 = 0.559_910_7;
    if signal <= 0.5 { signal * signal / 3.0 } else { (((signal - C) / A).exp() + B) / 12.0 }
}

/// A PQ signal, 0 to 1, in nits.
fn pq_nits(signal: f32) -> f32 {
    const M1: f32 = 0.159_301_76;
    const M2: f32 = 78.84375;
    const C1: f32 = 0.835_937_5;
    const C2: f32 = 18.851_563;
    const C3: f32 = 18.6875;
    let e = signal.powf(1.0 / M2);
    10_000.0 * ((e - C1).max(0.0) / (C2 - C3 * e)).powf(1.0 / M1)
}

fn srgb(light: f32) -> f32 {
    if light <= 0.003_130_8 { 12.92 * light } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 }
}

/// The three signals of one HDR sample, 0 to 1, as SDR ones.
fn hdr_to_sdr(signal: [f32; 3], transfer: Transfer) -> [f32; 3] {
    let nits = match transfer {
        Transfer::Hlg => {
            let light = signal.map(hlg_light);
            let bright = 0.2627 * light[0] + 0.6780 * light[1] + 0.0593 * light[2];
            // How a screen this bright spreads it (gamma 1.2).
            let scale = HLG_PEAK_NITS * bright.powf(0.2);
            light.map(|v| v * scale)
        }
        _ => signal.map(pq_nits),
    };
    let [r, g, b] = nits.map(|v| v / WHITE_NITS);
    // BT.2020's wider colors in BT.709's.
    let mut rgb = [
        1.6605 * r - 0.5876 * g - 0.0728 * b,
        -0.1246 * r + 1.1329 * g - 0.0083 * b,
        -0.0182 * r - 0.1006 * g + 1.1187 * b,
    ]
    .map(|v| v.max(0.0));
    // The brightest fifth makes room for everything above white, keeping hues.
    let peak = rgb.into_iter().fold(0.0, f32::max);
    if peak > 0.8 {
        let excess = peak - 0.8;
        let scale = (0.8 + 0.2 * excess / (0.2 + excess)) / peak;
        rgb = rgb.map(|v| v * scale);
    }
    rgb.map(srgb)
}

/// One sample as red, green and blue, 0 to 1. `y`, `cb` and `cr` are 10-bit
/// numbers (an 8-bit one times 4).
pub fn to_rgb(y: f32, cb: f32, cr: f32, colors: PictureColors) -> [f32; 3] {
    let [black, luma, chroma] = colors.range();
    let [r_cr, g_cb, g_cr, b_cb] = colors.weights();
    let (y, cb, cr) = ((y - black) * luma, (cb - 512.0) * chroma, (cr - 512.0) * chroma);
    let signal = [y + r_cr * cr, y - g_cb * cb - g_cr * cr, y + b_cb * cb].map(|v| v.clamp(0.0, 1.0));
    match colors.transfer {
        Transfer::Sdr => signal,
        transfer => hdr_to_sdr(signal, transfer),
    }
}

/// Steps of each color in [`Cube`]: with the values between them worked out,
/// no step shows (3 MB in all).
const STEPS: usize = 65;

/// Every HDR color as SDR, worked out once: the curves are far too slow for
/// millions of pixels a picture.
#[derive(Debug)]
struct Cube {
    colors: PictureColors,
    values: Vec<[f32; 3]>,
}

impl Cube {
    fn new(colors: PictureColors) -> Self {
        let step = |i: usize| i as f32 * 1023.0 / (STEPS - 1) as f32;
        let mut values = Vec::with_capacity(STEPS * STEPS * STEPS);
        for y in 0..STEPS {
            for cb in 0..STEPS {
                for cr in 0..STEPS {
                    values.push(to_rgb(step(y), step(cb), step(cr), colors));
                }
            }
        }
        Cube { colors, values }
    }

    fn at(&self, sample: [f32; 3]) -> [f32; 3] {
        let place = sample.map(|v| v.clamp(0.0, 1023.0) * (STEPS - 1) as f32 / 1023.0);
        let low = place.map(|v| (v as usize).min(STEPS - 2));
        let mut out = [0f32; 3];
        for corner in 0..8usize {
            let mut weight = 1.0;
            let mut index = 0;
            for (axis, (place, low)) in place.iter().zip(low).enumerate() {
                let up = (corner >> axis) & 1;
                let part = place - low as f32;
                weight *= if up == 1 { part } else { 1.0 - part };
                index = index * STEPS + low + up;
            }
            for (sum, value) in out.iter_mut().zip(self.values[index]) {
                *sum += weight * value;
            }
        }
        out
    }
}

/// Converts pictures one after another, keeping what it worked out for their
/// colors.
#[derive(Debug, Default)]
pub struct Converter {
    cube: Option<Cube>,
}

impl Converter {
    /// `picture` as rows of 32-bit BGRX, `width` x `height`. `None` for a
    /// picture that isn't whole.
    pub fn bgrx(
        &mut self,
        picture: &Planes<'_>,
        colors: PictureColors,
        (width, height): (usize, usize),
    ) -> Option<Vec<u8>> {
        if !picture.is_whole() || width == 0 || height == 0 {
            return None;
        }
        let bytes = width.checked_mul(height)?.checked_mul(4)?;
        let cube = if colors.transfer == Transfer::Sdr {
            None
        } else {
            if self.cube.as_ref().is_none_or(|cube| cube.colors != colors) {
                self.cube = Some(Cube::new(colors));
            }
            self.cube.as_ref()
        };
        let mut out = vec![255u8; bytes];
        let columns: Vec<usize> = (0..width).map(|x| nearest(x, width, picture.width)).collect();
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        // Small pictures aren't worth a thread.
        let bands = if width * height < 320 * 240 { 1 } else { cores.min(8) };
        let rows = height.div_ceil(bands);
        {
            let parts = std::sync::Mutex::new(out.chunks_mut(rows * width * 4).enumerate());
            nectarlink_core::threads::on_several(bands, || {
                loop {
                    let next = parts.lock().unwrap_or_else(|e| e.into_inner()).next();
                    let Some((band, out)) = next else { break };
                    for (i, row) in out.chunks_exact_mut(width * 4).enumerate() {
                        let y = nearest(band * rows + i, height, picture.height);
                        convert_row(picture, colors, cube, y, &columns, row);
                    }
                }
            });
        }
        Some(out)
    }
}

/// The place in `from` pixels that pixel `at` of `to` shows.
fn nearest(at: usize, to: usize, from: usize) -> usize {
    ((2 * at + 1) * from / (2 * to)).min(from - 1)
}

fn convert_row(
    picture: &Planes<'_>,
    colors: PictureColors,
    cube: Option<&Cube>,
    y: usize,
    columns: &[usize],
    out: &mut [u8],
) {
    let luma = &picture.luma[y * picture.stride..];
    let chroma = &picture.chroma[y / 2 * picture.stride..];
    for (pixel, &x) in out.as_chunks_mut::<4>().0.iter_mut().zip(columns) {
        let pair = x / 2 * 2;
        let (l, cb, cr) =
            (picture.sample(luma, x), picture.sample(chroma, pair), picture.sample(chroma, pair + 1));
        let [r, g, b] = match cube {
            Some(cube) => cube.at([l, cb, cr]),
            None => to_rgb(l, cb, cr, colors),
        };
        for (byte, value) in pixel.iter_mut().zip([b, g, r]) {
            *byte = (value * 255.0 + 0.5) as u8;
        }
    }
}

/// The size to show a `width` x `height` picture in, no side longer than
/// `most`: smaller ones keep their size. Even numbers, as decoders need.
pub fn fitted((width, height): (u32, u32), most: u32) -> (u32, u32) {
    let long = width.max(height);
    if long <= most || long == 0 {
        return (width, height);
    }
    let scale = |side: u32| {
        let scaled = u64::from(side) * u64::from(most) / u64::from(long);
        (scaled as u32 & !1).max(2)
    };
    (scale(width), scale(height))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HLG: PictureColors =
        PictureColors { transfer: Transfer::Hlg, bt601: false, bt2020: true, full_range: false };
    const PQ: PictureColors = PictureColors { transfer: Transfer::Pq, ..HLG };
    const SDR: PictureColors =
        PictureColors { transfer: Transfer::Sdr, bt601: false, bt2020: false, full_range: false };

    fn bytes(rgb: [f32; 3]) -> [i32; 3] {
        rgb.map(|v| (v * 255.0).round() as i32)
    }

    fn gray(code: f32, colors: PictureColors) -> i32 {
        let [r, g, b] = bytes(to_rgb(code, 512.0, 512.0, colors));
        assert!((r - g).abs() <= 1 && (g - b).abs() <= 1, "gray stays gray: {r} {g} {b}");
        g
    }

    #[test]
    fn sdr_black_white_and_red() {
        assert_eq!((gray(64.0, SDR), gray(940.0, SDR)), (0, 255));
        assert_eq!((gray(0.0, SDR), gray(1023.0, SDR)), (0, 255), "outside the range is cut off");
        // BT.709 red: 63, 102, 240 in 8 bits.
        let [r, g, b] = bytes(to_rgb(252.0, 408.0, 960.0, SDR));
        assert!(r >= 253 && g <= 2 && b <= 2, "{r} {g} {b}");
    }

    #[test]
    fn hdr_white_is_bright_and_highlights_dont_clip_together() {
        // BT.2408: SDR white is 75% HLG (721) and 58% PQ (573).
        for (white, colors) in [(721.0, HLG), (573.0, PQ)] {
            assert_eq!(gray(64.0, colors), 0);
            let shown = gray(white, colors);
            assert!((235..=250).contains(&shown), "white shows as {shown}");
            let brighter = gray(white + 100.0, colors);
            let brightest = gray(940.0, colors);
            assert!(shown < brighter && brighter <= brightest && brightest <= 255);
        }
        // A mid gray looks like one: 38% HLG and PQ, about 26 nits (18% of white).
        assert!((95..=140).contains(&gray(397.0, HLG)), "{}", gray(397.0, HLG));
        assert!((95..=140).contains(&gray(397.0, PQ)), "{}", gray(397.0, PQ));
    }

    #[test]
    fn brighter_in_is_never_darker_out() {
        for colors in [SDR, HLG, PQ] {
            let mut before = -1;
            for code in (0..1024).step_by(8) {
                let now = gray(code as f32, colors);
                assert!(now >= before, "{colors:?} at {code}: {before} then {now}");
                before = now;
            }
        }
    }

    #[test]
    fn the_worked_out_colors_match_the_sums() {
        for colors in [HLG, PQ] {
            let cube = Cube::new(colors);
            for y in (64..=940).step_by(73) {
                for cb in (384..=640).step_by(64) {
                    for cr in (384..=640).step_by(64) {
                        let sample = [y as f32, cb as f32, cr as f32];
                        let exact = bytes(to_rgb(sample[0], sample[1], sample[2], colors));
                        let close = bytes(cube.at(sample));
                        for (a, b) in exact.into_iter().zip(close) {
                            assert!((a - b).abs() <= 14, "{sample:?}: {exact:?} {close:?}");
                        }
                    }
                }
            }
        }
    }

    /// Left half black, right half white, in 10 or 8 bits.
    fn halves(width: usize, height: usize, wide: bool) -> (Vec<u8>, Vec<u8>, usize) {
        let sample = |v: u16| if wide { (v << 6).to_le_bytes().to_vec() } else { vec![(v >> 2) as u8] };
        let row: Vec<u8> = (0..width).flat_map(|x| sample(if x < width / 2 { 64 } else { 940 })).collect();
        let chroma: Vec<u8> = (0..width).flat_map(|_| sample(512)).collect();
        let stride = row.len();
        (row.repeat(height), chroma.repeat(height / 2), stride)
    }

    #[test]
    fn a_picture_is_converted_and_fitted() {
        for (wide, colors) in [(false, SDR), (true, HLG), (true, PQ), (true, SDR)] {
            let (luma, chroma, stride) = halves(640, 360, wide);
            let planes = Planes { width: 640, height: 360, stride, luma: &luma, chroma: &chroma, wide };
            let mut converter = Converter::default();
            for size in [(640, 360), (320, 180), (31, 17)] {
                let out = converter.bgrx(&planes, colors, size).unwrap();
                assert_eq!(out.len(), size.0 * size.1 * 4);
                for row in out.chunks_exact(size.0 * 4) {
                    assert!(row[0] <= 2, "{colors:?} {size:?}: the left is black");
                    assert!(row[size.0 * 4 - 4] >= 250, "{colors:?} {size:?}: the right is white");
                }
            }
        }
    }

    #[test]
    fn a_picture_with_bytes_missing_is_refused() {
        let (luma, chroma, stride) = halves(64, 36, true);
        let whole = Planes { width: 64, height: 36, stride, luma: &luma, chroma: &chroma, wide: true };
        let mut converter = Converter::default();
        assert!(converter.bgrx(&whole, HLG, (64, 36)).is_some());
        for broken in [
            Planes { luma: &luma[..luma.len() - 1], ..whole },
            Planes { chroma: &chroma[1..], ..whole },
            Planes { stride: 64, ..whole },
            Planes { width: 0, ..whole },
            Planes { height: usize::MAX, ..whole },
        ] {
            assert!(converter.bgrx(&broken, HLG, (64, 36)).is_none());
        }
        assert!(converter.bgrx(&whole, HLG, (0, 36)).is_none());
    }

    #[test]
    fn big_pictures_are_fitted() {
        assert_eq!(fitted((3840, 2160), 1920), (1920, 1080));
        assert_eq!(fitted((2160, 3840), 1920), (1080, 1920));
        assert_eq!(fitted((1280, 720), 1920), (1280, 720));
        assert_eq!(fitted((8000, 3), 1920), (1920, 2));
        assert_eq!(fitted((0, 0), 1920), (0, 0));
    }
}
