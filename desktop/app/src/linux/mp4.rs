// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Unix MP4 recording for mirrored phone screens and app windows.
//!
//! Video frames arrive as Annex-B H.264 access units and are muxed into an
//! ISO-BMFF (`.mp4`) container (`avc1`/`avcC` sample entries) without
//! re-encoding: as fragments while the recording goes on, and with one index
//! at the end (see [`MirrorRecorder`]). When phone audio (16-bit PCM) is
//! present, the recorded PCM track is encoded to AAC in-process via
//! `libavcodec` (falling back to `ffmpeg` on `PATH` if `libavcodec` is
//! unavailable) and muxed alongside the H.264 video stream.

#![allow(unsafe_code)]

use std::{
    fs::{self, File},
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Formats `<prefix> YYYY-MM-DD HH.MM.SS.<ext>` using the PC's local clock.
pub fn local_timestamp_filename(prefix: &str, ext: &str) -> String {
    let clean_ext = ext.trim_start_matches('.');
    let (year, month, day, hour, min, sec) = local_ymdhms();
    format!("{prefix} {year:04}-{month:02}-{day:02} {hour:02}.{min:02}.{sec:02}.{clean_ext}")
}

fn local_ymdhms() -> (i32, u32, u32, u32, u32, u32) {
    // SAFETY: `libc::time` and `libc::localtime_r` are thread-safe POSIX functions
    // called with stack-allocated `time_t` and `tm` structs.
    unsafe {
        let mut now: libc::time_t = 0;
        libc::time(&raw mut now);
        let mut tm: libc::tm = std::mem::zeroed();
        if !libc::localtime_r(&raw const now, &raw mut tm).is_null() {
            let year = tm.tm_year + 1900;
            let month = (tm.tm_mon + 1).clamp(1, 12) as u32;
            let day = tm.tm_mday.clamp(1, 31) as u32;
            let hour = tm.tm_hour.clamp(0, 23) as u32;
            let min = tm.tm_min.clamp(0, 59) as u32;
            let sec = tm.tm_sec.clamp(0, 60) as u32;
            return (year, month, day, hour, min, sec);
        }
    }

    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let hour = (rem / 3600) as u32;
    let min = ((rem % 3600) / 60) as u32;
    let sec = (rem % 60) as u32;
    let (year, month, day) = civil_from_days(days as i64);
    (year, month, day, hour, min, sec)
}

fn civil_from_days(days_since_epoch: i64) -> (i32, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year as i32, m, d)
}

// The children are named by path: macOS includes this file with
// `#[path = "../linux/mp4.rs"]` (`mac/mod.rs`), which would otherwise look
// for them next to it instead of in `mp4/`.
#[path = "mp4/aac.rs"]
mod aac;
#[path = "mp4/annexb.rs"]
mod annexb;
#[path = "mp4/boxes.rs"]
mod boxes;
#[path = "mp4/recorder.rs"]
mod recorder;

use aac::*;
pub use annexb::*;
use boxes::*;
pub use recorder::*;

#[cfg(test)]
mod tests {
    use super::*;

    /// The boxes in `bytes`: type and contents.
    fn boxes(bytes: &[u8]) -> Vec<(String, &[u8])> {
        let (mut out, mut at) = (Vec::new(), 0usize);
        while at < bytes.len() {
            let short = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
            let kind = String::from_utf8(bytes[at + 4..at + 8].to_vec()).unwrap();
            let (header, size) = if short == 1 {
                (16, u64::from_be_bytes(bytes[at + 8..at + 16].try_into().unwrap()) as usize)
            } else {
                (8, short)
            };
            out.push((kind, &bytes[at + header..at + size]));
            at += size;
        }
        out
    }

    fn kinds(bytes: &[u8]) -> Vec<String> {
        boxes(bytes).into_iter().map(|(kind, _)| kind).collect()
    }

    /// The contents of the box at `path`, one name per level.
    fn find<'a>(bytes: &'a [u8], path: &[&str]) -> &'a [u8] {
        path.iter().fold(bytes, |inside, name| {
            boxes(inside).into_iter().find(|(kind, _)| kind == name).unwrap_or_else(|| panic!("no {name}")).1
        })
    }

    const SPS_PPS: [u8; 23] = [
        0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0xC0, 0x1F, 0xDA, 0x01, 0x40, 0x16, 0xEC, 0x04, 0x40, 0x00, 0x00,
        0x00, 0x01, 0x68, 0xCE, 0x3C, 0x80,
    ];

    /// A recorder with three seconds in it: a keyframe, then two pictures a second.
    fn three_seconds(path: PathBuf, audio: Option<(u32, u8)>) -> MirrorRecorder {
        let mut rec = MirrorRecorder::new(path, 320, 240, 30, audio);
        rec.set_sps_pps(&SPS_PPS);
        rec.on_packet(true, 0, &[0, 0, 0, 1, 0x65, 0x88, 0x84]).unwrap();
        for i in 1..=6u8 {
            rec.on_packet(false, u64::from(i) * 500_000, &[0, 0, 0, 1, 0x41, 0x9A, i]).unwrap();
        }
        rec
    }

    #[test]
    fn a_recording_cut_off_plays_up_to_its_last_fragment() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cut.mp4");
        // The app went away: nothing finished it.
        drop(three_seconds(path.clone(), None));
        let bytes = fs::read(&path).unwrap();
        assert_eq!(
            kinds(&bytes),
            ["ftyp", "free", "moov", "moof", "mdat", "moof", "mdat", "moof", "mdat"],
            "whole boxes only"
        );
        let trex = find(&bytes, &["moov", "mvex", "trex"]);
        assert_eq!(&trex[4..12], &[0, 0, 0, 1, 0, 0, 0, 1]);
        // Two pictures in the first fragment, half a second each, the first a keyframe.
        let trun = find(&bytes, &["moof", "traf", "trun"]);
        let number = |at: usize| u32::from_be_bytes(trun[at..at + 4].try_into().unwrap());
        assert_eq!((number(0), number(4)), (0x0701, 2));
        assert_eq!((number(12), number(16), number(20)), (45_000, 7, 0x0200_0000));
        assert_eq!((number(24), number(28), number(32)), (45_000, 7, 0x0101_0000));
        // The offset leads from the `moof` to the first picture.
        let moof = bytes.windows(4).position(|w| w == b"moof").unwrap() - 4;
        let first = moof + number(8) as usize;
        assert_eq!(bytes[first..first + 7], [0, 0, 0, 3, 0x65, 0x88, 0x84]);
    }

    #[test]
    fn a_finished_recording_is_one_mdat_and_an_index_into_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("whole.mp4");
        let saved = three_seconds(path.clone(), None).finish().unwrap();
        let bytes = fs::read(&saved).unwrap();
        assert_eq!(kinds(&bytes), ["ftyp", "mdat", "moov"]);
        let table = ["moov", "trak", "mdia", "minf", "stbl"];
        let stbl = find(&bytes, &table);
        assert_eq!(kinds(stbl), ["stsd", "stts", "stss", "stsc", "stsz", "stco"]);
        let stco = find(stbl, &["stco"]);
        // Two, two, two and the last one.
        assert_eq!(&stco[4..8], &4u32.to_be_bytes());
        let numbers = |bytes: &[u8]| -> Vec<usize> {
            bytes.as_chunks::<4>().0.iter().map(|b| u32::from_be_bytes(*b) as usize).collect()
        };
        let offsets = numbers(&stco[8..]);
        assert_eq!(bytes[offsets[0]..offsets[0] + 7], [0, 0, 0, 3, 0x65, 0x88, 0x84]);
        assert_eq!(bytes[offsets[1]..offsets[1] + 7], [0, 0, 0, 3, 0x41, 0x9A, 2]);
        assert_eq!(bytes[offsets[3]..offsets[3] + 7], [0, 0, 0, 3, 0x41, 0x9A, 6]);
        let stsc = find(stbl, &["stsc"]);
        assert_eq!(numbers(&stsc[4..]), [2, 1, 2, 1, 4, 1, 1]);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "nothing else is left behind");
    }

    /// Seven pictures as an encoder makes them, two a second: a keyframe, then six others.
    #[cfg(target_os = "linux")]
    fn seven_pictures() -> Vec<Vec<u8>> {
        let made = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=320x240:rate=2", "-frames:v", "7"])
            .args(["-pix_fmt", "yuv420p", "-c:v", "libx264", "-tune", "zerolatency", "-g", "100"])
            // Each picture starts with a delimiter, to split them at.
            .args(["-x264-params", "aud=1:scenecut=0", "-f", "h264", "-"])
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        const DELIMITER: [u8; 5] = [0, 0, 0, 1, 9];
        let stream = made.stdout;
        let mut starts: Vec<usize> =
            (0..stream.len()).filter(|&at| stream[at..].starts_with(&DELIMITER)).collect();
        starts.push(stream.len());
        starts.windows(2).map(|w| stream[w[0]..w[1]].to_vec()).collect()
    }

    /// How many frames of `stream` (`v:0`, `a:0`) a player decodes from the file, without a
    /// complaint.
    #[cfg(target_os = "linux")]
    fn decoded(path: &Path, stream: &str) -> u32 {
        let read = std::process::Command::new("ffprobe")
            .args(["-v", "error", "-count_frames", "-select_streams", stream])
            .args(["-show_entries", "stream=nb_read_frames", "-of", "default=nk=1:nw=1"])
            .arg(path)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&read.stderr);
        assert!(read.status.success() && said.trim().is_empty(), "{}: {said}", path.display());
        String::from_utf8_lossy(&read.stdout).trim().parse().unwrap_or(0)
    }

    /// The boxes are right when a player that isn't ours finds every picture in them.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_player_decodes_a_cut_off_and_a_finished_recording() {
        if std::process::Command::new("ffprobe").arg("-version").output().is_err() {
            // CI installs it.
            assert!(std::env::var_os("CI").is_none(), "ffprobe is missing");
            eprintln!("skipped: no ffprobe here");
            return;
        }
        let pictures = seven_pictures();
        assert_eq!(pictures.len(), 7);
        let dir = tempfile::tempdir().unwrap();
        let record = |name: &str, audio: Option<(u32, u8)>| {
            let mut rec = MirrorRecorder::new(dir.path().join(name), 320, 240, 30, audio);
            for (i, picture) in pictures.iter().enumerate() {
                rec.on_packet(i == 0, i as u64 * 500_000, picture).unwrap();
            }
            rec
        };

        let cut = record("cut.mp4", None);
        let path = cut.path().to_owned();
        drop(cut);
        assert_eq!(decoded(&path, "v:0"), 6, "all but the one that waited for its fragment");

        let whole = record("whole.mp4", None).finish().unwrap();
        assert_eq!(decoded(&whole, "v:0"), 7);

        let mut with_sound = record("sound.mp4", Some((48_000, 2)));
        // 3 s of a quiet tone.
        let pcm: Vec<u8> = (0..144_000u32)
            .flat_map(|i| {
                let level = ((i as f32 / 48_000.0 * 440.0 * std::f32::consts::TAU).sin() * 3_000.0) as i16;
                [level.to_le_bytes(), level.to_le_bytes()].concat()
            })
            .collect();
        with_sound.on_audio_at(Instant::now(), 0, &pcm).unwrap();
        let with_sound = with_sound.finish().unwrap();
        assert_eq!(decoded(&with_sound, "v:0"), 7);
        // AAC has 1,024 samples in a frame.
        assert!(decoded(&with_sound, "a:0") >= 140, "the sound is in it");
    }

    #[test]
    fn a_recording_never_goes_over_a_file_that_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("taken.mp4");
        fs::write(&path, b"mine").unwrap();
        let mut rec = MirrorRecorder::new(path.clone(), 320, 240, 30, None);
        rec.on_packet(true, 0, &[0, 0, 0, 1, 0x65, 0x88]).unwrap();
        assert!(rec.on_packet(true, 500_000, &[0, 0, 0, 1, 0x65, 0x88]).is_err());
        assert!(rec.finish().is_err());
        assert_eq!(fs::read(&path).unwrap(), b"mine");
    }

    /// `/dev/full` takes no byte: a drive without room.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_drive_leaves_what_was_recorded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("full.mp4");
        let mut rec = three_seconds(path.clone(), None);
        let before = fs::read(&path).unwrap();
        rec.fill_drive();
        assert!(rec.on_packet(true, 3_500_000, &[0, 0, 0, 1, 0x65, 0x88]).is_err());
        assert_eq!(rec.finish().unwrap(), path);
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    #[test]
    fn a_gap_in_the_sound_is_filled_with_silence_and_jitter_is_not() {
        // 10 ms packets at 48 kHz: 480 frames each.
        assert_eq!(silence_gap_frames(1_000, 480, 11_000, 48_000), 0, "on time");
        assert_eq!(silence_gap_frames(1_000, 480, 31_000, 48_000), 0, "within the slack");
        assert_eq!(silence_gap_frames(1_000, 480, 2_011_000, 48_000), 96_000, "2 s of silence");
        assert_eq!(silence_gap_frames(5_000, 0, 1_000, 48_000), 0, "a packet from before the start");
        assert_eq!(
            silence_gap_frames(0, 0, u64::MAX, 48_000),
            3_600 * 48_000,
            "never more than an hour at once"
        );
    }

    #[test]
    fn recorded_sound_keeps_its_place_across_silent_gaps() {
        let dir = tempfile::tempdir().unwrap();
        let mut rec = MirrorRecorder::new(dir.path().join("gap.mp4"), 64, 64, 30, Some((48_000, 2)));
        let started = Instant::now();
        rec.video_started = Some(started);
        let packet = vec![1u8; 480 * 4];
        rec.on_audio_at(started, 0, &packet).unwrap();
        rec.on_audio_at(started, 10_000, &packet).unwrap();
        // Half a second with nothing sent, then sound again.
        rec.on_audio_at(started, 520_000, &packet).unwrap();
        assert_eq!(rec.audio_frames, 480 * 2 + 24_000 + 480);
        assert_eq!(rec.recorded_sound().len() as u64, rec.audio_frames * 4);
        assert!(rec.recorded_sound()[480 * 2 * 4..(480 * 2 + 24_000) * 4].iter().all(|&b| b == 0));
    }

    #[test]
    fn sound_from_before_the_first_keyframe_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let mut rec = MirrorRecorder::new(dir.path().join("early.mp4"), 64, 64, 30, Some((48_000, 2)));
        rec.on_audio_at(Instant::now(), 0, &[1u8; 480 * 4]).unwrap();
        assert_eq!(rec.audio_frames, 0);
        assert!(rec.recorded_sound().is_empty());
        assert_eq!(rec.audio_first_us, None);
    }

    #[test]
    fn sound_that_starts_after_the_picture_starts_as_far_in() {
        let dir = tempfile::tempdir().unwrap();
        let mut rec = MirrorRecorder::new(dir.path().join("lead.mp4"), 64, 64, 30, Some((48_000, 2)));
        let started = Instant::now();
        rec.video_started = Some(started);
        let packet = vec![1u8; 480 * 4];
        // The phone was silent for the first 2 s of the recording.
        let later = started + Duration::from_secs(2);
        rec.on_audio_at(later, 7_000_000, &packet).unwrap();
        assert_eq!(rec.audio_lead_frames, 96_000);
        assert_eq!(rec.recorded_sound().len(), (96_000 + 480) * 4);
        assert!(rec.recorded_sound()[..96_000 * 4].iter().all(|&b| b == 0));
        assert!(rec.recorded_sound()[96_000 * 4..].iter().all(|&b| b == 1));
        // Later packets keep their place from there.
        rec.on_audio_at(later, 7_010_000, &packet).unwrap();
        assert_eq!(rec.recorded_sound().len(), (96_000 + 960) * 4);
    }

    #[test]
    fn a_jump_in_the_phone_clock_adds_no_more_silence_than_time_passed() {
        let dir = tempfile::tempdir().unwrap();
        let mut rec = MirrorRecorder::new(dir.path().join("jump.mp4"), 64, 64, 30, Some((48_000, 2)));
        let started = Instant::now();
        rec.video_started = Some(started);
        let packet = vec![1u8; 480 * 4];
        rec.on_audio_at(started, 0, &packet).unwrap();
        for _ in 0..3 {
            rec.on_audio_at(started + Duration::from_millis(100), u64::MAX / 2, &packet).unwrap();
        }
        // 1.1 s of room, plus the real packets.
        assert!(rec.audio_frames <= 52_800 + 480 * 3, "{}", rec.audio_frames);
        assert_eq!(rec.recorded_sound().len() as u64, rec.audio_frames * 4);
    }

    #[test]
    fn an_hour_of_frames_keeps_its_length() {
        let hour = 60 * 60;
        let frame = |us: u64| RecordedFrame { pts_100ns: us * 10, keyframe: false, size: 1 };
        // 60 frames a second, as whole microseconds.
        let frames: Vec<_> = (0..=60 * hour).map(|i| frame(i * 1_000_000 / 60)).collect();
        let deltas = sample_deltas(&frames, 60);
        assert_eq!(deltas.len(), frames.len());
        let shown: u64 = deltas[..deltas.len() - 1].iter().map(|d| u64::from(*d)).sum();
        assert!(shown.abs_diff(90_000 * hour) <= 1, "{shown}");

        // Two at almost the same time: the tick the second needs comes off the next.
        let burst = [frame(0), frame(1), frame(2), frame(100_000)];
        assert_eq!(sample_deltas(&burst, 30), [1, 1, 8_998, 3_000]);
    }

    #[test]
    fn a_recording_over_13_hours_says_its_whole_length() {
        let day = 24 * 60 * 60 * u64::from(TIMESCALE);
        let (version, short) = timed_fields(&[TIMESCALE], 90_000);
        assert_eq!((version, short.len()), (0, 16));
        assert_eq!(short[8..], [0, 1, 0x5F, 0x90, 0, 1, 0x5F, 0x90]);
        let (version, long) = timed_fields(&[TIMESCALE], day);
        assert_eq!((version, long.len()), (1, 28));
        assert_eq!(long[16..20], TIMESCALE.to_be_bytes());
        assert_eq!(long[20..], day.to_be_bytes());

        // Pictures over a whole day.
        let frame = |hns: u64| RecordedFrame { pts_100ns: hns, keyframe: true, size: 7 };
        let frames = [frame(0), frame(12 * 3600 * 10_000_000), frame(24 * 3600 * 10_000_000)];
        let chunks = [Chunk { offset: 100, samples: 3 }];
        let index = build_index(320, 240, &SPS_PPS, &frames, 30, &chunks, None);
        let length = (day + 3_000).to_be_bytes();
        let mvhd = find(&index, &["moov", "mvhd"]);
        assert_eq!((mvhd[0], &mvhd[24..32]), (1, &length[..]));
        let mdhd = find(&index, &["moov", "trak", "mdia", "mdhd"]);
        assert_eq!((mdhd[0], &mdhd[24..32]), (1, &length[..]));
        let tkhd = find(&index, &["moov", "trak", "tkhd"]);
        assert_eq!((tkhd[0], &tkhd[28..36]), (1, &length[..]));
        assert_eq!(&tkhd[tkhd.len() - 8..], &[1, 0x40, 0, 0, 0, 240, 0, 0], "the size stays at the end");
    }

    #[test]
    fn sound_over_4_gb_says_its_whole_length() {
        let number = |bytes: &[u8]| bytes.iter().rev().fold(0u64, |n, b| (n << 8) | u64::from(*b));
        let small = wav_header(48_000, 2, Some(1_000));
        assert_eq!((&small[..4], &small[8..16]), (&b"RIFF"[..], &b"WAVEJUNK"[..]));
        assert_eq!((number(&small[4..8]), number(&small[76..])), (1_072, 1_000));
        // Cut off: as long as can be.
        let open = wav_header(48_000, 2, None);
        assert_eq!(&open[..4], b"RIFF");
        assert_eq!((number(&open[4..8]), number(&open[76..])), (0xFFFF_FFFF, 0xFFFF_FFFF));
        let long = wav_header(48_000, 2, Some(5_000_000_000));
        assert_eq!((&long[..4], &long[8..16]), (&b"RF64"[..], &b"WAVEds64"[..]));
        assert_eq!((number(&long[4..8]), number(&long[76..])), (0xFFFF_FFFF, 0xFFFF_FFFF));
        assert_eq!(number(&long[20..28]), 5_000_000_072);
        assert_eq!(number(&long[28..36]), 5_000_000_000);
        assert_eq!(number(&long[36..44]), 1_250_000_000, "of 4 bytes each");
        for header in [small, long] {
            assert_eq!((&header[48..52], &header[72..76]), (&b"fmt "[..], &b"data"[..]));
        }
    }

    #[test]
    fn a_half_made_copy_goes_once_nobody_works_on_it() {
        assert!(is_half_copy(".Recording 2026-12-28 10.00.00.4711.sound.mp4"));
        for other in [
            "Recording.4711.sound.mp4",
            ".sound.mp4",
            ".Rec.sound.mp4",
            ".Rec.12a.sound.mp4",
            ".4711.sound.mp4",
        ] {
            assert!(!is_half_copy(other), "{other}");
        }
        let dir = tempfile::tempdir().unwrap();
        let half = dir.path().join(".Rec.4711.sound.mp4");
        let mine = dir.path().join("Rec sound.mp4");
        fs::write(&half, b"half").unwrap();
        fs::write(&mine, b"mine").unwrap();
        let now = SystemTime::now();
        remove_half_copies(dir.path(), now + Duration::from_secs(60));
        assert!(half.exists(), "ffmpeg may be writing it");
        remove_half_copies(dir.path(), now + Duration::from_secs(2 * 60 * 60));
        assert!(!half.exists());
        assert!(mine.exists());
    }

    #[test]
    fn chunk_offsets_past_4_gib_use_co64() {
        let small = build_stco(&[1_000]);
        assert_eq!(&small[4..8], b"stco");
        assert_eq!(small.len(), 20);
        assert_eq!(&small[16..20], &1_000u32.to_be_bytes());
        let wide = build_stco(&[5_000_000_000]);
        assert_eq!(&wide[4..8], b"co64");
        assert_eq!(wide.len(), 24);
        assert_eq!(&wide[16..24], &5_000_000_000u64.to_be_bytes());
        assert_eq!(build_stco(&[u64::from(u32::MAX)]).len(), 20);
        let both = build_stco(&[1_000, 5_000_000_000]);
        assert_eq!(&both[4..8], b"co64");
        assert_eq!(&both[12..16], &2u32.to_be_bytes());
        assert_eq!(&both[16..24], &1_000u64.to_be_bytes());
    }

    #[test]
    fn merge_sps_pps_updates_each_parameter_set_in_place() {
        let mut buf = Vec::new();
        let sps1 = [0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0x00, 0x1F];
        let pps1 = [0x00, 0x00, 0x00, 0x01, 0x68, 0xCE, 0x3C, 0x80];
        merge_h264_sps_pps(&mut buf, &sps1);
        assert_eq!(buf, sps1);

        merge_h264_sps_pps(&mut buf, &pps1);
        let mut expected = Vec::new();
        expected.extend_from_slice(&sps1);
        expected.extend_from_slice(&pps1);
        assert_eq!(buf, expected);

        // Updating PPS alone preserves existing SPS and replaces PPS.
        let pps2 = [0x00, 0x00, 0x01, 0x68, 0xDE, 0xAD, 0xBE];
        merge_h264_sps_pps(&mut buf, &pps2);
        let mut expected2 = Vec::new();
        expected2.extend_from_slice(&sps1);
        expected2.extend_from_slice(&[0x00, 0x00, 0x00, 0x01, 0x68, 0xDE, 0xAD, 0xBE]);
        assert_eq!(buf, expected2);

        // Slice NAL without SPS/PPS leaves `buf` untouched.
        let idr = [0x00, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84];
        merge_h264_sps_pps(&mut buf, &idr);
        assert_eq!(buf, expected2);
    }

    #[test]
    fn has_idr_slice_detects_keyframe_nal() {
        let idr = [0x00, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84];
        let non_idr = [0x00, 0x00, 0x00, 0x01, 0x41, 0x9A, 0x22];
        assert!(has_idr_slice(&idr));
        assert!(!has_idr_slice(&non_idr));
    }

    #[test]
    fn is_parameter_only_ignores_slice_packets() {
        let params =
            [0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0x00, 0x1F, 0x00, 0x00, 0x00, 0x01, 0x68, 0xCE, 0x3C, 0x80];
        let with_slice =
            [0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0x00, 0x1F, 0x00, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84];
        assert!(is_parameter_only(&params));
        assert!(!is_parameter_only(&with_slice));
        assert!(!is_parameter_only(&[]));
    }

    #[test]
    fn local_timestamp_filename_has_expected_shape() {
        let name = local_timestamp_filename("Recording", "mp4");
        assert!(name.starts_with("Recording "), "unexpected filename: {name}");
        assert!(name.ends_with(".mp4"), "unexpected filename: {name}");
        // "Recording YYYY-MM-DD HH.MM.SS.mp4" -> length 33
        assert_eq!(name.len(), "Recording 2026-10-16 19.40.00.mp4".len());
    }

    #[test]
    fn recorder_writes_playable_mp4_from_synthetic_h264() {
        let dir = tempfile::tempdir().unwrap();
        let mp4_path = dir.path().join("synthetic.mp4");

        let mut rec = MirrorRecorder::new(mp4_path.clone(), 320, 240, 30, None);
        let sps_pps = [
            0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0xC0, 0x1F, 0xDA, 0x01, 0x40, 0x16, 0xEC, 0x04, 0x40, 0x00,
            0x00, 0x00, 0x01, 0x68, 0xCE, 0x3C, 0x80,
        ];
        rec.on_packet(false, 0, &sps_pps).unwrap();

        // Pre-keyframe P-slice is ignored until first keyframe arrives.
        let p_slice = [0x00, 0x00, 0x00, 0x01, 0x41, 0x9A, 0x24, 0x6C, 0x88];
        rec.on_packet(false, 10_000, &p_slice).unwrap();

        let mut idr = vec![0x00, 0x00, 0x00, 0x01, 0x65];
        idr.extend_from_slice(&[0x88u8; 64]);
        rec.on_packet(true, 33_333, &idr).unwrap();
        rec.on_packet(false, 66_666, &p_slice).unwrap();
        rec.on_packet(false, 100_000, &p_slice).unwrap();

        let saved = rec.finish().unwrap();
        assert_eq!(saved, mp4_path);
        let bytes = fs::read(&saved).unwrap();
        assert!(bytes.len() > 256, "unexpectedly small MP4: {} B", bytes.len());
        assert_eq!(&bytes[4..8], b"ftyp");
        assert!(contains_subslice(&bytes, b"moov"), "missing moov box");
        assert!(contains_subslice(&bytes, b"mdat"), "missing mdat box");
        assert!(contains_subslice(&bytes, b"avc1"), "missing avc1 sample entry");
        assert!(contains_subslice(&bytes, b"avcC"), "missing avcC config box");
    }

    #[cfg(linux_ffmpeg_video)]
    #[test]
    fn recorder_muxes_aac_audio_track_without_ffmpeg() {
        let dir = tempfile::tempdir().unwrap();
        let mp4_path = dir.path().join("synthetic_with_audio.mp4");

        // 0.25 seconds of 48 kHz stereo s16le 440 Hz sine wave (12,000 stereo frames = 48,000 bytes).
        let mut pcm_bytes = Vec::with_capacity(12_000 * 4);
        for i in 0..12_000 {
            let t = i as f32 / 48_000.0;
            let s = ((t * 440.0 * std::f32::consts::TAU).sin() * 12_000.0) as i16;
            pcm_bytes.extend_from_slice(&s.to_le_bytes());
            pcm_bytes.extend_from_slice(&s.to_le_bytes());
        }

        let encoded = encode_pcm_to_aac(48_000, 2, &pcm_bytes[..])
            .expect("in-process libavcodec AAC encoder should encode PCM");
        assert_eq!(encoded.sample_rate, 48_000);
        assert_eq!(encoded.channels, 2);
        assert!(!encoded.frame_sizes.is_empty());
        assert!(!encoded.payload.is_empty());

        let mut rec = MirrorRecorder::new(mp4_path.clone(), 320, 240, 30, Some((48_000, 2)));
        let sps_pps = [
            0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0xC0, 0x1F, 0xDA, 0x01, 0x40, 0x16, 0xEC, 0x04, 0x40, 0x00,
            0x00, 0x00, 0x01, 0x68, 0xCE, 0x3C, 0x80,
        ];
        rec.on_packet(false, 0, &sps_pps).unwrap();
        let mut idr = vec![0x00, 0x00, 0x00, 0x01, 0x65];
        idr.extend_from_slice(&[0x88u8; 64]);
        rec.on_packet(true, 33_333, &idr).unwrap();
        rec.on_audio(0, &pcm_bytes).unwrap();

        let saved = rec.finish().unwrap();
        let bytes = fs::read(&saved).unwrap();
        assert!(contains_subslice(&bytes, b"avc1"), "missing video avc1 sample entry");
        assert!(contains_subslice(&bytes, b"mp4a"), "missing audio mp4a sample entry");
        assert!(contains_subslice(&bytes, b"esds"), "missing audio esds descriptor box");
        assert!(contains_subslice(&bytes, b"soun"), "missing soun handler box");
    }
}
