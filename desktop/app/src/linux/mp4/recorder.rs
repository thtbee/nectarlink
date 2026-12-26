// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[derive(Debug, Clone, Copy)]
pub(super) struct RecordedFrame {
    pub(super) pts_100ns: u64,
    pub(super) keyframe: bool,
    pub(super) size: u32,
}

fn temp_path_for(mp4_path: &Path, kind: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let parent = mp4_path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let stem = mp4_path.file_stem().and_then(|s| s.to_str()).unwrap_or("rec");
    let pid = std::process::id();
    parent.join(format!(".{stem}.{pid}.{seq}.{kind}.tmp"))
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

/// Records a mirrored H.264 stream (and optional PCM audio stream) into an `.mp4` file.
#[derive(Debug)]
pub struct MirrorRecorder {
    pub(super) path: PathBuf,
    pub(super) payload_tmp_path: PathBuf,
    payload_file: Option<File>,
    pub(super) payload_bytes: u64,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) fps: u32,
    audio_cfg: Option<(u32, u8)>,
    pub(super) sps_pps: Vec<u8>,
    got_keyframe: bool,
    /// When the first keyframe was written: the picture's time zero.
    pub(super) video_started: Option<Instant>,
    first_pts_us: Option<u64>,
    last_pts_us: u64,
    pub(super) frames: Vec<RecordedFrame>,
    /// The sound as it came, on disk until the end: an hour is 700 MB.
    audio_tmp_path: PathBuf,
    audio_file: Option<std::io::BufWriter<File>>,
    /// The first audio packet's time, and how many frames were written
    /// since: a later packet that comes after a gap (the phone stops sending
    /// while it's silent) gets the gap filled with silence first.
    pub(super) audio_first_us: Option<u64>,
    pub(super) audio_frames: u64,
    /// Silence put before the first audio packet, which can come well after
    /// the picture started; not counted in `audio_frames`.
    pub(super) audio_lead_frames: u64,
}

impl MirrorRecorder {
    pub fn new(
        path: PathBuf,
        width: u32,
        height: u32,
        fps: u32,
        audio_cfg: Option<(u32, u8)>,
    ) -> MirrorRecorder {
        let payload_tmp_path = temp_path_for(&path, "mdat");
        let audio_tmp_path = temp_path_for(&path, "pcm");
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
            got_keyframe: false,
            video_started: None,
            first_pts_us: None,
            last_pts_us: 0,
            frames: Vec::new(),
            audio_tmp_path,
            audio_file: None,
            audio_first_us: None,
            audio_frames: 0,
            audio_lead_frames: 0,
        }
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

    pub(super) fn on_audio_at(&mut self, now: Instant, time_us: u64, pcm: &[u8]) -> Result<(), String> {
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
            self.push_silence(self.audio_lead_frames, frame_bytes)?;
        }
        let first = *self.audio_first_us.get_or_insert(time_us);
        let room = silence_room_frames(elapsed_us, rate)
            .saturating_sub(self.audio_lead_frames.saturating_add(self.audio_frames));
        let gap = silence_gap_frames(first, self.audio_frames, time_us, rate).min(room);
        if gap > 0 {
            self.push_silence(gap, frame_bytes)?;
            self.audio_frames += gap;
        }
        self.push_sound(pcm)?;
        self.audio_frames += (pcm.len() / frame_bytes) as u64;
        Ok(())
    }

    fn push_sound(&mut self, pcm: &[u8]) -> Result<(), String> {
        let path = &self.audio_tmp_path;
        let failed = |e: std::io::Error| format!("write the recording's sound {}: {e}", path.display());
        let file = match &mut self.audio_file {
            Some(file) => file,
            none => none.insert(std::io::BufWriter::new(open_private_temp_file(path).map_err(failed)?)),
        };
        file.write_all(pcm).map_err(failed)
    }

    fn push_silence(&mut self, frames: u64, frame_bytes: usize) -> Result<(), String> {
        const AT_ONCE: u64 = 4096;
        let silence = vec![0u8; AT_ONCE as usize * frame_bytes];
        let mut left = frames;
        while left > 0 {
            let now = left.min(AT_ONCE);
            self.push_sound(&silence[..now as usize * frame_bytes])?;
            left -= now;
        }
        Ok(())
    }

    /// What was written of the sound so far.
    #[cfg(test)]
    pub(super) fn recorded_sound(&mut self) -> Vec<u8> {
        if let Some(file) = &mut self.audio_file {
            file.flush().unwrap();
        }
        fs::read(&self.audio_tmp_path).unwrap_or_default()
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

        // The picture is kept even when the sound can't be.
        let has_sound = self.audio_file.take().is_some_and(|mut file| file.flush().is_ok());
        let audio_cfg = self.audio_cfg.filter(|&(rate, channels)| has_sound && rate > 0 && channels > 0);
        let encoded_audio = audio_cfg.and_then(|(rate, channels)| {
            encode_pcm_to_aac(rate, channels, File::open(&self.audio_tmp_path).ok()?)
        });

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
            mux_audio_with_ffmpeg(&self.path, rate, channels, &self.audio_tmp_path);
        }

        Ok(self.path.clone())
    }
}

impl Drop for MirrorRecorder {
    fn drop(&mut self) {
        self.payload_file = None;
        let _ = fs::remove_file(&self.payload_tmp_path);
        self.audio_file = None;
        let _ = fs::remove_file(&self.audio_tmp_path);
    }
}

fn mux_audio_with_ffmpeg(mp4_path: &Path, rate: u32, channels: u8, pcm: &Path) {
    use std::os::unix::fs::OpenOptionsExt;

    let parent = mp4_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = mp4_path.file_stem().and_then(|s| s.to_str()).unwrap_or("rec");
    let pid = std::process::id();
    let video_tmp = parent.join(format!(".{stem}.{pid}.video.mp4"));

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

    let status = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i"])
        .arg(&video_tmp)
        .args(["-f", "s16le", "-ar", &rate.to_string(), "-ac", &channels.to_string(), "-i"])
        .arg(pcm)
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
}
