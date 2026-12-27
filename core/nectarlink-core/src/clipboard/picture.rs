// SPDX-License-Identifier: MPL-2.0
//! What a picture shows, so it's recognized in whatever file it comes back.
//!
//! A picture that went through a clipboard is seldom the same bytes: Windows
//! keeps a bitmap, clipboard tools write their own PNG or JPEG, and some drop
//! the transparency. So [`Picture`] keeps, next to the size, how bright each
//! block of 8 × 8 pixels is (a byte), and for each cell of a coarse grid the
//! average colour and hashes of its pixels: about 75 KB for a 1080p screenshot,
//! and never the picture itself. It's read row by row, so the unpacked picture
//! isn't in memory as a whole either (but for the rare files that can't be read
//! that way, which have a lower limit).

use std::io::Cursor;

use zune_jpeg::{
    JpegDecoder, ScanlineReadStatus,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

/// The most cells along each side.
const GRID: usize = 32;
/// The fewest pixels along a cell's side (a smaller picture is one cell).
const CELL: usize = 32;
/// The side of a block of brightness, in pixels: what JPEG works in.
const BLOCK: usize = 8;
/// How much saving a picture as a JPEG of low quality changes a block's
/// brightness or a cell's average colour at most, in 255ths: coloured text on
/// white comes to 10.
const RESAVED: u32 = 12;
/// The same for a cell of one colour, which stays that but for rounding.
const RESAVED_FLAT: u32 = 2;
/// How much rounding a soft edge changes either, in 255ths.
const ROUNDED: u32 = 1;
/// The most pixels read: a little over an 8K screen's. A larger picture is
/// known by its bytes only.
const MAX_PIXELS: usize = 36_000_000;
/// The same for a file that has to be unpacked as a whole: an interlaced PNG
/// or a progressive JPEG.
const MAX_PIXELS_AT_ONCE: usize = 16_000_000;
/// The widest picture read, since a row is in memory as a whole: as wide as eight 4K
/// screens side by side. The height has no limit of its own: a screenshot of a long
/// page is very high.
const MAX_WIDTH: usize = 32_768;

/// The most a smaller copy of a picture differs in brightness, in 255ths: in any
/// part of it, and on average over all parts.
const SHRUNK: f32 = 6.0;
const SHRUNK_AVERAGE: f32 = 1.5;
/// The fewest parts that say anything about a smaller copy, and how much they
/// have to differ among themselves.
const SHRUNK_PARTS: usize = 8;
const SHRUNK_CONTRAST: f32 = 12.0;

/// The pixels of one cell.
#[derive(Debug, Clone, Copy, Default)]
struct Cell {
    hash: u64,
    /// Red, green and blue, added up.
    sum: [u32; 3],
    pixels: u32,
    first: [u8; 3],
    /// Not all one colour.
    varied: bool,
    /// Has pixels that aren't opaque.
    soft: bool,
    /// In a picture with transparency: the hash of the opaque pixels alone, which
    /// are the same whatever the picture is on. 0 when there are none.
    solid: u64,
}

/// A picture over one backdrop.
#[derive(Debug, Clone)]
struct Look {
    cells: Vec<Cell>,
    /// How bright each block is, 0 to 255.
    blocks: Vec<u8>,
    /// The brightness and number of pixels so far, for each block of the row
    /// of blocks being read. Empty once the picture is read.
    reading: Vec<(u32, u32)>,
}

impl Look {
    fn add(&mut self, cell: usize, block: usize, rgb: [u8; 3]) {
        self.cells[cell].add(rgb);
        let [red, green, blue] = rgb.map(u32::from);
        let (brightness, pixels) = &mut self.reading[block];
        *brightness += (red * 77 + green * 150 + blue * 29) >> 8;
        *pixels += 1;
    }

    /// The row of blocks being read is complete.
    fn end_blocks(&mut self) {
        for (brightness, pixels) in &mut self.reading {
            self.blocks.push(((*brightness + *pixels / 2) / (*pixels).max(1)) as u8);
            (*brightness, *pixels) = (0, 0);
        }
    }
}

impl Cell {
    fn add(&mut self, rgb: [u8; 3]) {
        if self.pixels == 0 {
            self.first = rgb;
        } else if self.first != rgb {
            self.varied = true;
        }
        self.pixels += 1;
        for (sum, value) in self.sum.iter_mut().zip(rgb) {
            *sum += u32::from(value);
        }
        self.hash = mixed(self.hash, rgb);
    }

    /// Notes how opaque a pixel is, in a picture with transparency.
    fn add_opacity(&mut self, rgb: [u8; 3], alpha: u8) {
        if alpha == u8::MAX {
            self.solid = mixed(self.solid, rgb);
        } else {
            self.soft = true;
        }
    }
}

/// The hash of some pixels and one more.
fn mixed(hash: u64, rgb: [u8; 3]) -> u64 {
    let pixel = u64::from(u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 1]));
    (hash.rotate_left(5) ^ pixel).wrapping_mul(0x517c_c1b7_2722_0a95)
}

/// What a picture shows (see the module).
#[derive(Debug)]
pub(crate) struct Picture {
    width: usize,
    height: usize,
    /// An opaque picture has one. One with transparency has three: over black,
    /// over white, and with its transparency ignored, which is what it can come
    /// back as.
    looks: Vec<Look>,
}

impl Picture {
    /// Reads a PNG or JPEG file. `None` when it's neither, damaged, or too large.
    pub(crate) fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            read_png(bytes)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            read_jpeg(bytes)
        } else {
            None
        }
    }

    /// Whether both show the same picture. Saving it again as a JPEG, or
    /// without its transparency, doesn't make it another one; an edit does, even
    /// a small one, such as the next digit of a clock in a screenshot (unless
    /// one of the two was also saved another way: that hides a small edit).
    pub(crate) fn shows_same(&self, other: &Self) -> bool {
        if (self.width, self.height) != (other.width, other.height) {
            return false;
        }
        match (self.looks.as_slice(), other.looks.as_slice()) {
            // Both are opaque, or one of them lost its transparency.
            ([opaque], looks) | (looks, [opaque]) => looks.iter().any(|look| alike(opaque, look)),
            // The same over black and over white: the same colours, as transparent.
            (looks, others) => looks.iter().zip(others).take(2).all(|(a, b)| alike(a, b)),
        }
    }

    /// Whether this is `original` made smaller, as Windows' Phone Link does with a
    /// picture over 1 MB. That can't tell a small edit, so it's only for the smaller
    /// one coming after the larger.
    pub(crate) fn is_smaller_copy_of(&self, original: &Self) -> bool {
        if self.width >= original.width || self.height >= original.height {
            return false;
        }
        // The same shape, to a pixel.
        let across = self.width * original.height;
        let down = self.height * original.width;
        if across.abs_diff(down) > original.width.max(original.height) {
            return false;
        }
        self.looks
            .iter()
            .any(|look| original.looks.iter().any(|other| shrunk((self, look), (original, other))))
    }

    /// How bright each of `columns` × `rows` equal parts of a look is.
    fn brightness(&self, look: &Look, columns: usize, rows: usize) -> Vec<f32> {
        let (across, down) = (shares(self.width, columns), shares(self.height, rows));
        let mut parts = vec![0f32; columns * rows];
        for (blocks, in_rows) in look.blocks.chunks_exact(across.len()).zip(&down) {
            for (&brightness, in_columns) in blocks.iter().zip(&across) {
                for &(row, height) in in_rows {
                    for &(column, width) in in_columns {
                        parts[row * columns + column] += f32::from(brightness) * width * height;
                    }
                }
            }
        }
        parts
    }
}

/// Whether `small` is `large` made smaller, by how bright its parts are.
fn shrunk(small: (&Picture, &Look), large: (&Picture, &Look)) -> bool {
    // Parts of a few blocks: where a block is on two parts, how bright each of
    // its halves is isn't known.
    let parts = |length: usize| (blocks(length) / 4).clamp(1, 16);
    let (columns, rows) = (parts(small.0.width), parts(small.0.height));
    if columns * rows < SHRUNK_PARTS {
        return false;
    }
    let small = small.0.brightness(small.1, columns, rows);
    let large = large.0.brightness(large.1, columns, rows);
    let (darkest, brightest) =
        small.iter().fold((f32::MAX, f32::MIN), |(low, high), part| (low.min(*part), high.max(*part)));
    let (mut most, mut all) = (0f32, 0f32);
    for (a, b) in small.iter().zip(&large) {
        let difference = (a - b).abs();
        most = most.max(difference);
        all += difference;
    }
    brightest - darkest >= SHRUNK_CONTRAST && most <= SHRUNK && all <= SHRUNK_AVERAGE * small.len() as f32
}

/// For each block along a side of `length` pixels, the parts it's in (of `parts`
/// equal ones) and how much of each part it is.
fn shares(length: usize, parts: usize) -> Vec<Vec<(usize, f32)>> {
    let last = blocks(length) - 1;
    (0..=last)
        .map(|block| {
            // In pixels times `parts`, where a part is `length` long.
            let from = block * BLOCK * parts;
            let end = if block == last { length } else { (block + 1) * BLOCK };
            let to = end * parts;
            (from / length..to.div_ceil(length))
                .map(|part| {
                    let share = to.min((part + 1) * length) - from.max(part * length);
                    (part, share as f32 / length as f32)
                })
                .collect()
        })
        .collect()
}

/// Whether two looks of the same size are of one picture.
///
/// Brightness and colour alone can't tell: one digit changes less than a JPEG
/// does. But saving a picture again changes it nearly everywhere, and an edit
/// leaves most of it as it was, to the pixel. Soft edges can also be rounded
/// differently, which never changes an opaque pixel: so those are counted apart too.
fn alike(a: &Look, b: &Look) -> bool {
    let (mut touched, mut untouched) = (0usize, 0usize);
    let (mut solid_touched, mut solid_untouched) = (0usize, 0usize);
    let mut only_rounding = true;
    for (a, b) in a.cells.iter().zip(&b.cells) {
        // Where only one has soft pixels, which of the other's were opaque isn't known.
        if a.soft == b.soft {
            let (a_solid, b_solid) = if a.soft { (a.solid, b.solid) } else { (a.hash, b.hash) };
            if a_solid != b_solid {
                solid_touched += 1;
            } else if a_solid != 0 {
                solid_untouched += usize::from(a.varied);
            }
        }
        if a.hash == b.hash {
            untouched += usize::from(a.varied);
            continue;
        }
        touched += 1;
        let limit = if a.varied || b.varied { RESAVED } else { RESAVED_FLAT };
        for (a_sum, b_sum) in a.sum.iter().zip(b.sum) {
            let difference = a_sum.abs_diff(b_sum);
            if difference > limit * a.pixels {
                return false;
            }
            only_rounding &= difference <= ROUNDED * a.pixels;
        }
    }
    for (a, b) in a.blocks.iter().zip(&b.blocks) {
        let difference = u32::from(a.abs_diff(*b));
        if difference > RESAVED {
            return false;
        }
        only_rounding &= difference <= ROUNDED;
    }
    if solid_touched == 0 {
        touched == 0 || only_rounding || touched > untouched
    } else {
        touched > untouched && solid_touched > solid_untouched
    }
}

/// Takes a picture's rows, top to bottom.
struct Rows {
    width: usize,
    height: usize,
    /// The columns of cells and blocks each pixel of a row is in.
    columns_of: Vec<(u32, u32)>,
    cell_columns: usize,
    cell_rows: usize,
    block_rows: usize,
    y: usize,
    looks: Vec<Look>,
}

/// How many cells a side of `length` pixels has.
fn cells(length: usize) -> usize {
    (length / CELL).clamp(1, GRID)
}

/// How many blocks a side of `length` pixels has: whole ones, the last with what's left over.
fn blocks(length: usize) -> usize {
    (length / BLOCK).max(1)
}

impl Rows {
    fn new(width: usize, height: usize, max_pixels: usize) -> Option<Self> {
        if width == 0 || height == 0 || width > MAX_WIDTH {
            return None;
        }
        // A side shorter than a block still takes a whole one.
        if width.max(BLOCK).checked_mul(height.max(BLOCK))? > max_pixels {
            return None;
        }
        let (cell_columns, cell_rows) = (cells(width), cells(height));
        let (block_columns, block_rows) = (blocks(width), blocks(height));
        let columns_of = (0..width)
            .map(|x| ((x * cell_columns / width) as u32, (x / BLOCK).min(block_columns - 1) as u32))
            .collect();
        let look = Look {
            cells: vec![Cell::default(); cell_columns * cell_rows],
            blocks: Vec::with_capacity(block_columns * block_rows),
            reading: vec![(0, 0); block_columns],
        };
        Some(Self { width, height, columns_of, cell_columns, cell_rows, block_rows, y: 0, looks: vec![look] })
    }

    /// The row of blocks the pixel row `y` is in.
    fn block_row(&self, y: usize) -> usize {
        (y / BLOCK).min(self.block_rows - 1)
    }

    /// Adds a row of gray, gray and alpha, RGB or RGBA pixels, by `channels`.
    fn add(&mut self, row: &[u8], channels: usize) {
        if self.y >= self.height {
            return;
        }
        let has_alpha = matches!(channels, 2 | 4);
        if has_alpha
            && self.looks.len() == 1
            && row.chunks_exact(channels).any(|pixel| pixel[channels - 1] != u8::MAX)
        {
            // Opaque so far: it looked the same over everything.
            for cell in &mut self.looks[0].cells {
                cell.solid = cell.hash;
            }
            let so_far = self.looks[0].clone();
            self.looks.extend([so_far.clone(), so_far]);
        }
        let first_cell = self.y * self.cell_rows / self.height * self.cell_columns;
        for (pixel, &(cell, block)) in row.chunks_exact(channels).zip(&self.columns_of) {
            let (rgb, alpha) = match *pixel {
                [gray] => ([gray; 3], u8::MAX),
                [gray, alpha] => ([gray; 3], alpha),
                [r, g, b] => ([r, g, b], u8::MAX),
                [r, g, b, alpha] => ([r, g, b], alpha),
                _ => return,
            };
            let (cell, block) = (first_cell + cell as usize, block as usize);
            match self.looks.as_mut_slice() {
                [black, white, ignored] => {
                    black.add(cell, block, over(rgb, alpha, 0));
                    white.add(cell, block, over(rgb, alpha, u8::MAX));
                    ignored.add(cell, block, rgb);
                    for look in [black, white, ignored] {
                        look.cells[cell].add_opacity(rgb, alpha);
                    }
                }
                looks => looks[0].add(cell, block, rgb),
            }
        }
        self.y += 1;
        if self.y == self.height || self.block_row(self.y) != self.block_row(self.y - 1) {
            self.looks.iter_mut().for_each(Look::end_blocks);
        }
    }

    fn finish(mut self) -> Option<Picture> {
        for look in &mut self.looks {
            look.reading = Vec::new();
            look.blocks.shrink_to_fit();
        }
        (self.y == self.height).then_some(Picture {
            width: self.width,
            height: self.height,
            looks: self.looks,
        })
    }
}

/// A pixel on a `backdrop` of black (0) or white (255).
fn over(rgb: [u8; 3], alpha: u8, backdrop: u8) -> [u8; 3] {
    let (alpha, rest) = (u32::from(alpha), u32::from(u8::MAX - alpha));
    rgb.map(|value| ((u32::from(value) * alpha + u32::from(backdrop) * rest + 127) / 255) as u8)
}

fn read_png(bytes: &[u8]) -> Option<Picture> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = reader.info().size();
    let (width, height) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
    let channels = reader.output_color_type().0.samples();
    if reader.info().interlaced {
        let mut rows = Rows::new(width, height, MAX_PIXELS_AT_ONCE)?;
        let mut pixels = vec![0; reader.output_buffer_size()?];
        let frame = reader.next_frame(&mut pixels).ok()?;
        for row in pixels[..frame.buffer_size()].chunks_exact(frame.line_size) {
            rows.add(row, channels);
        }
        return rows.finish();
    }
    let mut rows = Rows::new(width, height, MAX_PIXELS)?;
    while rows.y < height {
        rows.add(reader.next_row().ok()??.data(), channels);
    }
    rows.finish()
}

fn read_jpeg(bytes: &[u8]) -> Option<Picture> {
    // Its own limit for the height is lower than a screenshot of a long page.
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_max_width(MAX_WIDTH)
        .set_max_height(usize::from(u16::MAX));
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().ok()?;
    let (width, height) = decoder.dimensions()?;
    let max_pixels = if decoder.buffers_all_coefficients()? { MAX_PIXELS_AT_ONCE } else { MAX_PIXELS };
    let mut rows = Rows::new(width, height, max_pixels)?;
    let mut scanlines = decoder.scanline_output();
    let stride = width * 3;
    let mut buffer = vec![0; stride * 16];
    loop {
        match scanlines.read_scanlines(&mut buffer, stride).ok()? {
            ScanlineReadStatus::RowsProcessed { rows: read } if read > 0 => {
                for row in buffer.chunks_exact(stride).take(read) {
                    rows.add(row, 3);
                }
            }
            ScanlineReadStatus::Complete => return rows.finish(),
            _ => return None,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
