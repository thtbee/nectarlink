// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(unsafe_code)]

use super::*;

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

#[cfg(windows)]
use windows::Win32::{
    Media::Audio::{
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
        IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eConsole,
        eRender,
    },
    System::{
        Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree},
        Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL},
    },
};

use crate::core_host;

static ENABLED: AtomicBool = AtomicBool::new(false);
static WORKER_RUNNING: AtomicBool = AtomicBool::new(false);
/// The phone that last turned "Phone speaker" on. Audio goes only there; when
/// the PC turned it on, to the first phone that is online.
static TARGET: std::sync::Mutex<Option<nectarlink_core::DeviceId>> = std::sync::Mutex::new(None);

/// The phone the sound goes to first, if one asked.
pub fn target() -> Option<nectarlink_core::DeviceId> {
    *TARGET.lock().unwrap_or_else(|e| e.into_inner())
}

/// Records which phone asked to be the speaker.
pub fn set_target(phone: Option<nectarlink_core::DeviceId>) {
    *TARGET.lock().unwrap_or_else(|e| e.into_inner()) = phone;
}

/// Returns whether PC-to-phone audio streaming is currently enabled.
pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::SeqCst)
}

/// Enables or disables PC-to-phone audio loopback streaming.
pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::SeqCst);
    if enabled && core_host::node().is_some() {
        ensure_worker();
    }
}

/// Converts interleaved stereo `f32` samples (`[-1.0, 1.0]`) into 16-bit
/// signed little-endian PCM bytes (`pcm_s16le`).
#[cfg(test)]
pub fn f32_stereo_to_i16le(samples: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for &sample in samples {
        let clean = if sample.is_finite() { sample.clamp(-1.0, 1.0) } else { 0.0 };
        let scaled = (clean * 32767.0).round() as i16;
        out.extend_from_slice(&scaled.to_le_bytes());
    }
    out
}

#[derive(Clone, Copy)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1_l: f32,
    z2_l: f32,
    z1_r: f32,
    z2_r: f32,
}

impl Biquad {
    fn low_shelf(sample_rate: f32, freq: f32, gain_db: f32) -> Self {
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (freq / sample_rate.max(8_000.0)).clamp(0.001, 0.45);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / 2.0 * std::f32::consts::SQRT_2;
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let b0 = a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
        let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0);
        let b2 = a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
        let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0);
        let a2 = (a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha;

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            z1_l: 0.0,
            z2_l: 0.0,
            z1_r: 0.0,
            z2_r: 0.0,
        }
    }

    fn high_shelf(sample_rate: f32, freq: f32, gain_db: f32) -> Self {
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * (freq / sample_rate.max(8_000.0)).clamp(0.001, 0.45);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / 2.0 * std::f32::consts::SQRT_2;
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let b0 = a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
        let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0);
        let b2 = a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
        let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos_w0);
        let a2 = (a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha;

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            z1_l: 0.0,
            z2_l: 0.0,
            z1_r: 0.0,
            z2_r: 0.0,
        }
    }

    #[inline]
    fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        let out_l = self.b0 * l + self.z1_l;
        self.z1_l = self.b1 * l - self.a1 * out_l + self.z2_l;
        self.z2_l = self.b2 * l - self.a2 * out_l;

        let out_r = self.b0 * r + self.z1_r;
        self.z1_r = self.b1 * r - self.a1 * out_r + self.z2_r;
        self.z2_r = self.b2 * r - self.a2 * out_r;
        (out_l, out_r)
    }
}

struct SpeakerEnhancer {
    low_shelf: Biquad,
    high_shelf: Biquad,
}

impl SpeakerEnhancer {
    fn new(sample_rate: u32) -> Self {
        let sr = sample_rate as f32;
        Self { low_shelf: Biquad::low_shelf(sr, 155.0, 3.5), high_shelf: Biquad::high_shelf(sr, 3800.0, 1.5) }
    }

    #[inline]
    fn soft_limit(x: f32) -> f32 {
        if !x.is_finite() {
            return 0.0;
        }
        let boosted = x * 1.12;
        (boosted / (1.0 + 0.18 * boosted.abs())).clamp(-1.0, 1.0)
    }

    fn encode_stereo_f32(&mut self, floats: &[f32], channels: usize) -> Vec<u8> {
        let frames = floats.len() / channels.max(1);
        let mut out = Vec::with_capacity(frames * 4);
        for frame in floats.chunks_exact(channels.max(1)) {
            let l_in = if frame[0].is_finite() { frame[0] } else { 0.0 };
            let r_in = if channels > 1 && frame[1].is_finite() { frame[1] } else { l_in };
            let (l1, r1) = self.low_shelf.process_stereo(l_in, r_in);
            let (l2, r2) = self.high_shelf.process_stereo(l1, r1);
            let l_i16 = (Self::soft_limit(l2) * 32767.0).round() as i16;
            let r_i16 = (Self::soft_limit(r2) * 32767.0).round() as i16;
            out.extend_from_slice(&l_i16.to_le_bytes());
            out.extend_from_slice(&r_i16.to_le_bytes());
        }
        out
    }

    #[cfg_attr(any(target_os = "linux", target_os = "macos"), allow(dead_code))]
    fn encode_stereo_i16(&mut self, samples: &[i16], channels: usize) -> Vec<u8> {
        let frames = samples.len() / channels.max(1);
        let mut out = Vec::with_capacity(frames * 4);
        for frame in samples.chunks_exact(channels.max(1)) {
            let l_in = (frame[0] as f32) / 32768.0;
            let r_in = if channels > 1 { (frame[1] as f32) / 32768.0 } else { l_in };
            let (l1, r1) = self.low_shelf.process_stereo(l_in, r_in);
            let (l2, r2) = self.high_shelf.process_stereo(l1, r1);
            let l_i16 = (Self::soft_limit(l2) * 32767.0).round() as i16;
            let r_i16 = (Self::soft_limit(r2) * 32767.0).round() as i16;
            out.extend_from_slice(&l_i16.to_le_bytes());
            out.extend_from_slice(&r_i16.to_le_bytes());
        }
        out
    }
}

/// Clears the worker latch when dropped so an unwinding worker never
/// leaves PC audio streaming permanently wedged.
struct WorkerRunningGuard(&'static AtomicBool);

impl Drop for WorkerRunningGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn ensure_worker() {
    if WORKER_RUNNING.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return;
    }
    let spawned = std::thread::Builder::new().name("nectarlink-pc-audio-loopback".into()).spawn(|| {
        let _running = WorkerRunningGuard(&WORKER_RUNNING);
        run_loopback_worker();
    });
    if let Err(e) = spawned {
        WORKER_RUNNING.store(false, Ordering::SeqCst);
        tracing::warn!(error = %e, "can't start PC audio loopback worker");
    }
}

/// The connected phones. Another PC isn't one: it would leave this PC muted and play nothing.
fn online_peers(node: &nectarlink_core::Node) -> Vec<nectarlink_core::DeviceId> {
    node.paired_devices()
        .unwrap_or_default()
        .into_iter()
        .map(crate::state::DeviceView::from)
        .filter(|d| !d.is_pc() && d.is_online())
        .map(|d| d.id)
        .collect()
}

/// Watches for requested target changes and checks current online
/// eligibility so a newly online phone can take over while offline or
/// unknown requests never displace working playback.
struct TargetWatch {
    wanted: Option<nectarlink_core::DeviceId>,
    last_checked: Option<nectarlink_core::DeviceId>,
    checked_at: std::time::Instant,
}

impl TargetWatch {
    fn new(wanted: Option<nectarlink_core::DeviceId>) -> Self {
        Self { wanted, last_checked: wanted, checked_at: std::time::Instant::now() }
    }

    fn should_switch(&mut self, node: &nectarlink_core::Node) -> bool {
        let current = target();
        if current == self.wanted {
            self.last_checked = current;
            return false;
        }
        let Some(next) = current else {
            self.last_checked = None;
            return false;
        };
        if self.last_checked == Some(next) && self.checked_at.elapsed() < Duration::from_secs(1) {
            return false;
        }
        self.last_checked = Some(next);
        self.checked_at = std::time::Instant::now();
        let online = online_peers(node);
        super::should_switch_target(self.wanted, Some(next), &online)
    }
}

/// Formats a PulseAudio/PipeWire sink name into its monitor source name.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn format_monitor_source_name(default_sink: Option<&str>) -> String {
    let Some(trimmed) = default_sink.map(str::trim).filter(|s| !s.is_empty()) else {
        return "@DEFAULT_MONITOR@".to_owned();
    };
    if trimmed.ends_with(".monitor") { trimmed.to_owned() } else { format!("{trimmed}.monitor") }
}

/// Builds `pw-record` CLI arguments that capture desktop sink monitor loopback
/// (`-P stream.capture.sink=true`) rather than the default microphone input.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn pw_record_loopback_args(monitor: &str) -> Vec<String> {
    let mut args = vec![
        "--raw".to_owned(),
        "--format=f32".to_owned(),
        "--rate=48000".to_owned(),
        "--channels=2".to_owned(),
        "-P".to_owned(),
        "stream.capture.sink=true".to_owned(),
    ];
    let trimmed = monitor.trim();
    if !trimmed.is_empty() && trimmed != "@DEFAULT_MONITOR@" {
        let sink_name = trimmed.strip_suffix(".monitor").unwrap_or(trimmed).trim();
        if !sink_name.is_empty() && !sink_name.starts_with('-') {
            args.push("--target".to_owned());
            args.push(sink_name.to_owned());
        }
    }
    args.push("-".to_owned());
    args
}

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
use linux::*;

#[cfg(target_os = "macos")]
mod mac;

#[cfg(target_os = "macos")]
use mac::*;

#[cfg(windows)]
mod win;

#[cfg(windows)]
use win::*;

/// Whether an output playing at `native_rate` is captured converted to
/// 48 kHz: more than the phone's 96 kHz.
#[cfg_attr(not(windows), allow(dead_code))]
fn converts_to_48k(native_rate: u32) -> bool {
    native_rate > 96_000
}

#[cfg(test)]
mod tests;
