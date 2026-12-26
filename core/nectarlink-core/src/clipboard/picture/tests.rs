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
