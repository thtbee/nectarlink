// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

/// Where `mirror` saves the video, and what arrived.
pub(crate) static RECORDING: std::sync::OnceLock<std::sync::Arc<Recording>> = std::sync::OnceLock::new();

#[derive(Debug, Default)]
pub(crate) struct Recording {
    pub(crate) file: std::sync::Mutex<Option<std::fs::File>>,
    pub(crate) stats: std::sync::Mutex<RecordingStats>,
    /// The sound's format and samples, when asked for.
    pub(crate) sound: std::sync::Mutex<(Option<nectarlink_core::MirrorAudioConfig>, Vec<u8>)>,
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct RecordingStats {
    pub(crate) frames: u32,
    pub(crate) keyframes: u32,
    pub(crate) bytes: u64,
    pub(crate) size: Option<(u32, u32)>,
}

impl nectarlink_core::MirrorSink for Recording {
    fn config(&self, config: nectarlink_core::MirrorConfig) {
        say!("The phone streams {}x{} {}.", config.width, config.height, config.codec);
        self.stats.lock().unwrap().size = Some((config.width, config.height));
    }
    fn packet(&self, keyframe: bool, _time_us: u64, data: Vec<u8>) {
        use std::io::Write;
        let mut stats = self.stats.lock().unwrap();
        stats.frames += 1;
        stats.keyframes += u32::from(keyframe);
        stats.bytes += data.len() as u64;
        let mut file = self.file.lock().unwrap();
        if let Some(Err(e)) = file.as_mut().map(|f| f.write_all(&data)) {
            eprintln!("Can't write the recording ({e}); it stops here.");
            *file = None;
        }
    }
    fn ended(&self) {
        say!("The stream ended.");
    }
    fn audio_config(&self, config: nectarlink_core::MirrorAudioConfig) {
        say!("The phone streams its sound: {} Hz, {} channels.", config.rate, config.channels);
        self.sound.lock().unwrap().0 = Some(config);
    }
    fn audio(&self, _time_us: u64, data: Vec<u8>) {
        self.sound.lock().unwrap().1.extend_from_slice(&data);
    }
    fn audio_ended(&self) {
        say!("The sound ended.");
    }
}

/// A WAV file of 16-bit PCM: its format and samples.
pub(crate) fn read_wav(bytes: &[u8]) -> Option<(u32, u8, &[u8])> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let (mut at, mut format) = (12, None);
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let len = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
        let body = bytes.get(at + 8..(at + 8 + len).min(bytes.len()))?;
        match id {
            b"fmt " if body.len() >= 16 => {
                let tag = u16::from_le_bytes([body[0], body[1]]);
                let channels = u16::from_le_bytes([body[2], body[3]]);
                let rate = u32::from_le_bytes(body[4..8].try_into().ok()?);
                let bits = u16::from_le_bytes([body[14], body[15]]);
                if tag != 1 || bits != 16 || !(1..=2).contains(&channels) {
                    return None;
                }
                format = Some((rate, channels as u8));
            }
            b"data" => return format.map(|(rate, channels)| (rate, channels, body)),
            _ => {}
        }
        at += 8 + len + (len & 1);
    }
    None
}

pub(crate) fn write_wav(
    path: &std::path::Path,
    rate: u32,
    channels: u8,
    samples: &[u8],
) -> std::io::Result<()> {
    let block = 2 * u32::from(channels);
    let mut out = Vec::with_capacity(44 + samples.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + samples.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&u16::from(channels).to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * block).to_le_bytes());
    out.extend_from_slice(&(block as u16).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(samples.len() as u32).to_le_bytes());
    out.extend_from_slice(samples);
    std::fs::write(path, out)
}

/// Streams PCM in 10 ms packets, in real time, in a loop, until the PC
/// stops listening.
pub(crate) fn stream_sound(sound: &nectarlink_core::MirrorStream, rate: u32, channels: u8, samples: &[u8]) {
    use nectarlink_core::{MirrorAudioConfig, MirrorSend, PacketKind};
    let config = MirrorAudioConfig { codec: nectarlink_core::MIRROR_PCM.into(), rate, channels };
    if sound.send(PacketKind::Config, 0, config.to_cbor()) == MirrorSend::Closed {
        return;
    }
    let packet = (rate / 100) as usize * config.frame_bytes();
    if packet == 0 || samples.len() < packet {
        eprintln!("The sound is too short or its rate too low to stream.");
        return;
    }
    let started = std::time::Instant::now();
    for (sent, chunk) in (0u64..).zip(samples.chunks_exact(packet).cycle()) {
        let due = std::time::Duration::from_millis(sent * 10);
        if let Some(wait) = due.checked_sub(started.elapsed()) {
            std::thread::sleep(wait);
        }
        if sound.send(PacketKind::Frame, sent * 10_000, chunk.to_vec()) == MirrorSend::Closed {
            break;
        }
    }
    say!("Stopped sharing the sound.");
}

/// Builds a self-contained 48 kHz mono AAC-LC `.m4a` (MP4) file of `duration_secs`.
pub(crate) fn sample_m4a(duration_secs: u32) -> Vec<u8> {
    // 1024-sample 48 kHz mono AAC-LC frame (ID_SCE + HCB_1 tone + ID_END).
    const AAC_FRAME: [u8; 6] = [0x01, 0x48, 0x00, 0x84, 0x21, 0x7E];
    const SAMPLE_RATE: u32 = 48_000;
    let num_frames = (duration_secs.max(1) * SAMPLE_RATE).div_ceil(1024).max(1);
    let total_samples = num_frames * 1024;

    fn mp4_box(fourcc: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let len = (8 + payload.len()) as u32;
        let mut out = Vec::with_capacity(len as usize);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(fourcc);
        out.extend_from_slice(payload);
        out
    }

    fn full_box(fourcc: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
        let mut payload = Vec::with_capacity(4 + body.len());
        payload.push(version);
        payload.extend_from_slice(&flags.to_be_bytes()[1..4]);
        payload.extend_from_slice(body);
        mp4_box(fourcc, &payload)
    }

    let mut ftyp_body = Vec::new();
    ftyp_body.extend_from_slice(b"M4A ");
    ftyp_body.extend_from_slice(&0u32.to_be_bytes());
    ftyp_body.extend_from_slice(b"M4A mp42isom\0\0\0\0");
    let ftyp = mp4_box(b"ftyp", &ftyp_body);

    let build_moov = |chunk_offset: u32| -> Vec<u8> {
        let mut mvhd = Vec::new();
        mvhd.extend_from_slice(&0u32.to_be_bytes()); // creation_time
        mvhd.extend_from_slice(&0u32.to_be_bytes()); // modification_time
        mvhd.extend_from_slice(&SAMPLE_RATE.to_be_bytes()); // timescale
        mvhd.extend_from_slice(&total_samples.to_be_bytes()); // duration
        mvhd.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // rate 1.0
        mvhd.extend_from_slice(&0x0100u16.to_be_bytes()); // volume 1.0
        mvhd.extend_from_slice(&[0u8; 10]); // reserved
        for &m in &[0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
            mvhd.extend_from_slice(&m.to_be_bytes());
        }
        mvhd.extend_from_slice(&[0u8; 24]); // pre_defined
        mvhd.extend_from_slice(&2u32.to_be_bytes()); // next_track_id
        let mvhd_box = full_box(b"mvhd", 0, 0, &mvhd);

        let mut tkhd = Vec::new();
        tkhd.extend_from_slice(&0u32.to_be_bytes()); // creation_time
        tkhd.extend_from_slice(&0u32.to_be_bytes()); // modification_time
        tkhd.extend_from_slice(&1u32.to_be_bytes()); // track_id
        tkhd.extend_from_slice(&0u32.to_be_bytes()); // reserved
        tkhd.extend_from_slice(&total_samples.to_be_bytes()); // duration
        tkhd.extend_from_slice(&[0u8; 8]); // reserved
        tkhd.extend_from_slice(&0u16.to_be_bytes()); // layer
        tkhd.extend_from_slice(&0u16.to_be_bytes()); // alternate_group
        tkhd.extend_from_slice(&0x0100u16.to_be_bytes()); // volume 1.0
        tkhd.extend_from_slice(&0u16.to_be_bytes()); // reserved
        for &m in &[0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
            tkhd.extend_from_slice(&m.to_be_bytes());
        }
        tkhd.extend_from_slice(&0u32.to_be_bytes()); // width
        tkhd.extend_from_slice(&0u32.to_be_bytes()); // height
        let tkhd_box = full_box(b"tkhd", 0, 3, &tkhd);

        let mut mdhd = Vec::new();
        mdhd.extend_from_slice(&0u32.to_be_bytes()); // creation_time
        mdhd.extend_from_slice(&0u32.to_be_bytes()); // modification_time
        mdhd.extend_from_slice(&SAMPLE_RATE.to_be_bytes()); // timescale
        mdhd.extend_from_slice(&total_samples.to_be_bytes()); // duration
        mdhd.extend_from_slice(&0x55c4u16.to_be_bytes()); // "und"
        mdhd.extend_from_slice(&0u16.to_be_bytes()); // pre_defined
        let mdhd_box = full_box(b"mdhd", 0, 0, &mdhd);

        let mut hdlr = Vec::new();
        hdlr.extend_from_slice(&0u32.to_be_bytes()); // pre_defined
        hdlr.extend_from_slice(b"soun"); // handler_type
        hdlr.extend_from_slice(&[0u8; 12]); // reserved
        hdlr.extend_from_slice(b"SoundHandler\0");
        let hdlr_box = full_box(b"hdlr", 0, 0, &hdlr);

        let smhd_box = full_box(b"smhd", 0, 0, &[0u8; 4]);
        let url_box = full_box(b"url ", 0, 1, &[]);
        let mut dref = Vec::new();
        dref.extend_from_slice(&1u32.to_be_bytes());
        dref.extend_from_slice(&url_box);
        let dinf_box = mp4_box(b"dinf", &full_box(b"dref", 0, 0, &dref));

        // ESDescriptor for AAC-LC, 48000 Hz, mono (AudioSpecificConfig = [0x11, 0x88]).
        let esds_body: [u8; 27] = [
            0x03, 25, 0x00, 0x01, 0x00, // ES_Descriptor (ES_ID=1)
            0x04, 17, 0x40, 0x15, 0x00, 0x00, 0x00, // DecoderConfigDescriptor (AAC, audio)
            0x00, 0x01, 0xF4, 0x00, // maxBitrate = 128000
            0x00, 0x01, 0xF4, 0x00, // avgBitrate = 128000
            0x05, 2, 0x11, 0x88, // DecoderSpecificInfo (AAC-LC 48kHz mono)
            0x06, 1, 0x02, // SLConfigDescriptor
        ];
        let esds_box = full_box(b"esds", 0, 0, &esds_body);

        let mut mp4a = Vec::new();
        mp4a.extend_from_slice(&[0u8; 6]); // reserved
        mp4a.extend_from_slice(&1u16.to_be_bytes()); // data_reference_index
        mp4a.extend_from_slice(&[0u8; 8]); // reserved
        mp4a.extend_from_slice(&1u16.to_be_bytes()); // channelcount = 1
        mp4a.extend_from_slice(&16u16.to_be_bytes()); // samplesize = 16
        mp4a.extend_from_slice(&0u16.to_be_bytes()); // pre_defined
        mp4a.extend_from_slice(&0u16.to_be_bytes()); // reserved
        mp4a.extend_from_slice(&(SAMPLE_RATE << 16).to_be_bytes()); // samplerate 16.16
        mp4a.extend_from_slice(&esds_box);
        let mp4a_box = mp4_box(b"mp4a", &mp4a);

        let mut stsd = Vec::new();
        stsd.extend_from_slice(&1u32.to_be_bytes());
        stsd.extend_from_slice(&mp4a_box);
        let stsd_box = full_box(b"stsd", 0, 0, &stsd);

        let mut stts = Vec::new();
        stts.extend_from_slice(&1u32.to_be_bytes());
        stts.extend_from_slice(&num_frames.to_be_bytes());
        stts.extend_from_slice(&1024u32.to_be_bytes());
        let stts_box = full_box(b"stts", 0, 0, &stts);

        let mut stsc = Vec::new();
        stsc.extend_from_slice(&1u32.to_be_bytes());
        stsc.extend_from_slice(&1u32.to_be_bytes()); // first_chunk
        stsc.extend_from_slice(&num_frames.to_be_bytes()); // samples_per_chunk
        stsc.extend_from_slice(&1u32.to_be_bytes()); // sample_description_index
        let stsc_box = full_box(b"stsc", 0, 0, &stsc);

        let mut stsz = Vec::new();
        stsz.extend_from_slice(&(AAC_FRAME.len() as u32).to_be_bytes()); // constant sample_size
        stsz.extend_from_slice(&num_frames.to_be_bytes());
        let stsz_box = full_box(b"stsz", 0, 0, &stsz);

        let mut stco = Vec::new();
        stco.extend_from_slice(&1u32.to_be_bytes());
        stco.extend_from_slice(&chunk_offset.to_be_bytes());
        let stco_box = full_box(b"stco", 0, 0, &stco);

        let mut stbl_body = Vec::new();
        stbl_body.extend_from_slice(&stsd_box);
        stbl_body.extend_from_slice(&stts_box);
        stbl_body.extend_from_slice(&stsc_box);
        stbl_body.extend_from_slice(&stsz_box);
        stbl_body.extend_from_slice(&stco_box);
        let stbl_box = mp4_box(b"stbl", &stbl_body);

        let mut minf_body = Vec::new();
        minf_body.extend_from_slice(&smhd_box);
        minf_body.extend_from_slice(&dinf_box);
        minf_body.extend_from_slice(&stbl_box);
        let minf_box = mp4_box(b"minf", &minf_body);

        let mut mdia_body = Vec::new();
        mdia_body.extend_from_slice(&mdhd_box);
        mdia_body.extend_from_slice(&hdlr_box);
        mdia_body.extend_from_slice(&minf_box);
        let mdia_box = mp4_box(b"mdia", &mdia_body);

        let mut trak_body = Vec::new();
        trak_body.extend_from_slice(&tkhd_box);
        trak_body.extend_from_slice(&mdia_box);
        let trak_box = mp4_box(b"trak", &trak_body);

        let mut moov_body = Vec::new();
        moov_body.extend_from_slice(&mvhd_box);
        moov_body.extend_from_slice(&trak_box);
        mp4_box(b"moov", &moov_body)
    };

    let moov_len = build_moov(0).len();
    let chunk_offset = (ftyp.len() + moov_len + 8) as u32;
    let moov = build_moov(chunk_offset);
    let mdat_payload = AAC_FRAME.repeat(num_frames as usize);
    let mdat = mp4_box(b"mdat", &mdat_payload);

    let mut out = Vec::with_capacity(ftyp.len() + moov.len() + mdat.len());
    out.extend_from_slice(&ftyp);
    out.extend_from_slice(&moov);
    out.extend_from_slice(&mdat);
    out
}

/// Splits an Annex B stream at its access unit delimiters (a 4-byte start
/// code, then NAL type 9).
pub(crate) fn access_units(stream: &[u8]) -> Vec<Vec<u8>> {
    let starts: Vec<usize> =
        (0..stream.len()).filter(|&i| stream[i..].starts_with(&[0, 0, 0, 1, 9])).collect();
    starts
        .iter()
        .enumerate()
        .map(|(n, &s)| stream[s..*starts.get(n + 1).unwrap_or(&stream.len())].to_vec())
        .collect()
}

/// Whether an access unit holds an IDR picture (NAL type 5).
fn is_keyframe(unit: &[u8]) -> bool {
    unit.windows(4).any(|w| w[..3] == [0, 0, 1] && w[3] & 0x1f == 5)
}

/// Streams `units` in a loop at `fps` until the PC stops watching.
pub(crate) fn stream_screen(
    mirror: &nectarlink_core::MirrorStream,
    units: &[Vec<u8>],
    width: u32,
    height: u32,
    fps: u32,
    session: u32,
    pending: &std::sync::Mutex<Option<(u32, u32)>>,
) {
    use nectarlink_core::{MirrorSend, PacketKind};
    let config =
        nectarlink_core::MirrorConfig { codec: "h264".into(), width, height, session, display: None }
            .to_cbor();
    if mirror.send(PacketKind::Config, 0, config) == MirrorSend::Closed {
        return;
    }
    let keyframe = units.iter().find(|u| is_keyframe(u));
    let frame = std::time::Duration::from_secs_f64(1.0 / f64::from(fps.max(1)));
    let started = std::time::Instant::now();
    let mut dropped = 0u32;
    for (n, unit) in units.iter().cycle().enumerate() {
        let due = started + frame * n as u32;
        if let Some(wait) = due.checked_duration_since(std::time::Instant::now()) {
            std::thread::sleep(wait);
        }
        let time = started.elapsed().as_micros() as u64;
        if let Some((w, h)) = pending.lock().unwrap().take() {
            let cfg = nectarlink_core::MirrorConfig {
                codec: "h264".into(),
                width: w,
                height: h,
                session,
                display: None,
            }
            .to_cbor();
            if mirror.send(PacketKind::Config, time, cfg) == MirrorSend::Closed {
                break;
            }
            if let Some(kf) = keyframe
                && mirror.send(PacketKind::Keyframe, time, kf.clone()) == MirrorSend::Closed
            {
                break;
            }
        }
        let kind = if is_keyframe(unit) { PacketKind::Keyframe } else { PacketKind::Frame };
        match mirror.send(kind, time, unit.clone()) {
            MirrorSend::Queued => {}
            MirrorSend::NeedKeyframe | MirrorSend::Dropped => dropped += 1,
            MirrorSend::Closed => break,
        }
    }
    say!("Stopped sharing the screen ({dropped} frames dropped to keep up).");
}

pub(crate) fn stream_webcam(
    webcam: &nectarlink_core::MirrorStream,
    units: &[Vec<u8>],
    width: u32,
    height: u32,
    fps: u32,
    camera: &str,
) {
    use nectarlink_core::{MirrorSend, PacketKind};
    let config = nectarlink_core::WebcamConfig {
        codec: nectarlink_core::WEBCAM_H264.into(),
        width,
        height,
        camera: camera.into(),
        fps,
        max_height: 2160,
        picture: None,
    }
    .to_cbor();
    if webcam.send(PacketKind::Config, 0, config) == MirrorSend::Closed {
        return;
    }
    let frame = std::time::Duration::from_secs_f64(1.0 / f64::from(fps.max(1)));
    let started = std::time::Instant::now();
    let mut dropped = 0u32;
    for (n, unit) in units.iter().cycle().enumerate() {
        let due = started + frame * n as u32;
        if let Some(wait) = due.checked_duration_since(std::time::Instant::now()) {
            std::thread::sleep(wait);
        }
        let time = started.elapsed().as_micros() as u64;
        let kind = if is_keyframe(unit) { PacketKind::Keyframe } else { PacketKind::Frame };
        match webcam.send(kind, time, unit.clone()) {
            MirrorSend::Queued => {}
            MirrorSend::NeedKeyframe | MirrorSend::Dropped => dropped += 1,
            MirrorSend::Closed => break,
        }
    }
    say!("Stopped sharing the webcam ({dropped} frames dropped to keep up).");
}
