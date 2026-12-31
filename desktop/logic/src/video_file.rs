// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What an MP4 or MOV file says about its video: how it's turned, how many
//! bits a color has, and whether it's HDR. Phones film sideways and note the
//! turn in the file, and players that hand out decoded pictures leave both to
//! the app.
//!
//! The file comes from another device, so nothing in it is trusted: a length
//! only counts within the bytes that are really there, what's kept in memory
//! has a limit, and every step moves forward.

use std::io;

/// A file read in parts, from any place in it.
pub trait ReadAt {
    fn size(&self) -> u64;
    /// Fills `buf` with the bytes at `offset`, all of them or an error.
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()>;
}

impl ReadAt for &[u8] {
    fn size(&self) -> u64 {
        self.len() as u64
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let part = usize::try_from(offset)
            .ok()
            .and_then(|start| Some(start..start.checked_add(buf.len())?))
            .and_then(|range| self.get(range))
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        buf.copy_from_slice(part);
        Ok(())
    }
}

/// Why a file can't be read as an MP4.
#[derive(Debug)]
pub enum Problem {
    /// Its bytes couldn't be read.
    Io(io::Error),
    /// It's another kind of file.
    NotMp4,
    /// It is one, but it's cut short or contradicts itself.
    Broken(&'static str),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::Io(e) => write!(f, "{e}"),
            Problem::NotMp4 => write!(f, "not an MP4 or MOV file"),
            Problem::Broken(what) => write!(f, "a broken MP4 file: {what}"),
        }
    }
}

impl std::error::Error for Problem {}

impl From<io::Error> for Problem {
    fn from(e: io::Error) -> Self {
        Problem::Io(e)
    }
}

/// The video formats phones film and save in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
    Av1,
    /// Another one, by the four letters it has in the file.
    Other([u8; 4]),
}

/// How a picture's numbers turn into light.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Transfer {
    #[default]
    Sdr,
    /// Hybrid log-gamma, what most phones film HDR in.
    Hlg,
    /// Perceptual quantizer: HDR10, HDR10+ and Dolby Vision.
    Pq,
}

/// The colors a file names (its `colr` box).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Colors {
    pub transfer: Transfer,
    pub bt601: bool,
    pub bt2020: bool,
    pub full_range: bool,
}

/// The first video track of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub codec: Codec,
    /// The size its pictures are stored in, before they're turned.
    pub width: u32,
    pub height: u32,
    /// Quarter turns clockwise to show them upright, 0 to 3.
    pub turns: u8,
    /// Bits a color.
    pub depth: u8,
    /// `None` when the file doesn't name them.
    pub colors: Option<Colors>,
}

/// The most boxes looked through for the index.
const MAX_BOXES: usize = 4096;
/// The biggest index read: a day of video has a smaller one.
const MAX_INDEX: u64 = 64 << 20;
/// How much of the index is read at a time, so memory follows what's there.
const PIECE: usize = 1 << 20;

/// What `file` says about its first video track; `None` when it has none.
pub fn look(file: &mut impl ReadAt) -> Result<Option<Look>, Problem> {
    let moov = index(file)?;
    Ok(boxes(&moov).filter(|(kind, _)| kind == b"trak").find_map(|(_, trak)| video(trak)))
}

/// The body of the file's `moov` box, wherever in the file it is.
pub(crate) fn index(file: &mut impl ReadAt) -> Result<Vec<u8>, Problem> {
    let end = file.size();
    let mut at = 0u64;
    for count in 0..MAX_BOXES {
        if end.saturating_sub(at) < 8 {
            break;
        }
        let mut head = [0u8; 8];
        file.read_at(at, &mut head)?;
        let [s0, s1, s2, s3, kind @ ..] = head;
        if count == 0
            && !matches!(&kind, b"ftyp" | b"moov" | b"mdat" | b"free" | b"skip" | b"wide" | b"pnot" | b"uuid")
        {
            return Err(Problem::NotMp4);
        }
        let (header, size) = match u32::from_be_bytes([s0, s1, s2, s3]) {
            // To the end of the file.
            0 => (8, end - at),
            1 => {
                let mut big = [0u8; 8];
                file.read_at(at + 8, &mut big)?;
                (16, u64::from_be_bytes(big))
            }
            size => (8, u64::from(size)),
        };
        if size < header {
            return Err(Problem::Broken("a box smaller than its header"));
        }
        let next = at.checked_add(size).filter(|next| *next <= end);
        if &kind == b"moov" {
            let next = next.ok_or(Problem::Broken("its index is cut off"))?;
            return body(file, at + header, next);
        }
        at = next.ok_or(Problem::Broken("it has no index"))?;
    }
    Err(Problem::Broken("it has no index"))
}

fn body(file: &mut impl ReadAt, mut at: u64, end: u64) -> Result<Vec<u8>, Problem> {
    if end - at > MAX_INDEX {
        return Err(Problem::Broken("its index is too big"));
    }
    let mut out = Vec::new();
    while at < end {
        let piece = (end - at).min(PIECE as u64) as usize;
        let have = out.len();
        out.resize(have + piece, 0);
        file.read_at(at, &mut out[have..])?;
        at += piece as u64;
    }
    Ok(out)
}

/// The boxes in `bytes`, by kind, ending at the first that doesn't fit.
pub(crate) fn boxes(bytes: &[u8]) -> Boxes<'_> {
    Boxes(bytes)
}

pub(crate) struct Boxes<'a>(&'a [u8]);

impl<'a> Iterator for Boxes<'a> {
    type Item = ([u8; 4], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let rest = std::mem::take(&mut self.0);
        let kind: [u8; 4] = rest.get(4..8)?.try_into().ok()?;
        let (header, size) = match u32_at(rest, 0)? {
            0 => (8, rest.len()),
            1 => {
                let big: [u8; 8] = rest.get(8..16)?.try_into().ok()?;
                (16, usize::try_from(u64::from_be_bytes(big)).ok()?)
            }
            size => (8, size as usize),
        };
        // At least the header is taken each time, so this ends.
        let inner = rest.get(header..size)?;
        self.0 = &rest[size..];
        Some((kind, inner))
    }
}

pub(crate) fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

pub(crate) fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// The first box down `path` from `bytes`.
pub(crate) fn child<'a>(bytes: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(bytes, |bytes, wanted| {
        boxes(bytes).find(|(kind, _)| kind == *wanted).map(|(_, inner)| inner)
    })
}

/// The look of a track, if it's a video with a format of its own.
pub(crate) fn video(trak: &[u8]) -> Option<Look> {
    let mdia = child(trak, &[b"mdia"])?;
    if child(mdia, &[b"hdlr"])?.get(8..12)? != b"vide" {
        return None;
    }
    let formats = child(mdia, &[b"minf", b"stbl", b"stsd"])?;
    let (kind, format) = boxes(formats.get(8..)?).next()?;
    let codec = match &kind {
        b"avc1" | b"avc3" => Codec::H264,
        b"hvc1" | b"hev1" | b"dvh1" | b"dvhe" => Codec::Hevc,
        b"av01" => Codec::Av1,
        _ => Codec::Other(kind),
    };
    // Past the fixed fields: what the decoder needs, and the colors.
    let details = format.get(78..)?;
    Some(Look {
        codec,
        width: u16_at(format, 24)?.into(),
        height: u16_at(format, 26)?.into(),
        turns: child(trak, &[b"tkhd"]).and_then(turns).unwrap_or(0),
        depth: depth(codec, details).unwrap_or(8),
        colors: child(details, &[b"colr"]).and_then(colors),
    })
}

/// Quarter turns clockwise, from a `tkhd` box's matrix. Anything else a
/// matrix can do (slants, mirrors) isn't what a camera writes: not turned.
fn turns(tkhd: &[u8]) -> Option<u8> {
    let matrix = if *tkhd.first()? == 1 { 52 } else { 40 };
    let part = |i: usize| u32_at(tkhd, matrix + 4 * i).map(|v| (v as i32).signum());
    Some(match (part(0)?, part(1)?, part(3)?, part(4)?) {
        (0, 1, -1, 0) => 1,
        (-1, 0, 0, -1) => 2,
        (0, -1, 1, 0) => 3,
        _ => 0,
    })
}

/// Bits a color, from what the file keeps for the decoder.
fn depth(codec: Codec, details: &[u8]) -> Option<u8> {
    match codec {
        Codec::H264 => {
            // The profiles with more than 8 bits: High 10, 4:2:2 and 4:4:4.
            let profile = *child(details, &[b"avcC"])?.get(1)?;
            Some(if matches!(profile, 110 | 122 | 244) { 10 } else { 8 })
        }
        Codec::Hevc => Some(8 + (child(details, &[b"hvcC"])?.get(17)? & 7)),
        Codec::Av1 => Some(if child(details, &[b"av1C"])?.get(2)? & 0x40 != 0 { 10 } else { 8 }),
        Codec::Other(_) => None,
    }
}

/// A `colr` box, in MP4's form or QuickTime's. Its numbers are H.273's.
fn colors(colr: &[u8]) -> Option<Colors> {
    let full_range = match colr.get(..4)? {
        b"nclx" => colr.get(10)? & 0x80 != 0,
        b"nclc" => false,
        _ => return None,
    };
    Some(Colors {
        transfer: match u16_at(colr, 6)? {
            16 => Transfer::Pq,
            18 => Transfer::Hlg,
            _ => Transfer::Sdr,
        },
        bt601: matches!(u16_at(colr, 8)?, 5 | 6),
        bt2020: matches!(u16_at(colr, 8)?, 9 | 10),
        full_range,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = (body.len() as u32 + 8).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    fn tkhd(matrix: [i32; 4]) -> Vec<u8> {
        let mut body = vec![0u8; 84];
        for (at, v) in [0, 1, 3, 4].into_iter().zip(matrix) {
            body[40 + 4 * at..44 + 4 * at].copy_from_slice(&(v * 0x1_0000).to_be_bytes());
        }
        bx(b"tkhd", &body)
    }

    fn track(matrix: [i32; 4], kind: &[u8; 4], details: &[u8]) -> Vec<u8> {
        let mut format = vec![0u8; 78];
        format[24..26].copy_from_slice(&1920u16.to_be_bytes());
        format[26..28].copy_from_slice(&1080u16.to_be_bytes());
        format.extend_from_slice(details);
        let mut stsd = vec![0, 0, 0, 0, 0, 0, 0, 1];
        stsd.extend(bx(kind, &format));
        let minf = bx(b"minf", &bx(b"stbl", &bx(b"stsd", &stsd)));
        let hdlr = bx(b"hdlr", b"\0\0\0\0\0\0\0\0vide\0\0\0\0\0\0\0\0\0\0\0\0\0");
        let mdia = bx(b"mdia", &[hdlr, minf].concat());
        bx(b"trak", &[tkhd(matrix), mdia].concat())
    }

    const UPRIGHT: [i32; 4] = [1, 0, 0, 1];

    fn hvcc(depth: u8) -> Vec<u8> {
        let mut body = vec![0u8; 23];
        body[17] = 0xF8 | (depth - 8);
        bx(b"hvcC", &body)
    }

    fn colr(transfer: u16, matrix: u16) -> Vec<u8> {
        let mut body = b"nclx\0\x09".to_vec();
        body.extend(transfer.to_be_bytes());
        body.extend(matrix.to_be_bytes());
        body.push(0);
        bx(b"colr", &body)
    }

    fn sound() -> Vec<u8> {
        bx(b"trak", &bx(b"mdia", &bx(b"hdlr", b"\0\0\0\0\0\0\0\0soun\0\0\0\0\0\0\0\0\0\0\0\0\0")))
    }

    fn file(tracks: &[u8]) -> Vec<u8> {
        [bx(b"ftyp", b"isom\0\0\0\0"), bx(b"mdat", &[7; 5000]), bx(b"moov", tracks)].concat()
    }

    #[test]
    fn a_portrait_hdr_video_says_so() {
        let details = [hvcc(10), colr(18, 9)].concat();
        let bytes = file(&[sound(), track([0, 1, -1, 0], b"hvc1", &details)].concat());
        let look = look(&mut bytes.as_slice()).unwrap().unwrap();
        assert_eq!((look.codec, look.width, look.height), (Codec::Hevc, 1920, 1080));
        assert_eq!((look.turns, look.depth), (1, 10));
        assert_eq!(look.colors, Some(Colors { transfer: Transfer::Hlg, bt2020: true, ..Default::default() }));
    }

    /// The clips the players are tested with, as FFmpeg and Apple write them,
    /// with the index at the end.
    #[test]
    fn real_files() {
        macro_rules! clip {
            ($name:literal) => {
                include_bytes!(concat!("../../app/src/video_player/testdata/", $name)).as_slice()
            };
        }
        for (mut bytes, codec, turns, depth, transfer) in [
            (clip!("portrait-h264.mp4"), Codec::H264, 1, 8, Transfer::Sdr),
            (clip!("portrait-hevc.mp4"), Codec::Hevc, 1, 8, Transfer::Sdr),
            (clip!("hlg-hevc.mp4"), Codec::Hevc, 0, 10, Transfer::Hlg),
            (clip!("pq-hevc.mp4"), Codec::Hevc, 0, 10, Transfer::Pq),
            // As an iPhone writes them.
            (clip!("iphone-h264.mov"), Codec::H264, 1, 8, Transfer::Sdr),
            (clip!("iphone-hlg.mov"), Codec::Hevc, 1, 10, Transfer::Hlg),
        ] {
            let look = look(&mut bytes).unwrap().unwrap();
            assert_eq!((look.codec, look.width, look.height), (codec, 320, 180));
            assert_eq!((look.turns, look.depth), (turns, depth));
            let colors = look.colors.unwrap();
            assert_eq!((colors.transfer, colors.bt2020), (transfer, depth == 10));
        }
    }

    #[test]
    fn every_way_a_phone_is_held() {
        for (matrix, turns) in [
            (UPRIGHT, 0),
            ([0, 1, -1, 0], 1),
            ([-1, 0, 0, -1], 2),
            ([0, -1, 1, 0], 3),
            // Mirrored, and nothing at all: left as they are.
            ([-1, 0, 0, 1], 0),
            ([0, 0, 0, 0], 0),
        ] {
            let bytes = file(&track(matrix, b"avc1", &bx(b"avcC", &[1, 100, 0, 30])));
            let look = look(&mut bytes.as_slice()).unwrap().unwrap();
            assert_eq!(look.turns, turns, "{matrix:?}");
            assert_eq!((look.codec, look.depth, look.colors), (Codec::H264, 8, None));
        }
    }

    #[test]
    fn a_file_without_a_video_and_another_kind_of_file() {
        assert!(look(&mut file(&sound()).as_slice()).unwrap().is_none());
        assert!(matches!(look(&mut [0x1A, 0x45, 0xDF, 0xA3].repeat(20).as_slice()), Err(Problem::NotMp4)));
        assert!(matches!(look(&mut [].as_slice()), Err(Problem::Broken(_))));
    }

    #[test]
    fn sizes_a_file_makes_up_are_not_believed() {
        // A box as big as the number allows, an empty one, one that would
        // wrap around, and an index longer than the file.
        let huge = |size: u64| {
            let mut out = bx(b"ftyp", b"isom");
            out.extend(1u32.to_be_bytes());
            out.extend(b"moov");
            out.extend(size.to_be_bytes());
            out.extend([0; 64]);
            out
        };
        for size in [0, 8, 15, 100_000, u64::MAX, u64::MAX - 8] {
            assert!(matches!(look(&mut huge(size).as_slice()), Err(Problem::Broken(_))), "{size}");
        }
        // The same inside the index: what's left of it isn't looked at.
        for size in [2u32, 7, 9, u32::MAX] {
            let mut inside = bx(b"free", &[]);
            inside.extend(size.to_be_bytes());
            inside.extend(b"trak");
            assert!(look(&mut file(&inside).as_slice()).unwrap().is_none(), "{size}");
        }
    }

    /// Reports a size with nothing behind it, as a file that shrank does.
    struct Claims(u64);

    impl ReadAt for Claims {
        fn size(&self) -> u64 {
            self.0
        }

        fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
            buf.fill(0);
            if offset == 0 {
                buf[..4].copy_from_slice(&(MAX_INDEX as u32).to_be_bytes());
                buf[4..8].copy_from_slice(b"moov");
                return Ok(());
            }
            Err(io::ErrorKind::UnexpectedEof.into())
        }
    }

    #[test]
    fn an_index_that_isnt_there_costs_one_piece_at_most() {
        assert!(matches!(look(&mut Claims(u64::MAX)), Err(Problem::Io(_))));
    }

    #[test]
    fn many_boxes_end_somewhere() {
        let bytes = bx(b"free", &[]).repeat(MAX_BOXES * 2);
        assert!(matches!(look(&mut bytes.as_slice()), Err(Problem::Broken(_))));
    }

    #[test]
    fn cut_or_garbled_files_never_panic() {
        let whole = file(&track([0, 1, -1, 0], b"hvc1", &[hvcc(10), colr(16, 9)].concat()));
        for end in 0..whole.len() {
            let _ = look(&mut &whole[..end]);
        }
        // Every byte of the headers and the index, changed a few ways.
        for at in (0..32).chain(5000..whole.len()) {
            for value in [0, 1, 0x7F, 0xFF] {
                let mut bytes = whole.clone();
                bytes[at] = value;
                let _ = look(&mut bytes.as_slice());
            }
        }
    }
}
