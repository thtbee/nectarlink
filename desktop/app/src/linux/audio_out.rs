// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Low-latency 16-bit signed little-endian PCM playback on Linux via
//! PulseAudio (`pacat`), PipeWire (`pw-play`), or ALSA (`aplay`), backed by an
//! adaptive jitter buffer with smooth sample interpolation.

use std::collections::VecDeque;
use std::io::{Result, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const BYTES_PER_SAMPLE: usize = 2;
const JITTER_START_MS: usize = 40;
const JITTER_LOW_MS: usize = 20;
const JITTER_TARGET_MS: usize = 80;
const JITTER_HIGH_MS: usize = 160;
const JITTER_MAX_MS: usize = 220;

/// Linearly interpolates two interleaved `s16le` frames (`a` and `b`) into `out`.
pub(crate) fn interpolate_frame_s16le(a: &[u8], b: &[u8], out: &mut [u8]) {
    let len = a.len().min(b.len()).min(out.len()) & !1;
    for i in (0..len).step_by(2) {
        let sa = i16::from_le_bytes([a[i], a[i + 1]]);
        let sb = i16::from_le_bytes([b[i], b[i + 1]]);
        let mid = ((i32::from(sa) + i32::from(sb)) / 2) as i16;
        let bytes = mid.to_le_bytes();
        out[i] = bytes[0];
        out[i + 1] = bytes[1];
    }
}

#[derive(Debug)]
struct Jitter {
    pcm: VecDeque<u8>,
    frame_bytes: usize,
    start_bytes: usize,
    low_bytes: usize,
    target_bytes: usize,
    high_bytes: usize,
    max_bytes: usize,
    primed: bool,
    last_frame: Vec<u8>,
}

impl Jitter {
    #[cfg(test)]
    fn new(rate: u32, channels: u16) -> Self {
        Self::with_buffer(rate, channels, JITTER_START_MS)
    }

    /// `start_ms` from the buffer setting (#321): the other levels scale with
    /// it, and 40 gives the old 40 / 20 / 80 / 160 / 220.
    fn with_buffer(rate: u32, channels: u16, start_ms: usize) -> Self {
        let start_ms = start_ms.clamp(20, 500);
        let scale = |ms: usize| ms * start_ms / JITTER_START_MS;
        let frame_bytes = (channels as usize).max(1) * BYTES_PER_SAMPLE;
        let bytes_per_ms = ((rate as usize) * frame_bytes / 1000).max(frame_bytes);
        let align = |ms: usize| {
            let raw = (ms * bytes_per_ms).max(frame_bytes);
            (raw / frame_bytes) * frame_bytes
        };
        Self {
            pcm: VecDeque::with_capacity(align(scale(JITTER_MAX_MS))),
            frame_bytes,
            start_bytes: align(start_ms),
            low_bytes: align(scale(JITTER_LOW_MS)),
            target_bytes: align(scale(JITTER_TARGET_MS)),
            high_bytes: align(scale(JITTER_HIGH_MS)),
            max_bytes: align(scale(JITTER_MAX_MS)),
            primed: false,
            last_frame: vec![0u8; frame_bytes],
        }
    }

    fn push(&mut self, data: &[u8]) {
        let usable = (data.len() / self.frame_bytes) * self.frame_bytes;
        if usable == 0 {
            return;
        }
        self.pcm.extend(&data[..usable]);
        if self.pcm.len() > self.max_bytes {
            let drop = ((self.pcm.len() - self.target_bytes) / self.frame_bytes) * self.frame_bytes;
            self.pcm.drain(..drop.min(self.pcm.len()));
        }
        if self.pcm.len() >= self.start_bytes {
            self.primed = true;
        }
    }

    fn pull(&mut self, dst: &mut [u8], frames: usize) -> bool {
        let total_bytes = (frames * self.frame_bytes).min(dst.len());
        if !self.primed {
            dst[..total_bytes].fill(0);
            return false;
        }

        if self.pcm.len() > self.high_bytes && frames >= 8 {
            for _ in 0..self.frame_bytes {
                let _ = self.pcm.pop_front();
            }
        }

        let available_frames = self.pcm.len() / self.frame_bytes;
        if available_frames == 0 {
            self.primed = false;
            self.last_frame.fill(0);
            dst[..total_bytes].fill(0);
            return false;
        }

        let stretch = self.pcm.len() < self.low_bytes && frames >= 16;
        let mut written = 0usize;
        let mut produced_frames = 0usize;
        let mut next_peek = vec![0u8; self.frame_bytes];

        while produced_frames < frames && written + self.frame_bytes <= total_bytes {
            if self.pcm.len() >= self.frame_bytes {
                for b in &mut self.last_frame {
                    *b = self.pcm.pop_front().unwrap_or(0);
                }
                dst[written..written + self.frame_bytes].copy_from_slice(&self.last_frame);
                written += self.frame_bytes;
                produced_frames += 1;

                if stretch && produced_frames == frames / 2 && written + self.frame_bytes <= total_bytes {
                    if self.pcm.len() >= self.frame_bytes {
                        for (i, b) in next_peek.iter_mut().enumerate() {
                            *b = self.pcm.get(i).copied().unwrap_or(0);
                        }
                        interpolate_frame_s16le(
                            &self.last_frame,
                            &next_peek,
                            &mut dst[written..written + self.frame_bytes],
                        );
                    } else {
                        dst[written..written + self.frame_bytes].copy_from_slice(&self.last_frame);
                    }
                    written += self.frame_bytes;
                    produced_frames += 1;
                }
            } else {
                self.primed = false;
                dst[written..total_bytes].fill(0);
                break;
            }
        }
        true
    }
}

/// The players tried in order: PulseAudio's `pacat`, PipeWire's `pw-play`,
/// then ALSA's `aplay`.
pub(super) const BACKENDS: [&str; 3] = ["pacat", "pw-play", "aplay"];

/// A player that ends sooner than this after it started didn't work here
/// (`pacat` with no PulseAudio server to talk to, say): the next one is
/// tried instead of starting the same one again (#1263).
const QUICK_EXIT: Duration = Duration::from_secs(2);

/// Which player to start after the one at `current` ended, `ran_for` after
/// it started: the same one again if it had been playing a while, else the
/// next one, and none once every player ended at once.
fn next_backend(current: usize, ran_for: Duration) -> Option<usize> {
    if ran_for >= QUICK_EXIT { Some(current) } else { (current + 1 < BACKENDS.len()).then_some(current + 1) }
}

fn pcm_sink_command(backend: usize, rate: u32, channels: u16, device: Option<&str>) -> Command {
    let rate_s = rate.to_string();
    let ch_s = channels.to_string();
    let mut cmd = Command::new(BACKENDS[backend]);
    match backend {
        0 => {
            cmd.args([
                "--playback",
                "--raw",
                "--format=s16le",
                &format!("--rate={rate_s}"),
                &format!("--channels={ch_s}"),
                "--latency-msec=20",
            ]);
            if let Some(d) = device {
                cmd.arg(format!("--device={d}"));
            }
        }
        1 => {
            cmd.args(["--raw", "--format=s16", &format!("--rate={rate_s}"), &format!("--channels={ch_s}")]);
            if let Some(d) = device {
                cmd.arg(format!("--target={d}"));
            }
            cmd.arg("-");
        }
        _ => {
            cmd.args([
                "-q",
                "-t",
                "raw",
                "-f",
                "S16_LE",
                "-r",
                &rate_s,
                "-c",
                &ch_s,
                "--buffer-size=1920",
                "-",
            ]);
        }
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd
}

/// Starts the first player from `from` on that can be started, and says
/// which one it is.
fn spawn_pcm_sink(rate: u32, channels: u16, device_id: Option<&str>, from: usize) -> Option<(Child, usize)> {
    let dev = device_id.map(str::trim).filter(|s| {
        !s.is_empty() && *s != "default" && !s.starts_with('-') && !s.chars().any(char::is_control)
    });
    (from..BACKENDS.len())
        .find_map(|backend| pcm_sink_command(backend, rate, channels, dev).spawn().ok().map(|c| (c, backend)))
}

#[derive(Debug)]
pub struct Player {
    tx: SyncSender<Vec<u8>>,
    stop: Arc<AtomicBool>,
    /// The running player process. Its stdin is the worker's, which can block
    /// writing to it while the sound server doesn't read: [`Drop`] ends the
    /// process, which ends that write, instead of waiting on it.
    proc: Arc<Mutex<Option<Child>>>,
    handle: Option<JoinHandle<()>>,
}

/// Takes `child`'s stdin for writing and keeps the process in `proc`.
fn hold(proc: &Mutex<Option<Child>>, mut child: Child) -> Option<ChildStdin> {
    let stdin = child.stdin.take();
    *proc.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
    stdin
}

/// Ends the process in `proc`, if any, and waits for it.
fn end(proc: &Mutex<Option<Child>>) {
    if let Some(mut child) = proc.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Player {
    pub fn start(rate: u32, channels: u16) -> Result<Player> {
        Self::start_for_device(rate, channels, None)
    }

    pub fn start_on(device: Option<String>, rate: u32, channels: u16) -> Result<Player> {
        Self::start_for_device(rate, channels, device.as_deref())
    }

    pub fn start_for_device(rate: u32, channels: u16, device_id: Option<&str>) -> Result<Player> {
        let clean_rate = rate.max(8_000);
        let clean_channels = channels.max(1);
        let (initial_child, initial_backend) = spawn_pcm_sink(clean_rate, clean_channels, device_id, 0)
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "no audio playback backend (pacat, pw-play, or aplay) available",
                )
            })?;

        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(64);
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let dev_owned = device_id.map(str::to_owned);
        let proc = Arc::new(Mutex::new(None));
        let thread_proc = Arc::clone(&proc);
        let mut stdin = hold(&proc, initial_child);

        let handle = thread::Builder::new().name("nectarlink-audio-out".into()).spawn(move || {
            let mut jitter = Jitter::with_buffer(
                clean_rate,
                clean_channels,
                crate::settings::phone_sound_buffer_ms() as usize,
            );
            let frame_bytes = jitter.frame_bytes;
            let frames_per_tick = ((clean_rate as usize) / 100).max(1);
            let mut scratch = vec![0u8; frames_per_tick * frame_bytes];
            let mut backend = initial_backend;
            let mut started = Instant::now();
            let tick = Duration::from_millis(10);
            let mut next_tick = Instant::now() + tick;

            while !thread_stop.load(Ordering::Acquire) {
                while let Ok(chunk) = rx.try_recv() {
                    jitter.push(&chunk);
                }
                let has_audio = jitter.pull(&mut scratch, frames_per_tick);
                if has_audio
                    && let Some(pipe) = stdin.as_mut()
                    && pipe.write_all(&scratch).is_err()
                {
                    stdin = None;
                    end(&thread_proc);
                    // Ended by `Drop`: no other player.
                    if thread_stop.load(Ordering::Acquire) {
                        break;
                    }
                    let next = next_backend(backend, started.elapsed());
                    if next != Some(backend) {
                        tracing::info!(player = BACKENDS[backend], "the audio player ended at once");
                    }
                    stdin = next
                        .and_then(|from| {
                            spawn_pcm_sink(clean_rate, clean_channels, dev_owned.as_deref(), from)
                        })
                        .and_then(|(child, at)| {
                            backend = at;
                            started = Instant::now();
                            hold(&thread_proc, child)
                        });
                    if stdin.is_none() {
                        tracing::warn!(
                            "no audio player keeps running here (pacat, pw-play, aplay); the sound is dropped"
                        );
                    }
                }
                let now = Instant::now();
                if next_tick > now {
                    thread::sleep(next_tick - now);
                } else if now.duration_since(next_tick) > Duration::from_millis(50) {
                    next_tick = now;
                }
                next_tick += tick;
            }

            drop(stdin);
            end(&thread_proc);
        })?;

        Ok(Player { tx, stop, proc, handle: Some(handle) })
    }

    pub fn push(&self, data: Vec<u8>) {
        if data.is_empty() {
            return;
        }
        match self.tx.try_send(data) {
            Ok(()) | Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {}
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // A worker stuck writing to a player the sound server stopped reading
        // gets an error from the ended process and stops too.
        if let Some(child) = self.proc.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = child.kill();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jitter_waits_for_prime_threshold_before_emitting_audio() {
        let mut jitter = Jitter::new(48_000, 2);
        let mut out = vec![0xFFu8; 480 * 4];
        jitter.push(&vec![0x11u8; 480 * 4]);
        assert!(!jitter.pull(&mut out, 480));
        assert!(out.iter().all(|&b| b == 0));

        jitter.push(&vec![0x22u8; 480 * 4 * 4]);
        assert!(jitter.pull(&mut out, 480));
        assert!(out.iter().any(|&b| b != 0));
    }

    #[test]
    fn jitter_caps_overflow_to_target_depth() {
        let mut jitter = Jitter::new(48_000, 2);
        jitter.push(&vec![0x33u8; jitter.max_bytes + 4096]);
        assert!(jitter.pcm.len() <= jitter.max_bytes);
        assert!(jitter.pcm.len() >= jitter.target_bytes);
    }

    #[test]
    fn interpolate_frame_s16le_averages_per_channel_samples() {
        let mut a = Vec::new();
        a.extend_from_slice(&1000i16.to_le_bytes());
        a.extend_from_slice(&(-2000i16).to_le_bytes());

        let mut b = Vec::new();
        b.extend_from_slice(&3000i16.to_le_bytes());
        b.extend_from_slice(&(-1000i16).to_le_bytes());

        let mut out = [0u8; 4];
        interpolate_frame_s16le(&a, &b, &mut out);
        assert_eq!(i16::from_le_bytes([out[0], out[1]]), 2000);
        assert_eq!(i16::from_le_bytes([out[2], out[3]]), -1500);
    }

    #[test]
    fn a_player_that_ends_at_once_hands_over_to_the_next() {
        let at_once = Duration::from_millis(50);
        assert_eq!(next_backend(0, at_once), Some(1));
        assert_eq!(next_backend(1, at_once), Some(2));
        assert_eq!(next_backend(BACKENDS.len() - 1, at_once), None);
    }

    #[test]
    fn a_player_that_played_a_while_starts_again() {
        for backend in 0..BACKENDS.len() {
            assert_eq!(next_backend(backend, QUICK_EXIT), Some(backend));
            assert_eq!(next_backend(backend, Duration::from_secs(600)), Some(backend));
        }
    }

    #[test]
    fn player_starts_accepts_pushes_and_drops_cleanly() {
        match Player::start(48_000, 2) {
            Ok(player) => {
                player.push(vec![0u8; 1920]);
                drop(player);
            }
            Err(e) => {
                assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
            }
        }
    }
}
