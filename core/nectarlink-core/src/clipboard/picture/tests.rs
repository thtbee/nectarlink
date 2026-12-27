// SPDX-License-Identifier: MPL-2.0

use super::*;

/// A picture with a photo's half and an app's half, as a PNG.
pub(crate) const COPIED: &[u8] = include_bytes!("../../../tests/fixtures/pictures/copied.png");
/// The same, saved as a JPEG (quality 75), and that JPEG saved as a PNG.
pub(crate) const AS_JPEG: &[u8] = include_bytes!("../../../tests/fixtures/pictures/copied.jpg");
const JPEG_AS_PNG: &[u8] = include_bytes!("../../../tests/fixtures/pictures/copied-jpg.png");
/// It at 61 % of its size.
const SMALLER: &[u8] = include_bytes!("../../../tests/fixtures/pictures/copied-smaller.png");
/// The same but for one digit of its clock.
pub(crate) const A_MINUTE_LATER: &[u8] =
    include_bytes!("../../../tests/fixtures/pictures/a-minute-later.png");

fn same(a: &[u8], b: &[u8]) -> bool {
    let (a, b) = (Picture::read(a).expect("a picture"), Picture::read(b).expect("a picture"));
    assert_eq!(a.shows_same(&b), b.shows_same(&a), "the order doesn't matter");
    a.shows_same(&b)
}

/// A PNG file of `pixels`.
fn png(width: usize, height: usize, color: png::ColorType, pixels: &[u8]) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width as u32, height as u32);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    // Not how the fixtures were saved.
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    writer.finish().unwrap();
    file
}

/// The RGB pixels of a fixture.
fn pixels(file: &[u8]) -> (usize, usize, Vec<u8>) {
    let mut reader = png::Decoder::new(Cursor::new(file)).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(frame.color_type, png::ColorType::Rgb);
    (frame.width as usize, frame.height as usize, pixels)
}

/// A round logo with a soft edge: RGBA.
fn logo(size: usize) -> Vec<u8> {
    let middle = size as f32 / 2.0;
    (0..size * size)
        .flat_map(|at| {
            let (x, y) = ((at % size) as f32 - middle, (at / size) as f32 - middle);
            let inside = ((middle * 0.8 - x.hypot(y)) / 6.0).clamp(0.0, 1.0);
            [200, (at % size) as u8, 40, (inside * 255.0) as u8]
        })
        .collect()
}

#[test]
fn a_picture_saved_again_is_the_same_picture() {
    let (width, height, rgb) = pixels(COPIED);
    let again = png(width, height, png::ColorType::Rgb, &rgb);
    assert_ne!(again, COPIED, "another file");
    assert!(same(COPIED, &again));
    // With an alpha channel nothing uses, as Windows' bitmaps have.
    let rgba: Vec<u8> = rgb.as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [r, g, b, 255]).collect();
    assert!(same(COPIED, &png(width, height, png::ColorType::Rgba, &rgba)));
}

#[test]
fn a_picture_that_became_a_jpeg_is_the_same_picture() {
    assert!(same(COPIED, AS_JPEG));
    assert!(same(COPIED, JPEG_AS_PNG));
    assert!(same(AS_JPEG, JPEG_AS_PNG));
}

#[test]
fn a_small_change_makes_another_picture() {
    assert!(!same(COPIED, A_MINUTE_LATER));
    // One pixel, a little: still not what saving it again does.
    let (width, height, mut rgb) = pixels(COPIED);
    let middle = (height / 2 * width + width / 4) * 3;
    rgb[middle] ^= 1;
    assert!(!same(COPIED, &png(width, height, png::ColorType::Rgb, &rgb)));
}

#[test]
fn a_slightly_other_colour_is_another_picture() {
    let swatch = |gray: u8| png(300, 300, png::ColorType::Grayscale, &vec![gray; 300 * 300]);
    assert!(same(&swatch(240), &swatch(240)));
    assert!(!same(&swatch(240), &swatch(244)));
}

#[test]
fn another_size_is_another_picture() {
    let gray = |width: usize, height: usize| {
        png(width, height, png::ColorType::Grayscale, &vec![90; width * height])
    };
    assert!(same(&gray(100, 50), &gray(100, 50)));
    assert!(!same(&gray(100, 50), &gray(50, 100)));
}

#[test]
fn a_picture_made_smaller_is_known_by_the_original() {
    let read = |file: &[u8]| Picture::read(file).expect("a picture");
    let (original, smaller) = (read(COPIED), read(SMALLER));
    assert!(smaller.is_smaller_copy_of(&original));
    assert!(smaller.is_smaller_copy_of(&read(AS_JPEG)));
    assert!(!original.is_smaller_copy_of(&smaller), "a larger one is a new copy");
    assert!(!original.is_smaller_copy_of(&original));

    // Another picture of the same shape: this one upside down.
    let (width, height, rgb) = pixels(COPIED);
    let turned: Vec<u8> = rgb.chunks_exact(width * 3).rev().flatten().copied().collect();
    assert!(!smaller.is_smaller_copy_of(&read(&png(width, height, png::ColorType::Rgb, &turned))));
    // One colour says too little.
    let gray = |width: usize, height: usize| {
        read(&png(width, height, png::ColorType::Grayscale, &vec![90; width * height]))
    };
    assert!(!gray(200, 200).is_smaller_copy_of(&gray(400, 400)));
}

#[test]
fn a_blocks_shares_add_up() {
    for (length, parts) in [(195, 6), (320, 6), (8, 1), (1000, 16), (129, 4)] {
        let shares = shares(length, parts);
        assert_eq!(shares.len(), blocks(length));
        for part in 0..parts {
            let whole: f32 =
                shares.iter().flatten().filter(|(of, _)| *of == part).map(|(_, share)| share).sum();
            assert!((whole - 1.0).abs() < 1e-4, "{length} px, part {part}: {whole}");
        }
    }
}

#[test]
fn a_picture_without_its_transparency_is_the_same_picture() {
    let size = 96;
    let rgba = logo(size);
    let file = png(size, size, png::ColorType::Rgba, &rgba);
    let flat = |backdrop: Option<u8>| {
        let rgb: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[r, g, b, alpha]| backdrop.map_or([r, g, b], |on| over([r, g, b], alpha, on)))
            .collect();
        png(size, size, png::ColorType::Rgb, &rgb)
    };
    assert!(same(&file, &file));
    assert!(same(&file, &flat(Some(0))), "on black");
    assert!(same(&file, &flat(Some(255))), "on white");
    assert!(same(&file, &flat(None)), "with its transparency ignored");
    assert!(!same(&flat(Some(0)), &flat(Some(255))), "but those are two opaque pictures");

    // The colours of what can't be seen don't matter; how transparent it is does.
    let cleared: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, alpha]| if alpha == 0 { [0; 4] } else { [r, g, b, alpha] })
        .collect();
    assert!(same(&file, &png(size, size, png::ColorType::Rgba, &cleared)));
    let faint: Vec<u8> =
        rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, alpha]| [r, g, b, alpha / 2]).collect();
    assert!(!same(&file, &png(size, size, png::ColorType::Rgba, &faint)));
}

/// `rgba` as an app has it that keeps colours multiplied by their opacity, rounded down.
fn rounded(rgba: &[u8]) -> Vec<u8> {
    let through = |value: u8, alpha: u8| {
        let (value, alpha) = (u32::from(value), u32::from(alpha));
        let multiplied = value * alpha / 255;
        (multiplied * 255 + alpha / 2).checked_div(alpha).unwrap_or(0) as u8
    };
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, alpha]| [through(r, alpha), through(g, alpha), through(b, alpha), alpha])
        .collect()
}

#[test]
fn a_small_change_in_a_picture_with_transparency_makes_another_picture() {
    let size = 400;
    let rgba = logo(size);
    let file = |rgba: &[u8]| png(size, size, png::ColorType::Rgba, rgba);
    let original = file(&rgba);
    // One pixel, a little: in the middle, and near the edge, where some around it are soft.
    for (x, y) in [(200, 200), (200, 50)] {
        let at = (y * size + x) * 4;
        assert_eq!(rgba[at + 3], 255, "an opaque part");
        let mut edited = rgba.clone();
        edited[at] ^= 1;
        assert!(!same(&original, &file(&edited)), "at {x}, {y}");
        assert!(!same(&original, &file(&rounded(&edited))), "at {x}, {y}, and its edges rounded");
    }
    // Also when the edited one has no transparency any more.
    let mut edited = rgba.clone();
    edited[(200 * size + 200) * 4] ^= 1;
    let on_white: Vec<u8> = edited
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, alpha]| over([r, g, b], alpha, u8::MAX))
        .collect();
    assert!(!same(&original, &png(size, size, png::ColorType::Rgb, &on_white)));
}

#[test]
fn a_picture_with_its_soft_edges_rounded_is_the_same_picture() {
    for size in [96, 400] {
        let rgba = logo(size);
        let again = rounded(&rgba);
        let changed = |on: u8| {
            rgba.as_chunks::<4>().0.iter().zip(again.as_chunks::<4>().0).any(
                |(&[r, g, b, alpha], &[r2, g2, b2, _])| {
                    over([r, g, b], alpha, on) != over([r2, g2, b2], alpha, on)
                },
            )
        };
        assert!(changed(0) && changed(255), "it looks a little different");
        let file = |rgba: &[u8]| png(size, size, png::ColorType::Rgba, rgba);
        assert!(same(&file(&rgba), &file(&again)), "{size} px");
        // And on white, with what the rounding did to it.
        let on_white: Vec<u8> = again
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[r, g, b, alpha]| over([r, g, b], alpha, u8::MAX))
            .collect();
        assert!(same(&file(&rgba), &png(size, size, png::ColorType::Rgb, &on_white)), "{size} px, on white");
    }
}

/// A row is in memory as a whole, so a very wide picture isn't read. A high one is.
#[test]
fn a_very_wide_picture_is_known_by_its_bytes_only() {
    let line = |width: usize| png(width, 1, png::ColorType::Grayscale, &vec![0; width]);
    assert!(Picture::read(&line(MAX_WIDTH)).is_some());
    assert!(Picture::read(&line(MAX_WIDTH + 1)).is_none());
    assert!(Rows::new(32_000_000, 1, MAX_PIXELS).is_none());
    // Nor one so narrow that every eight pixels are a block of their own.
    assert!(Rows::new(1, MAX_PIXELS, MAX_PIXELS).is_none());
    assert!(Rows::new(1, MAX_PIXELS / BLOCK, MAX_PIXELS).is_some());
}

#[test]
fn a_screenshot_of_a_long_page_is_known_by_what_it_shows() {
    let (width, height) = (120, 20_000);
    let mut gray: Vec<u8> = (0..width * height).map(|at| (at % width + at / width / 7) as u8).collect();
    let file = png(width, height, png::ColorType::Grayscale, &gray);
    let rgb: Vec<u8> = gray.iter().flat_map(|&gray| [gray; 3]).collect();
    assert!(same(&file, &png(width, height, png::ColorType::Rgb, &rgb)), "saved another way");
    gray[height / 2 * width + width / 2] ^= 1;
    assert!(!same(&file, &png(width, height, png::ColorType::Grayscale, &gray)), "edited");
}

#[test]
fn nothing_is_kept_that_only_reading_needs() {
    let logo = png(96, 96, png::ColorType::Rgba, &logo(96));
    for file in [COPIED, AS_JPEG, logo.as_slice()] {
        let picture = Picture::read(file).expect("a picture");
        assert!(picture.looks.iter().all(|look| look.reading.capacity() == 0));
    }
}

#[test]
fn what_cant_be_read_is_no_picture() {
    assert!(Picture::read(b"").is_none());
    assert!(Picture::read(b"GIF89a").is_none());
    assert!(Picture::read(&COPIED[..COPIED.len() / 2]).is_none(), "a PNG cut short");
    assert!(Picture::read(&AS_JPEG[..200]).is_none(), "a JPEG cut short");
    // A size no one unpacks: only the header is looked at.
    assert!(Rows::new(20_000, 20_000, MAX_PIXELS).is_none());
    assert!(Rows::new(usize::MAX, 2, MAX_PIXELS).is_none());
    assert!(Rows::new(0, 5, MAX_PIXELS).is_none());
}

#[test]
fn a_large_picture_keeps_a_small_grid() {
    // An 8K screen's worth of one gray.
    let mut rows = Rows::new(7680, 4320, MAX_PIXELS).expect("8K is read");
    let row = vec![7; 7680];
    for _ in 0..4320 {
        rows.add(&row, 1);
    }
    let picture = rows.finish().expect("every row came");
    assert_eq!(picture.looks.len(), 1);
    assert_eq!(picture.looks[0].cells.len(), GRID * GRID);
    assert_eq!(picture.looks[0].blocks.len(), 960 * 540);
}
