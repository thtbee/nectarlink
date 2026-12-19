// SPDX-License-Identifier: GPL-3.0-or-later
//! Unix MP4 recording for mirrored phone screens and app windows.
//!
//! Video frames arrive as Annex-B H.264 access units and are muxed into an
//! ISO-BMFF (`.mp4`) container (`ftyp` + `moov` + `mdat` with `avc1`/`avcC`
//! sample entries) without re-encoding. When phone audio (16-bit PCM) is
//! present, the recorded PCM track is encoded to AAC in-process via
//! `libavcodec` (falling back to `ffmpeg` on `PATH` if `libavcodec` is
//! unavailable) and muxed alongside the H.264 video stream.

#![allow(unsafe_code)]

use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Instant, SystemTime, UNIX_EPOCH},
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

/// Splits an Annex-B byte stream into individual NAL payloads (without start codes).
pub fn split_annexb(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if i + 4 <= data.len() && data[i..i + 4] == [0, 0, 0, 1] {
            starts.push((i, i + 4));
            i += 4;
        } else if data[i..i + 3] == [0, 0, 1] {
            starts.push((i, i + 3));
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::with_capacity(starts.len());
    for (idx, &(_, payload_start)) in starts.iter().enumerate() {
        let payload_end = starts.get(idx + 1).map_or(data.len(), |&(next_code, _)| next_code);
        if payload_start < payload_end {
            out.push(&data[payload_start..payload_end]);
        }
    }
    out
}

/// Returns the 5-bit H.264 NAL unit type of a NAL payload (without start code).
pub fn nal_type(nal: &[u8]) -> Option<u8> {
    nal.first().map(|b| b & 0x1F)
}

/// Returns `true` if `data` contains an H.264 IDR slice (NAL type 5).
pub fn has_idr_slice(data: &[u8]) -> bool {
    split_annexb(data).into_iter().any(|nal| nal_type(nal) == Some(5))
}

/// Returns `true` if `data` is non-empty and every NAL unit is a parameter set (SPS/PPS).
pub fn is_parameter_only(data: &[u8]) -> bool {
    let nals = split_annexb(data);
    !nals.is_empty() && nals.into_iter().all(|nal| matches!(nal_type(nal), Some(7 | 8)))
}

/// The video codec of a mirror stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VideoCodec {
    #[default]
    H264,
    Hevc,
}

impl VideoCodec {
    /// From a stream's codec name ("h264", "h265").
    pub fn from_name(name: &str) -> VideoCodec {
        if name.eq_ignore_ascii_case("h265") || name.eq_ignore_ascii_case("hevc") {
            VideoCodec::Hevc
        } else {
            VideoCodec::H264
        }
    }
}

/// Whether recordings of `codec` streams can be made here: this muxer writes
/// H.264 (`avc1`) only.
pub fn can_record(codec: VideoCodec) -> bool {
    codec == VideoCodec::H264
}

/// Merges the parameter sets in `incoming` into `dest` (H.264 only here).
pub fn merge_sps_pps(codec: VideoCodec, dest: &mut Vec<u8>, incoming: &[u8]) {
    if codec == VideoCodec::H264 {
        merge_h264_sps_pps(dest, incoming);
    }
}

/// Extracts any SPS (NAL 7) and PPS (NAL 8) units from `incoming` and merges them
/// into `dest` with 4-byte `00 00 00 01` Annex-B start codes, preserving SPS-then-PPS order.
fn merge_h264_sps_pps(dest: &mut Vec<u8>, incoming: &[u8]) {
    let nals = split_annexb(incoming);
    if !nals.iter().any(|nal| matches!(nal_type(nal), Some(7 | 8))) {
        return;
    }
    let existing = split_annexb(dest);
    let mut sps: Option<Vec<u8>> =
        existing.iter().find(|nal| nal_type(nal) == Some(7)).map(|nal| (*nal).to_vec());
    let mut pps: Option<Vec<u8>> =
        existing.iter().find(|nal| nal_type(nal) == Some(8)).map(|nal| (*nal).to_vec());
    for nal in nals {
        match nal_type(nal) {
            Some(7) => sps = Some(nal.to_vec()),
            Some(8) => pps = Some(nal.to_vec()),
            _ => {}
        }
    }
    dest.clear();
    if let Some(s) = sps {
        dest.extend_from_slice(&[0, 0, 0, 1]);
        dest.extend_from_slice(&s);
    }
    if let Some(p) = pps {
        dest.extend_from_slice(&[0, 0, 0, 1]);
        dest.extend_from_slice(&p);
    }
}

#[derive(Debug, Clone, Copy)]
struct RecordedFrame {
    pts_100ns: u64,
    keyframe: bool,
    size: u32,
}

fn temp_payload_path_for(mp4_path: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let parent = mp4_path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let stem = mp4_path.file_stem().and_then(|s| s.to_str()).unwrap_or("rec");
    let pid = std::process::id();
    parent.join(format!(".{stem}.{pid}.{seq}.mdat.tmp"))
}

fn open_private_temp_file(path: &Path) -> std::io::Result<File> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o600)
            .open(path)
    }
    #[cfg(not(unix))]
    {
        fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(path)
    }
}

fn annexb_to_avcc_sample(data: &[u8]) -> Vec<u8> {
    let nals = split_annexb(data);
    let mut sample_bytes = Vec::with_capacity(data.len());
    for nal in &nals {
        if nal.is_empty() || matches!(nal_type(nal), Some(7..=9)) {
            continue;
        }
        let len = nal.len() as u32;
        sample_bytes.extend_from_slice(&len.to_be_bytes());
        sample_bytes.extend_from_slice(nal);
    }
    if sample_bytes.is_empty() {
        for nal in &nals {
            if nal.is_empty() {
                continue;
            }
            let len = nal.len() as u32;
            sample_bytes.extend_from_slice(&len.to_be_bytes());
            sample_bytes.extend_from_slice(nal);
        }
    }
    sample_bytes
}

/// Records a mirrored H.264 stream (and optional PCM audio stream) into an `.mp4` file.
#[derive(Debug)]
pub struct MirrorRecorder {
    path: PathBuf,
    payload_tmp_path: PathBuf,
    payload_file: Option<File>,
    payload_bytes: u64,
    width: u32,
    height: u32,
    fps: u32,
    audio_cfg: Option<(u32, u8)>,
    sps_pps: Vec<u8>,
    started: Instant,
    started_epoch_ms: i64,
    got_keyframe: bool,
    /// When the first keyframe was written: the picture's time zero.
    video_started: Option<Instant>,
    first_pts_us: Option<u64>,
    last_pts_us: u64,
    frames: Vec<RecordedFrame>,
    audio_pcm: Vec<u8>,
    /// The first audio packet's time, and how many frames are in `audio_pcm`
    /// since: a later packet that comes after a gap (the phone stops sending
    /// while it's silent) gets the gap filled with silence first.
    audio_first_us: Option<u64>,
    audio_frames: u64,
    /// Silence put before the first audio packet, which can come well after
    /// the picture started; not counted in `audio_frames`.
    audio_lead_frames: u64,
}

impl MirrorRecorder {
    pub fn new(
        path: PathBuf,
        width: u32,
        height: u32,
        fps: u32,
        audio_cfg: Option<(u32, u8)>,
    ) -> MirrorRecorder {
        let started_epoch_ms =
            SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let payload_tmp_path = temp_payload_path_for(&path);
        MirrorRecorder {
            path,
            payload_tmp_path,
            payload_file: None,
            payload_bytes: 0,
            width: width.max(1),
            height: height.max(1),
            fps: fps.max(1),
            audio_cfg,
            sps_pps: Vec::new(),
            started: Instant::now(),
            started_epoch_ms,
            got_keyframe: false,
            video_started: None,
            first_pts_us: None,
            last_pts_us: 0,
            frames: Vec::new(),
            audio_pcm: Vec::new(),
            audio_first_us: None,
            audio_frames: 0,
            audio_lead_frames: 0,
        }
    }

    pub fn started_at(&self) -> Instant {
        self.started
    }

    pub fn started_epoch_ms(&self) -> i64 {
        self.started_epoch_ms
    }

    /// Seeds cached SPS/PPS NAL units collected before recording started.
    pub fn set_sps_pps(&mut self, sps_pps: &[u8]) {
        if !sps_pps.is_empty() {
            merge_h264_sps_pps(&mut self.sps_pps, sps_pps);
        }
    }

    /// The stream's codec; only H.264 is recorded here (see [`can_record`]).
    pub fn set_codec(&mut self, _codec: VideoCodec) {}

    /// Whether the first keyframe is in: from then on the size is fixed.
    pub fn is_writing(&self) -> bool {
        self.got_keyframe
    }

    /// Updates stream dimensions before the first keyframe initializes the recording.
    pub fn on_config(&mut self, width: u32, height: u32) {
        if !self.got_keyframe && width > 0 && height > 0 {
            self.width = width;
            self.height = height;
        }
    }

    /// Updates audio configuration before the first keyframe initializes the recording.
    pub fn on_audio_config(&mut self, rate: u32, channels: u8) {
        if !self.got_keyframe && rate > 0 && channels > 0 {
            self.audio_cfg = Some((rate, channels));
        }
    }

    fn write_video_sample(&mut self, pts_100ns: u64, keyframe: bool, data: &[u8]) -> Result<(), String> {
        let sample_bytes = annexb_to_avcc_sample(data);
        if sample_bytes.is_empty() {
            return Ok(());
        }
        if self.payload_file.is_none() {
            let f = open_private_temp_file(&self.payload_tmp_path).map_err(|e| {
                format!("create temporary MP4 payload {}: {e}", self.payload_tmp_path.display())
            })?;
            self.payload_file = Some(f);
        }
        if let Some(f) = self.payload_file.as_mut() {
            f.write_all(&sample_bytes).map_err(|e| format!("write MP4 payload: {e}"))?;
        }
        let size = sample_bytes.len() as u32;
        self.payload_bytes = self.payload_bytes.saturating_add(u64::from(size));
        self.frames.push(RecordedFrame { pts_100ns, keyframe, size });
        Ok(())
    }

    /// Processes an incoming Annex-B H.264 access unit, streaming its AVCC
    /// payload bytes directly to the temporary `mdat` file on disk.
    pub fn on_packet(&mut self, keyframe: bool, time_us: u64, data: &[u8]) -> Result<(), String> {
        if data.is_empty() {
            return Ok(());
        }
        merge_h264_sps_pps(&mut self.sps_pps, data);

        if is_parameter_only(data) {
            return Ok(());
        }

        let is_keyframe = keyframe || has_idr_slice(data);
        if !self.got_keyframe {
            if !is_keyframe {
                return Ok(());
            }
            self.got_keyframe = true;
            self.video_started = Some(Instant::now());
        }

        let first_us = *self.first_pts_us.get_or_insert(time_us);
        let frame_duration_us = (1_000_000 / u64::from(self.fps.max(1))).max(1);
        let mut rel_us = time_us.saturating_sub(first_us);
        if !self.frames.is_empty() && rel_us <= self.last_pts_us {
            rel_us = self.last_pts_us + frame_duration_us;
        }
        self.last_pts_us = rel_us;
        let pts_100ns = rel_us.saturating_mul(10);

        self.write_video_sample(pts_100ns, is_keyframe, data)
    }

    /// Processes an incoming 16-bit interleaved PCM audio packet.
    pub fn on_audio(&mut self, time_us: u64, pcm: &[u8]) -> Result<(), String> {
        self.on_audio_at(Instant::now(), time_us, pcm)
    }

    fn on_audio_at(&mut self, now: Instant, time_us: u64, pcm: &[u8]) -> Result<(), String> {
        let Some((rate, channels)) = self.audio_cfg else {
            return Ok(());
        };
        if pcm.is_empty() || rate == 0 || channels == 0 {
            return Ok(());
        }
        // Sound from before the first keyframe has no picture to go with.
        let Some(video_started) = self.video_started else {
            return Ok(());
        };
        let frame_bytes = usize::from(channels) * 2;
        let elapsed_us =
            u64::try_from(now.saturating_duration_since(video_started).as_micros()).unwrap_or(u64::MAX);
        if self.audio_first_us.is_none() {
            // The phone sends nothing while it's silent: start the sound as far
            // into the picture as it came.
            self.audio_lead_frames = elapsed_us.saturating_mul(u64::from(rate)) / 1_000_000;
            self.push_silence(self.audio_lead_frames, frame_bytes);
        }
        let first = *self.audio_first_us.get_or_insert(time_us);
        let room = silence_room_frames(elapsed_us, rate)
            .saturating_sub(self.audio_lead_frames.saturating_add(self.audio_frames));
        let gap = silence_gap_frames(first, self.audio_frames, time_us, rate).min(room);
        if gap > 0 {
            self.push_silence(gap, frame_bytes);
            self.audio_frames += gap;
        }
        self.audio_pcm.extend_from_slice(pcm);
        self.audio_frames += (pcm.len() / frame_bytes) as u64;
        Ok(())
    }

    fn push_silence(&mut self, frames: u64, frame_bytes: usize) {
        let bytes = usize::try_from(frames).unwrap_or(usize::MAX).saturating_mul(frame_bytes);
        self.audio_pcm.resize(self.audio_pcm.len().saturating_add(bytes), 0);
    }

    /// Finalizes the MP4 container and flushes it to disk.
    pub fn finish(mut self) -> Result<PathBuf, String> {
        if self.frames.is_empty() || self.payload_bytes == 0 {
            self.payload_file = None;
            let _ = fs::remove_file(&self.payload_tmp_path);
            let _ = fs::remove_file(&self.path);
            return Err("No video frames were recorded yet.".into());
        }
        if let Some(mut f) = self.payload_file.take() {
            let _ = f.flush();
        }
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let audio_cfg =
            self.audio_cfg.filter(|&(rate, channels)| !self.audio_pcm.is_empty() && rate > 0 && channels > 0);
        let encoded_audio =
            audio_cfg.and_then(|(rate, channels)| encode_pcm_to_aac(rate, channels, &self.audio_pcm));

        let write_res = write_mp4_container(
            &self.path,
            &self.payload_tmp_path,
            self.payload_bytes,
            self.width,
            self.height,
            self.fps,
            &self.sps_pps,
            &self.frames,
            encoded_audio.as_ref(),
        );
        let _ = fs::remove_file(&self.payload_tmp_path);
        write_res?;

        if encoded_audio.is_none()
            && let Some((rate, channels)) = audio_cfg
        {
            mux_audio_with_ffmpeg(&self.path, rate, channels, &self.audio_pcm);
        }

        Ok(self.path.clone())
    }
}

impl Drop for MirrorRecorder {
    fn drop(&mut self) {
        self.payload_file = None;
        let _ = fs::remove_file(&self.payload_tmp_path);
    }
}

fn mux_audio_with_ffmpeg(mp4_path: &Path, rate: u32, channels: u8, pcm: &[u8]) {
    use std::os::unix::fs::OpenOptionsExt;

    let parent = mp4_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = mp4_path.file_stem().and_then(|s| s.to_str()).unwrap_or("rec");
    let pid = std::process::id();
    let video_tmp = parent.join(format!(".{stem}.{pid}.video.mp4"));
    let audio_tmp = parent.join(format!(".{stem}.{pid}.audio.pcm"));

    let Ok(mut src_file) = fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(mp4_path)
    else {
        return;
    };
    let Ok(mut v_out) = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open(&video_tmp)
    else {
        return;
    };
    if std::io::copy(&mut src_file, &mut v_out).is_err() {
        let _ = fs::remove_file(&video_tmp);
        return;
    }
    drop(v_out);
    drop(src_file);

    let Ok(mut a_out) = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open(&audio_tmp)
    else {
        let _ = fs::remove_file(&video_tmp);
        return;
    };
    if a_out.write_all(pcm).is_err() {
        drop(a_out);
        let _ = fs::remove_file(&video_tmp);
        let _ = fs::remove_file(&audio_tmp);
        return;
    }
    drop(a_out);

    let status = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i"])
        .arg(&video_tmp)
        .args(["-f", "s16le", "-ar", &rate.to_string(), "-ac", &channels.to_string(), "-i"])
        .arg(&audio_tmp)
        .args(["-c:v", "copy", "-c:a", "aac", "-b:a", "128k", "-shortest", "-movflags", "+faststart"])
        .arg(mp4_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    if !status.is_ok_and(|s| s.success()) {
        // Restore pure-Rust video MP4 if ffmpeg was unavailable or failed.
        let _ = fs::copy(&video_tmp, mp4_path);
    }
    let _ = fs::remove_file(&video_tmp);
    let _ = fs::remove_file(&audio_tmp);
}

const TIMESCALE: u32 = 90_000;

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

struct EncodedAacTrack {
    sample_rate: u32,
    channels: u8,
    frame_sizes: Vec<u32>,
    payload: Vec<u8>,
}

#[cfg(linux_ffmpeg_video)]
unsafe extern "C" {
    fn nectarlink_video_aac_encoder_create(
        sample_rate: std::ffi::c_int,
        channels: std::ffi::c_int,
        error: *mut std::ffi::c_char,
        capacity: usize,
    ) -> *mut std::ffi::c_void;
    fn nectarlink_video_aac_encoder_destroy(encoder: *mut std::ffi::c_void);
    fn nectarlink_video_aac_encoder_send(
        encoder: *mut std::ffi::c_void,
        pcm: *const i16,
        frames: usize,
        error: *mut std::ffi::c_char,
        capacity: usize,
    ) -> std::ffi::c_int;
    fn nectarlink_video_aac_encoder_receive(
        encoder: *mut std::ffi::c_void,
        bytes: *mut *const u8,
        length: *mut usize,
        error: *mut std::ffi::c_char,
        capacity: usize,
    ) -> std::ffi::c_int;
}

/// Encodes 16-bit signed little-endian interleaved PCM (`pcm_s16le`) into raw AAC-LC packets
/// in-process using the FFmpeg ABI adapter (`linux_video_codec.cpp`).
#[cfg(linux_ffmpeg_video)]
fn encode_pcm_to_aac(rate: u32, channels: u8, pcm_s16le: &[u8]) -> Option<EncodedAacTrack> {
    let ch = channels.clamp(1, 2) as usize;
    let total_pcm_frames = pcm_s16le.len() / (ch * 2);
    if total_pcm_frames == 0 || rate == 0 {
        return None;
    }
    let samples: Vec<i16> = pcm_s16le
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .take(total_pcm_frames * ch)
        .map(i16::from_le_bytes)
        .collect();

    unsafe {
        let mut error = [0 as std::ffi::c_char; 256];
        let enc = nectarlink_video_aac_encoder_create(
            rate as std::ffi::c_int,
            ch as std::ffi::c_int,
            error.as_mut_ptr(),
            error.len(),
        );
        if enc.is_null() {
            return None;
        }
        struct Guard(*mut std::ffi::c_void);
        impl Drop for Guard {
            fn drop(&mut self) {
                unsafe { nectarlink_video_aac_encoder_destroy(self.0) };
            }
        }
        let guard = Guard(enc);
        if nectarlink_video_aac_encoder_send(
            guard.0,
            samples.as_ptr(),
            total_pcm_frames,
            error.as_mut_ptr(),
            error.len(),
        ) < 0
            || nectarlink_video_aac_encoder_send(
                guard.0,
                std::ptr::null(),
                0,
                error.as_mut_ptr(),
                error.len(),
            ) < 0
        {
            return None;
        }

        let mut frame_sizes = Vec::new();
        let mut payload = Vec::new();
        loop {
            let mut ptr: *const u8 = std::ptr::null();
            let mut len = 0usize;
            let status = nectarlink_video_aac_encoder_receive(
                guard.0,
                &mut ptr,
                &mut len,
                error.as_mut_ptr(),
                error.len(),
            );
            if status < 0 {
                return None;
            }
            if status == 0 {
                break;
            }
            if !ptr.is_null() && len > 0 {
                frame_sizes.push(len as u32);
                payload.extend_from_slice(std::slice::from_raw_parts(ptr, len));
            }
        }
        if frame_sizes.is_empty() || payload.is_empty() {
            return None;
        }
        Some(EncodedAacTrack { sample_rate: rate, channels: ch as u8, frame_sizes, payload })
    }
}

#[cfg(not(linux_ffmpeg_video))]
fn encode_pcm_to_aac(_rate: u32, _channels: u8, _pcm_s16le: &[u8]) -> Option<EncodedAacTrack> {
    None
}

#[allow(clippy::too_many_arguments)]
fn write_mp4_container(
    path: &Path,
    payload_tmp_path: &Path,
    payload_bytes: u64,
    width: u32,
    height: u32,
    fps: u32,
    sps_pps: &[u8],
    frames: &[RecordedFrame],
    audio_track: Option<&EncodedAacTrack>,
) -> Result<(), String> {
    let default_delta = (TIMESCALE / fps.max(1)).max(1);
    let mut sample_sizes = Vec::with_capacity(frames.len());
    let mut sample_deltas = Vec::with_capacity(frames.len());
    let mut sync_samples = Vec::new();

    for (idx, frame) in frames.iter().enumerate() {
        sample_sizes.push(frame.size);

        let delta = if let Some(next) = frames.get(idx + 1) {
            let diff_100ns = next.pts_100ns.saturating_sub(frame.pts_100ns);
            ((diff_100ns * u64::from(TIMESCALE)) / 10_000_000).max(1) as u32
        } else {
            default_delta
        };
        sample_deltas.push(delta);

        if frame.keyframe {
            sync_samples.push((idx + 1) as u32);
        }
    }

    if sync_samples.is_empty() {
        sync_samples.push(1);
    }

    let audio_payload_bytes = audio_track.map_or(0u64, |a| a.payload.len() as u64);
    let total_mdat_payload = payload_bytes.saturating_add(audio_payload_bytes);

    let (sps, pps) = extract_sps_and_pps_vecs(sps_pps);
    let ftyp = build_ftyp();
    let dummy_moov = build_moov(
        width.max(1) as u16,
        height.max(1) as u16,
        &sps,
        &pps,
        &sample_deltas,
        &sync_samples,
        &sample_sizes,
        0,
        audio_track,
        0,
    );
    let use_large_mdat = total_mdat_payload + 8 > u64::from(u32::MAX);
    let mdat_header_len = if use_large_mdat { 16 } else { 8 };
    // The sound comes after the whole picture: past 4 GiB its offset needs a
    // `co64` box, which is 4 bytes longer than the `stco` in `dummy_moov`.
    let audio_offset_if_wide = (ftyp.len() + dummy_moov.len() + 4 + mdat_header_len) as u64 + payload_bytes;
    let audio_wide = audio_track.is_some() && audio_offset_if_wide > u64::from(u32::MAX);
    let moov_len = dummy_moov.len() + if audio_wide { 4 } else { 0 };
    let video_chunk_offset = (ftyp.len() + moov_len + mdat_header_len) as u32;
    let audio_chunk_offset = u64::from(video_chunk_offset) + payload_bytes;
    let moov = build_moov(
        width.max(1) as u16,
        height.max(1) as u16,
        &sps,
        &pps,
        &sample_deltas,
        &sync_samples,
        &sample_sizes,
        video_chunk_offset,
        audio_track,
        audio_chunk_offset,
    );

    let mut payload_reader = File::open(payload_tmp_path)
        .map_err(|e| format!("open temporary MP4 payload {}: {e}", payload_tmp_path.display()))?;
    let mut file = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    file.write_all(&ftyp).map_err(|e| e.to_string())?;
    file.write_all(&moov).map_err(|e| e.to_string())?;
    if use_large_mdat {
        file.write_all(&1u32.to_be_bytes()).map_err(|e| e.to_string())?;
        file.write_all(b"mdat").map_err(|e| e.to_string())?;
        file.write_all(&(total_mdat_payload + 16).to_be_bytes()).map_err(|e| e.to_string())?;
    } else {
        let total = (total_mdat_payload as u32).saturating_add(8);
        file.write_all(&total.to_be_bytes()).map_err(|e| e.to_string())?;
        file.write_all(b"mdat").map_err(|e| e.to_string())?;
    }
    std::io::copy(&mut payload_reader, &mut file).map_err(|e| e.to_string())?;
    if let Some(audio) = audio_track {
        file.write_all(&audio.payload).map_err(|e| e.to_string())?;
    }
    file.flush().map_err(|e| e.to_string())?;
    Ok(())
}

fn extract_sps_and_pps_vecs(sps_pps: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut sps = None;
    let mut pps = None;
    for nal in split_annexb(sps_pps) {
        match nal_type(nal) {
            Some(7) => sps = Some(nal.to_vec()),
            Some(8) => pps = Some(nal.to_vec()),
            _ => {}
        }
    }
    let sps = sps.unwrap_or_else(|| vec![0x67, 0x42, 0xC0, 0x1F, 0xDA, 0x01, 0x40, 0x16, 0xEC, 0x04, 0x40]);
    let pps = pps.unwrap_or_else(|| vec![0x68, 0xCE, 0x3C, 0x80]);
    (sps, pps)
}

fn build_ftyp() -> Vec<u8> {
    let mut body = Vec::with_capacity(24);
    body.extend_from_slice(b"isom");
    body.extend_from_slice(&0x0000_0200u32.to_be_bytes());
    body.extend_from_slice(b"isom");
    body.extend_from_slice(b"iso2");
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
    chunk_offset: u32,
    audio_track: Option<&EncodedAacTrack>,
    audio_chunk_offset: u64,
) -> Vec<u8> {
    let total_duration: u32 = sample_deltas.iter().copied().fold(0u32, u32::saturating_add).max(1);
    let next_track_id = if audio_track.is_some() { 3 } else { 2 };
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
        chunk_offset,
    );
    let audio_trak = audio_track.map(|a| build_audio_trak(a, audio_chunk_offset)).unwrap_or_default();
    let mut body = Vec::with_capacity(mvhd.len() + trak.len() + audio_trak.len());
    body.extend_from_slice(&mvhd);
    body.extend_from_slice(&trak);
    body.extend_from_slice(&audio_trak);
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

fn aac_lc_audio_specific_config(sample_rate: u32, channels: u8) -> [u8; 2] {
    let freq_idx: u8 = match sample_rate {
        96_000 => 0,
        88_200 => 1,
        64_000 => 2,
        48_000 => 3,
        44_100 => 4,
        32_000 => 5,
        24_000 => 6,
        22_050 => 7,
        16_000 => 8,
        12_000 => 9,
        11_025 => 10,
        8_000 => 11,
        7_350 => 12,
        _ => 3,
    };
    let ch = channels.clamp(1, 2);
    let b0 = (2u8 << 3) | ((freq_idx >> 1) & 0x07);
    let b1 = ((freq_idx & 0x01) << 7) | ((ch & 0x0F) << 3);
    [b0, b1]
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

    let stsc = build_stsc(num_frames);
    let stsz = build_stsz(&audio.frame_sizes);
    let stco = build_stco(chunk_offset);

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
    chunk_offset: u32,
) -> Vec<u8> {
    let tkhd = build_tkhd(width, height, duration);
    let mdia = build_mdia(
        width,
        height,
        duration,
        sps,
        pps,
        sample_deltas,
        sync_samples,
        sample_sizes,
        chunk_offset,
    );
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
    chunk_offset: u32,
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

    let minf = build_minf(width, height, sps, pps, sample_deltas, sync_samples, sample_sizes, chunk_offset);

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
    chunk_offset: u32,
) -> Vec<u8> {
    let vmhd = mp4_full_box(b"vmhd", 0, 1, &[0u8; 8]);
    let url = mp4_full_box(b"url ", 0, 1, &[]);
    let mut dref_body = Vec::with_capacity(4 + url.len());
    dref_body.extend_from_slice(&1u32.to_be_bytes());
    dref_body.extend_from_slice(&url);
    let dref = mp4_full_box(b"dref", 0, 0, &dref_body);
    let dinf = mp4_box(b"dinf", &dref);

    let stbl = build_stbl(width, height, sps, pps, sample_deltas, sync_samples, sample_sizes, chunk_offset);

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
    chunk_offset: u32,
) -> Vec<u8> {
    let stsd = build_stsd(width, height, sps, pps);
    let stts = build_stts(sample_deltas);
    let stss = build_stss(sync_samples);
    let stsc = build_stsc(sample_sizes.len() as u32);
    let stsz = build_stsz(sample_sizes);
    let stco = build_stco(u64::from(chunk_offset));

    let mut body = Vec::new();
    body.extend_from_slice(&stsd);
    body.extend_from_slice(&stts);
    body.extend_from_slice(&stss);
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

fn build_stsc(total_samples: u32) -> Vec<u8> {
    let mut body = Vec::with_capacity(16);
    body.extend_from_slice(&1u32.to_be_bytes()); // entry_count = 1
    body.extend_from_slice(&1u32.to_be_bytes()); // first_chunk = 1
    body.extend_from_slice(&total_samples.to_be_bytes()); // samples_per_chunk
    body.extend_from_slice(&1u32.to_be_bytes()); // sample_description_index = 1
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

/// One chunk's offset: `stco`, or `co64` once it's past 4 GiB.
fn build_stco(chunk_offset: u64) -> Vec<u8> {
    let mut body = Vec::with_capacity(12);
    body.extend_from_slice(&1u32.to_be_bytes()); // entry_count = 1
    match u32::try_from(chunk_offset) {
        Ok(offset) => {
            body.extend_from_slice(&offset.to_be_bytes());
            mp4_full_box(b"stco", 0, 0, &body)
        }
        Err(_) => {
            body.extend_from_slice(&chunk_offset.to_be_bytes());
            mp4_full_box(b"co64", 0, 0, &body)
        }
    }
}

/// Frames of silence to put before a sound packet stamped `time_us`, when the
/// sound so far (`frames_so_far` from `first_us`) ends more than a little
/// before it: the phone sends nothing while it's silent. Small jitter is left
/// alone, and one gap is never filled with more than an hour.
fn silence_gap_frames(first_us: u64, frames_so_far: u64, time_us: u64, rate: u32) -> u64 {
    const SLACK_US: u64 = 30_000;
    const MAX_GAP_US: u64 = 3_600_000_000;
    let rate = u64::from(rate.max(1));
    let played_until = first_us.saturating_add(frames_so_far.saturating_mul(1_000_000) / rate);
    let gap_us = time_us.saturating_sub(played_until);
    if gap_us <= SLACK_US {
        return 0;
    }
    gap_us.min(MAX_GAP_US).saturating_mul(rate) / 1_000_000
}

/// The most sound frames the recording can hold `elapsed_us` after its
/// picture started, with a second to spare: a jump in the phone's clock is
/// never filled with more silence than really passed.
fn silence_room_frames(elapsed_us: u64, rate: u32) -> u64 {
    const SPARE_US: u64 = 1_000_000;
    elapsed_us.saturating_add(SPARE_US).saturating_mul(u64::from(rate.max(1))) / 1_000_000
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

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
        let dir = std::env::temp_dir().join(format!("nl-mp4-gap-{}", std::process::id()));
        let mut rec = MirrorRecorder::new(dir.join("gap.mp4"), 64, 64, 30, Some((48_000, 2)));
        let started = Instant::now();
        rec.video_started = Some(started);
        let packet = vec![1u8; 480 * 4];
        rec.on_audio_at(started, 0, &packet).unwrap();
        rec.on_audio_at(started, 10_000, &packet).unwrap();
        // Half a second with nothing sent, then sound again.
        rec.on_audio_at(started, 520_000, &packet).unwrap();
        assert_eq!(rec.audio_frames, 480 * 2 + 24_000 + 480);
        assert_eq!(rec.audio_pcm.len() as u64, rec.audio_frames * 4);
        assert!(rec.audio_pcm[480 * 2 * 4..(480 * 2 + 24_000) * 4].iter().all(|&b| b == 0));
    }

    #[test]
    fn sound_from_before_the_first_keyframe_is_left_out() {
        let dir = std::env::temp_dir().join(format!("nl-mp4-early-{}", std::process::id()));
        let mut rec = MirrorRecorder::new(dir.join("early.mp4"), 64, 64, 30, Some((48_000, 2)));
        rec.on_audio_at(Instant::now(), 0, &[1u8; 480 * 4]).unwrap();
        assert_eq!(rec.audio_frames, 0);
        assert!(rec.audio_pcm.is_empty());
        assert_eq!(rec.audio_first_us, None);
    }

    #[test]
    fn sound_that_starts_after_the_picture_starts_as_far_in() {
        let dir = std::env::temp_dir().join(format!("nl-mp4-lead-{}", std::process::id()));
        let mut rec = MirrorRecorder::new(dir.join("lead.mp4"), 64, 64, 30, Some((48_000, 2)));
        let started = Instant::now();
        rec.video_started = Some(started);
        let packet = vec![1u8; 480 * 4];
        // The phone was silent for the first 2 s of the recording.
        let later = started + Duration::from_secs(2);
        rec.on_audio_at(later, 7_000_000, &packet).unwrap();
        assert_eq!(rec.audio_lead_frames, 96_000);
        assert_eq!(rec.audio_pcm.len(), (96_000 + 480) * 4);
        assert!(rec.audio_pcm[..96_000 * 4].iter().all(|&b| b == 0));
        assert!(rec.audio_pcm[96_000 * 4..].iter().all(|&b| b == 1));
        // Later packets keep their place from there.
        rec.on_audio_at(later, 7_010_000, &packet).unwrap();
        assert_eq!(rec.audio_pcm.len(), (96_000 + 960) * 4);
    }

    #[test]
    fn a_jump_in_the_phone_clock_adds_no_more_silence_than_time_passed() {
        let dir = std::env::temp_dir().join(format!("nl-mp4-jump-{}", std::process::id()));
        let mut rec = MirrorRecorder::new(dir.join("jump.mp4"), 64, 64, 30, Some((48_000, 2)));
        let started = Instant::now();
        rec.video_started = Some(started);
        let packet = vec![1u8; 480 * 4];
        rec.on_audio_at(started, 0, &packet).unwrap();
        for _ in 0..3 {
            rec.on_audio_at(started + Duration::from_millis(100), u64::MAX / 2, &packet).unwrap();
        }
        // 1.1 s of room, plus the real packets.
        assert!(rec.audio_frames <= 52_800 + 480 * 3, "{}", rec.audio_frames);
        assert_eq!(rec.audio_pcm.len() as u64, rec.audio_frames * 4);
    }

    #[test]
    fn chunk_offsets_past_4_gib_use_co64() {
        let small = build_stco(1_000);
        assert_eq!(&small[4..8], b"stco");
        assert_eq!(small.len(), 20);
        assert_eq!(&small[16..20], &1_000u32.to_be_bytes());
        let wide = build_stco(5_000_000_000);
        assert_eq!(&wide[4..8], b"co64");
        assert_eq!(wide.len(), 24);
        assert_eq!(&wide[16..24], &5_000_000_000u64.to_be_bytes());
        assert_eq!(build_stco(u64::from(u32::MAX)).len(), 20);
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

        let encoded = encode_pcm_to_aac(48_000, 2, &pcm_bytes)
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
