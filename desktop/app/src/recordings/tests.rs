// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn recordings_keep_the_phones_time() {
    assert_eq!(
        stem_from_phone("Recording 2026-10-07 14.32.m4a").as_deref(),
        Some("Recording 2026-10-07 14.32")
    );
    assert_eq!(
        stem_from_phone("Recording 2026-10-07 14.32 (2).m4a").as_deref(),
        Some("Recording 2026-10-07 14.32")
    );
    assert_eq!(stem_from_phone("Recording ../../x.m4a"), None);
    assert_eq!(stem_from_phone("Voice 2026-10-07 14.32.m4a"), None);
    assert_eq!(stem_from_phone("Recording 2026-10-07 14.32 extra.m4a"), None);
}

/// Builds a valid 48 kHz mono AAC-LC `.m4a` file for Media Foundation tests.
#[allow(dead_code)]
fn test_m4a(duration_secs: u32) -> Vec<u8> {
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
        mvhd.extend_from_slice(&0u32.to_be_bytes());
        mvhd.extend_from_slice(&0u32.to_be_bytes());
        mvhd.extend_from_slice(&SAMPLE_RATE.to_be_bytes());
        mvhd.extend_from_slice(&total_samples.to_be_bytes());
        mvhd.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        mvhd.extend_from_slice(&0x0100u16.to_be_bytes());
        mvhd.extend_from_slice(&[0u8; 10]);
        for &m in &[0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
            mvhd.extend_from_slice(&m.to_be_bytes());
        }
        mvhd.extend_from_slice(&[0u8; 24]);
        mvhd.extend_from_slice(&2u32.to_be_bytes());
        let mvhd_box = full_box(b"mvhd", 0, 0, &mvhd);

        let mut tkhd = Vec::new();
        tkhd.extend_from_slice(&0u32.to_be_bytes());
        tkhd.extend_from_slice(&0u32.to_be_bytes());
        tkhd.extend_from_slice(&1u32.to_be_bytes());
        tkhd.extend_from_slice(&0u32.to_be_bytes());
        tkhd.extend_from_slice(&total_samples.to_be_bytes());
        tkhd.extend_from_slice(&[0u8; 8]);
        tkhd.extend_from_slice(&0u16.to_be_bytes());
        tkhd.extend_from_slice(&0u16.to_be_bytes());
        tkhd.extend_from_slice(&0x0100u16.to_be_bytes());
        tkhd.extend_from_slice(&0u16.to_be_bytes());
        for &m in &[0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
            tkhd.extend_from_slice(&m.to_be_bytes());
        }
        tkhd.extend_from_slice(&0u32.to_be_bytes());
        tkhd.extend_from_slice(&0u32.to_be_bytes());
        let tkhd_box = full_box(b"tkhd", 0, 3, &tkhd);

        let mut mdhd = Vec::new();
        mdhd.extend_from_slice(&0u32.to_be_bytes());
        mdhd.extend_from_slice(&0u32.to_be_bytes());
        mdhd.extend_from_slice(&SAMPLE_RATE.to_be_bytes());
        mdhd.extend_from_slice(&total_samples.to_be_bytes());
        mdhd.extend_from_slice(&0x55c4u16.to_be_bytes());
        mdhd.extend_from_slice(&0u16.to_be_bytes());
        let mdhd_box = full_box(b"mdhd", 0, 0, &mdhd);

        let mut hdlr = Vec::new();
        hdlr.extend_from_slice(&0u32.to_be_bytes());
        hdlr.extend_from_slice(b"soun");
        hdlr.extend_from_slice(&[0u8; 12]);
        hdlr.extend_from_slice(b"SoundHandler\0");
        let hdlr_box = full_box(b"hdlr", 0, 0, &hdlr);

        let smhd_box = full_box(b"smhd", 0, 0, &[0u8; 4]);
        let url_box = full_box(b"url ", 0, 1, &[]);
        let mut dref = Vec::new();
        dref.extend_from_slice(&1u32.to_be_bytes());
        dref.extend_from_slice(&url_box);
        let dinf_box = mp4_box(b"dinf", &full_box(b"dref", 0, 0, &dref));

        let esds_body: [u8; 27] = [
            0x03, 25, 0x00, 0x01, 0x00, 0x04, 17, 0x40, 0x15, 0x00, 0x00, 0x00, 0x00, 0x01, 0xF4, 0x00, 0x00,
            0x01, 0xF4, 0x00, 0x05, 2, 0x11, 0x88, 0x06, 1, 0x02,
        ];
        let esds_box = full_box(b"esds", 0, 0, &esds_body);

        let mut mp4a = Vec::new();
        mp4a.extend_from_slice(&[0u8; 6]);
        mp4a.extend_from_slice(&1u16.to_be_bytes());
        mp4a.extend_from_slice(&[0u8; 8]);
        mp4a.extend_from_slice(&1u16.to_be_bytes());
        mp4a.extend_from_slice(&16u16.to_be_bytes());
        mp4a.extend_from_slice(&0u16.to_be_bytes());
        mp4a.extend_from_slice(&0u16.to_be_bytes());
        mp4a.extend_from_slice(&(SAMPLE_RATE << 16).to_be_bytes());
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
        stsc.extend_from_slice(&1u32.to_be_bytes());
        stsc.extend_from_slice(&num_frames.to_be_bytes());
        stsc.extend_from_slice(&1u32.to_be_bytes());
        let stsc_box = full_box(b"stsc", 0, 0, &stsc);

        let mut stsz = Vec::new();
        stsz.extend_from_slice(&(AAC_FRAME.len() as u32).to_be_bytes());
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

#[test]
fn naming_and_collision_avoidance_never_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let stem = format_recording_stem(2026, 10, 7, 14, 32);
    assert_eq!(stem, "Recording 2026-10-07 14.32");

    let p1 = unique_recording_path(dir.path(), &stem, "m4a");
    assert_eq!(p1, dir.path().join("Recording 2026-10-07 14.32.m4a"));
    fs::write(&p1, b"first").unwrap();

    let p2 = unique_recording_path(dir.path(), &stem, "m4a");
    assert_eq!(p2, dir.path().join("Recording 2026-10-07 14.32 (2).m4a"));
    fs::write(&p2, b"second").unwrap();

    // Even if only the marker file for (3) exists, (3) is skipped so it isn't overwritten.
    fs::write(dir.path().join("Recording 2026-10-07 14.32 (3).markers.txt"), b"m").unwrap();
    let p4 = unique_recording_path(dir.path(), &stem, "m4a");
    assert_eq!(p4, dir.path().join("Recording 2026-10-07 14.32 (4).m4a"));
}

#[test]
fn marker_files_format_timestamps_and_labels() {
    let markers = vec![
        RecordingMarker { at_ms: 1_250, label: Some("Intro".into()) },
        RecordingMarker { at_ms: 65_000, label: None },
        RecordingMarker { at_ms: 3_661_005, label: Some("Wrap-up".into()) },
    ];
    let text = format_markers(&markers);
    assert_eq!(text, "00:01.250  Intro\n01:05.000  Marker 2\n01:01:01.005  Wrap-up\n");

    let stem = current_recording_stem();
    assert!(stem.starts_with("Recording "));
    assert_eq!(stem_from_phone(&format!("{stem}.m4a")).as_deref(), Some(stem.as_str()));

    #[cfg(target_os = "linux")]
    {
        let args =
            ffmpeg_args(Path::new("-odd name!.m4a"), Path::new("/tmp/out it's.mp3"), RecordingFormat::Mp3);
        let args: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args[..5], ["-nostdin", "-v", "error", "-y", "-i"]);
        assert_eq!(args[5], "./-odd name!.m4a", "a path can't be read as an option");
        assert!(args.windows(2).any(|w| w == ["-c:a", "libmp3lame"]));
        assert_eq!(
            args.last().map(String::as_str),
            Some("/tmp/out it's.mp3"),
            "names are passed as they are"
        );
    }
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn media_foundation_converts_m4a_to_m4a_mp3_wav_and_flac_with_markers() {
    let dir = tempfile::tempdir().unwrap();
    let stem = "Recording 2026-10-07 14.32";
    let markers = vec![
        RecordingMarker { at_ms: 500, label: Some("Start".into()) },
        RecordingMarker { at_ms: 1_500, label: None },
    ];

    for format in [RecordingFormat::M4a, RecordingFormat::Mp3, RecordingFormat::Wav, RecordingFormat::Flac] {
        let src = dir.path().join(format!("incoming-{}.m4a", format.as_str()));
        fs::write(&src, test_m4a(2)).unwrap();
        let out_dir = dir.path().join(format.as_str());
        let saved = save_received_recording(&src, &out_dir, stem, format, &markers).unwrap();
        assert!(!src.exists(), "temporary incoming file is removed for {}", format.as_str());
        assert_eq!(
            saved.extension().and_then(|e| e.to_str()),
            Some(format.as_str()),
            "saved in requested format {}",
            format.as_str()
        );
        let bytes = fs::read(&saved).unwrap();
        assert!(bytes.len() > 100, "{} output has non-trivial size ({} B)", format.as_str(), bytes.len());
        match format {
            RecordingFormat::M4a => assert_eq!(&bytes[4..8], b"ftyp"),
            RecordingFormat::Wav => {
                assert_eq!(&bytes[0..4], b"RIFF");
                assert_eq!(&bytes[8..12], b"WAVE");
            }
            RecordingFormat::Flac => assert_eq!(&bytes[0..4], b"fLaC"),
            RecordingFormat::Mp3 => {
                // Either ID3 tag or MP3 frame sync (0xFF 0xFB / 0xF3 / 0xF2).
                assert!(
                    &bytes[0..3] == b"ID3" || (bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0),
                    "valid MP3 header: {:02X?}",
                    &bytes[..4]
                );
            }
        }
        let marker_path = markers_path_for(&saved);
        assert!(marker_path.exists(), "marker file written next to {}", saved.display());
        assert_eq!(fs::read_to_string(&marker_path).unwrap(), "00:00.500  Start\n00:01.500  Marker 2\n");
    }
}

#[cfg(all(target_os = "linux", linux_ffmpeg_video))]
#[test]
fn in_process_audio_conversion_works_without_ffmpeg() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("source.m4a");
    fs::write(&src, test_m4a(1)).unwrap();

    for format in [RecordingFormat::Wav, RecordingFormat::Flac, RecordingFormat::Mp3] {
        let dest = dir.path().join(format!("out.{}", format.as_str()));
        convert_audio_in_process(&src, &dest, format)
            .unwrap_or_else(|| panic!("in-process conversion to {} should succeed", format.as_str()));
        let bytes = fs::read(&dest).unwrap();
        assert!(bytes.len() > 100);
    }
}

#[cfg(all(target_os = "linux", linux_ffmpeg_video))]
fn make_mp4_box(fourcc: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let len = (8 + body.len()) as u32;
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(fourcc);
    out.extend_from_slice(body);
    out
}

#[cfg(all(target_os = "linux", linux_ffmpeg_video))]
#[test]
fn demux_m4a_rejects_deeply_nested_containers() {
    let mut stsz_body = Vec::new();
    stsz_body.extend_from_slice(&0u32.to_be_bytes());
    stsz_body.extend_from_slice(&4u32.to_be_bytes());
    stsz_body.extend_from_slice(&1u32.to_be_bytes());

    let mut stco_body = Vec::new();
    stco_body.extend_from_slice(&0u32.to_be_bytes());
    stco_body.extend_from_slice(&1u32.to_be_bytes());
    stco_body.extend_from_slice(&8u32.to_be_bytes());

    let mut inner = Vec::new();
    inner.extend_from_slice(&make_mp4_box(b"stsz", &stsz_body));
    inner.extend_from_slice(&make_mp4_box(b"stco", &stco_body));

    let mut nested = inner;
    for _ in 0..24 {
        nested = make_mp4_box(b"moov", &nested);
    }

    let mut file = make_mp4_box(b"mdat", &[1, 2, 3, 4]);
    file.extend_from_slice(&nested);

    assert!(demux_m4a_aac(&file).is_none());
}

#[cfg(all(target_os = "linux", linux_ffmpeg_video))]
#[test]
fn demux_m4a_rejects_oversized_fixed_stsz_count_and_accepts_valid() {
    let build = |fixed_size: u32, count: u32| -> Vec<u8> {
        let mut stsz_body = Vec::new();
        stsz_body.extend_from_slice(&0u32.to_be_bytes());
        stsz_body.extend_from_slice(&fixed_size.to_be_bytes());
        stsz_body.extend_from_slice(&count.to_be_bytes());

        let mut stco_body = Vec::new();
        stco_body.extend_from_slice(&0u32.to_be_bytes());
        stco_body.extend_from_slice(&1u32.to_be_bytes());
        stco_body.extend_from_slice(&8u32.to_be_bytes());

        let mut stbl_body = Vec::new();
        stbl_body.extend_from_slice(&make_mp4_box(b"stsz", &stsz_body));
        stbl_body.extend_from_slice(&make_mp4_box(b"stco", &stco_body));

        let mut file = make_mp4_box(b"mdat", &[1, 2, 3, 4, 5, 6, 7, 8]);
        file.extend_from_slice(&make_mp4_box(b"moov", &make_mp4_box(b"stbl", &stbl_body)));
        file
    };

    // Count far larger than buffer or cap must fail without huge allocation.
    assert!(demux_m4a_aac(&build(4, u32::MAX)).is_none());
    assert!(demux_m4a_aac(&build(1024, 10_000)).is_none());

    // Valid fixed-size samples within buffer bounds continue to demux.
    let valid = demux_m4a_aac(&build(4, 2)).expect("valid fixed-size m4a should demux");
    assert_eq!(valid.frames, vec![vec![1, 2, 3, 4], vec![5, 6, 7, 8]]);
}
