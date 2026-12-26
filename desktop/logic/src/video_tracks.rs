// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Where in an MP4 or MOV file each picture and each piece of sound is, and
//! when it's due: what a player needs that has decoders but nothing to open
//! the file with (Linux).
//!
//! As in `video_file`, the file isn't trusted. Every table is read only as
//! far as its bytes go, a track has at most [`MAX_SAMPLES`], and a sample
//! that isn't wholly in the file makes the file a broken one.

use crate::video_file::{Codec, Look, Problem, ReadAt, boxes, child, index, u16_at, u32_at, video};

/// The most samples a track may have: nine hours at 60 pictures a second.
pub const MAX_SAMPLES: usize = 2_000_000;
/// The biggest sample: far above any picture a phone films.
const MAX_SAMPLE: u32 = 32 << 20;

/// One picture or piece of sound, as it's stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    pub offset: u64,
    pub size: u32,
    /// When it's shown, in microseconds; before 0 it's cut off.
    pub at_us: i64,
    /// A decoder can start here.
    pub key: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pictures {
    pub look: Look,
    /// In the order they're decoded in.
    pub samples: Vec<Sample>,
    /// What goes before each key sample, with start codes.
    setup: Vec<u8>,
    /// Bytes in the length before each part of a sample; 0 when there are no
    /// lengths (AV1).
    lengths: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sound {
    pub samples: Vec<Sample>,
    /// The AAC settings (AudioSpecificConfig).
    config: Vec<u8>,
}

/// A file's first video track and first sound track.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tracks {
    pub duration_us: i64,
    pub pictures: Option<Pictures>,
    pub sound: Option<Sound>,
    /// It has sound, but not in AAC.
    pub other_sound: bool,
}

/// Reads the index of `file`.
pub fn tracks(file: &mut impl ReadAt) -> Result<Tracks, Problem> {
    let end = file.size();
    let moov = index(file)?;
    let mvhd = child(&moov, &[b"mvhd"]).ok_or(Problem::Broken("it doesn't say how long it is"))?;
    let (scale, duration) = clock(mvhd).ok_or(Problem::Broken("it doesn't say how long it is"))?;
    let mut tracks = Tracks { duration_us: micros(i128::from(duration), scale), ..Default::default() };
    for (_, trak) in boxes(&moov).filter(|(kind, _)| kind == b"trak") {
        let Some(mdia) = child(trak, &[b"mdia"]) else { continue };
        match child(mdia, &[b"hdlr"]).and_then(|hdlr| hdlr.get(8..12)) {
            Some(b"vide") if tracks.pictures.is_none() => {
                let Some(look) = video(trak) else { continue };
                let (setup, lengths) =
                    setup(look.codec, mdia).ok_or(Problem::Broken("no settings for its decoder"))?;
                let samples = samples(trak, mdia, scale, end)?;
                tracks.pictures = Some(Pictures { look, samples, setup, lengths });
            }
            Some(b"soun") if tracks.sound.is_none() => match aac(mdia) {
                Some(config) => {
                    tracks.sound = Some(Sound { samples: samples(trak, mdia, scale, end)?, config });
                }
                None => tracks.other_sound = true,
            },
            _ => {}
        }
    }
    Ok(tracks)
}

impl Pictures {
    /// The sample to start decoding at to show what's on screen at `at_us`.
    pub fn start_for(&self, at_us: i64) -> usize {
        let mut start = 0;
        for (i, sample) in self.samples.iter().enumerate().filter(|(_, sample)| sample.key) {
            if sample.at_us > at_us {
                break;
            }
            start = i;
        }
        start
    }

    /// A stored sample as decoders take it: a start code before each part,
    /// and the settings before a key one. `None` for one that's garbled.
    pub fn for_decoder(&self, stored: &[u8], key: bool) -> Option<Vec<u8>> {
        let setup = if key { self.setup.as_slice() } else { &[] };
        let mut out = Vec::with_capacity(setup.len() + stored.len() + 16);
        out.extend_from_slice(setup);
        if self.lengths == 0 {
            out.extend_from_slice(stored);
            return Some(out);
        }
        let mut rest = stored;
        while !rest.is_empty() {
            let (length, after) = rest.split_at_checked(self.lengths)?;
            let length = length.iter().fold(0usize, |sum, byte| sum << 8 | usize::from(*byte));
            let (part, after) = after.split_at_checked(length)?;
            out.extend_from_slice(&START);
            out.extend_from_slice(part);
            rest = after;
        }
        Some(out)
    }
}

impl Sound {
    /// The first sample that's heard at `at_us` or after.
    pub fn start_for(&self, at_us: i64) -> usize {
        // One before: it may still sound then.
        self.samples.partition_point(|sample| sample.at_us <= at_us).saturating_sub(1)
    }

    /// How many channels it says it has: 0 when it's one of the odd layouts.
    pub fn channels(&self) -> u8 {
        self.config[1] >> 3 & 0x0F
    }

    /// The header that makes a stored sample of `length` bytes one a decoder
    /// takes by itself (ADTS). `None` for one that's too long.
    pub fn header(&self, length: usize) -> Option<[u8; 7]> {
        adts_header(&self.config, length)
    }
}

const START: [u8; 4] = [0, 0, 0, 1];
/// The most settings a decoder is given.
const MOST_SETUP: usize = 1 << 20;

/// An ADTS header for `length` bytes of AAC with these settings.
pub fn adts_header(config: &[u8], length: usize) -> Option<[u8; 7]> {
    let (first, second) = (*config.first()?, *config.get(1)?);
    let full = u16::try_from(length + 7).ok().filter(|full| *full < 1 << 13)?;
    let profile = ((first >> 3).max(1) - 1) & 3;
    let rate = (first & 7) << 1 | second >> 7;
    let channels = second >> 3 & 7;
    Some([
        0xFF,
        0xF1,
        profile << 6 | rate << 2 | channels >> 2,
        (channels & 3) << 6 | (full >> 11) as u8,
        (full >> 3) as u8,
        (full << 5) as u8 | 0x1F,
        0xFC,
    ])
}

/// `ticks` of a clock with `scale` a second, in microseconds.
fn micros(ticks: i128, scale: u32) -> i64 {
    let us = ticks * 1_000_000 / i128::from(scale.max(1));
    i64::try_from(us).unwrap_or(if us < 0 { i64::MIN / 2 } else { i64::MAX / 2 })
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(bytes.get(at..at.checked_add(8)?)?.try_into().ok()?))
}

/// Ticks a second and the length in them, of an `mvhd` or `mdhd` box.
fn clock(header: &[u8]) -> Option<(u32, u64)> {
    let (scale, duration) = if *header.first()? == 1 {
        (u32_at(header, 20)?, u64_at(header, 24)?)
    } else {
        (u32_at(header, 12)?, u32_at(header, 16)?.into())
    };
    // All ones: not known.
    let unknown = duration == u64::MAX || duration == u64::from(u32::MAX);
    (scale > 0).then_some((scale, if unknown { 0 } else { duration }))
}

/// The numbers of a table: a count, then that many rows of `N` numbers. Only
/// the rows that are there.
fn rows<const N: usize>(table: &[u8]) -> impl Iterator<Item = [u32; N]> {
    let count = u32_at(table, 4).unwrap_or(0) as usize;
    let body = table.get(8..).unwrap_or_default();
    body.chunks_exact(4 * N).take(count).map(|row| std::array::from_fn(|i| u32_at(row, 4 * i).unwrap_or(0)))
}

/// When the track starts, from its edit list: what it waits first, in the
/// file's ticks, and where in the track it begins, in the track's.
fn edits(trak: &[u8]) -> (u64, i64) {
    let Some(list) = child(trak, &[b"edts", b"elst"]) else { return (0, 0) };
    let long = list.first() == Some(&1);
    let mut wait = 0u64;
    for row in list.get(8..).unwrap_or_default().chunks_exact(if long { 20 } else { 12 }).take(16) {
        let parts = if long {
            u64_at(row, 0).zip(u64_at(row, 8).map(|v| v as i64))
        } else {
            u32_at(row, 0).map(u64::from).zip(u32_at(row, 4).map(|v| i64::from(v as i32)))
        };
        match parts {
            Some((length, -1)) => wait = wait.saturating_add(length),
            Some((_, from)) => return (wait, from),
            None => break,
        }
    }
    (wait, 0)
}

/// Every sample of a track, in the order they're stored.
fn samples(trak: &[u8], mdia: &[u8], file_scale: u32, end: u64) -> Result<Vec<Sample>, Problem> {
    let broken = |what| Problem::Broken(what);
    let (scale, _) = child(mdia, &[b"mdhd"]).and_then(clock).ok_or(broken("a track without a clock"))?;
    let stbl = child(mdia, &[b"minf", b"stbl"]).ok_or(broken("a track without tables"))?;
    let table = |kind: &[u8; 4]| child(stbl, &[kind]).unwrap_or_default();

    let stsz = child(stbl, &[b"stsz"]).ok_or(broken("a track without sizes"))?;
    let same = u32_at(stsz, 4).ok_or(broken("a track without sizes"))?;
    let count = u32_at(stsz, 8).ok_or(broken("a track without sizes"))? as usize;
    if count > MAX_SAMPLES || same == 0 && stsz.len().saturating_sub(12) / 4 < count {
        return Err(broken("more samples than there can be"));
    }
    if u64::from(same).saturating_mul(count as u64) > end {
        return Err(broken("more samples than there can be"));
    }

    let mut times = rows::<2>(table(b"stts"))
        .flat_map(|[count, step]| std::iter::repeat_n(step, (count as usize).min(MAX_SAMPLES)));
    let mut later = rows::<2>(table(b"ctts"))
        .flat_map(|[count, by]| std::iter::repeat_n(by as i32, (count as usize).min(MAX_SAMPLES)));
    let keys = child(stbl, &[b"stss"]);
    let mut keys = keys.map(|keys| rows::<1>(keys).map(|[number]| number as usize).peekable());
    let (wait, from) = edits(trak);
    let wait = micros(wait.into(), file_scale);

    let long = child(stbl, &[b"co64"]);
    let chunks: Vec<u64> = match long {
        Some(table) => rows::<2>(table).map(|[high, low]| u64::from(high) << 32 | u64::from(low)).collect(),
        None => rows::<1>(table(b"stco")).map(|[at]| at.into()).collect(),
    };
    let mut runs = rows::<3>(table(b"stsc")).peekable();
    let mut in_chunk = 0;

    let mut out: Vec<Sample> = Vec::new();
    let mut ticks = 0i128;
    for (chunk, start) in chunks.into_iter().enumerate() {
        while let Some([_, samples, _]) = runs.next_if(|[first, ..]| *first as usize <= chunk + 1) {
            in_chunk = samples as usize;
        }
        let mut offset = start;
        for _ in 0..in_chunk.min(count - out.len()) {
            let number = out.len();
            let size = if same > 0 { same } else { u32_at(stsz, 12 + 4 * number).unwrap_or(0) };
            let next = offset.checked_add(size.into()).filter(|next| *next <= end && size <= MAX_SAMPLE);
            let next = next.ok_or(broken("a sample that isn't in the file"))?;
            let shown = ticks + i128::from(later.next().unwrap_or(0)) - i128::from(from);
            let key = keys.as_mut().is_none_or(|keys| {
                while keys.next_if(|key| *key < number + 1).is_some() {}
                keys.next_if_eq(&(number + 1)).is_some()
            });
            out.push(Sample { offset, size, at_us: micros(shown, scale).saturating_add(wait), key });
            ticks += i128::from(times.next().unwrap_or(0));
            offset = next;
        }
        if out.len() == count {
            break;
        }
    }
    // A file in fragments has its samples elsewhere.
    if out.is_empty() { Err(broken("a track without samples")) } else { Ok(out) }
}

/// The first format of a track: its kind and what's in it.
fn format(mdia: &[u8]) -> Option<([u8; 4], &[u8])> {
    boxes(child(mdia, &[b"minf", b"stbl", b"stsd"])?.get(8..)?).next()
}

/// What the decoder of a video needs before its first picture, and how long
/// the lengths in its samples are.
fn setup(codec: Codec, mdia: &[u8]) -> Option<(Vec<u8>, usize)> {
    let details = format(mdia)?.1.get(78..)?;
    let mut out = Vec::new();
    let mut take = |config: &[u8], at: &mut usize| {
        let length = usize::from(u16_at(config, *at)?);
        out.extend_from_slice(&START);
        out.extend_from_slice(config.get(*at + 2..*at + 2 + length)?);
        *at += 2 + length;
        Some(())
    };
    let lengths = match codec {
        Codec::H264 => {
            let config = child(details, &[b"avcC"])?;
            let mut at = 6;
            for _ in 0..config.get(5)? & 0x1F {
                take(config, &mut at)?;
            }
            let count = *config.get(at)?;
            at += 1;
            for _ in 0..count {
                take(config, &mut at)?;
            }
            config[4] & 3
        }
        Codec::Hevc => {
            let config = child(details, &[b"hvcC"])?;
            let mut at = 23;
            for _ in 0..*config.get(22)? {
                let count = u16_at(config, at + 1)?;
                at += 3;
                for _ in 0..count {
                    take(config, &mut at)?;
                }
            }
            config[21] & 3
        }
        Codec::Av1 => {
            out.extend_from_slice(child(details, &[b"av1C"])?.get(4..)?);
            return (out.len() <= MOST_SETUP).then_some((out, 0));
        }
        Codec::Other(_) => return Some((out, 0)),
    };
    // They go before every key sample, and are a few hundred bytes.
    (out.len() <= MOST_SETUP).then_some((out, usize::from(lengths) + 1))
}

/// The AAC settings of a sound track, if it's AAC.
fn aac(mdia: &[u8]) -> Option<Vec<u8>> {
    let (kind, format) = format(mdia)?;
    if &kind != b"mp4a" {
        return None;
    }
    // QuickTime's later versions have more fields before the boxes.
    let fixed = match u16_at(format, 8)? {
        1 => 44,
        2 => 64,
        _ => 28,
    };
    let details = format.get(fixed..)?;
    let esds = child(details, &[b"esds"]).or_else(|| child(details, &[b"wave", b"esds"]))?;
    let stream = part(esds.get(4..)?, 3)?;
    // After its ID and flags, which may say there's more first.
    let flags = *stream.get(2)?;
    let mut at = 3;
    if flags & 0x80 != 0 {
        at += 2;
    }
    if flags & 0x40 != 0 {
        at += 1 + usize::from(*stream.get(at)?);
    }
    if flags & 0x20 != 0 {
        at += 2;
    }
    let decoder = part(stream.get(at..)?, 4)?;
    // MPEG-4 AAC, and the MPEG-2 kinds.
    if !matches!(decoder.first()?, 0x40 | 0x66..=0x68) {
        return None;
    }
    let config = part(decoder.get(13..)?, 5)?;
    (config.len() >= 2).then(|| config.to_vec())
}

/// The first descriptor in `bytes`, if it has this tag.
fn part(bytes: &[u8], tag: u8) -> Option<&[u8]> {
    if *bytes.first()? != tag {
        return None;
    }
    let mut length = 0usize;
    for (i, byte) in bytes.get(1..)?.iter().take(4).enumerate() {
        length = length << 7 | usize::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            return bytes.get(2 + i..)?.get(..length);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! clip {
        ($name:literal) => {
            include_bytes!(concat!("../../app/src/video_player/testdata/", $name)).as_slice()
        };
    }

    #[test]
    fn real_files() {
        for (bytes, codec, sounds) in [
            (clip!("portrait-h264.mp4"), Codec::H264, 48),
            (clip!("portrait-hevc.mp4"), Codec::Hevc, 48),
            (clip!("hlg-hevc.mp4"), Codec::Hevc, 48),
            (clip!("pq-hevc.mp4"), Codec::Hevc, 48),
            // As an iPhone writes them: QuickTime files whose AAC is described in a box of its
            // own, with spatial audio after it that nothing but Apple's players takes.
            (clip!("iphone-h264.mov"), Codec::H264, 49),
            (clip!("iphone-hlg.mov"), Codec::Hevc, 49),
        ] {
            let tracks = tracks(&mut { bytes }).unwrap();
            assert!((900_000..=1_100_000).contains(&tracks.duration_us));
            let pictures = tracks.pictures.unwrap();
            assert_eq!((pictures.look.codec, pictures.samples.len()), (codec, 30));
            // Every 33 ms from 0, though they aren't stored in that order.
            let mut times: Vec<i64> = pictures.samples.iter().map(|sample| sample.at_us).collect();
            assert!(!times.is_sorted());
            times.sort_unstable();
            for (i, at) in times.iter().enumerate() {
                assert!((at - i as i64 * 33_333).abs() < 100, "{i}: {at}");
            }
            assert!(pictures.samples[0].key);
            assert!((3..=30).contains(&pictures.samples.iter().filter(|sample| sample.key).count()));
            // Each sample is whole, and gets start codes in place of lengths.
            for sample in &pictures.samples {
                let stored = &bytes[sample.offset as usize..][..sample.size as usize];
                let ready = pictures.for_decoder(stored, sample.key).unwrap();
                assert_eq!(ready[..4], START);
                assert!(ready.len() >= stored.len());
                assert!(pictures.for_decoder(&stored[..stored.len() - 1], false).is_none(), "cut short");
            }

            let sound = tracks.sound.unwrap();
            assert_eq!((sound.samples.len(), sound.channels(), tracks.other_sound), (sounds, 2, false));
            assert!(sound.samples.is_sorted_by_key(|sample| sample.at_us));
            // The encoder's run-up is cut off by the edit list.
            assert!((-60_000..=0).contains(&sound.samples[0].at_us), "{:?}", sound.samples[0]);
        }
    }

    #[test]
    fn a_place_in_the_video_finds_where_to_start() {
        let tracks = tracks(&mut clip!("portrait-h264.mp4")).unwrap();
        let (pictures, sound) = (tracks.pictures.unwrap(), tracks.sound.unwrap());
        assert_eq!((pictures.start_for(-5), pictures.start_for(0)), (0, 0));
        for at in [100_000, 500_000, 900_000, i64::MAX] {
            let start = pictures.start_for(at);
            assert!(pictures.samples[start].key && pictures.samples[start].at_us <= at);
            assert!(pictures.samples[start + 1..].iter().all(|s| !s.key || s.at_us > at));
            let heard = sound.start_for(at);
            assert!(sound.samples[heard].at_us <= at);
            assert!(sound.samples.get(heard + 1).is_none_or(|next| next.at_us > at));
        }
        assert_eq!(sound.start_for(i64::MIN), 0);
    }

    #[test]
    fn the_header_for_a_piece_of_sound() {
        // AAC-LC, 48 kHz, stereo.
        let header = adts_header(&[0x11, 0x90], 100).unwrap();
        assert_eq!(header[..3], [0xFF, 0xF1, 0x4C]);
        let length =
            usize::from(header[3] & 3) << 11 | usize::from(header[4]) << 3 | usize::from(header[5] >> 5);
        assert_eq!((length, header[3] >> 6), (107, 2));
        assert!(adts_header(&[0x11, 0x90], 8185).is_none());
        assert!(adts_header(&[0x11], 1).is_none());
    }

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = (body.len() as u32 + 8).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    fn table(kind: &[u8; 4], numbers: &[u32]) -> Vec<u8> {
        let mut body = vec![0; 4];
        body.extend(numbers.iter().flat_map(|n| n.to_be_bytes()));
        bx(kind, &body)
    }

    /// A made-up track in a file of 1000 bytes: 10 ticks a second.
    fn made(edit: &[u8], tables: &[Vec<u8>]) -> Result<Vec<Sample>, Problem> {
        let mdhd = table(b"mdhd", &[0, 0, 10, 100]);
        let mdia = [mdhd, bx(b"minf", &bx(b"stbl", &tables.concat()))].concat();
        samples(edit, &mdia, 1000, 1000)
    }

    #[test]
    fn chunks_edits_and_reordered_pictures() {
        // It waits half a second, then starts one tick in.
        let edit = bx(b"edts", &table(b"elst", &[2, 500, u32::MAX, 0, 9000, 1, 0]));
        let samples = made(
            &edit,
            &[
                table(b"stsz", &[0, 5, 10, 11, 12, 13, 14]),
                table(b"stts", &[2, 3, 1, 2, 2]),
                table(b"ctts", &[3, 1, 1, 1, 3, 3, u32::MAX]),
                table(b"stss", &[2, 1, 4]),
                // Two in the first chunk, one in each after it.
                table(b"stsc", &[2, 1, 2, 1, 2, 1, 1]),
                table(b"stco", &[4, 100, 300, 500, 700]),
            ],
        )
        .unwrap();
        let got: Vec<_> = samples.iter().map(|s| (s.offset, s.size, s.at_us / 1000, s.key)).collect();
        assert_eq!(
            got,
            [
                (100, 10, 500, true),
                (110, 11, 800, false),
                (300, 12, 500, false),
                (500, 13, 600, true),
                (700, 14, 800, false),
            ]
        );
    }

    #[test]
    fn tables_that_lie_are_caught() {
        let good = |stsz: Vec<u8>, stco: Vec<u8>, stsc: Vec<u8>| {
            made(&[], &[stsz, stco, stsc, table(b"stts", &[1, u32::MAX, u32::MAX])])
        };
        let one = || table(b"stsc", &[1, 1, u32::MAX, 1]);
        let at = |offset| table(b"stco", &[1, offset]);
        assert_eq!(good(table(b"stsz", &[0, 2, 3, 4]), at(0), one()).unwrap().len(), 2);
        for (what, stsz, stco) in [
            ("a count without sizes", table(b"stsz", &[0, 1000, 3]), at(0)),
            ("more than anyone filmed", table(b"stsz", &[1, u32::MAX]), at(0)),
            ("more than the file holds", table(b"stsz", &[100, 11]), at(0)),
            ("past the end", table(b"stsz", &[0, 1, 10]), at(995)),
            ("a huge one", table(b"stsz", &[0, 1, u32::MAX]), at(0)),
            ("none", table(b"stsz", &[0, 0]), at(0)),
            ("no places", table(b"stsz", &[0, 1, 10]), table(b"stco", &[u32::MAX])),
        ] {
            assert!(matches!(good(stsz, stco, one()), Err(Problem::Broken(_))), "{what}");
        }
        // Empty chunks, and runs out of order, end all the same.
        let empty = table(b"stsc", &[2, 1, 0, 1, 1, 0, 1]);
        assert!(good(table(b"stsz", &[0, 1, 10]), at(0), empty).is_err());
    }

    #[test]
    fn cut_or_garbled_files_never_panic() {
        for whole in [clip!("portrait-h264.mp4"), clip!("hlg-hevc.mp4"), clip!("iphone-h264.mov")] {
            let index = whole.windows(4).position(|four| four == b"moov").unwrap();
            for end in (0..index).step_by(97).chain(index..whole.len()) {
                let _ = tracks(&mut &whole[..end]);
            }
            for at in index..whole.len() {
                for value in [0, 1, 0x7F, 0xFF] {
                    let mut bytes = whole.to_vec();
                    bytes[at] = value;
                    if let Ok(Tracks { pictures: Some(pictures), sound, .. }) = tracks(&mut bytes.as_slice())
                    {
                        for sample in pictures.samples.iter().take(3) {
                            let stored = &bytes[sample.offset as usize..][..sample.size as usize];
                            let _ = pictures.for_decoder(stored, sample.key);
                        }
                        let _ = (pictures.start_for(500_000), sound.map(|s| (s.start_for(1), s.channels())));
                    }
                }
            }
        }
    }
}
