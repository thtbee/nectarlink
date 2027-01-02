// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

#![allow(unsafe_code)]

use super::*;

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

#[cfg(windows)]
use windows::Win32::{
    Media::Audio::{
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
        AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
        MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
    },
    System::{
        Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree},
        Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL, WaitForSingleObject,
        },
    },
};

use crate::core_host;
#[cfg(windows)]
use crate::platform::audio_out::Event;

/// Who wants this PC's sound on a phone. Kept apart, so the end of one doesn't
/// undo what was switched for the other meanwhile.
struct Wanted {
    /// Phone as speaker is on.
    speaker: bool,
    /// The phone that last turned it on. The sound goes only there; when the
    /// PC turned it on, to the first phone that is online.
    speaker_phone: Option<nectarlink_core::DeviceId>,
    /// The phone that watches this PC with its sound (`pc_mirror`).
    viewer: Option<nectarlink_core::DeviceId>,
}

impl Wanted {
    const fn new() -> Wanted {
        Wanted { speaker: false, speaker_phone: None, viewer: None }
    }

    fn any(&self) -> bool {
        self.speaker || self.viewer.is_some()
    }

    fn phone(&self) -> Option<nectarlink_core::DeviceId> {
        self.viewer.or(self.speaker_phone)
    }

    /// The latest ask wins: a phone made the speaker takes the sound from
    /// another one that watches.
    fn set_speaker_phone(&mut self, phone: Option<nectarlink_core::DeviceId>) {
        self.speaker_phone = phone;
        if phone.is_some() && self.viewer != phone {
            self.viewer = None;
        }
    }
}

static WANTED: std::sync::Mutex<Wanted> = std::sync::Mutex::new(Wanted::new());
static WORKER_RUNNING: AtomicBool = AtomicBool::new(false);
/// Whether the sound is changed for a phone's own small speaker.
static BOOST: AtomicBool = AtomicBool::new(false);

fn wanted() -> std::sync::MutexGuard<'static, Wanted> {
    WANTED.lock().unwrap_or_else(|e| e.into_inner())
}

/// The phone the sound goes to first, if one asked.
pub fn target() -> Option<nectarlink_core::DeviceId> {
    wanted().phone()
}

/// The phone that turned Phone as speaker on, if one did and it's on.
pub fn speaker_phone() -> Option<nectarlink_core::DeviceId> {
    let wanted = wanted();
    wanted.speaker_phone.filter(|_| wanted.speaker)
}

/// Records which phone asked to be the speaker.
pub fn set_target(phone: Option<nectarlink_core::DeviceId>) {
    wanted().set_speaker_phone(phone);
}

/// Whether this PC's sound goes to a phone, for Phone as speaker or one that watches.
pub fn is_enabled() -> bool {
    wanted().any()
}

/// Whether Phone as speaker is on (a phone that watches doesn't count).
pub fn speaker_on() -> bool {
    wanted().speaker
}

/// Turns Phone as speaker on or off.
pub fn set_enabled(enabled: bool) {
    wanted().speaker = enabled;
    ensure_worker();
}

/// This PC's sound goes to `viewer` while it watches; `None` once it doesn't.
/// A Mac's screen isn't shared with a phone, so nothing sets one there.
#[cfg(not(target_os = "macos"))]
pub(crate) fn set_viewer(viewer: Option<nectarlink_core::DeviceId>) {
    wanted().viewer = viewer;
    ensure_worker();
}

/// No phone gets this PC's sound any more, one that watches included.
pub fn stop() {
    let mut wanted = wanted();
    wanted.speaker = false;
    wanted.viewer = None;
}

/// The setting Boost for phone speakers: more bass, treble and loudness.
pub fn set_boost(on: bool) {
    BOOST.store(on, Ordering::Relaxed);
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

/// Turns captured sound into what's sent: as it is, or with [`BOOST`] on with
/// more bass and treble and a little louder, for a phone's small speaker.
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

    /// One frame, both channels as 16-bit samples.
    fn frame(&mut self, boost: bool, left: f32, right: f32) -> [i16; 2] {
        if !boost {
            return [left, right].map(|s| (s.clamp(-1.0, 1.0) * 32767.0).round() as i16);
        }
        let (left, right) = self.low_shelf.process_stereo(left, right);
        let (left, right) = self.high_shelf.process_stereo(left, right);
        [left, right].map(|s| (Self::soft_limit(s) * 32767.0).round() as i16)
    }

    fn encode_stereo_f32(&mut self, floats: &[f32], channels: usize) -> Vec<u8> {
        self.encode_f32(BOOST.load(Ordering::Relaxed), floats, channels)
    }

    fn encode_f32(&mut self, boost: bool, floats: &[f32], channels: usize) -> Vec<u8> {
        let frames = floats.len() / channels.max(1);
        let mut out = Vec::with_capacity(frames * 4);
        for frame in floats.chunks_exact(channels.max(1)) {
            let l_in = if frame[0].is_finite() { frame[0] } else { 0.0 };
            let r_in = if channels > 1 && frame[1].is_finite() { frame[1] } else { l_in };
            let [l_i16, r_i16] = self.frame(boost, l_in, r_in);
            out.extend_from_slice(&l_i16.to_le_bytes());
            out.extend_from_slice(&r_i16.to_le_bytes());
        }
        out
    }

    #[cfg_attr(any(target_os = "linux", target_os = "macos"), allow(dead_code))]
    fn encode_stereo_i16(&mut self, samples: &[i16], channels: usize) -> Vec<u8> {
        let boost = BOOST.load(Ordering::Relaxed);
        let frames = samples.len() / channels.max(1);
        let mut out = Vec::with_capacity(frames * 4);
        for frame in samples.chunks_exact(channels.max(1)) {
            let l_in = (frame[0] as f32) / 32768.0;
            let r_in = if channels > 1 { (frame[1] as f32) / 32768.0 } else { l_in };
            let [l_i16, r_i16] = self.frame(boost, l_in, r_in);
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

/// Starts the capture if the sound is wanted and it isn't running yet.
fn ensure_worker() {
    if !is_enabled() || core_host::node().is_none() {
        return;
    }
    if WORKER_RUNNING.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return;
    }
    let spawned = std::thread::Builder::new().name("nectarlink-pc-audio-loopback".into()).spawn(|| {
        {
            let _running = WorkerRunningGuard(&WORKER_RUNNING);
            run_loopback_worker();
        }
        // Wanted again while this one ended, when it still counted as running.
        ensure_worker();
    });
    if let Err(e) = spawned {
        WORKER_RUNNING.store(false, Ordering::SeqCst);
        tracing::warn!(error = %e, "can't start PC audio loopback worker");
    }
}

/// Whether `link` carries sound: one over Bluetooth takes light messages only,
/// and this PC would go quiet for a phone that plays nothing.
fn carries_sound(link: &nectarlink_core::LinkState) -> bool {
    use nectarlink_core::{ConnectionPath, LinkState};
    matches!(link, LinkState::Online { path, .. } if *path != ConnectionPath::Bluetooth)
}

/// The connected phones that play it. Another PC isn't one: it would leave this PC muted and play nothing.
fn online_peers(node: &nectarlink_core::Node) -> Vec<nectarlink_core::DeviceId> {
    node.paired_devices()
        .unwrap_or_default()
        .into_iter()
        .map(crate::state::DeviceView::from)
        .filter(|d| !d.is_pc() && carries_sound(&d.link) && !cant_play(&d.id))
        .map(|d| d.id)
        .collect()
}

/// Whether `peer` is still online and can be sent sound, as far as the app
/// knows; one it doesn't know (yet) counts as online.
#[cfg(not(target_os = "macos"))]
fn online(peer: &nectarlink_core::DeviceId) -> bool {
    core_host::host().hub.read(|s| !s.devices.iter().any(|d| d.id == *peer && !carries_sound(&d.link)))
}

/// An iPhone whose app plays no PC sound yet: it comes with its microphone.
fn cant_play(device: &nectarlink_core::DeviceId) -> bool {
    crate::core_host::try_host().is_some_and(|host| host.hub.read(|s| s.rules_out(device, "media.phone_mic")))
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

/// Whether an output playing `channels` at `native_rate` is captured converted
/// to 48 kHz stereo: it's faster than the phone's 96 kHz, or has more than two
/// channels, where the first two alone would leave the voices out.
#[cfg_attr(not(windows), allow(dead_code))]
fn converts_to_48k_stereo(native_rate: u32, channels: u16) -> bool {
    native_rate > 96_000 || channels > 2
}

/// How sending the sound to a phone went, for the capture to see.
#[derive(Clone, Default)]
struct Sent(std::sync::Arc<std::sync::Mutex<Option<nectarlink_core::Error>>>);

impl Sent {
    fn failed(&self, e: nectarlink_core::Error) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
    }

    /// Why sending ended, if it did.
    fn why(&self) -> Option<nectarlink_core::Error> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

/// Sends the captured sound to `peer` (its rate, channels and samples, as they
/// come from the returned queue) until the queue is dropped or a send fails.
fn send_to(
    node: &nectarlink_core::Node,
    peer: nectarlink_core::DeviceId,
) -> (tokio::sync::mpsc::Sender<(u32, u8, Vec<u8>)>, Sent) {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<(u32, u8, Vec<u8>)>(64);
    let (node, sent) = (node.clone(), Sent::default());
    let result = sent.clone();
    core_host::spawn(async move {
        while let Some((rate, channels, pcm)) = rx.recv().await {
            // Slice into 960-byte (5 ms at 48 kHz stereo) sub-MTU chunks so each
            // chunk travels in a single QUIC datagram without HOL blocking.
            for chunk in pcm.chunks(960) {
                if let Err(e) = node.send_pc_audio_pcm(&peer, rate, channels, chunk.to_vec()).await {
                    result.failed(e);
                    return;
                }
            }
        }
    });
    (tx, sent)
}

/// `peer` takes no sound from this PC (Media is off for it): asking again and
/// again changes nothing, so it's switched off, saying why.
fn refused(peer: nectarlink_core::DeviceId) {
    use crate::i18n::tr;
    tracing::info!(peer = %peer.short(), "the phone takes no sound: Media is off for it");
    let was_speaker = {
        let mut wanted = wanted();
        if wanted.viewer == Some(peer) {
            wanted.viewer = None;
            false
        } else {
            true
        }
    };
    if was_speaker {
        crate::deck::play_on_phone(None);
    }
    let name = core_host::host().hub.read(|s| s.name_of(&peer)).unwrap_or_else(|| tr!("App", "your phone"));
    crate::bridge::app::show_message(tr!(
        "PcAudio",
        "Media is off for %1. Turn it on in Settings, then try again.",
        name
    ));
}

#[cfg(test)]
mod tests;
