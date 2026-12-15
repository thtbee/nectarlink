// SPDX-License-Identifier: GPL-3.0-or-later
//! Phone as Speaker / Headphones for PC Audio (§3.8 P2): captures Windows
//! system audio via WASAPI loopback (`AUDCLNT_STREAMFLAGS_LOOPBACK`), converts
//! 32-bit float stereo samples to 16-bit signed little-endian PCM, and streams
//! them to connected phones over NectarLink's low-latency audio stream.

/// Where the PC's sound goes: only to the phone that asked for it, waiting
/// while it's away (never to another phone, which may be someone else's), or
/// to the first online phone when the PC itself turned the speaker on.
#[cfg_attr(not(any(windows, target_os = "linux", target_os = "macos")), allow(dead_code))]
fn pick_target(
    wanted: Option<nectarlink_core::DeviceId>,
    online: &[nectarlink_core::DeviceId],
) -> Option<nectarlink_core::DeviceId> {
    match wanted {
        Some(phone) => online.contains(&phone).then_some(phone),
        None => online.first().copied(),
    }
}

/// Whether a running capture for `wanted` should stop so the worker can
/// switch to a newly requested target `current` that is currently online.
/// Offline and unknown devices never displace working playback.
#[cfg_attr(not(any(windows, target_os = "linux", target_os = "macos")), allow(dead_code))]
fn should_switch_target(
    wanted: Option<nectarlink_core::DeviceId>,
    current: Option<nectarlink_core::DeviceId>,
    online: &[nectarlink_core::DeviceId],
) -> bool {
    current != wanted && current.is_some_and(|t| online.contains(&t))
}

/// The recorders tried in turn for this PC's sound on Linux: PulseAudio's
/// `parec`, then PipeWire's `pw-record`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const RECORDERS: [&str; 2] = ["parec", "pw-record"];

/// How one run of a recorder for this PC's sound went.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    /// No phone to send it to was connected; nothing was started.
    NoPhone,
    /// It gave sound, or was stopped on purpose.
    Done,
    /// It couldn't be started: it isn't installed.
    Missing,
    /// It started but ended before giving any sound.
    Failed,
}

/// Why Phone as speaker gave up.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GiveUp {
    /// No recorder is installed.
    NotInstalled,
    /// Recorders started, but none gave any sound.
    NoSound,
}

/// Which recorder runs next. One that gets no sound hands over to the next,
/// and once each has had its tries in a row without sound, it's given up
/// on, rather than starting them again forever with nothing said (#1263).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Default)]
struct RecorderPick {
    /// The one to run next, in [`RECORDERS`].
    current: usize,
    /// Runs in a row that got no sound.
    failed: usize,
    /// Whether one of those runs at least started its recorder.
    started: bool,
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl RecorderPick {
    /// Runs in a row without sound each recorder gets: a few seconds'
    /// worth, so PipeWire starting up a moment after NectarLink isn't
    /// taken for a PC that can't record.
    const TRIES_EACH: usize = 3;

    /// Notes how a run of the current recorder went; says why to give up
    /// once every recorder has had its tries.
    fn ran(&mut self, run: Run) -> Option<GiveUp> {
        match run {
            Run::NoPhone => None,
            Run::Done => {
                self.failed = 0;
                self.started = false;
                None
            }
            Run::Missing | Run::Failed => {
                self.started |= run == Run::Failed;
                self.failed += 1;
                self.current = (self.current + 1) % RECORDERS.len();
                (self.failed >= Self::TRIES_EACH * RECORDERS.len()).then_some(if self.started {
                    GiveUp::NoSound
                } else {
                    GiveUp::NotInstalled
                })
            }
        }
    }
}

#[cfg(any(windows, test))]
mod mixer {
    use std::{
        collections::{HashMap, HashSet, VecDeque},
        time::{Duration, Instant},
    };

    pub(super) const DEFAULT_QUANTUM_TICKS: u64 = 100_000;
    const ALIGN_WAIT: Duration = Duration::from_millis(20);
    pub(super) const MAX_SUBTRACTORS: usize = 8;
    /// The most packets a subtracted stream keeps waiting for the main one,
    /// about 640 ms: while the main stream sends nothing (silent or stalled),
    /// nothing drains them, and older ones would be passed over anyway.
    const MAX_REF_PACKETS: usize = 64;

    /// Returns whether `pid` equals `ancestor` or descends from it through `parents`.
    pub(super) fn is_self_or_descendant(mut pid: u32, ancestor: u32, parents: &HashMap<u32, u32>) -> bool {
        if pid == 0 || ancestor == 0 {
            return false;
        }
        for _ in 0..64 {
            if pid == ancestor {
                return true;
            }
            let Some(&next) = parents.get(&pid) else { break };
            if next == 0 || next == pid {
                break;
            }
            pid = next;
        }
        false
    }

    /// Chooses process trees on non-default endpoints (`other_pids`) to subtract
    /// from Windows' system-wide process loopback so virtual audio routers
    /// (FxSound, Sonar, Voicemeeter, etc.) neither double desktop audio nor feed
    /// NectarLink's phone audio back to the phone (#281).
    ///
    /// Skips NectarLink itself, its descendants (already excluded), and its
    /// ancestors (subtracting a parent like `explorer.exe` or a shell/terminal
    /// process tree would subtract NectarLink itself via process-tree loopback),
    /// and deduplicates nested candidates so a subtree is never subtracted twice.
    /// Does not filter out PIDs that also appear in the default endpoint's
    /// session list: Windows Core Audio reports WASAPI loopback capture sessions
    /// (`AUDCLNT_STREAMFLAGS_LOOPBACK`, which routers like FxSound open on their
    /// default virtual endpoint to read desktop audio) as `AudioSessionStateActive`
    /// in `IAudioSessionManager2::GetSessionEnumerator()`, indistinguishable from
    /// render sessions.
    pub(super) fn select_subtraction_pids(
        self_pid: u32,
        other_pids: &[u32],
        parents: &HashMap<u32, u32>,
    ) -> Vec<u32> {
        let mut unique = Vec::new();
        for &pid in other_pids {
            if pid == 0 || unique.contains(&pid) {
                continue;
            }
            if is_self_or_descendant(pid, self_pid, parents) || is_self_or_descendant(self_pid, pid, parents)
            {
                continue;
            }
            unique.push(pid);
        }
        unique
            .iter()
            .copied()
            .filter(|&pid| {
                !unique.iter().any(|&other| other != pid && is_self_or_descendant(pid, other, parents))
            })
            .take(MAX_SUBTRACTORS)
            .collect()
    }

    pub(super) struct QuantumPacket {
        pub(super) qpc: u64,
        pub(super) arrived: Instant,
        pub(super) samples: Vec<f32>,
    }

    #[derive(Default)]
    struct RefQueue {
        packets: VecDeque<QuantumPacket>,
        seen_any: bool,
    }

    /// Aligns Windows `PROCESS_LOOPBACK` streams by their shared AudioEngine
    /// `qpc_pos` mix tick and subtracts unwanted non-default render streams (#281).
    pub(super) struct QuantumMixer {
        main: VecDeque<QuantumPacket>,
        refs: HashMap<u32, RefQueue>,
        quantum_ticks: u64,
        last_main_qpc: Option<u64>,
    }

    impl QuantumMixer {
        pub(super) fn new() -> Self {
            Self {
                main: VecDeque::new(),
                refs: HashMap::new(),
                quantum_ticks: DEFAULT_QUANTUM_TICKS,
                last_main_qpc: None,
            }
        }

        pub(super) fn push_main(&mut self, qpc: u64, samples: Vec<f32>, now: Instant) {
            if let Some(prev) = self.last_main_qpc {
                let dt = qpc.saturating_sub(prev);
                if dt > 1_000 && dt < self.quantum_ticks * 4 {
                    self.quantum_ticks = dt;
                }
            }
            self.last_main_qpc = Some(qpc);
            self.main.push_back(QuantumPacket { qpc, arrived: now, samples });
        }

        pub(super) fn push_ref(&mut self, pid: u32, qpc: u64, samples: Vec<f32>, now: Instant) {
            let entry = self.refs.entry(pid).or_default();
            entry.seen_any = true;
            entry.packets.push_back(QuantumPacket { qpc, arrived: now, samples });
            while entry.packets.len() > MAX_REF_PACKETS {
                entry.packets.pop_front();
            }
        }

        #[cfg(test)]
        pub(super) fn waiting_refs(&self, pid: u32) -> usize {
            self.refs.get(&pid).map_or(0, |queue| queue.packets.len())
        }

        pub(super) fn retain_refs(&mut self, active_pids: &HashSet<u32>) {
            self.refs.retain(|pid, _| active_pids.contains(pid));
            for &pid in active_pids {
                self.refs.entry(pid).or_default();
            }
        }

        pub(super) fn pop_ready(&mut self, now: Instant) -> Option<Vec<f32>> {
            let front = self.main.front()?;
            let tol = (self.quantum_ticks / 2).max(1);
            let q = front.qpc;
            let timed_out = now.duration_since(front.arrived) >= ALIGN_WAIT;

            for queue in self.refs.values_mut() {
                while let Some(r) = queue.packets.front() {
                    if r.qpc + tol < q {
                        queue.packets.pop_front();
                    } else {
                        break;
                    }
                }
                if !timed_out && queue.seen_any && queue.packets.is_empty() {
                    return None;
                }
            }

            let mut pkt = self.main.pop_front()?;
            for (&pid, queue) in &mut self.refs {
                if let Some(r) = queue.packets.front()
                    && r.qpc.abs_diff(pkt.qpc) <= tol
                {
                    let r_pkt = queue.packets.pop_front()?;
                    if r_pkt.samples.len() == pkt.samples.len() {
                        for (dst, &sub) in pkt.samples.iter_mut().zip(&r_pkt.samples) {
                            *dst = (*dst - sub).clamp(-1.0, 1.0);
                        }
                    } else {
                        tracing::debug!(
                            pid,
                            main_len = pkt.samples.len(),
                            ref_len = r_pkt.samples.len(),
                            "skipping audio subtraction due to mismatched packet length"
                        );
                    }
                }
            }
            Some(pkt.samples)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::pick_target;
    use nectarlink_core::DeviceId;

    #[test]
    fn sound_never_moves_to_a_phone_that_did_not_ask() {
        let (a, b) = (DeviceId([1; 32]), DeviceId([2; 32]));
        assert_eq!(pick_target(Some(a), &[b, a]), Some(a));
        assert_eq!(pick_target(Some(a), &[b]), None);
        assert_eq!(pick_target(None, &[b, a]), Some(b));
        assert_eq!(pick_target(None, &[]), None);
    }

    #[test]
    fn target_switch_requires_changed_and_currently_online_peer() {
        use super::should_switch_target;
        let (a, b, unknown) = (DeviceId([1; 32]), DeviceId([2; 32]), DeviceId([9; 32]));
        // Newly online phone requesting audio switches even if it wasn't in the initial peer list.
        assert!(should_switch_target(Some(a), Some(b), &[a, b]));
        assert!(should_switch_target(None, Some(b), &[a, b]));
        // Offline or unknown requested target must not displace working playback.
        assert!(!should_switch_target(Some(a), Some(b), &[a]));
        assert!(!should_switch_target(Some(a), Some(unknown), &[a]));
        // Unchanged or cleared target does not trigger a switch.
        assert!(!should_switch_target(Some(a), Some(a), &[a, b]));
        assert!(!should_switch_target(Some(a), None, &[a, b]));
        assert!(!should_switch_target(None, None, &[a, b]));
    }

    #[test]
    fn a_recorder_that_gives_no_sound_hands_over_to_the_next() {
        use super::{RecorderPick, Run};
        let mut pick = RecorderPick::default();
        assert_eq!(pick.current, 0);
        assert_eq!(pick.ran(Run::Failed), None);
        assert_eq!(pick.current, 1);
        // Sound from the second keeps it, and clears the count.
        assert_eq!(pick.ran(Run::Done), None);
        assert_eq!(pick.current, 1);
        assert_eq!(pick.ran(Run::NoPhone), None);
        assert_eq!(pick.current, 1);
        assert_eq!(pick.failed, 0);
    }

    #[test]
    fn with_no_recorder_installed_it_gives_up_and_says_so() {
        use super::{GiveUp, RECORDERS, RecorderPick, Run};
        let mut pick = RecorderPick::default();
        let tries = RecorderPick::TRIES_EACH * RECORDERS.len();
        for _ in 1..tries {
            assert_eq!(pick.ran(Run::Missing), None);
        }
        assert_eq!(pick.ran(Run::Missing), Some(GiveUp::NotInstalled));
    }

    #[test]
    fn recorders_that_start_but_give_nothing_are_given_up_on() {
        use super::{GiveUp, RECORDERS, RecorderPick, Run};
        let mut pick = RecorderPick::default();
        let tries = RecorderPick::TRIES_EACH * RECORDERS.len();
        // parec missing, pw-record starting and ending at once.
        for i in 1..tries {
            assert_eq!(pick.ran(if i % 2 == 1 { Run::Missing } else { Run::Failed }), None);
        }
        assert_eq!(pick.ran(Run::Failed), Some(GiveUp::NoSound));
        // A phone that comes and goes in between never counts.
        let mut pick = RecorderPick::default();
        for _ in 0..10 {
            assert_eq!(pick.ran(Run::NoPhone), None);
        }
        assert_eq!(pick.failed, 0);
    }

    #[test]
    fn subtraction_selection_handles_mixers_shells_and_shared_trees() {
        use super::mixer::select_subtraction_pids;
        use std::collections::HashMap;

        // explorer (100) launches both NectarLink (200 -> child 201) and FxSound (400 -> helper 401).
        let parents = HashMap::from([(200, 100), (201, 200), (400, 100), (401, 400)]);

        // NectarLink ancestor/parent (100), self (200), and child (201) are skipped
        // so process-tree loopback never subtracts NectarLink itself;
        // duplicate PIDs (400) and PID 0 are skipped;
        // nested FxSound helper (401) deduplicates under FxSound (400).
        let selected = select_subtraction_pids(200, &[100, 200, 201, 400, 401, 400, 0], &parents);
        assert_eq!(selected, vec![400]);
    }

    #[test]
    fn quantum_mixer_aligns_late_subtractors_and_prunes_stale_packets() {
        use super::mixer::QuantumMixer;
        use std::collections::HashSet;
        use std::time::{Duration, Instant};

        let mut mixer = QuantumMixer::new();
        let t0 = Instant::now();
        mixer.retain_refs(&HashSet::from([42]));

        // A newly added ref that has emitted no packets yet must not stall main packets.
        mixer.push_main(900_000, vec![0.4, -0.4], t0);
        assert_eq!(mixer.pop_ready(t0), Some(vec![0.4, -0.4]));

        // Early main packet before subtractor 42 starts emitting stale/newer packets:
        // stale packet on ref (850_000 < 1_000_000 - tol) is discarded, and ref packet
        // at 1_100_000 (> q + tol) proves ref started later.
        mixer.push_main(1_000_000, vec![0.5, -0.5], t0);
        mixer.push_ref(42, 850_000, vec![9.0, 9.0], t0);
        mixer.push_ref(42, 1_100_000, vec![0.25, -0.25], t0);
        assert_eq!(mixer.pop_ready(t0), Some(vec![0.5, -0.5]));

        // Matching QPC within half quantum (1_102_000 vs 1_100_000) cancels out subtractor signal.
        mixer.push_main(1_102_000, vec![0.75, -0.75], t0 + Duration::from_millis(10));
        assert_eq!(mixer.pop_ready(t0 + Duration::from_millis(10)), Some(vec![0.5, -0.5]));

        // Once subtractor has emitted packets, a temporary stall waits up to 20ms, then unblocks.
        mixer.push_main(1_200_000, vec![0.3, -0.3], t0 + Duration::from_millis(20));
        assert!(mixer.pop_ready(t0 + Duration::from_millis(25)).is_none());
        assert_eq!(mixer.pop_ready(t0 + Duration::from_millis(45)), Some(vec![0.3, -0.3]));

        // Mismatched ref packet length skips subtraction safely.
        mixer.push_main(1_300_000, vec![0.2, -0.2], t0 + Duration::from_millis(50));
        mixer.push_ref(42, 1_300_000, vec![0.1], t0 + Duration::from_millis(50));
        assert_eq!(mixer.pop_ready(t0 + Duration::from_millis(50)), Some(vec![0.2, -0.2]));
    }

    #[test]
    fn a_silent_main_stream_leaves_a_bounded_queue_of_subtracted_sound() {
        use super::mixer::QuantumMixer;
        use std::{collections::HashSet, time::Instant};

        let mut mixer = QuantumMixer::new();
        let t0 = Instant::now();
        mixer.retain_refs(&HashSet::from([42]));
        for n in 0..10_000u64 {
            mixer.push_ref(42, n * 100_000, vec![0.1, -0.1], t0);
        }
        assert_eq!(mixer.waiting_refs(42), 64);
        // The main stream comes back: the newest subtracted sound still lines up.
        mixer.push_main(9_999 * 100_000, vec![0.5, -0.5], t0);
        assert_eq!(mixer.pop_ready(t0), Some(vec![0.4, -0.4]));
    }
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod imp {

    #![allow(unsafe_code)]

    use std::{
        sync::atomic::{AtomicBool, Ordering},
        time::Duration,
    };

    #[cfg(windows)]
    use windows::Win32::{
        Media::Audio::{
            AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
            IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX,
            eConsole, eRender,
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
            Self {
                low_shelf: Biquad::low_shelf(sr, 155.0, 3.5),
                high_shelf: Biquad::high_shelf(sr, 3800.0, 1.5),
            }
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

    fn online_peers(node: &nectarlink_core::Node) -> Vec<nectarlink_core::DeviceId> {
        node.paired_devices()
            .unwrap_or_default()
            .into_iter()
            .filter(|d| matches!(d.link, nectarlink_core::LinkState::Online { .. }))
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
    fn resolve_default_monitor_source() -> String {
        let default_sink = std::process::Command::new("pactl")
            .arg("get-default-sink")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        format_monitor_source_name(default_sink.as_deref())
    }

    #[cfg(target_os = "linux")]
    fn run_loopback_worker() {
        let mut pick = super::RecorderPick::default();
        while is_enabled() {
            let run = capture_and_stream_once(super::RECORDERS[pick.current]);
            let give_up = pick.ran(run);
            if let Some(why) = give_up {
                if is_enabled() {
                    give_up_speaker(why);
                }
                break;
            }
            // A recorder that ends by itself may end again at once: never
            // start one after another without a pause. One that didn't work
            // hands over to the next at once, and a round of them that didn't
            // waits a few seconds before the next round.
            let pause = match run {
                super::Run::NoPhone => 0,
                super::Run::Done => 2,
                super::Run::Missing | super::Run::Failed if pick.current != 0 => 0,
                super::Run::Missing | super::Run::Failed => 30,
            };
            for _ in 0..pause {
                if !is_enabled() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }

    /// No recorder gave this PC's sound: Phone as speaker goes off where
    /// the phone and the PC show it, and the PC says why (#1263).
    #[cfg(target_os = "linux")]
    fn give_up_speaker(why: super::GiveUp) {
        use crate::i18n::tr;
        tracing::warn!(?why, "no recorder gave this PC's sound; Phone as speaker is off");
        crate::deck::play_on_phone(None);
        crate::bridge::app::show_message(match why {
            super::GiveUp::NotInstalled => tr!(
                "PcAudio",
                "Phone as speaker turned off: it needs parec or pw-record to record this PC's sound. \
                 Install pulseaudio-utils or pipewire-bin, then turn it on again."
            ),
            super::GiveUp::NoSound => tr!(
                "PcAudio",
                "Phone as speaker turned off: this PC's sound couldn't be recorded. Check that PipeWire \
                 or PulseAudio is running, then turn it on again."
            ),
        });
    }

    /// One run of `recorder` on this PC's sound, sent to the phone until it
    /// ends, the phone changes or Phone as speaker goes off.
    #[cfg(target_os = "linux")]
    fn capture_and_stream_once(recorder: &str) -> super::Run {
        use super::Run;
        use std::io::Read;
        use std::process::{Command, Stdio};

        let Some(node) = core_host::node() else {
            std::thread::sleep(Duration::from_millis(500));
            return Run::NoPhone;
        };
        let peers = online_peers(&node);
        let wanted = target();
        let Some(peer) = super::pick_target(wanted, &peers) else {
            std::thread::sleep(Duration::from_millis(500));
            return Run::NoPhone;
        };
        let mut target_watch = TargetWatch::new(wanted);

        let monitor = resolve_default_monitor_source();
        let rate: u32 = 48_000;
        let channels: usize = 2;

        let spawned = if recorder == "parec" {
            Command::new("parec")
                .args([
                    "--raw",
                    "--format=float32le",
                    "--rate=48000",
                    "--channels=2",
                    "--latency-msec=10",
                    &format!("--device={monitor}"),
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
        } else {
            Command::new(recorder)
                .args(pw_record_loopback_args(&monitor))
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
        };
        let mut child = match spawned {
            Ok(child) => child,
            Err(e) => {
                tracing::debug!(recorder, error = %e, "can't start a recorder for this PC's sound");
                return Run::Missing;
            }
        };

        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Run::Failed;
        };

        let mut enhancer = SpeakerEnhancer::new(rate);
        let (tx, mut rx) = tokio::sync::mpsc::channel::<(u32, u8, Vec<u8>)>(64);
        let send_node = node.clone();
        core_host::spawn(async move {
            while let Some((r, ch, pcm)) = rx.recv().await {
                for chunk in pcm.chunks(960) {
                    if send_node.send_pc_audio_pcm(&peer, r, ch, chunk.to_vec()).await.is_err() {
                        return;
                    }
                }
            }
        });

        // 480 stereo f32 frames = 10 ms = 3840 bytes.
        let frames_per_read = 480usize;
        let mut raw_buf = vec![0u8; frames_per_read * channels * 4];
        let mut floats = vec![0.0_f32; frames_per_read * channels];
        let mut silence_tail_packets: u32 = 0;
        // Until the recorder gives its first sound, its ending counts against it.
        let mut run = Run::Failed;

        while is_enabled() {
            if target_watch.should_switch(&node) {
                run = Run::Done;
                break;
            }
            if stdout.read_exact(&mut raw_buf).is_err() {
                break;
            }
            run = Run::Done;
            for (dst, &chunk) in floats.iter_mut().zip(raw_buf.as_chunks::<4>().0) {
                *dst = f32::from_le_bytes(chunk);
            }
            let has_signal = floats.iter().any(|&s| s.is_finite() && s.abs() > 1e-5);
            let pcm_bytes = if has_signal {
                silence_tail_packets = 50;
                enhancer.encode_stereo_f32(&floats, channels)
            } else if silence_tail_packets > 0 {
                silence_tail_packets -= 1;
                vec![0u8; frames_per_read * 4]
            } else {
                Vec::new()
            };

            if !pcm_bytes.is_empty()
                && matches!(
                    tx.try_send((rate, 2, pcm_bytes)),
                    Err(tokio::sync::mpsc::error::TrySendError::Closed(_))
                )
            {
                break;
            }
        }

        let _ = child.kill();
        let _ = child.wait();
        if run == Run::Failed && is_enabled() {
            tracing::debug!(recorder, "the recorder for this PC's sound ended before giving any");
            run
        } else {
            Run::Done
        }
    }

    #[cfg(target_os = "macos")]
    mod mac_ffi {
        use std::ffi::{c_char, c_void};

        pub type MacAudioCallback = unsafe extern "C" fn(
            ctx: *mut c_void,
            samples: *const f32,
            frame_count: usize,
            sample_rate: u32,
            channels: u32,
        );
        pub type MacAudioStopCallback = unsafe extern "C" fn(ctx: *mut c_void, code: i32, msg: *const c_char);

        unsafe extern "C" {
            pub fn mac_audio_loopback_has_permission() -> bool;
            pub fn mac_audio_loopback_start(
                on_audio: MacAudioCallback,
                on_stop: MacAudioStopCallback,
                audio_ctx: *mut c_void,
                stop_ctx: *mut c_void,
                out_err_code: *mut i32,
                err_buf: *mut c_char,
                err_buf_len: usize,
            ) -> *mut c_void;
            pub fn mac_audio_loopback_stop(handle: *mut c_void);
        }
    }

    #[cfg(target_os = "macos")]
    enum MacLoopbackError {
        PermissionDenied(String),
        Other(String),
    }

    /// `SCStreamErrorUserDeclined` (-3801) from ScreenCaptureKit.
    #[cfg(target_os = "macos")]
    const SC_STREAM_ERROR_USER_DECLINED: i32 = -3801;

    #[cfg(target_os = "macos")]
    struct MacAudioState {
        tx: tokio::sync::mpsc::Sender<(u32, u8, Vec<u8>)>,
        enhancer: SpeakerEnhancer,
        enhancer_rate: u32,
        silence_tail_packets: u32,
        stopped: std::sync::Arc<AtomicBool>,
    }

    #[cfg(target_os = "macos")]
    struct MacStopCtxGuard(*const AtomicBool);

    #[cfg(target_os = "macos")]
    impl Drop for MacStopCtxGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was created via `Arc::into_raw` for `mac_on_stop` and is
                // dropped after `MacStreamGuard` has stopped `SCStream` and cleared callbacks.
                unsafe { drop(std::sync::Arc::from_raw(self.0)) };
            }
        }
    }

    #[cfg(target_os = "macos")]
    struct MacStreamGuard(*mut std::ffi::c_void);

    #[cfg(target_os = "macos")]
    impl Drop for MacStreamGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was returned by `mac_audio_loopback_start` and has not been stopped yet.
                unsafe { mac_ffi::mac_audio_loopback_stop(self.0) };
            }
        }
    }

    #[cfg(target_os = "macos")]
    unsafe extern "C" fn mac_on_audio(
        ctx: *mut std::ffi::c_void,
        samples_ptr: *const f32,
        frame_count: usize,
        sample_rate: u32,
        channels: u32,
    ) {
        if ctx.is_null() || samples_ptr.is_null() || frame_count == 0 || channels == 0 {
            return;
        }
        // SAFETY: `ctx` points to a live `MacAudioState` exclusively accessed on the serial audio queue
        // until `mac_audio_loopback_stop` drains it, and `samples_ptr` points to `frame_count * channels` floats.
        let ctx = unsafe { &mut *ctx.cast::<MacAudioState>() };
        if ctx.stopped.load(Ordering::Acquire) {
            return;
        }
        let Some(total_samples) = frame_count.checked_mul(channels as usize) else {
            return;
        };
        // SAFETY: Checked non-null and bounded by `frame_count * channels`.
        let samples = unsafe { std::slice::from_raw_parts(samples_ptr, total_samples) };

        let rate = sample_rate.clamp(8_000, 96_000);
        if ctx.enhancer_rate != rate {
            ctx.enhancer = SpeakerEnhancer::new(rate);
            ctx.enhancer_rate = rate;
        }

        let has_signal = samples.iter().any(|&s| s.is_finite() && s.abs() > 1e-5);
        let pcm_bytes = if has_signal {
            ctx.silence_tail_packets = 50;
            ctx.enhancer.encode_stereo_f32(samples, channels as usize)
        } else if ctx.silence_tail_packets > 0 {
            ctx.silence_tail_packets -= 1;
            vec![0u8; frame_count * 4]
        } else {
            Vec::new()
        };

        if !pcm_bytes.is_empty()
            && matches!(
                ctx.tx.try_send((rate, 2, pcm_bytes)),
                Err(tokio::sync::mpsc::error::TrySendError::Closed(_))
            )
        {
            ctx.stopped.store(true, Ordering::Release);
        }
    }

    #[cfg(target_os = "macos")]
    unsafe extern "C" fn mac_on_stop(ctx: *mut std::ffi::c_void, code: i32, msg: *const std::ffi::c_char) {
        if ctx.is_null() {
            return;
        }
        // SAFETY: `ctx` points to a shared `Arc<AtomicBool>` kept alive by `MacStopCtxGuard` until after `mac_audio_loopback_stop`.
        let stopped = unsafe { &*ctx.cast::<AtomicBool>() };
        stopped.store(true, Ordering::Release);
        let reason = if msg.is_null() {
            std::borrow::Cow::Borrowed("stream stopped")
        } else {
            // SAFETY: `msg` is a valid NUL-terminated C string for this callback.
            unsafe { std::ffi::CStr::from_ptr(msg) }.to_string_lossy()
        };
        tracing::debug!(code, reason = %reason, "macOS ScreenCaptureKit audio stream stopped");
    }

    #[cfg(target_os = "macos")]
    fn run_loopback_worker() {
        let mut permission_warned = false;
        while is_enabled() {
            match capture_and_stream_once(permission_warned) {
                Ok(()) => {
                    permission_warned = false;
                }
                Err(MacLoopbackError::PermissionDenied(msg)) => {
                    if !permission_warned {
                        tracing::warn!(
                            error = %msg,
                            "macOS screen recording permission required for PC audio loopback"
                        );
                        permission_warned = true;
                    }
                    for _ in 0..50 {
                        if !is_enabled() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
                Err(MacLoopbackError::Other(msg)) => {
                    tracing::debug!(error = %msg, "PC audio loopback stream cycle ended");
                    for _ in 0..30 {
                        if !is_enabled() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn capture_and_stream_once(permission_warned: bool) -> Result<(), MacLoopbackError> {
        let node =
            core_host::node().ok_or_else(|| MacLoopbackError::Other("core node not running".into()))?;
        let peers = online_peers(&node);
        let wanted = target();
        let Some(peer) = super::pick_target(wanted, &peers) else {
            std::thread::sleep(Duration::from_millis(500));
            return Ok(());
        };
        let mut target_watch = TargetWatch::new(wanted);

        // Avoid repeatedly invoking ScreenCaptureKit while Screen Recording permission is still missing.
        // SAFETY: `CGPreflightScreenCaptureAccess` is thread-safe and takes no arguments.
        if permission_warned && !unsafe { mac_ffi::mac_audio_loopback_has_permission() } {
            return Err(MacLoopbackError::PermissionDenied("screen recording permission not granted".into()));
        }

        let rate: u32 = 48_000;
        let (tx, mut rx) = tokio::sync::mpsc::channel::<(u32, u8, Vec<u8>)>(64);
        let send_node = node.clone();
        core_host::spawn(async move {
            while let Some((r, ch, pcm)) = rx.recv().await {
                // Slice into 960-byte (5 ms at 48 kHz stereo) sub-MTU chunks so each
                // chunk travels in a single QUIC datagram without HOL blocking.
                for chunk in pcm.chunks(960) {
                    if send_node.send_pc_audio_pcm(&peer, r, ch, chunk.to_vec()).await.is_err() {
                        return;
                    }
                }
            }
        });

        let stopped = std::sync::Arc::new(AtomicBool::new(false));
        let mut audio_ctx = Box::new(MacAudioState {
            tx,
            enhancer: SpeakerEnhancer::new(rate),
            enhancer_rate: rate,
            silence_tail_packets: 0,
            stopped: std::sync::Arc::clone(&stopped),
        });
        let stop_ctx_guard = MacStopCtxGuard(std::sync::Arc::into_raw(std::sync::Arc::clone(&stopped)));
        let mut err_code: i32 = 0;
        let mut err_buf = [0 as std::ffi::c_char; 512];
        // SAFETY: `audio_ctx` and `stop_ctx_guard` outlive `_guard` (dropped in reverse declaration order).
        let handle = unsafe {
            mac_ffi::mac_audio_loopback_start(
                mac_on_audio,
                mac_on_stop,
                std::ptr::from_mut(audio_ctx.as_mut()).cast(),
                stop_ctx_guard.0.cast_mut().cast(),
                &raw mut err_code,
                err_buf.as_mut_ptr(),
                err_buf.len(),
            )
        };
        if handle.is_null() {
            // SAFETY: `err_buf` was NUL-terminated by `mac_audio_loopback_start` (or initialized to 0).
            let msg = unsafe { std::ffi::CStr::from_ptr(err_buf.as_ptr()) }.to_string_lossy().into_owned();
            let has_perm = unsafe { mac_ffi::mac_audio_loopback_has_permission() };
            if err_code == SC_STREAM_ERROR_USER_DECLINED || !has_perm {
                return Err(MacLoopbackError::PermissionDenied(if msg.is_empty() {
                    "screen recording permission denied".into()
                } else {
                    msg
                }));
            }
            return Err(MacLoopbackError::Other(if msg.is_empty() {
                "failed to start ScreenCaptureKit audio stream".into()
            } else {
                msg
            }));
        }
        let _guard = MacStreamGuard(handle);

        while is_enabled() && !stopped.load(Ordering::Acquire) {
            if target_watch.should_switch(&node) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }

        // `_guard` drops first, stopping the SCStream and draining `audioQueue`, before `ctx` drops.
        Ok(())
    }

    #[cfg(windows)]
    fn run_loopback_worker() {
        // SAFETY: Initialize COM and elevate thread priority for low-latency audio capture.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        }

        // However the sound stops going to a phone, a panic included, this
        // PC's speakers come back (#1082).
        let _unmute = Unmute;
        while is_enabled() {
            if let Err(e) = capture_and_stream_once() {
                tracing::debug!(error = %e, "PC audio loopback stream cycle ended");
                crate::pc_mute::release();
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }

    /// Gives this PC's speakers back when dropped (#1082).
    #[cfg(windows)]
    struct Unmute;

    #[cfg(windows)]
    impl Drop for Unmute {
        fn drop(&mut self) {
            crate::pc_mute::release();
        }
    }

    /// Tells [`process_loopback_client`] that Windows has made the client.
    #[cfg(windows)]
    #[windows::core::implement(windows::Win32::Media::Audio::IActivateAudioInterfaceCompletionHandler)]
    struct Activated(std::sync::mpsc::Sender<()>);

    #[cfg(windows)]
    impl windows::Win32::Media::Audio::IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
        fn ActivateCompleted(
            &self,
            _: windows::core::Ref<windows::Win32::Media::Audio::IActivateAudioInterfaceAsyncOperation>,
        ) -> windows::core::Result<()> {
            let _ = self.0.send(());
            Ok(())
        }
    }

    #[cfg(windows)]
    const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 3;

    #[cfg(windows)]
    fn process_loopback_client(pid: u32, exclude: bool) -> Result<IAudioClient, String> {
        use windows::Win32::{
            Media::Audio::{
                AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
                AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
                ActivateAudioInterfaceAsync, IActivateAudioInterfaceCompletionHandler,
                PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
                PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            },
            System::{
                Com::{
                    BLOB,
                    StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0},
                },
                Variant::VT_BLOB,
            },
        };
        use windows::core::{IUnknown, Interface};

        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: if exclude {
                        PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE
                    } else {
                        PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
                    },
                },
            },
        };
        // The parameters go as a blob, which the PROPVARIANT only points to. It's
        // never dropped: dropping one frees its blob, which here is on the stack.
        let blob = std::mem::ManuallyDrop::new(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_BLOB,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 {
                        blob: BLOB {
                            cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                            pBlobData: (&raw mut params).cast(),
                        },
                    },
                }),
            },
        });
        let (done, finished) = std::sync::mpsc::channel();
        let handler: IActivateAudioInterfaceCompletionHandler = Activated(done).into();
        // SAFETY: `params` and `blob` outlive the call, which copies them before it returns.
        let operation = unsafe {
            ActivateAudioInterfaceAsync(
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                &IAudioClient::IID,
                Some(&raw const *blob),
                &handler,
            )
        }
        .map_err(|e| e.to_string())?;
        finished.recv_timeout(Duration::from_secs(5)).map_err(|_| "activation timed out".to_owned())?;
        let mut result = windows::core::HRESULT(0);
        let mut unknown: Option<IUnknown> = None;
        // SAFETY: the operation has completed, as the handler said.
        unsafe { operation.GetActivateResult(&mut result, &mut unknown) }.map_err(|e| e.to_string())?;
        result.ok().map_err(|e| e.to_string())?;
        unknown.ok_or("no audio client")?.cast::<IAudioClient>().map_err(|e| e.to_string())
    }

    #[cfg(windows)]
    fn start_process_loopback(
        pid: u32,
        exclude: bool,
        allow_i16_fallback: bool,
    ) -> Result<(IAudioClient, IAudioCaptureClient, u16), String> {
        use windows::Win32::Media::Audio::{AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, WAVE_FORMAT_PCM};
        let formats: &[(u16, u16)] = if allow_i16_fallback {
            &[(WAVE_FORMAT_IEEE_FLOAT_TAG, 32), (WAVE_FORMAT_PCM as u16, 16)]
        } else {
            &[(WAVE_FORMAT_IEEE_FLOAT_TAG, 32)]
        };
        let mut last_err = String::from("no process loopback formats");
        for &(tag, bits) in formats {
            let client = process_loopback_client(pid, exclude)?;
            let block = 2 * (bits / 8);
            let format = WAVEFORMATEX {
                wFormatTag: tag,
                nChannels: 2,
                nSamplesPerSec: 48_000,
                nAvgBytesPerSec: 48_000 * u32::from(block),
                nBlockAlign: block,
                wBitsPerSample: bits,
                cbSize: 0,
            };
            // SAFETY: shared-mode process loopback capture of a format we own.
            let started = unsafe {
                client
                    .Initialize(
                        AUDCLNT_SHAREMODE_SHARED,
                        AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                        200_000,
                        0,
                        &format,
                        None,
                    )
                    .and_then(|()| client.GetService::<IAudioCaptureClient>())
                    .and_then(|capture| client.Start().map(|()| capture))
            };
            match started {
                Ok(capture) => return Ok((client, capture, bits)),
                Err(e) => last_err = e.to_string(),
            }
        }
        Err(last_err)
    }

    #[cfg(windows)]
    struct CaptureStream {
        client: IAudioClient,
        capture: IAudioCaptureClient,
        rate: u32,
        channels: usize,
        bits_per_sample: u16,
        is_process_loopback: bool,
    }

    /// The capture client, its rate, channels and bits per sample. Normally what
    /// the default output plays. With `without_own`, every program's sound but
    /// NectarLink's (Windows version 2004 and later), for while it plays a phone's
    /// sound here: that would go back to the phone and loop (#281). Any virtual
    /// mixer rendering on another endpoint is subtracted separately in float mode.
    #[cfg(windows)]
    fn open_capture(without_own: bool) -> Result<CaptureStream, String> {
        if without_own {
            match start_process_loopback(std::process::id(), true, true) {
                Ok((client, capture, bits_per_sample)) => {
                    return Ok(CaptureStream {
                        client,
                        capture,
                        rate: 48_000,
                        channels: 2,
                        bits_per_sample,
                        is_process_loopback: true,
                    });
                }
                Err(e) => tracing::info!(error = %e, "can't capture without NectarLink's own sound"),
            }
        }
        // SAFETY: WASAPI loopback initialization on the default render endpoint.
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).map_err(|e| e.to_string())?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(|e| e.to_string())?;
            let mix_ptr: *mut WAVEFORMATEX = client.GetMixFormat().map_err(|e| e.to_string())?;
            if mix_ptr.is_null() {
                return Err("GetMixFormat returned null".into());
            }
            let mix = *mix_ptr;
            // The phone plays up to 96 kHz, and the samples go as captured: a
            // faster output (a 192 kHz DAC) would play slow and low there. Ask
            // Windows to convert to 48 kHz instead; as before if it can't.
            if converts_to_48k(mix.nSamplesPerSec) {
                match loopback_48k_float(&device) {
                    Ok((client, capture)) => {
                        CoTaskMemFree(Some(mix_ptr.cast()));
                        return Ok(CaptureStream {
                            client,
                            capture,
                            rate: 48_000,
                            channels: 2,
                            bits_per_sample: 32,
                            is_process_loopback: false,
                        });
                    }
                    Err(e) => tracing::info!(error = %e, "can't capture the output at 48 kHz"),
                }
            }
            let rate = mix.nSamplesPerSec.clamp(8_000, 96_000);
            let channels = mix.nChannels.max(1) as usize;
            let bits_per_sample = mix.wBitsPerSample;
            // 10 ms shared loopback buffer in 100-ns units = 100_000.
            let init_res = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                100_000,
                0,
                mix_ptr,
                None,
            );
            CoTaskMemFree(Some(mix_ptr.cast()));
            init_res.map_err(|e| e.to_string())?;
            let capture: IAudioCaptureClient = client.GetService().map_err(|e| e.to_string())?;
            client.Start().map_err(|e| e.to_string())?;
            Ok(CaptureStream { client, capture, rate, channels, bits_per_sample, is_process_loopback: false })
        }
    }

    /// Whether an output playing at `native_rate` is captured converted to
    /// 48 kHz: more than the phone's 96 kHz.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn converts_to_48k(native_rate: u32) -> bool {
        native_rate > 96_000
    }

    /// A loopback capture of `device` that Windows converts to 48 kHz float stereo.
    #[cfg(windows)]
    fn loopback_48k_float(
        device: &windows::Win32::Media::Audio::IMMDevice,
    ) -> windows::core::Result<(IAudioClient, IAudioCaptureClient)> {
        use windows::Win32::Media::Audio::{
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
        };
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT_TAG,
            nChannels: 2,
            nSamplesPerSec: 48_000,
            nAvgBytesPerSec: 48_000 * 8,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        // SAFETY: shared-mode loopback capture of a format we own, on a client of its own.
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                100_000,
                0,
                &format,
                None,
            )?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok((client, capture))
        }
    }

    /// Whether `peer` is still online, as far as the app knows; one it doesn't
    /// know (yet) counts as online.
    #[cfg(windows)]
    fn online(peer: &nectarlink_core::DeviceId) -> bool {
        core_host::host().hub.read(|s| {
            !s.devices
                .iter()
                .any(|d| d.id == *peer && !matches!(d.link, nectarlink_core::LinkState::Online { .. }))
        })
    }

    #[cfg(windows)]
    fn device_id_string(device: &windows::Win32::Media::Audio::IMMDevice) -> Option<String> {
        // SAFETY: `GetId` allocates a CoTaskMem string freed immediately below.
        unsafe {
            let raw = device.GetId().ok()?;
            let id = raw.to_string().ok();
            CoTaskMemFree(Some(raw.0.cast()));
            id.filter(|s| !s.is_empty())
        }
    }

    #[cfg(windows)]
    fn snapshot_process_parents() -> std::collections::HashMap<u32, u32> {
        use windows::Win32::{
            Foundation::CloseHandle,
            System::Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
        };
        let mut map = std::collections::HashMap::new();
        // SAFETY: ToolHelp snapshot enumeration and CloseHandle on exit.
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return map;
            };
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    if entry.th32ProcessID != 0 {
                        map.insert(entry.th32ProcessID, entry.th32ParentProcessID);
                    }
                    if Process32NextW(snap, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        map
    }

    #[cfg(windows)]
    struct Subtractor {
        client: IAudioClient,
        capture: IAudioCaptureClient,
    }

    #[cfg(windows)]
    impl Drop for Subtractor {
        fn drop(&mut self) {
            // SAFETY: Stops the WASAPI loopback client before COM release.
            unsafe {
                let _ = self.client.Stop();
            }
        }
    }

    #[cfg(windows)]
    struct SessionWatcher {
        enumerator: Option<IMMDeviceEnumerator>,
        default_id: Option<String>,
        managers: std::collections::HashMap<String, windows::Win32::Media::Audio::IAudioSessionManager2>,
        subtractors: std::collections::HashMap<u32, Subtractor>,
        failed_pids: std::collections::HashSet<u32>,
        mixer: super::mixer::QuantumMixer,
        last_other_pids: Vec<u32>,
        last_device_refresh: std::time::Instant,
        last_session_scan: std::time::Instant,
    }

    #[cfg(windows)]
    impl SessionWatcher {
        fn new() -> Self {
            let past = std::time::Instant::now() - Duration::from_secs(10);
            // SAFETY: Creates the thread-local IMMDeviceEnumerator on the capture MTA thread.
            let enumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() };
            let mut watcher = Self {
                enumerator,
                default_id: None,
                managers: std::collections::HashMap::new(),
                subtractors: std::collections::HashMap::new(),
                failed_pids: std::collections::HashSet::new(),
                mixer: super::mixer::QuantumMixer::new(),
                last_other_pids: Vec::new(),
                last_device_refresh: past,
                last_session_scan: past,
            };
            watcher.refresh(std::time::Instant::now());
            watcher
        }

        fn refresh_devices(&mut self, now: std::time::Instant) {
            use windows::Win32::Media::Audio::{DEVICE_STATE_ACTIVE, IAudioSessionManager2};
            self.last_device_refresh = now;
            let Some(enumerator) = &self.enumerator else { return };
            // SAFETY: Enumerates active render endpoints and caches IAudioSessionManager2 handles.
            unsafe {
                let new_default = enumerator
                    .GetDefaultAudioEndpoint(eRender, eConsole)
                    .ok()
                    .and_then(|d| device_id_string(&d));
                if new_default != self.default_id {
                    self.default_id = new_default;
                }
                let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
                    return;
                };
                let count = collection.GetCount().unwrap_or(0);
                let mut active_ids = std::collections::HashSet::with_capacity(count as usize);
                for i in 0..count {
                    let Ok(dev) = collection.Item(i) else { continue };
                    let Some(id) = device_id_string(&dev) else { continue };
                    active_ids.insert(id.clone());
                    if !self.managers.contains_key(&id)
                        && let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
                    {
                        self.managers.insert(id, mgr);
                    }
                }
                self.managers.retain(|id, _| active_ids.contains(id));
            }
        }

        fn refresh(&mut self, now: std::time::Instant) {
            use windows::Win32::{
                Foundation::S_OK,
                Media::Audio::{AudioSessionStateActive, AudioSessionStateInactive, IAudioSessionControl2},
            };
            use windows::core::Interface;

            if now.duration_since(self.last_device_refresh) >= Duration::from_millis(500) {
                self.refresh_devices(now);
            }
            if now.duration_since(self.last_session_scan) < Duration::from_millis(50) {
                return;
            }
            self.last_session_scan = now;

            let mut other_active = Vec::new();

            // SAFETY: Queries cached session managers on the capture COM thread.
            unsafe {
                if let Some(enumerator) = &self.enumerator
                    && let Ok(def) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)
                {
                    let current_default = device_id_string(&def);
                    if current_default != self.default_id {
                        self.refresh_devices(now);
                    }
                }
                if let Some(default_id) = self.default_id.as_deref() {
                    for (id, mgr) in &self.managers {
                        if id == default_id {
                            continue;
                        }
                        let Ok(se) = mgr.GetSessionEnumerator() else { continue };
                        let count = se.GetCount().unwrap_or(0);
                        for i in 0..count {
                            let Ok(ctl) = se.GetSession(i) else { continue };
                            let Ok(c2) = ctl.cast::<IAudioSessionControl2>() else { continue };
                            if c2.IsSystemSoundsSession() == S_OK {
                                continue;
                            }
                            let Ok(pid) = c2.GetProcessId() else { continue };
                            if pid == 0 || other_active.contains(&pid) {
                                continue;
                            }
                            let state = c2.GetState().unwrap_or(AudioSessionStateInactive);
                            if state != AudioSessionStateActive {
                                continue;
                            }
                            other_active.push(pid);
                        }
                    }
                }
            }

            other_active.sort_unstable();
            if other_active == self.last_other_pids {
                return;
            }
            self.last_other_pids = other_active;

            let target_pids: Vec<u32> = if self.last_other_pids.is_empty() {
                Vec::new()
            } else {
                let parents = snapshot_process_parents();
                super::mixer::select_subtraction_pids(std::process::id(), &self.last_other_pids, &parents)
            };

            let wanted: std::collections::HashSet<u32> = target_pids.iter().copied().collect();
            self.failed_pids.retain(|pid| wanted.contains(pid));
            self.subtractors.retain(|pid, _| wanted.contains(pid));
            for pid in target_pids {
                if self.subtractors.contains_key(&pid) || self.failed_pids.contains(&pid) {
                    continue;
                }
                match start_process_loopback(pid, false, false) {
                    Ok((client, capture, _)) => {
                        self.subtractors.insert(pid, Subtractor { client, capture });
                    }
                    Err(e) => {
                        tracing::debug!(pid, error = %e, "couldn't isolate non-default render session");
                        self.failed_pids.insert(pid);
                    }
                }
            }
            let active_refs: std::collections::HashSet<u32> = self.subtractors.keys().copied().collect();
            self.mixer.retain_refs(&active_refs);
        }

        fn drain_subtractors(&mut self, now: std::time::Instant) {
            for (&pid, sub) in &self.subtractors {
                for (qpc, samples) in drain_f32_packets(&sub.capture, 2) {
                    self.mixer.push_ref(pid, qpc, samples, now);
                }
            }
        }
    }

    #[cfg(windows)]
    fn drain_f32_packets(capture: &IAudioCaptureClient, channels: usize) -> Vec<(u64, Vec<f32>)> {
        let mut out = Vec::new();
        // SAFETY: Reads available WASAPI capture packets and releases each buffer immediately.
        unsafe {
            loop {
                let Ok(packet_frames) = capture.GetNextPacketSize() else { break };
                if packet_frames == 0 {
                    break;
                }
                let mut data_ptr: *mut u8 = std::ptr::null_mut();
                let mut frames_to_read: u32 = 0;
                let mut flags: u32 = 0;
                let mut qpc_pos: u64 = 0;
                if capture
                    .GetBuffer(&mut data_ptr, &mut frames_to_read, &mut flags, None, Some(&mut qpc_pos))
                    .is_err()
                {
                    break;
                }
                let silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null();
                let frames = frames_to_read as usize;
                let samples = if silent {
                    vec![0.0_f32; frames * channels]
                } else {
                    std::slice::from_raw_parts(data_ptr.cast::<f32>(), frames * channels).to_vec()
                };
                let _ = capture.ReleaseBuffer(frames_to_read);
                out.push((qpc_pos, samples));
            }
        }
        out
    }

    #[cfg(windows)]
    fn encode_f32_gated(
        floats: &[f32],
        channels: usize,
        enhancer: &mut SpeakerEnhancer,
        silence_tail_packets: &mut u32,
    ) -> Vec<u8> {
        let frames = floats.len() / channels.max(1);
        let has_signal = floats.iter().any(|&s| s.is_finite() && s.abs() > 1e-5);
        if has_signal {
            *silence_tail_packets = 50;
            enhancer.encode_stereo_f32(floats, channels)
        } else if *silence_tail_packets > 0 {
            *silence_tail_packets -= 1;
            vec![0u8; frames * 4]
        } else {
            Vec::new()
        }
    }

    #[cfg(windows)]
    fn capture_and_stream_once() -> Result<(), String> {
        let node = core_host::node().ok_or_else(|| "core node not running".to_owned())?;
        let peers = online_peers(&node);
        let wanted = target();
        let Some(peer) = super::pick_target(wanted, &peers) else {
            // No phone plays it: this PC's speakers do (#1082).
            crate::pc_mute::release();
            std::thread::sleep(Duration::from_millis(500));
            return Ok(());
        };
        let mut target_watch = TargetWatch::new(wanted);

        let without_own = crate::platform::audio_out::playing();
        // This PC goes quiet while the phone plays its sound (#1082), unless
        // NectarLink plays a phone's sound or a call here just then. Muting the
        // speakers can silence a capture of what they play: Windows taps it
        // before their volume and mute by default, but some drivers only after.
        // So it captures every program's sound instead (Windows 10 version 2004
        // and later), which never passes through the speakers' mute. Without
        // that capture, the speakers stay as they are.
        let mute_wanted = crate::pc_mute::wanted();
        let mute = mute_wanted && !without_own;
        let stream = open_capture(without_own || mute)?;
        if mute && stream.is_process_loopback {
            crate::pc_mute::hold();
        } else {
            crate::pc_mute::release();
        }
        let rate = stream.rate;
        let channels = stream.channels;
        let bits_per_sample = stream.bits_per_sample;
        let use_mixer = stream.is_process_loopback && bits_per_sample == 32;
        let mut watcher = use_mixer.then(SessionWatcher::new);

        let mut enhancer = SpeakerEnhancer::new(rate);
        let (tx, mut rx) = tokio::sync::mpsc::channel::<(u32, u8, Vec<u8>)>(64);
        let send_node = node.clone();
        core_host::spawn(async move {
            while let Some((r, ch, pcm)) = rx.recv().await {
                // Slice into 960-byte (5 ms at 48 kHz stereo) sub-MTU chunks so each
                // chunk travels in a single QUIC datagram without HOL blocking.
                for chunk in pcm.chunks(960) {
                    if send_node.send_pc_audio_pcm(&peer, r, ch, chunk.to_vec()).await.is_err() {
                        return;
                    }
                }
            }
        });

        // Keep sending zero-filled PCM for ~500 ms after audible audio stops so brief
        // pauses between words or beats never starve the phone's AudioTrack ringbuffer.
        let mut silence_tail_packets: u32 = 0;
        let mut link_checked = std::time::Instant::now();

        'capture: while is_enabled() {
            std::thread::sleep(Duration::from_millis(2));
            // Another phone asked for the sound (it watches the PC's playback):
            // start over for that one once it is online.
            if target_watch.should_switch(&node) {
                break 'capture;
            }
            // NectarLink started or stopped playing a phone's sound here: capture
            // the other way from now on.
            if crate::platform::audio_out::playing() != without_own {
                break 'capture;
            }
            // Mute this PC changed: capture for that from now on.
            if crate::pc_mute::wanted() != mute_wanted {
                break 'capture;
            }
            // The phone went away: start over, which gives the speakers back
            // now rather than at the next sound that fails to send (#1082).
            if link_checked.elapsed() >= Duration::from_secs(1) {
                link_checked = std::time::Instant::now();
                if !online(&peer) {
                    break 'capture;
                }
            }

            if let Some(w) = watcher.as_mut() {
                let now = std::time::Instant::now();
                w.refresh(now);
                for (qpc, samples) in drain_f32_packets(&stream.capture, channels) {
                    w.mixer.push_main(qpc, samples, now);
                }
                w.drain_subtractors(now);
                while let Some(mixed) = w.mixer.pop_ready(now) {
                    let pcm_bytes =
                        encode_f32_gated(&mixed, channels, &mut enhancer, &mut silence_tail_packets);
                    if !pcm_bytes.is_empty()
                        && matches!(
                            tx.try_send((rate, 2, pcm_bytes)),
                            Err(tokio::sync::mpsc::error::TrySendError::Closed(_))
                        )
                    {
                        break 'capture;
                    }
                }
                continue;
            }

            // SAFETY: Drain available capture packets from `IAudioCaptureClient`.
            unsafe {
                loop {
                    let Ok(packet_frames) = stream.capture.GetNextPacketSize() else { break };
                    if packet_frames == 0 {
                        break;
                    }
                    let mut data_ptr: *mut u8 = std::ptr::null_mut();
                    let mut frames_to_read: u32 = 0;
                    let mut flags: u32 = 0;
                    if stream
                        .capture
                        .GetBuffer(&mut data_ptr, &mut frames_to_read, &mut flags, None, None)
                        .is_err()
                    {
                        break;
                    }
                    let silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null();
                    let frames = frames_to_read as usize;
                    let pcm_bytes = if silent {
                        if silence_tail_packets > 0 {
                            silence_tail_packets -= 1;
                            vec![0u8; frames * 4]
                        } else {
                            Vec::new()
                        }
                    } else if bits_per_sample == 32 {
                        let floats = std::slice::from_raw_parts(data_ptr.cast::<f32>(), frames * channels);
                        encode_f32_gated(floats, channels, &mut enhancer, &mut silence_tail_packets)
                    } else if bits_per_sample == 16 {
                        let i16s = std::slice::from_raw_parts(data_ptr.cast::<i16>(), frames * channels);
                        let has_signal = i16s.iter().any(|&s| s.unsigned_abs() > 2);
                        if has_signal {
                            silence_tail_packets = 50;
                            enhancer.encode_stereo_i16(i16s, channels)
                        } else if silence_tail_packets > 0 {
                            silence_tail_packets -= 1;
                            vec![0u8; frames * 4]
                        } else {
                            Vec::new()
                        }
                    } else {
                        Vec::new()
                    };
                    let _ = stream.capture.ReleaseBuffer(frames_to_read);

                    if !pcm_bytes.is_empty()
                        && matches!(
                            tx.try_send((rate, 2, pcm_bytes)),
                            Err(tokio::sync::mpsc::error::TrySendError::Closed(_))
                        )
                    {
                        break 'capture;
                    }
                }
            }
        }

        drop(watcher);
        // SAFETY: Stop the WASAPI client before dropping.
        unsafe {
            let _ = stream.client.Stop();
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn outputs_faster_than_the_phone_plays_are_captured_at_48k() {
            assert!(converts_to_48k(192_000));
            assert!(converts_to_48k(176_400));
            assert!(!converts_to_48k(96_000));
            assert!(!converts_to_48k(48_000));
        }

        /// Plays a tone too quiet to hear and checks what each capture picks up:
        /// everything sees it, the one for Phone as speaker doesn't. Needs a sound
        /// device, so it runs by hand: `cargo test -- --ignored own_sound`.
        #[cfg(windows)]
        #[test]
        #[ignore = "plays sound and needs a sound device"]
        fn phone_as_speaker_leaves_out_nectarlinks_own_sound() {
            use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
            // SAFETY: COM for this test thread.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };

            // The peak of what a capture has picked up since the last look.
            let drain = |capture: &IAudioCaptureClient, bits: u16| -> f32 {
                let mut loudest = 0f32;
                // SAFETY: draining the capture as the worker does.
                unsafe {
                    while capture.GetNextPacketSize().unwrap_or(0) > 0 {
                        let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                        if capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None).is_err() {
                            break;
                        }
                        if !data.is_null() && flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) == 0 {
                            let n = frames as usize * 2;
                            let peak = if bits == 32 {
                                std::slice::from_raw_parts(data.cast::<f32>(), n)
                                    .iter()
                                    .fold(0f32, |m, s| m.max(s.abs()))
                            } else {
                                std::slice::from_raw_parts(data.cast::<i16>(), n)
                                    .iter()
                                    .fold(0f32, |m, s| m.max(f32::from(s.unsigned_abs()) / 32_768.0))
                            };
                            loudest = loudest.max(peak);
                        }
                        let _ = capture.ReleaseBuffer(frames);
                    }
                }
                loudest
            };

            let stream = open_capture(true).expect("a capture");
            assert!(stream.is_process_loopback, "the capture without NectarLink's own sound opened");
            // SAFETY: the whole output, as before this change.
            let (all, all_capture, all_bits) = unsafe {
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
                let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).unwrap();
                let client: IAudioClient = device.Activate(CLSCTX_ALL, None).unwrap();
                let mix = client.GetMixFormat().unwrap();
                let bits = (*mix).wBitsPerSample;
                client
                    .Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 100_000, 0, mix, None)
                    .unwrap();
                let capture: IAudioCaptureClient = client.GetService().unwrap();
                client.Start().unwrap();
                (client, capture, bits)
            };

            let player = crate::platform::audio_out::Player::start(48_000, 2).expect("a sound device");
            // About -50 dB, in 100 ms pieces as the mirror plays them.
            let piece: Vec<u8> = (0..4_800)
                .flat_map(|i| {
                    let s = ((i as f32 * 400.0 * std::f32::consts::TAU / 48_000.0).sin() * 100.0) as i16;
                    [s.to_le_bytes(), s.to_le_bytes()].concat()
                })
                .collect();
            let (mut without_us, mut everything) = (0f32, 0f32);
            for _ in 0..20 {
                player.push(piece.clone());
                std::thread::sleep(Duration::from_millis(100));
                without_us = without_us.max(drain(&stream.capture, stream.bits_per_sample));
                everything = everything.max(drain(&all_capture, all_bits));
            }
            drop(player);
            // SAFETY: done with them.
            unsafe {
                let _ = stream.client.Stop();
                let _ = all.Stop();
            }
            eprintln!("whole output {everything}, without NectarLink {without_us}");
            assert!(everything > 0.001, "the whole output didn't pick the tone up: {everything}");
            assert!(without_us < everything / 10.0, "own sound got through: {without_us} vs {everything}");
        }

        #[test]
        fn f32_stereo_to_i16le_clamps_and_encodes_little_endian() {
            let samples = [0.0_f32, 1.0, -1.0, 2.5, -3.0, f32::NAN];
            let bytes = f32_stereo_to_i16le(&samples);
            assert_eq!(bytes.len(), samples.len() * 2);
            let decoded: Vec<i16> = bytes.as_chunks::<2>().0.iter().map(|&c| i16::from_le_bytes(c)).collect();
            assert_eq!(decoded, vec![0, 32767, -32767, 32767, -32767, 0]);
        }

        #[test]
        fn set_enabled_toggles_atomic_state_cleanly() {
            set_enabled(false);
            assert!(!is_enabled());
            set_enabled(true);
            assert!(is_enabled());
            set_enabled(false);
            assert!(!is_enabled());
        }

        #[test]
        fn format_monitor_source_name_appends_monitor_suffix_or_uses_default() {
            assert_eq!(
                format_monitor_source_name(Some("alsa_output.pci-0000_00_1f.3.analog-stereo\n")),
                "alsa_output.pci-0000_00_1f.3.analog-stereo.monitor"
            );
            assert_eq!(
                format_monitor_source_name(Some("alsa_output.pci.monitor")),
                "alsa_output.pci.monitor"
            );
            assert_eq!(format_monitor_source_name(Some("  ")), "@DEFAULT_MONITOR@");
            assert_eq!(format_monitor_source_name(None), "@DEFAULT_MONITOR@");

            let default_pw = pw_record_loopback_args("@DEFAULT_MONITOR@");
            assert!(default_pw.windows(2).any(|w| w == ["-P", "stream.capture.sink=true"]));
            assert!(!default_pw.iter().any(|a| a == "--target"));
            assert_eq!(default_pw.last().map(String::as_str), Some("-"));

            let targeted_pw = pw_record_loopback_args("alsa_output.pci-0000_00_1f.3.analog-stereo.monitor");
            assert!(targeted_pw.windows(2).any(|w| w == ["-P", "stream.capture.sink=true"]));
            assert!(
                targeted_pw
                    .windows(2)
                    .any(|w| w == ["--target", "alsa_output.pci-0000_00_1f.3.analog-stereo"])
            );
            assert_eq!(targeted_pw.last().map(String::as_str), Some("-"));
        }

        #[test]
        fn speaker_enhancer_encodes_stereo_f32_and_i16_without_clipping() {
            let mut enhancer = SpeakerEnhancer::new(48_000);
            let floats = [0.25_f32, -0.25, 0.95, -0.95, f32::NAN, 0.5];
            let encoded = enhancer.encode_stereo_f32(&floats, 2);
            assert_eq!(encoded.len(), 3 * 4);
            assert!(encoded.iter().any(|&b| b != 0));

            let i16s = [8000i16, -8000, 16000, -16000];
            let encoded_i16 = enhancer.encode_stereo_i16(&i16s, 2);
            assert_eq!(encoded_i16.len(), 2 * 4);
            assert!(encoded_i16.iter().any(|&b| b != 0));
        }

        #[test]
        fn worker_running_guard_clears_latch_on_normal_return_and_unwind() {
            static TEST_LATCH: AtomicBool = AtomicBool::new(false);
            TEST_LATCH.store(true, Ordering::SeqCst);
            {
                let _guard = WorkerRunningGuard(&TEST_LATCH);
                assert!(TEST_LATCH.load(Ordering::SeqCst));
            }
            assert!(!TEST_LATCH.load(Ordering::SeqCst));

            TEST_LATCH.store(true, Ordering::SeqCst);
            let unwound = std::panic::catch_unwind(|| {
                let _guard = WorkerRunningGuard(&TEST_LATCH);
                panic!("simulated worker panic");
            });
            assert!(unwound.is_err());
            assert!(!TEST_LATCH.load(Ordering::SeqCst));
        }
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod imp {
    #![allow(dead_code)]

    pub fn target() -> Option<nectarlink_core::DeviceId> {
        None
    }

    pub fn set_target(_phone: Option<nectarlink_core::DeviceId>) {}

    pub fn is_enabled() -> bool {
        false
    }

    pub fn set_enabled(_enabled: bool) {}

    pub fn f32_stereo_to_i16le(_samples: &[f32]) -> Vec<u8> {
        Vec::new()
    }
}

pub use imp::*;
