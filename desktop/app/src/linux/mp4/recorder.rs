// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[derive(Debug, Clone, Copy)]
pub(super) struct RecordedFrame {
    pub(super) pts_100ns: u64,
    pub(super) keyframe: bool,
    pub(super) size: u32,
}

/// A fragment is written once it holds this much time or this many bytes: what
/// a crash or a power cut can cost at most.
const FRAGMENT_HNS: u64 = 10_000_000;
const FRAGMENT_BYTES: usize = 4 * 1024 * 1024;

/// Where the sound of the recording at `mp4_path` goes until it's in there. It
/// stays when it can't be put in.
pub fn sound_path(mp4_path: &Path) -> PathBuf {
    let stem = mp4_path.file_stem().and_then(|s| s.to_str()).unwrap_or("rec");
    mp4_path.with_file_name(format!("{stem} sound.wav"))
}

/// The bytes before the samples of a WAV file.
pub(super) const WAV_HEADER: usize = 80;

/// The header of a WAV file with `bytes` of 16-bit samples, or (`None`) with as many as
/// there are, for players that find `u32::MAX`.
///
/// Over 4 GB, about 6 hours of stereo, the lengths don't fit a WAV file's 32 bits. They go into
/// the room kept for them behind `WAVE` then, which makes it an RF64 file (EBU Tech 3306);
/// players skip that room otherwise.
pub(super) fn wav_header(rate: u32, channels: u8, bytes: Option<u64>) -> [u8; WAV_HEADER] {
    const RIFF_REST: u64 = WAV_HEADER as u64 - 8;
    let frame = u32::from(channels) * 2;
    let riff = bytes.map(|bytes| bytes.saturating_add(RIFF_REST));
    let short = riff.and_then(|riff| u32::try_from(riff).ok());
    let mut out = [0u8; WAV_HEADER];
    out[..4].copy_from_slice(b"RIFF");
    out[4..8].copy_from_slice(&short.unwrap_or(u32::MAX).to_le_bytes());
    out[8..12].copy_from_slice(b"WAVE");
    out[12..16].copy_from_slice(b"JUNK");
    out[16..20].copy_from_slice(&28u32.to_le_bytes());
    if let (Some(bytes), Some(riff), None) = (bytes, riff, short) {
        out[..4].copy_from_slice(b"RF64");
        out[12..16].copy_from_slice(b"ds64");
        out[20..28].copy_from_slice(&riff.to_le_bytes());
        out[28..36].copy_from_slice(&bytes.to_le_bytes());
        out[36..44].copy_from_slice(&(bytes / u64::from(frame.max(1))).to_le_bytes());
        // No table of other long chunks: its length, 0, ends this one.
    }
    out[48..52].copy_from_slice(b"fmt ");
    out[52..56].copy_from_slice(&16u32.to_le_bytes());
    out[56..58].copy_from_slice(&1u16.to_le_bytes()); // PCM
    out[58..60].copy_from_slice(&u16::from(channels).to_le_bytes());
    out[60..64].copy_from_slice(&rate.to_le_bytes());
    out[64..68].copy_from_slice(&rate.saturating_mul(frame).to_le_bytes());
    out[68..70].copy_from_slice(&(frame as u16).to_le_bytes());
    out[70..72].copy_from_slice(&16u16.to_le_bytes());
    out[72..76].copy_from_slice(b"data");
    let data = short.map_or(u32::MAX, |riff| riff - RIFF_REST as u32);
    out[76..].copy_from_slice(&data.to_le_bytes());
    out
}

/// Makes a new file, never over one that's there.
fn create_new(path: &Path) -> std::io::Result<File> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    fs::OpenOptions::new().read(true).write(true).create_new(true).open(path)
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
///
/// While it goes on the file is a row of fragments, each complete in itself, so
/// it plays up to the last one whatever happens: a crash, a full drive, one
/// that's unplugged. [`finish`](Self::finish) adds the sound and one index for
/// everything behind them and makes it an ordinary MP4, in place: no second
/// copy of the picture is ever needed.
#[derive(Debug)]
pub struct MirrorRecorder {
    pub(super) path: PathBuf,
    file: Option<File>,
    /// Where the file's last whole fragment ends.
    end: u64,
    /// Where the [`free_box`] is that becomes the header of the finished file's `mdat`.
    free_at: u64,
    pub(super) chunks: Vec<Chunk>,
    /// The pictures of the next fragment, the last of `frames`.
    pending: Vec<u8>,
    /// How many of `frames` are in the file.
    written: usize,
    /// How long those show, in ticks.
    shown: u64,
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
    audio_path: PathBuf,
    audio_file: Option<std::io::BufWriter<File>>,
    audio_bytes: u64,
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
        let audio_path = sound_path(&path);
        MirrorRecorder {
            path,
            file: None,
            end: 0,
            free_at: 0,
            chunks: Vec::new(),
            pending: Vec::new(),
            written: 0,
            shown: 0,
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
            audio_path,
            audio_file: None,
            audio_bytes: 0,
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

    /// The file it writes.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the first keyframe is in: from then on the size is fixed.
    pub fn is_writing(&self) -> bool {
        self.got_keyframe
    }

    fn write_video_sample(&mut self, pts_100ns: u64, keyframe: bool, data: &[u8]) -> Result<(), String> {
        let sample_bytes = annexb_to_avcc_sample(data);
        if sample_bytes.is_empty() {
            return Ok(());
        }
        let waiting = self.frames.get(self.written).map(|first| pts_100ns.saturating_sub(first.pts_100ns));
        let written = match waiting {
            Some(time) if keyframe || time >= FRAGMENT_HNS || self.pending.len() >= FRAGMENT_BYTES => {
                self.write_fragment(Some(pts_100ns))
            }
            _ => Ok(()),
        };
        // Kept either way: there may be room for it by the end.
        self.pending.extend_from_slice(&sample_bytes);
        self.frames.push(RecordedFrame { pts_100ns, keyframe, size: sample_bytes.len() as u32 });
        written
    }

    /// Writes the pictures that wait as a fragment. `next` is when the picture
    /// after them shows, if there is one.
    fn write_fragment(&mut self, next: Option<u64>) -> Result<(), String> {
        let frames = &self.frames[self.written..];
        if frames.is_empty() {
            return Ok(());
        }
        let last = u64::from((TIMESCALE / self.fps).max(1));
        let mut shown = self.shown;
        let mut deltas = Vec::with_capacity(frames.len());
        for i in 0..frames.len() {
            // As `sample_deltas` counts them for the whole recording.
            let until = frames.get(i + 1).map(|f| f.pts_100ns).or(next);
            let delta = until.map_or(last, |until| ticks(until).saturating_sub(shown).max(1));
            shown += delta;
            deltas.push(u32::try_from(delta).unwrap_or(u32::MAX));
        }
        let sequence = self.chunks.len() as u32 + 1;
        let mut bytes = build_fragment(sequence, self.shown, frames, &deltas);
        let samples = frames.len() as u32;

        if self.file.is_none() {
            remove_half_copies(self.path.parent().unwrap_or(Path::new("")), SystemTime::now());
            let file = create_new(&self.path).map_err(|e| format!("create {}: {e}", self.path.display()))?;
            self.file = Some(file);
        }
        if self.end == 0 {
            let (start, free_at) = build_start(self.width, self.height, &self.sps_pps);
            self.append(&[&start])?;
            self.free_at = free_at;
        }
        let offset = self.end + bytes.len() as u64;
        bytes.extend_from_slice(&self.pending);
        self.append(&[&bytes])?;
        self.chunks.push(Chunk { offset, samples });
        self.pending.clear();
        self.written = self.frames.len();
        self.shown = shown;
        Ok(())
    }

    /// Adds `parts` to the file, all of them or, when that fails, nothing.
    fn append(&mut self, parts: &[&[u8]]) -> Result<(), String> {
        let Some(file) = self.file.as_mut() else { return Err("the recording has no file".into()) };
        let end = self.end;
        let added = file
            .seek(SeekFrom::Start(end))
            .and_then(|_| parts.iter().try_for_each(|part| file.write_all(part)));
        if let Err(e) = added {
            // What did get in would only stop players.
            if let Err(e) = file.set_len(end) {
                tracing::warn!(error = %e, "can't cut a recording back to its last whole fragment");
            }
            return Err(format!("write the recording: {e}"));
        }
        self.end += parts.iter().map(|part| part.len() as u64).sum::<u64>();
        Ok(())
    }

    /// Processes an incoming Annex-B H.264 access unit, which goes to disk
    /// with the next fragment.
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
        let path = &self.audio_path;
        let failed = |e: std::io::Error| format!("write the recording's sound {}: {e}", path.display());
        let file = match &mut self.audio_file {
            Some(file) => file,
            none => {
                let (rate, channels) = self.audio_cfg.unwrap_or((48_000, 2));
                let mut file = std::io::BufWriter::new(create_new(path).map_err(failed)?);
                // The real length comes at the end, if it's kept.
                file.write_all(&wav_header(rate, channels, None)).map_err(failed)?;
                none.insert(file)
            }
        };
        file.write_all(pcm).map_err(failed)?;
        self.audio_bytes += pcm.len() as u64;
        Ok(())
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

    /// The drive has no room from now on.
    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn fill_drive(&mut self) {
        self.file = Some(fs::OpenOptions::new().write(true).open("/dev/full").unwrap());
    }

    /// What was written of the sound so far.
    #[cfg(test)]
    pub(super) fn recorded_sound(&mut self) -> Vec<u8> {
        if let Some(file) = &mut self.audio_file {
            file.flush().unwrap();
        }
        fs::read(&self.audio_path).unwrap_or_default().get(WAV_HEADER..).unwrap_or_default().to_vec()
    }

    /// Ends the file. What's in it is never taken back: when the end can't be
    /// written, it stays as it is, which plays, and sound that can't go in
    /// stays at [`sound_path`].
    pub fn finish(mut self) -> Result<PathBuf, String> {
        // The sound's end may still be in memory. What can't be written of it is lost.
        if let Some(mut sound) = self.audio_file.take()
            && let Err(e) = sound.flush()
        {
            tracing::warn!(error = %e, "couldn't write the end of a recording's sound");
        }
        let last = self.write_fragment(None);
        if self.written == 0 {
            // Nothing but the start of a file, if anything.
            if self.file.take().is_some() {
                let _ = fs::remove_file(&self.path);
            }
            if self.audio_bytes > 0 {
                let _ = fs::remove_file(&self.audio_path);
            }
            return Err(last.err().unwrap_or_else(|| "No video frames were recorded yet.".into()));
        }
        if let Err(e) = last {
            tracing::warn!(error = %e, "couldn't write a recording's last pictures");
            self.frames.truncate(self.written);
        }

        let sound = self.audio_cfg.filter(|_| self.audio_bytes > 0);
        let encoded = sound.and_then(|(rate, channels)| {
            let mut wav = File::open(&self.audio_path).ok()?;
            wav.seek(SeekFrom::Start(WAV_HEADER as u64)).ok()?;
            encode_pcm_to_aac(rate, channels, wav)
        });
        let mut has_sound = false;
        if let Some(track) = &encoded {
            match self.write_end(Some(track)) {
                Ok(()) => has_sound = true,
                Err(e) => tracing::warn!(error = %e, "couldn't put the sound in a recording"),
            }
        }
        if !has_sound && let Err(e) = self.write_end(None) {
            tracing::warn!(error = %e, "couldn't write a recording's index; it stays in fragments");
        }
        self.file = None;
        if let Some((rate, channels)) = sound {
            if !has_sound && encoded.is_none() {
                has_sound = mux_audio_with_ffmpeg(&self.path, &self.audio_path);
            }
            if has_sound {
                let _ = fs::remove_file(&self.audio_path);
            } else {
                let length = fs::OpenOptions::new()
                    .write(true)
                    .open(&self.audio_path)
                    .and_then(|mut wav| wav.write_all(&wav_header(rate, channels, Some(self.audio_bytes))));
                if let Err(e) = length {
                    tracing::warn!(error = %e, "couldn't finish the sound beside a recording");
                }
            }
        }
        Ok(self.path.clone())
    }

    /// Puts the sound and the index behind the fragments, then makes everything
    /// before the index one `mdat` it points into. The file is unchanged when it fails.
    fn write_end(&mut self, sound: Option<&EncodedAacTrack>) -> Result<(), String> {
        let before = self.end;
        // In a box of its own, so the file stays readable at every step.
        let header = sound.map(|track| wide_box_header(b"mdat", track.payload.len() as u64 + 16));
        let index_at = before + sound.map_or(0, |track| track.payload.len() as u64 + 16);
        let index = build_index(
            self.width,
            self.height,
            &self.sps_pps,
            &self.frames,
            self.fps,
            &self.chunks,
            sound.map(|track| (track, before + 16)),
        );
        let mut parts: Vec<&[u8]> = Vec::with_capacity(3);
        if let (Some(header), Some(track)) = (&header, sound) {
            parts.push(header);
            parts.push(&track.payload);
        }
        parts.push(&index);
        self.append(&parts)?;

        let free_at = self.free_at;
        let Some(file) = self.file.as_mut() else { return Err("the recording has no file".into()) };
        let mut put = |bytes: &[u8]| file.seek(SeekFrom::Start(free_at)).and_then(|_| file.write_all(bytes));
        if let Err(e) = put(&wide_box_header(b"mdat", index_at - free_at)) {
            let _ = put(&free_box());
            let _ = file.set_len(before);
            self.end = before;
            return Err(format!("finish the recording: {e}"));
        }
        Ok(())
    }
}

/// The `ffmpeg` to use: the one on `PATH`, or on a Mac where Homebrew puts it, which isn't on
/// the `PATH` of an app opened from Finder.
fn ffmpeg() -> &'static str {
    ["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"]
        .into_iter()
        .find(|path| cfg!(target_os = "macos") && Path::new(path).exists())
        .unwrap_or("ffmpeg")
}

/// How the copies end that [`mux_audio_with_ffmpeg`] works on.
const HALF_COPY: &str = ".sound.mp4";
/// How long nothing has been written to such a copy before it counts as left behind: `ffmpeg`
/// may still be at one, for this app or after it quit.
const LEFT_BEHIND: Duration = Duration::from_secs(60 * 60);

/// Whether `name` is one of [`mux_audio_with_ffmpeg`]'s copies: `.<recording>.<process>.sound.mp4`.
pub(super) fn is_half_copy(name: &str) -> bool {
    name.strip_prefix('.')
        .and_then(|rest| rest.strip_suffix(HALF_COPY))
        .and_then(|rest| rest.rsplit_once('.'))
        .is_some_and(|(recording, process)| {
            !recording.is_empty() && !process.is_empty() && process.bytes().all(|b| b.is_ascii_digit())
        })
}

/// Removes the copies in `dir` that NectarLink quit in the middle of. They're hidden, so nobody
/// would find what fills the drive; the recordings themselves are complete without them.
pub(super) fn remove_half_copies(dir: &Path, now: SystemTime) {
    let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        if !entry.file_name().to_str().is_some_and(is_half_copy) {
            continue;
        }
        let left = entry
            .metadata()
            .ok()
            .filter(fs::Metadata::is_file)
            .and_then(|meta| meta.modified().ok())
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|age| age >= LEFT_BEHIND);
        if left && let Err(e) = fs::remove_file(entry.path()) {
            tracing::debug!(error = %e, "can't remove a recording's half-made copy");
        }
    }
}

/// Puts the sound at `wav` in the recording, with the [`ffmpeg`] there is: in a
/// copy, which takes the recording's place once it's complete. Whether it did.
fn mux_audio_with_ffmpeg(mp4_path: &Path, wav: &Path) -> bool {
    let stem = mp4_path.file_stem().and_then(|s| s.to_str()).unwrap_or("rec");
    let with_sound = mp4_path.with_file_name(format!(".{stem}.{}{HALF_COPY}", std::process::id()));
    if open_private_temp_file(&with_sound).is_err() {
        return false;
    }
    let status = Command::new(ffmpeg())
        .args(["-y", "-loglevel", "error", "-i"])
        .arg(mp4_path)
        .arg("-i")
        .arg(wav)
        .args(["-c:v", "copy", "-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart", "-f", "mp4"])
        .arg(&with_sound)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let done = status.is_ok_and(|s| s.success()) && {
        // The copy was private while it was written.
        if let Ok(meta) = fs::metadata(mp4_path) {
            let _ = fs::set_permissions(&with_sound, meta.permissions());
        }
        fs::rename(&with_sound, mp4_path).is_ok()
    };
    if !done {
        let _ = fs::remove_file(&with_sound);
    }
    done
}
