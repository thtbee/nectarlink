// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(super) const TIMESCALE: u32 = 90_000;

/// A time in 100-ns units, in ticks.
pub(super) fn ticks(hns: u64) -> u64 {
    hns.saturating_mul(u64::from(TIMESCALE)) / 10_000_000
}

fn mp4_box(fourcc: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let total = (8 + payload.len()) as u32;
    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(&total.to_be_bytes());
    out.extend_from_slice(fourcc);
    out.extend_from_slice(payload);
    out
}

fn mp4_full_box(fourcc: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let total = (12 + body.len()) as u32;
    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(&total.to_be_bytes());
    out.extend_from_slice(fourcc);
    let vf = (u32::from(version) << 24) | (flags & 0x00FF_FFFF);
    out.extend_from_slice(&vf.to_be_bytes());
    out.extend_from_slice(body);
    out
}

/// How long each frame shows, in ticks. Each ends where the next one's own
/// time falls, counted from the start: rounding every length by itself let the
/// picture run ahead of the sound, a second in an hour.
pub(super) fn sample_deltas(frames: &[RecordedFrame], fps: u32) -> Vec<u32> {
    let Some(first) = frames.first() else { return Vec::new() };
    let mut shown_until = 0u64;
    let mut deltas: Vec<u32> = frames
        .iter()
        .skip(1)
        .map(|next| {
            // At least one tick, taken back from the frames after it.
            let delta =
                ticks(next.pts_100ns.saturating_sub(first.pts_100ns)).saturating_sub(shown_until).max(1);
            shown_until += delta;
            u32::try_from(delta).unwrap_or(u32::MAX)
        })
        .collect();
    deltas.push((TIMESCALE / fps.max(1)).max(1));
    deltas
}

/// Samples that lie one after the other in the file, and where they start.
#[derive(Debug, Clone, Copy)]
pub(super) struct Chunk {
    pub(super) offset: u64,
    pub(super) samples: u32,
}

/// The 16 bytes of a box that are its type and a 64-bit length.
pub(super) fn wide_box_header(fourcc: &[u8; 4], total: u64) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[..4].copy_from_slice(&1u32.to_be_bytes());
    out[4..8].copy_from_slice(fourcc);
    out[8..].copy_from_slice(&total.to_be_bytes());
    out
}

/// Room for a [`wide_box_header`], which players skip until it's one.
pub(super) fn free_box() -> [u8; 16] {
    let mut out = [0u8; 16];
    out[..4].copy_from_slice(&16u32.to_be_bytes());
    out[4..8].copy_from_slice(b"free");
    out
}

/// What a recording's file starts with: enough to play the fragments that
/// follow it. Also where its [`free_box`] is.
pub(super) fn build_start(width: u32, height: u32, sps_pps: &[u8]) -> (Vec<u8>, u64) {
    let mut out = build_ftyp();
    let free_at = out.len() as u64;
    out.extend_from_slice(&free_box());
    out.extend_from_slice(&build_index(width, height, sps_pps, &[], 0, &[], None));
    (out, free_at)
}

/// The box that says where every picture and all the sound is. Without any
/// frames it's the one fragments go by.
pub(super) fn build_index(
    width: u32,
    height: u32,
    sps_pps: &[u8],
    frames: &[RecordedFrame],
    fps: u32,
    chunks: &[Chunk],
    audio: Option<(&EncodedAacTrack, u64)>,
) -> Vec<u8> {
    let sizes: Vec<u32> = frames.iter().map(|f| f.size).collect();
    let mut sync_samples: Vec<u32> =
        frames.iter().enumerate().filter(|(_, f)| f.keyframe).map(|(i, _)| i as u32 + 1).collect();
    if sync_samples.is_empty() && !frames.is_empty() {
        sync_samples.push(1);
    }
    let (sps, pps) = extract_sps_and_pps_vecs(sps_pps);
    build_moov(
        width.max(1) as u16,
        height.max(1) as u16,
        &sps,
        &pps,
        &sample_deltas(frames, fps),
        &sync_samples,
        &sizes,
        chunks,
        audio,
    )
}

/// The boxes before a fragment's pictures. `start` is when the first one
/// shows, `deltas` how long each does, both in ticks.
pub(super) fn build_fragment(sequence: u32, start: u64, frames: &[RecordedFrame], deltas: &[u32]) -> Vec<u8> {
    const KEYFRAME: u32 = 0x0200_0000;
    const DEPENDS_ON_OTHERS: u32 = 0x0101_0000;
    let moof = |data_offset: u32| {
        let mut trun = Vec::with_capacity(8 + frames.len() * 12);
        trun.extend_from_slice(&(frames.len() as u32).to_be_bytes());
        trun.extend_from_slice(&data_offset.to_be_bytes());
        for (frame, delta) in frames.iter().zip(deltas) {
            trun.extend_from_slice(&delta.to_be_bytes());
            trun.extend_from_slice(&frame.size.to_be_bytes());
            let flags = if frame.keyframe { KEYFRAME } else { DEPENDS_ON_OTHERS };
            trun.extend_from_slice(&flags.to_be_bytes());
        }
        // Offsets count from the `moof` (default-base-is-moof).
        let mut traf = mp4_full_box(b"tfhd", 0, 0x02_0000, &1u32.to_be_bytes());
        traf.extend_from_slice(&mp4_full_box(b"tfdt", 1, 0, &start.to_be_bytes()));
        // With an offset, and each picture's length, size and flags.
        traf.extend_from_slice(&mp4_full_box(b"trun", 0, 0x0701, &trun));
        let mut body = mp4_full_box(b"mfhd", 0, 0, &sequence.to_be_bytes());
        body.extend_from_slice(&mp4_box(b"traf", &traf));
        mp4_box(b"moof", &body)
    };
    let mut out = moof(moof(0).len() as u32 + 8);
    let payload: u32 = frames.iter().map(|f| f.size).sum();
    out.extend_from_slice(&(payload + 8).to_be_bytes());
    out.extend_from_slice(b"mdat");
    out
}

fn build_ftyp() -> Vec<u8> {
    let mut body = Vec::with_capacity(28);
    body.extend_from_slice(b"isom");
    body.extend_from_slice(&0x0000_0200u32.to_be_bytes());
    body.extend_from_slice(b"isom");
    body.extend_from_slice(b"iso2");
    // Fragments whose offsets count from themselves.
    body.extend_from_slice(b"iso5");
    body.extend_from_slice(b"avc1");
    body.extend_from_slice(b"mp41");
    mp4_box(b"ftyp", &body)
}

#[allow(clippy::too_many_arguments)]
fn build_moov(
    width: u16,
    height: u16,
    sps: &[u8],
    pps: &[u8],
    sample_deltas: &[u32],
    sync_samples: &[u32],
    sample_sizes: &[u32],
    chunks: &[Chunk],
    audio: Option<(&EncodedAacTrack, u64)>,
) -> Vec<u8> {
    let total_duration = sample_deltas.iter().copied().fold(0u32, u32::saturating_add);
    let next_track_id = if audio.is_some() { 3 } else { 2 };
    let mvhd = build_mvhd(total_duration, next_track_id);
    let trak = build_trak(
        width,
        height,
        total_duration,
        sps,
        pps,
        sample_deltas,
        sync_samples,
        sample_sizes,
        chunks,
    );
    let audio_trak = audio.map(|(track, offset)| build_audio_trak(track, offset)).unwrap_or_default();
    let mut body = Vec::with_capacity(mvhd.len() + trak.len() + audio_trak.len());
    body.extend_from_slice(&mvhd);
    body.extend_from_slice(&trak);
    body.extend_from_slice(&audio_trak);
    if sample_deltas.is_empty() {
        // The pictures come in fragments.
        let mut trex = Vec::with_capacity(20);
        for value in [1u32, 1, 0, 0, 0] {
            trex.extend_from_slice(&value.to_be_bytes());
        }
        body.extend_from_slice(&mp4_box(b"mvex", &mp4_full_box(b"trex", 0, 0, &trex)));
    }
    mp4_box(b"moov", &body)
}

fn build_mvhd(duration: u32, next_track_id: u32) -> Vec<u8> {
    let mut body = Vec::with_capacity(96);
    body.extend_from_slice(&0u32.to_be_bytes()); // creation_time
    body.extend_from_slice(&0u32.to_be_bytes()); // modification_time
    body.extend_from_slice(&TIMESCALE.to_be_bytes());
    body.extend_from_slice(&duration.to_be_bytes());
    body.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // rate 1.0
    body.extend_from_slice(&0x0100u16.to_be_bytes()); // volume 1.0
    body.extend_from_slice(&[0u8; 10]); // reserved
    // Unity matrix
    for val in [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
        body.extend_from_slice(&val.to_be_bytes());
    }
    body.extend_from_slice(&[0u8; 24]); // pre_defined
    body.extend_from_slice(&next_track_id.to_be_bytes()); // next_track_ID
    mp4_full_box(b"mvhd", 0, 0, &body)
}

fn build_audio_trak(audio: &EncodedAacTrack, chunk_offset: u64) -> Vec<u8> {
    let num_frames = audio.frame_sizes.len() as u32;
    let audio_samples = num_frames.saturating_mul(1024).max(1);
    let mvhd_duration = ((u64::from(audio_samples) * u64::from(TIMESCALE))
        / u64::from(audio.sample_rate.max(1)))
    .max(1) as u32;

    let mut tkhd_body = Vec::with_capacity(80);
    tkhd_body.extend_from_slice(&0u32.to_be_bytes()); // creation_time
    tkhd_body.extend_from_slice(&0u32.to_be_bytes()); // modification_time
    tkhd_body.extend_from_slice(&2u32.to_be_bytes()); // track_ID = 2
    tkhd_body.extend_from_slice(&0u32.to_be_bytes()); // reserved
    tkhd_body.extend_from_slice(&mvhd_duration.to_be_bytes());
    tkhd_body.extend_from_slice(&[0u8; 8]); // reserved
    tkhd_body.extend_from_slice(&0u16.to_be_bytes()); // layer
    tkhd_body.extend_from_slice(&0u16.to_be_bytes()); // alternate_group
    tkhd_body.extend_from_slice(&0x0100u16.to_be_bytes()); // volume = 1.0
    tkhd_body.extend_from_slice(&0u16.to_be_bytes()); // reserved
    for val in [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
        tkhd_body.extend_from_slice(&val.to_be_bytes());
    }
    tkhd_body.extend_from_slice(&0u32.to_be_bytes()); // width = 0
    tkhd_body.extend_from_slice(&0u32.to_be_bytes()); // height = 0
    let tkhd = mp4_full_box(b"tkhd", 0, 0x0000_0003, &tkhd_body);

    let mut mdhd_body = Vec::with_capacity(20);
    mdhd_body.extend_from_slice(&0u32.to_be_bytes());
    mdhd_body.extend_from_slice(&0u32.to_be_bytes());
    mdhd_body.extend_from_slice(&audio.sample_rate.to_be_bytes());
    mdhd_body.extend_from_slice(&audio_samples.to_be_bytes());
    mdhd_body.extend_from_slice(&0x55C4u16.to_be_bytes()); // "und"
    mdhd_body.extend_from_slice(&0u16.to_be_bytes());
    let mdhd = mp4_full_box(b"mdhd", 0, 0, &mdhd_body);

    let mut hdlr_body = Vec::with_capacity(32);
    hdlr_body.extend_from_slice(&0u32.to_be_bytes());
    hdlr_body.extend_from_slice(b"soun");
    hdlr_body.extend_from_slice(&[0u8; 12]);
    hdlr_body.extend_from_slice(b"SoundHandler\0");
    let hdlr = mp4_full_box(b"hdlr", 0, 0, &hdlr_body);

    let smhd = mp4_full_box(b"smhd", 0, 0, &[0u8; 4]);
    let url = mp4_full_box(b"url ", 0, 1, &[]);
    let mut dref_body = Vec::with_capacity(4 + url.len());
    dref_body.extend_from_slice(&1u32.to_be_bytes());
    dref_body.extend_from_slice(&url);
    let dinf = mp4_box(b"dinf", &mp4_full_box(b"dref", 0, 0, &dref_body));

    let asc = aac_lc_audio_specific_config(audio.sample_rate, audio.channels);
    let esds_body: [u8; 27] = [
        0x03, 25, 0x00, 0x02, 0x00, 0x04, 17, 0x40, 0x15, 0x00, 0x00, 0x00, 0x00, 0x01, 0xF4, 0x00, 0x00,
        0x01, 0xF4, 0x00, 0x05, 2, asc[0], asc[1], 0x06, 1, 0x02,
    ];
    let esds = mp4_full_box(b"esds", 0, 0, &esds_body);

    let mut mp4a_body = Vec::with_capacity(28 + esds.len());
    mp4a_body.extend_from_slice(&[0u8; 6]);
    mp4a_body.extend_from_slice(&1u16.to_be_bytes()); // data_reference_index
    mp4a_body.extend_from_slice(&[0u8; 8]);
    mp4a_body.extend_from_slice(&u16::from(audio.channels.clamp(1, 2)).to_be_bytes());
    mp4a_body.extend_from_slice(&16u16.to_be_bytes()); // sampleSize = 16
    mp4a_body.extend_from_slice(&0u16.to_be_bytes());
    mp4a_body.extend_from_slice(&0u16.to_be_bytes());
    mp4a_body.extend_from_slice(&(audio.sample_rate.min(65535) << 16).to_be_bytes());
    mp4a_body.extend_from_slice(&esds);
    let mp4a = mp4_box(b"mp4a", &mp4a_body);

    let mut stsd_body = Vec::with_capacity(4 + mp4a.len());
    stsd_body.extend_from_slice(&1u32.to_be_bytes());
    stsd_body.extend_from_slice(&mp4a);
    let stsd = mp4_full_box(b"stsd", 0, 0, &stsd_body);

    let mut stts_body = Vec::with_capacity(12);
    stts_body.extend_from_slice(&1u32.to_be_bytes());
    stts_body.extend_from_slice(&num_frames.to_be_bytes());
    stts_body.extend_from_slice(&1024u32.to_be_bytes());
    let stts = mp4_full_box(b"stts", 0, 0, &stts_body);

    let stsc = build_stsc([num_frames]);
    let stsz = build_stsz(&audio.frame_sizes);
    let stco = build_stco(&[chunk_offset]);

    let mut stbl_body = Vec::new();
    stbl_body.extend_from_slice(&stsd);
    stbl_body.extend_from_slice(&stts);
    stbl_body.extend_from_slice(&stsc);
    stbl_body.extend_from_slice(&stsz);
    stbl_body.extend_from_slice(&stco);
    let stbl = mp4_box(b"stbl", &stbl_body);

    let mut minf_body = Vec::new();
    minf_body.extend_from_slice(&smhd);
    minf_body.extend_from_slice(&dinf);
    minf_body.extend_from_slice(&stbl);
    let minf = mp4_box(b"minf", &minf_body);

    let mut mdia_body = Vec::new();
    mdia_body.extend_from_slice(&mdhd);
    mdia_body.extend_from_slice(&hdlr);
    mdia_body.extend_from_slice(&minf);
    let mdia = mp4_box(b"mdia", &mdia_body);

    let mut trak_body = Vec::new();
    trak_body.extend_from_slice(&tkhd);
    trak_body.extend_from_slice(&mdia);
    mp4_box(b"trak", &trak_body)
}

#[allow(clippy::too_many_arguments)]
fn build_trak(
    width: u16,
    height: u16,
    duration: u32,
    sps: &[u8],
    pps: &[u8],
    sample_deltas: &[u32],
    sync_samples: &[u32],
    sample_sizes: &[u32],
    chunks: &[Chunk],
) -> Vec<u8> {
    let tkhd = build_tkhd(width, height, duration);
    let mdia =
        build_mdia(width, height, duration, sps, pps, sample_deltas, sync_samples, sample_sizes, chunks);
    let mut body = Vec::with_capacity(tkhd.len() + mdia.len());
    body.extend_from_slice(&tkhd);
    body.extend_from_slice(&mdia);
    mp4_box(b"trak", &body)
}

fn build_tkhd(width: u16, height: u16, duration: u32) -> Vec<u8> {
    let mut body = Vec::with_capacity(80);
    body.extend_from_slice(&0u32.to_be_bytes()); // creation_time
    body.extend_from_slice(&0u32.to_be_bytes()); // modification_time
    body.extend_from_slice(&1u32.to_be_bytes()); // track_ID
    body.extend_from_slice(&0u32.to_be_bytes()); // reserved
    body.extend_from_slice(&duration.to_be_bytes());
    body.extend_from_slice(&[0u8; 8]); // reserved
    body.extend_from_slice(&0u16.to_be_bytes()); // layer
    body.extend_from_slice(&0u16.to_be_bytes()); // alternate_group
    body.extend_from_slice(&0u16.to_be_bytes()); // volume (0 for video)
    body.extend_from_slice(&0u16.to_be_bytes()); // reserved
    for val in [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
        body.extend_from_slice(&val.to_be_bytes());
    }
    body.extend_from_slice(&(u32::from(width) << 16).to_be_bytes());
    body.extend_from_slice(&(u32::from(height) << 16).to_be_bytes());
    mp4_full_box(b"tkhd", 0, 0x0000_0003, &body)
}

#[allow(clippy::too_many_arguments)]
fn build_mdia(
    width: u16,
    height: u16,
    duration: u32,
    sps: &[u8],
    pps: &[u8],
    sample_deltas: &[u32],
    sync_samples: &[u32],
    sample_sizes: &[u32],
    chunks: &[Chunk],
) -> Vec<u8> {
    let mut mdhd_body = Vec::with_capacity(20);
    mdhd_body.extend_from_slice(&0u32.to_be_bytes());
    mdhd_body.extend_from_slice(&0u32.to_be_bytes());
    mdhd_body.extend_from_slice(&TIMESCALE.to_be_bytes());
    mdhd_body.extend_from_slice(&duration.to_be_bytes());
    mdhd_body.extend_from_slice(&0x55C4u16.to_be_bytes()); // "und"
    mdhd_body.extend_from_slice(&0u16.to_be_bytes());
    let mdhd = mp4_full_box(b"mdhd", 0, 0, &mdhd_body);

    let mut hdlr_body = Vec::with_capacity(32);
    hdlr_body.extend_from_slice(&0u32.to_be_bytes()); // pre_defined
    hdlr_body.extend_from_slice(b"vide");
    hdlr_body.extend_from_slice(&[0u8; 12]); // reserved
    hdlr_body.extend_from_slice(b"VideoHandler\0");
    let hdlr = mp4_full_box(b"hdlr", 0, 0, &hdlr_body);

    let minf = build_minf(width, height, sps, pps, sample_deltas, sync_samples, sample_sizes, chunks);

    let mut body = Vec::with_capacity(mdhd.len() + hdlr.len() + minf.len());
    body.extend_from_slice(&mdhd);
    body.extend_from_slice(&hdlr);
    body.extend_from_slice(&minf);
    mp4_box(b"mdia", &body)
}

#[allow(clippy::too_many_arguments)]
fn build_minf(
    width: u16,
    height: u16,
    sps: &[u8],
    pps: &[u8],
    sample_deltas: &[u32],
    sync_samples: &[u32],
    sample_sizes: &[u32],
    chunks: &[Chunk],
) -> Vec<u8> {
    let vmhd = mp4_full_box(b"vmhd", 0, 1, &[0u8; 8]);
    let url = mp4_full_box(b"url ", 0, 1, &[]);
    let mut dref_body = Vec::with_capacity(4 + url.len());
    dref_body.extend_from_slice(&1u32.to_be_bytes());
    dref_body.extend_from_slice(&url);
    let dref = mp4_full_box(b"dref", 0, 0, &dref_body);
    let dinf = mp4_box(b"dinf", &dref);

    let stbl = build_stbl(width, height, sps, pps, sample_deltas, sync_samples, sample_sizes, chunks);

    let mut body = Vec::with_capacity(vmhd.len() + dinf.len() + stbl.len());
    body.extend_from_slice(&vmhd);
    body.extend_from_slice(&dinf);
    body.extend_from_slice(&stbl);
    mp4_box(b"minf", &body)
}

#[allow(clippy::too_many_arguments)]
fn build_stbl(
    width: u16,
    height: u16,
    sps: &[u8],
    pps: &[u8],
    sample_deltas: &[u32],
    sync_samples: &[u32],
    sample_sizes: &[u32],
    chunks: &[Chunk],
) -> Vec<u8> {
    let stsd = build_stsd(width, height, sps, pps);
    let stts = build_stts(sample_deltas);
    let stss = build_stss(sync_samples);
    let stsc = build_stsc(chunks.iter().map(|c| c.samples));
    let stsz = build_stsz(sample_sizes);
    let stco = build_stco(&chunks.iter().map(|c| c.offset).collect::<Vec<_>>());

    let mut body = Vec::new();
    body.extend_from_slice(&stsd);
    body.extend_from_slice(&stts);
    // An empty one would say that no picture can be started from.
    if !sync_samples.is_empty() {
        body.extend_from_slice(&stss);
    }
    body.extend_from_slice(&stsc);
    body.extend_from_slice(&stsz);
    body.extend_from_slice(&stco);
    mp4_box(b"stbl", &body)
}

fn build_stsd(width: u16, height: u16, sps: &[u8], pps: &[u8]) -> Vec<u8> {
    let profile_idc = *sps.get(1).unwrap_or(&0x42);
    let profile_compat = *sps.get(2).unwrap_or(&0xC0);
    let level_idc = *sps.get(3).unwrap_or(&0x1F);

    let mut avcc_body = vec![
        1, // configurationVersion
        profile_idc,
        profile_compat,
        level_idc,
        0xFF, // 4-byte NAL unit lengths
        0xE1, // 1 SPS
    ];
    avcc_body.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    avcc_body.extend_from_slice(sps);
    avcc_body.push(1); // 1 PPS
    avcc_body.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    avcc_body.extend_from_slice(pps);
    let avcc = mp4_box(b"avcC", &avcc_body);

    let mut avc1_body = Vec::with_capacity(78 + avcc.len());
    avc1_body.extend_from_slice(&[0u8; 6]); // reserved
    avc1_body.extend_from_slice(&1u16.to_be_bytes()); // data_reference_index
    avc1_body.extend_from_slice(&[0u8; 16]); // pre_defined + reserved
    avc1_body.extend_from_slice(&width.to_be_bytes());
    avc1_body.extend_from_slice(&height.to_be_bytes());
    avc1_body.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // horizresolution 72 dpi
    avc1_body.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // vertresolution 72 dpi
    avc1_body.extend_from_slice(&0u32.to_be_bytes()); // reserved
    avc1_body.extend_from_slice(&1u16.to_be_bytes()); // frame_count
    avc1_body.extend_from_slice(&[0u8; 32]); // compressorname
    avc1_body.extend_from_slice(&0x0018u16.to_be_bytes()); // depth = 24
    avc1_body.extend_from_slice(&(-1i16).to_be_bytes()); // pre_defined = -1
    avc1_body.extend_from_slice(&avcc);
    let avc1 = mp4_box(b"avc1", &avc1_body);

    let mut stsd_body = Vec::with_capacity(4 + avc1.len());
    stsd_body.extend_from_slice(&1u32.to_be_bytes()); // entry_count = 1
    stsd_body.extend_from_slice(&avc1);
    mp4_full_box(b"stsd", 0, 0, &stsd_body)
}

fn build_stts(sample_deltas: &[u32]) -> Vec<u8> {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for &delta in sample_deltas {
        if let Some(last) = runs.last_mut()
            && last.1 == delta
        {
            last.0 += 1;
        } else {
            runs.push((1, delta));
        }
    }
    let mut body = Vec::with_capacity(4 + runs.len() * 8);
    body.extend_from_slice(&(runs.len() as u32).to_be_bytes());
    for (count, delta) in runs {
        body.extend_from_slice(&count.to_be_bytes());
        body.extend_from_slice(&delta.to_be_bytes());
    }
    mp4_full_box(b"stts", 0, 0, &body)
}

fn build_stss(sync_samples: &[u32]) -> Vec<u8> {
    let mut body = Vec::with_capacity(4 + sync_samples.len() * 4);
    body.extend_from_slice(&(sync_samples.len() as u32).to_be_bytes());
    for &idx in sync_samples {
        body.extend_from_slice(&idx.to_be_bytes());
    }
    mp4_full_box(b"stss", 0, 0, &body)
}

/// How many samples each chunk holds, one entry per run of the same number.
fn build_stsc(chunks: impl IntoIterator<Item = u32>) -> Vec<u8> {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for (first_chunk, samples) in (1u32..).zip(chunks) {
        if runs.last().is_none_or(|run| run.1 != samples) {
            runs.push((first_chunk, samples));
        }
    }
    let mut body = Vec::with_capacity(4 + runs.len() * 12);
    body.extend_from_slice(&(runs.len() as u32).to_be_bytes());
    for (first_chunk, samples) in runs {
        body.extend_from_slice(&first_chunk.to_be_bytes());
        body.extend_from_slice(&samples.to_be_bytes());
        body.extend_from_slice(&1u32.to_be_bytes()); // sample_description_index
    }
    mp4_full_box(b"stsc", 0, 0, &body)
}

fn build_stsz(sample_sizes: &[u32]) -> Vec<u8> {
    let mut body = Vec::with_capacity(8 + sample_sizes.len() * 4);
    body.extend_from_slice(&0u32.to_be_bytes()); // sample_size = 0 (variable)
    body.extend_from_slice(&(sample_sizes.len() as u32).to_be_bytes());
    for &sz in sample_sizes {
        body.extend_from_slice(&sz.to_be_bytes());
    }
    mp4_full_box(b"stsz", 0, 0, &body)
}

/// Where the chunks are: `stco`, or `co64` once one is past 4 GiB.
pub(super) fn build_stco(offsets: &[u64]) -> Vec<u8> {
    let mut body = Vec::with_capacity(4 + offsets.len() * 8);
    body.extend_from_slice(&(offsets.len() as u32).to_be_bytes());
    if offsets.iter().all(|offset| *offset <= u64::from(u32::MAX)) {
        for offset in offsets {
            body.extend_from_slice(&(*offset as u32).to_be_bytes());
        }
        mp4_full_box(b"stco", 0, 0, &body)
    } else {
        for offset in offsets {
            body.extend_from_slice(&offset.to_be_bytes());
        }
        mp4_full_box(b"co64", 0, 0, &body)
    }
}
