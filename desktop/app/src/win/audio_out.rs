// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Playing a mirrored phone's sound on the PC's speakers: 16-bit PCM from
//! the phone goes through a small jitter buffer to the default output
//! device (WASAPI, shared mode), on a thread of its own.
//!
//! The buffer favors low delay: playback starts once a few packets are in,
//! falls back to silence (and waits again) when the network stalls, and
//! drops the oldest sound when it piles up, so the sound stays in step
//! with the picture. When it keeps stalling, it gathers more before playing
//! on (up to [`GROWN_MOST_MS`]), and less again once it's steady.
//!
//! It follows the output: another default device, or the chosen one plugged
//! back in, is played on from then on, and while there's no output at all it
//! waits for one. A call on its own device plays there or nowhere, and a
//! phone's microphone on its way into VB-CABLE waits for the cable.

#![allow(unsafe_code)]

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel},
    },
    time::{Duration, Instant},
};

use windows::Win32::{
    Foundation::{CloseHandle, ERROR_NOT_FOUND, HANDLE},
    Media::Audio::{
        AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
        AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, DEVICE_STATE_ACTIVE, IAudioClient, IAudioRenderClient,
        IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, WAVE_FORMAT_PCM, WAVEFORMATEX, eCommunications,
        eConsole, eRender,
    },
    System::{
        Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
        Threading::{CreateEventW, WaitForSingleObject},
    },
};

use crate::call_output::{Gone, Output};

/// Sound packets waiting for the player thread, at most.
const QUEUE: usize = 64;
/// How much sound waits: gathered before playing (and again after a stall),
/// the most that may pile up, and what a pile-up is cut back to. All three
/// come from one buffer size (#321), so the cut always leaves more than the
/// start: a burst can't leave a waiting player stuck under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sizes {
    start_ms: u32,
    most_ms: u32,
    trim_to_ms: u32,
}

impl Sizes {
    /// From the buffer setting; 40 ms gives the old 40 / 200 / 60.
    fn for_buffer(start_ms: u32) -> Sizes {
        let start_ms = start_ms.clamp(20, 500);
        let trim_to_ms = start_ms + (start_ms / 2).max(20);
        Sizes { start_ms, most_ms: trim_to_ms + 140, trim_to_ms }
    }
}
/// The device's buffer.
const DEVICE_BUFFER: Duration = Duration::from_millis(40);
/// Two stalls this close together, in played time, double what is gathered
/// before playing on (#624): each Wi-Fi delay longer than the buffer was a
/// gap, again and again.
const STALLS_WITHIN_MS: u64 = 20_000;
/// The most stalls may grow the start to, so the delay stays bounded.
const GROWN_MOST_MS: u32 = 300;
/// A grown start halves (down to the setting) after this long without a stall.
const STEADY_MS: u64 = 60_000;
/// After the start shrinks, what piled up for the bigger one is played away
/// a little at a time: at most one part in this many of each packet that
/// comes in, cut where the sound is quietest, so it isn't heard as a jump.
const CATCH_UP_SHARE: usize = 20;

/// How many [`Player`]s are alive.
static PLAYERS: AtomicUsize = AtomicUsize::new(0);

/// Whether NectarLink is playing a phone's sound on this PC right now. Phone as
/// speaker asks: only then does it have to leave NectarLink's own sound out.
pub fn playing() -> bool {
    PLAYERS.load(Ordering::Relaxed) > 0
}

/// Counts a [`Player`] for [`playing`] while it lives.
#[derive(Debug)]
struct Counted;

impl Counted {
    fn new() -> Counted {
        PLAYERS.fetch_add(1, Ordering::Relaxed);
        Counted
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        PLAYERS.fetch_sub(1, Ordering::Relaxed);
    }
}

/// What a [`Player`] plays on.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Wanted {
    /// The default output.
    Default,
    /// The output with this endpoint ID while it's there, else the default one.
    Preferred(String),
    /// The default output for calls (Windows' communications device).
    Communications,
    /// The output with this endpoint ID, and no other.
    Only(String),
    /// VB-CABLE's playback end ([`super::mic_setup`]), and no other, for as
    /// long as it takes. Not by its ID: that changes when it's installed again.
    Cable,
}

impl Wanted {
    fn for_call(output: &Output) -> Wanted {
        match output {
            Output::Default => Wanted::Default,
            Output::Communications => Wanted::Communications,
            Output::Device(id) => Wanted::Only(id.clone()),
        }
    }

    /// Whether to stop looking for the output after `failures` tries in a
    /// row, the last of which ended in `error`: only a call's own device is
    /// given up on, when it's gone or can't be played on for a few seconds.
    /// The cable is waited for: whoever is in a call is heard again with it.
    fn is_lost(&self, error: &windows::core::Error, failures: u32) -> bool {
        matches!(self, Wanted::Only(_)) && (error.code() == ERROR_NOT_FOUND.to_hresult() || failures >= 5)
    }

    /// Whether nothing else will do while it's away.
    fn is_only_one(&self) -> bool {
        matches!(self, Wanted::Only(_) | Wanted::Cable)
    }
}

/// Plays sound until dropped.
#[derive(Debug)]
pub struct Player {
    queue: SyncSender<Vec<u8>>,
    /// An output is open now, rather than looked for.
    playing: Arc<AtomicBool>,
    _counted: Option<Counted>,
}

impl Player {
    /// Starts playing `channels` × 16-bit PCM at `rate` on the default
    /// output device.
    pub fn start(rate: u32, channels: u16) -> std::io::Result<Player> {
        Self::start_on(None, rate, channels)
    }

    /// As [`Player::start`], on the output device with this endpoint ID
    /// (from [`super::audio::output_devices`]), or the default one when
    /// it's `None` or, for as long as it is, unplugged.
    pub fn start_on(device: Option<String>, rate: u32, channels: u16) -> std::io::Result<Player> {
        let wanted = device.map_or(Wanted::Default, Wanted::Preferred);
        Self::start_counted(wanted, rate, channels, Some(Counted::new()), None)
    }

    /// As [`Player::start`], into VB-CABLE: never on the speakers, also while
    /// the cable isn't there, and into it again once it is.
    pub fn start_on_cable(rate: u32, channels: u16) -> std::io::Result<Player> {
        Self::start_counted(Wanted::Cable, rate, channels, Some(Counted::new()), None)
    }

    /// As [`Player::start`], for a call's sound: on the output chosen for
    /// calls. A chosen device is never swapped for another: when it isn't
    /// there, or goes away, nothing plays any more and `gone` is told.
    pub fn start_for_call(output: &Output, rate: u32, channels: u16, gone: Gone) -> std::io::Result<Player> {
        Self::start_counted(Wanted::for_call(output), rate, channels, Some(Counted::new()), Some(gone))
    }

    /// As [`Player::start`], for sound of this PC's own (a video in Photos):
    /// Phone as speaker plays it like any other app's, so [`playing`] leaves
    /// it out.
    pub fn start_own(rate: u32, channels: u16) -> std::io::Result<Player> {
        Self::start_counted(Wanted::Default, rate, channels, None, None)
    }

    fn start_counted(
        wanted: Wanted,
        rate: u32,
        channels: u16,
        counted: Option<Counted>,
        gone: Option<Gone>,
    ) -> std::io::Result<Player> {
        let (queue, packets) = sync_channel(QUEUE);
        let playing = Arc::new(AtomicBool::new(false));
        let open = playing.clone();
        std::thread::Builder::new().name("mirror-sound".into()).spawn(move || {
            keep_playing(&wanted, &packets, gone.as_ref(), || {
                let end = play(&wanted, rate, channels, &packets, &open);
                open.store(false, Ordering::Relaxed);
                end
            });
        })?;
        Ok(Player { queue, playing, _counted: counted })
    }

    /// Whether what's pushed goes to an output now. False while there's none.
    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }

    /// Hands over a packet without waiting (dropped if the player is far
    /// behind: it would be too late to hear anyway).
    pub fn push(&self, data: Vec<u8>) {
        if let Err(TrySendError::Full(_)) = self.queue.try_send(data) {
            tracing::debug!("a sound packet was dropped");
        }
    }
}

/// Plays (`play`, on one output until it ends) until the [`Player`] is dropped,
/// and looks for the wanted output again whenever it's gone.
fn keep_playing(
    wanted: &Wanted,
    packets: &Receiver<Vec<u8>>,
    gone: Option<&Gone>,
    mut play: impl FnMut() -> windows::core::Result<End>,
) {
    let mut failures = 0;
    loop {
        let began = Instant::now();
        match play() {
            Ok(End::Dropped) => return,
            Ok(End::Moved) => {
                tracing::info!("the sound moves to another output");
                failures = 0;
            }
            // The device went away (headphones unplugged, a monitor
            // asleep), and there may be no other for a while.
            Err(e) => {
                failures = next_failure(failures, began.elapsed());
                if wanted.is_lost(&e, failures) {
                    tracing::info!(error = %e, "the chosen output is gone");
                    if let Some(gone) = gone {
                        gone();
                    }
                    // Silence until the player is dropped.
                    while packets.recv().is_ok() {}
                    return;
                }
                if failures == 1 {
                    tracing::warn!(error = %e, "the sound stopped; looking for an output again");
                } else {
                    tracing::debug!(error = %e, failures, "still no output to play on");
                }
                if !wait_without_output(packets, next_wait(failures)) {
                    return;
                }
            }
        }
    }
}

/// How playing on one device ended, when nothing went wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    /// The [`Player`] was dropped.
    Dropped,
    /// Another device is the one to play on now.
    Moved,
}

/// The count of failed tries in a row after one that played for `played`: a
/// device that played a good while before going away starts the count over.
fn next_failure(failures: u32, played: Duration) -> u32 {
    if played >= Duration::from_secs(5) { 1 } else { failures.saturating_add(1) }
}

/// How long to wait before looking for an output again, after this many
/// failed tries in a row: a moment at first, then every two seconds.
fn next_wait(failures: u32) -> Duration {
    Duration::from_millis(300 << failures.saturating_sub(1).min(3)).min(Duration::from_secs(2))
}

/// Waits this long with no output, throwing away the sound that comes in
/// meanwhile (it would be old by the time there's one). False when the
/// [`Player`] was dropped.
fn wait_without_output(packets: &Receiver<Vec<u8>>, wait: Duration) -> bool {
    let until = Instant::now() + wait;
    loop {
        match packets.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => return true,
            Err(RecvTimeoutError::Disconnected) => return false,
        }
    }
}

/// The output to play on, with its ID. `ERROR_NOT_FOUND` for one that's asked
/// for by itself ([`Wanted::Only`], [`Wanted::Cable`]) and isn't plugged in and on.
fn pick_output(
    devices: &IMMDeviceEnumerator,
    wanted: &Wanted,
) -> windows::core::Result<(IMMDevice, Option<String>)> {
    // SAFETY: plain enumerator and endpoint calls on live objects. Windows
    // finds an unplugged device by its ID too, so its state is asked for.
    let with_id = |id: &str| unsafe {
        devices
            .GetDevice(&windows::core::HSTRING::from(id))
            .ok()
            .filter(|device| device.GetState().is_ok_and(|state| state == DEVICE_STATE_ACTIVE))
    };
    // SAFETY: as above.
    let default = |role| unsafe { devices.GetDefaultAudioEndpoint(eRender, role) };
    let not_there = || windows::core::Error::from_hresult(ERROR_NOT_FOUND.to_hresult());
    let device = match wanted {
        Wanted::Default => default(eConsole)?,
        Wanted::Preferred(id) => with_id(id).map_or_else(|| default(eConsole), Ok)?,
        Wanted::Communications => default(eCommunications)?,
        Wanted::Only(id) => with_id(id).ok_or_else(not_there)?,
        Wanted::Cable => {
            let cable = super::mic_setup::detect();
            with_id(&cable.render).filter(|_| cable.ready()).ok_or_else(not_there)?
        }
    };
    let id = super::audio::device_id_string(&device);
    Ok((device, id))
}

/// The jitter buffer, in bytes of interleaved 16-bit samples.
#[derive(Debug)]
struct Jitter {
    sizes: Sizes,
    /// The start the buffer setting asks for; stalls grow it, never shrink it.
    setting_ms: u32,
    bytes: VecDeque<u8>,
    /// Bytes in one sample frame.
    frame: usize,
    /// Bytes in one millisecond.
    per_ms: usize,
    /// Gathering sound before playing.
    waiting: bool,
    /// Times it ran dry, and bytes dropped for piling up (for the log).
    stalls: u32,
    trimmed: usize,
    /// Bytes handed to the device, sound or silence: the played time.
    played: u64,
    /// When it last ran dry, and since when it has been steady, in played ms.
    last_stall_ms: Option<u64>,
    steady_from_ms: u64,
    /// Since the start shrank: the bytes to come back down to.
    catch_up_to: Option<usize>,
}

impl Jitter {
    fn new(rate: u32, channels: u16, sizes: Sizes) -> Jitter {
        let frame = 2 * usize::from(channels);
        Jitter {
            sizes,
            setting_ms: sizes.start_ms,
            bytes: VecDeque::new(),
            frame,
            per_ms: frame * rate as usize / 1000,
            waiting: true,
            stalls: 0,
            trimmed: 0,
            played: 0,
            last_stall_ms: None,
            steady_from_ms: 0,
            catch_up_to: None,
        }
    }

    fn played_ms(&self) -> u64 {
        self.played / self.per_ms.max(1) as u64
    }

    /// Ran dry: a second time soon after the last, it gathers more from now on.
    fn stalled(&mut self) {
        self.stalls += 1;
        let now = self.played_ms();
        let again = self.last_stall_ms.is_some_and(|at| now - at <= STALLS_WITHIN_MS);
        self.last_stall_ms = Some(now);
        self.steady_from_ms = now;
        // Gathering again sets the delay from scratch.
        self.catch_up_to = None;
        if again && self.sizes.start_ms < GROWN_MOST_MS {
            let start_ms = (self.sizes.start_ms * 2).min(GROWN_MOST_MS);
            self.sizes = Sizes::for_buffer(start_ms);
            tracing::info!(
                start_ms,
                stalls = self.stalls,
                "the phone's sound keeps stalling, buffering more"
            );
        }
    }

    /// Steady for a while: back a step towards the setting.
    fn steady(&mut self) {
        let now = self.played_ms();
        if self.sizes.start_ms > self.setting_ms && now - self.steady_from_ms >= STEADY_MS {
            let start_ms = (self.sizes.start_ms / 2).max(self.setting_ms);
            self.sizes = Sizes::for_buffer(start_ms);
            self.steady_from_ms = now;
            // What's queued was gathered for the bigger start; the delay
            // only comes down if some of it goes.
            self.catch_up_to = Some(self.per_ms * start_ms as usize);
            tracing::info!(start_ms, "the phone's sound is steady, buffering less");
        }
    }

    fn push(&mut self, data: &[u8]) {
        // Whole frames only: one odd packet would shift every sample after it.
        let data = &data[..data.len() / self.frame * self.frame];
        self.bytes.extend(data);
        if self.bytes.len() > self.per_ms * self.sizes.most_ms as usize {
            let keep = self.per_ms * self.sizes.trim_to_ms as usize;
            // Whole frames only, or the channels swap.
            let drop = (self.bytes.len() - keep) / self.frame * self.frame;
            self.bytes.drain(..drop);
            self.trimmed += drop;
        }
        self.catch_up(data.len());
    }

    /// After the start shrank: drops a sliver of what just came in, at its
    /// quietest, until the queue is down to the new start.
    fn catch_up(&mut self, pushed: usize) {
        let Some(target) = self.catch_up_to else { return };
        let excess = self.bytes.len().saturating_sub(target);
        if excess < self.frame {
            self.catch_up_to = None;
            return;
        }
        let pushed = pushed.min(self.bytes.len()) / self.frame * self.frame;
        let drop = excess.min(pushed / CATCH_UP_SHARE) / self.frame * self.frame;
        if drop == 0 {
            return;
        }
        let at = self.quietest(self.bytes.len() - pushed, drop);
        self.bytes.drain(at..at + drop);
        self.trimmed += drop;
    }

    /// Where, from byte `from` (a frame boundary) on, the `len` bytes (whole
    /// frames) with the least sound start.
    fn quietest(&self, from: usize, len: usize) -> usize {
        let frames = (self.bytes.len() - from) / self.frame;
        let span = len / self.frame;
        if span == 0 || span >= frames {
            return from;
        }
        let loudness: Vec<u64> = (0..frames)
            .map(|f| {
                let at = from + f * self.frame;
                (0..self.frame / 2)
                    .map(|s| {
                        let sample = i16::from_le_bytes([self.bytes[at + 2 * s], self.bytes[at + 2 * s + 1]]);
                        u64::from(sample.unsigned_abs())
                    })
                    .sum()
            })
            .collect();
        let mut sum: u64 = loudness[..span].iter().sum();
        let (mut best, mut best_sum) = (0, sum);
        for f in span..frames {
            sum = sum + loudness[f] - loudness[f - span];
            if sum < best_sum {
                best = f + 1 - span;
                best_sum = sum;
            }
        }
        from + best * self.frame
    }

    /// Fills `out` (whole frames): sound when there is some, silence when
    /// gathering or stalled.
    fn fill(&mut self, out: &mut [u8]) {
        if self.waiting && self.bytes.len() >= self.per_ms * self.sizes.start_ms as usize {
            self.waiting = false;
        }
        let mut n = 0;
        if !self.waiting {
            n = out.len().min(self.bytes.len()) / self.frame * self.frame;
            if n > 0 {
                let (s1, s2) = self.bytes.as_slices();
                let first = s1.len().min(n);
                out[..first].copy_from_slice(&s1[..first]);
                if first < n {
                    let second = n - first;
                    out[first..n].copy_from_slice(&s2[..second]);
                }
                self.bytes.drain(..n);
            }
        }
        out[n..].fill(0);
        self.played += out.len() as u64;
        if !self.waiting && n < out.len() {
            // Ran dry: gather again before playing on.
            self.waiting = true;
            self.stalled();
        } else if !self.waiting {
            self.steady();
        }
    }
}

/// Plays until the sender is gone, another device is the one to play on, or
/// the device fails (`Err`).
fn play(
    wanted: &Wanted,
    rate: u32,
    channels: u16,
    packets: &Receiver<Vec<u8>>,
    open: &AtomicBool,
) -> windows::core::Result<End> {
    // SAFETY: balanced below; this thread is ours and uses only the MTA.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
    let event = Event::new()?;
    let result = render(wanted, rate, channels, packets, event.0, open);
    drop(event);
    // SAFETY: pairs with CoInitializeEx above; every COM object is gone.
    unsafe { CoUninitialize() };
    result
}

fn render(
    wanted: &Wanted,
    rate: u32,
    channels: u16,
    packets: &Receiver<Vec<u8>>,
    event: HANDLE,
    open: &AtomicBool,
) -> windows::core::Result<End> {
    let block = 2 * channels;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: channels,
        nSamplesPerSec: rate,
        nAvgBytesPerSec: rate * u32::from(block),
        nBlockAlign: block,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    // SAFETY: COM calls on live objects, in this thread's apartment; the
    // render buffer is written only within its frame count, between
    // GetBuffer and ReleaseBuffer.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        // Read first: a change while this opens is seen below.
        let mut changes = super::audio::device_changes();
        let (device, id) = pick_output(&devices, wanted)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        // Windows converts the rate and channels to the device's own.
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            (DEVICE_BUFFER.as_nanos() / 100) as i64,
            0,
            &format,
            None,
        )?;
        client.SetEventHandle(event)?;
        let size = client.GetBufferSize()?;
        let output: IAudioRenderClient = client.GetService()?;
        let mut jitter =
            Jitter::new(rate, channels, Sizes::for_buffer(crate::settings::phone_sound_buffer_ms()));
        client.Start()?;
        open.store(true, Ordering::Relaxed);
        tracing::debug!(rate, channels, frames = size, "playing a phone's sound");
        let result = loop {
            // Woken when the device wants sound (or after a while regardless,
            // to notice the end).
            let _ = WaitForSingleObject(event, 200);
            // Everything that came in.
            let mut gone = false;
            loop {
                match packets.recv_timeout(Duration::ZERO) {
                    Ok(data) => jitter.push(&data),
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => {
                        gone = true;
                        break;
                    }
                }
            }
            if gone {
                break Ok(End::Dropped);
            }
            // A stream stays on the device it was opened on: when the
            // devices changed, see whether it's still the right one.
            let now = super::audio::device_changes();
            if now != changes {
                changes = now;
                match pick_output(&devices, wanted) {
                    Ok((_, now)) if now != id => break Ok(End::Moved),
                    // Gone, even if this stream hasn't failed yet.
                    Err(e) if wanted.is_only_one() => break Err(e),
                    _ => {}
                }
            }
            let free = match client.GetCurrentPadding() {
                Ok(padding) => size - padding,
                Err(e) => break Err(e),
            };
            if free == 0 {
                continue;
            }
            let buffer = match output.GetBuffer(free) {
                Ok(buffer) => buffer,
                Err(e) => break Err(e),
            };
            let out = std::slice::from_raw_parts_mut(buffer, free as usize * usize::from(block));
            jitter.fill(out);
            if let Err(e) = output.ReleaseBuffer(free, 0) {
                break Err(e);
            }
        };
        let _ = client.Stop();
        tracing::info!(
            stalls = jitter.stalls,
            dropped_ms = jitter.trimmed / jitter.per_ms.max(1),
            start_ms = jitter.sizes.start_ms,
            "the phone's sound stopped"
        );
        result
    }
}

/// An auto-reset event, closed when dropped.
pub(crate) struct Event(pub(crate) HANDLE);

impl Event {
    pub(crate) fn new() -> windows::core::Result<Event> {
        // SAFETY: creates an unnamed event with default security.
        unsafe { CreateEventW(None, false, false, None) }.map(Event)
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateEventW and is closed once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 48 kHz stereo: 192 bytes a millisecond.
    const MS: usize = 192;

    #[test]
    fn plays_once_enough_has_come() {
        let mut jitter = Jitter::new(48_000, 2, Sizes::for_buffer(40));
        let mut out = vec![9u8; 10 * MS];
        jitter.push(&vec![1; 30 * MS]);
        jitter.fill(&mut out);
        assert!(out.iter().all(|&b| b == 0), "silence while gathering");
        jitter.push(&vec![1; 10 * MS]);
        jitter.fill(&mut out);
        assert!(out.iter().all(|&b| b == 1), "then the sound");
    }

    #[test]
    fn a_stall_is_silence_then_gathers_again() {
        let mut jitter = Jitter::new(48_000, 2, Sizes::for_buffer(40));
        jitter.push(&vec![1; 45 * MS]);
        let mut out = vec![9u8; 50 * MS];
        jitter.fill(&mut out);
        assert!(out[..45 * MS].iter().all(|&b| b == 1));
        assert!(out[45 * MS..].iter().all(|&b| b == 0), "silence when dry");
        jitter.push(&vec![2; 10 * MS]);
        let mut out = vec![9u8; 5 * MS];
        jitter.fill(&mut out);
        assert!(out.iter().all(|&b| b == 0), "gathers before playing on");
    }

    #[test]
    fn a_pile_up_drops_the_oldest_whole_frames() {
        let mut jitter = Jitter::new(48_000, 2, Sizes::for_buffer(40));
        jitter.push(&vec![1; 150 * MS]);
        jitter.push(&vec![2; 60 * MS]);
        assert_eq!(jitter.bytes.len(), 60 * MS);
        assert_eq!(jitter.bytes.len() % 4, 0, "whole frames");
        assert!(jitter.bytes.iter().all(|&b| b == 2), "the newest stays");
    }

    #[test]
    fn an_odd_packet_keeps_the_frames_in_step() {
        let mut jitter = Jitter::new(48_000, 2, Sizes::for_buffer(40));
        jitter.push(&[7, 7, 7]);
        jitter.push(&[1, 2, 3, 4]);
        assert_eq!(jitter.bytes.iter().copied().collect::<Vec<_>>(), vec![1, 2, 3, 4]);
    }

    #[test]
    fn a_device_that_played_a_while_starts_the_tries_over() {
        assert_eq!(next_failure(0, Duration::from_millis(10)), 1);
        assert_eq!(next_failure(4, Duration::from_millis(10)), 5);
        assert_eq!(next_failure(4, Duration::from_secs(60)), 1);
        assert_eq!(next_failure(u32::MAX, Duration::ZERO), u32::MAX);
    }

    #[test]
    fn only_a_calls_own_device_is_given_up_on() {
        let gone = windows::core::Error::from_hresult(ERROR_NOT_FOUND.to_hresult());
        let failed =
            windows::core::Error::from_hresult(windows::Win32::Media::Audio::AUDCLNT_E_DEVICE_INVALIDATED);
        let only = Wanted::for_call(&Output::Device("headset".into()));
        assert_eq!(only, Wanted::Only("headset".into()));
        assert!(only.is_lost(&gone, 1));
        assert!(!only.is_lost(&failed, 1), "its format changed: opened again");
        assert!(!only.is_lost(&failed, 4), "a Bluetooth headset takes a moment to change to its microphone");
        assert!(only.is_lost(&failed, 5), "nor is it silent for ever");
        let others = [
            Wanted::Default,
            Wanted::Preferred("cable".into()),
            Wanted::for_call(&Output::Default),
            Wanted::for_call(&Output::Communications),
            Wanted::Cable,
        ];
        for wanted in others {
            assert!(!wanted.is_lost(&gone, u32::MAX), "{wanted:?} waits for an output");
        }
    }

    #[test]
    fn the_cable_is_played_into_again_once_it_is_back() {
        let (queue, packets) = sync_channel(4);
        let missing = || windows::core::Error::from_hresult(ERROR_NOT_FOUND.to_hresult());
        let mut looks = 0;
        keep_playing(&Wanted::Cable, &packets, None, || {
            looks += 1;
            match looks {
                // Missing at the start, and gone again while it played.
                1 | 3 => {
                    queue.try_send(vec![0u8; 4]).expect("what came without a cable was thrown away");
                    Err(missing())
                }
                2 => Ok(End::Moved),
                _ => Ok(End::Dropped),
            }
        });
        assert_eq!(looks, 4);

        // A call's own output isn't waited for.
        drop(queue);
        let mut looks = 0;
        keep_playing(&Wanted::Only("headset".into()), &packets, None, || {
            looks += 1;
            Err(missing())
        });
        assert_eq!(looks, 1);
        assert!(Wanted::Cable.is_only_one(), "the speakers never stand in for it");
        assert!(!Wanted::Preferred("cable".into()).is_only_one());
    }

    #[test]
    fn an_output_is_looked_for_for_as_long_as_it_takes() {
        let waits: Vec<u128> = (1..=6).map(|n| next_wait(n).as_millis()).collect();
        assert_eq!(waits, [300, 600, 1200, 2000, 2000, 2000]);
        assert_eq!(next_wait(u32::MAX), Duration::from_secs(2));
    }

    #[test]
    fn sound_that_comes_in_without_an_output_is_thrown_away() {
        let (queue, packets) = sync_channel(4);
        for _ in 0..4 {
            queue.try_send(vec![0u8; 4]).unwrap();
        }
        assert!(wait_without_output(&packets, Duration::from_millis(20)));
        assert!(queue.try_send(vec![0u8; 4]).is_ok(), "there's room again");
        drop(queue);
        let began = Instant::now();
        assert!(!wait_without_output(&packets, Duration::from_secs(30)), "the player is gone");
        assert!(began.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn the_default_buffer_keeps_the_old_sizes() {
        assert_eq!(Sizes::for_buffer(40), Sizes { start_ms: 40, most_ms: 200, trim_to_ms: 60 });
    }

    #[test]
    fn every_buffer_cuts_back_above_its_start() {
        for ms in [0, 20, 40, 100, 200, 500, 2000] {
            let s = Sizes::for_buffer(ms);
            assert!(s.trim_to_ms > s.start_ms && s.most_ms > s.trim_to_ms, "{ms}: {s:?}");
        }
    }

    /// Plays `ms` of steady sound through the jitter buffer.
    fn play_steady(jitter: &mut Jitter, ms: usize) {
        let mut out = vec![0u8; 10 * MS];
        for _ in 0..ms / 10 {
            jitter.push(&vec![1; 10 * MS]);
            jitter.fill(&mut out);
        }
    }

    /// Gathers enough to play, then runs dry once.
    fn stall(jitter: &mut Jitter) {
        jitter.push(&vec![1; jitter.sizes.start_ms as usize * MS]);
        let mut out = vec![0u8; (jitter.sizes.most_ms as usize + 10) * MS];
        jitter.fill(&mut out);
        assert!(jitter.waiting);
    }

    #[test]
    fn stalls_close_together_grow_the_start_up_to_a_limit() {
        let mut jitter = Jitter::new(48_000, 2, Sizes::for_buffer(40));
        stall(&mut jitter);
        assert_eq!(jitter.sizes.start_ms, 40, "one stall is just a stall");
        stall(&mut jitter);
        assert_eq!(jitter.sizes, Sizes::for_buffer(80));
        stall(&mut jitter);
        assert_eq!(jitter.sizes.start_ms, 160);
        stall(&mut jitter);
        assert_eq!(jitter.sizes.start_ms, GROWN_MOST_MS);
        stall(&mut jitter);
        assert_eq!(jitter.sizes.start_ms, GROWN_MOST_MS, "and no further");
        assert_eq!(jitter.stalls, 5);
    }

    #[test]
    fn stalls_far_apart_leave_the_start_alone() {
        let mut jitter = Jitter::new(48_000, 2, Sizes::for_buffer(40));
        stall(&mut jitter);
        play_steady(&mut jitter, STALLS_WITHIN_MS as usize + 1_000);
        stall(&mut jitter);
        assert_eq!(jitter.sizes.start_ms, 40);
    }

    #[test]
    fn a_grown_start_shrinks_back_to_the_setting_once_steady() {
        let mut jitter = Jitter::new(48_000, 2, Sizes::for_buffer(40));
        for _ in 0..3 {
            stall(&mut jitter);
        }
        assert_eq!(jitter.sizes.start_ms, 160);
        play_steady(&mut jitter, STEADY_MS as usize - 1_000);
        assert_eq!(jitter.sizes.start_ms, 160, "not yet");
        play_steady(&mut jitter, 2_000);
        assert_eq!(jitter.sizes.start_ms, 80);
        play_steady(&mut jitter, STEADY_MS as usize + 1_000);
        assert_eq!(jitter.sizes.start_ms, 40);
        play_steady(&mut jitter, 2 * STEADY_MS as usize);
        assert_eq!(jitter.sizes.start_ms, 40, "never below the setting");
    }

    #[test]
    fn after_shrinking_the_delay_comes_back_down_gradually() {
        // The setting is 200 ms; two stalls grow the start to 300 ms.
        let mut jitter = Jitter::new(48_000, 2, Sizes::for_buffer(200));
        stall(&mut jitter);
        stall(&mut jitter);
        assert_eq!(jitter.sizes.start_ms, GROWN_MOST_MS);
        // Steady at the grown start: about 300 ms waits.
        play_steady(&mut jitter, 1_000);
        assert!(jitter.bytes.len() >= 290 * MS, "{} ms", jitter.bytes.len() / MS);
        let mut out = vec![0u8; 10 * MS];
        let mut steps = 0;
        while jitter.sizes.start_ms != 200 {
            jitter.push(&vec![1; 10 * MS]);
            jitter.fill(&mut out);
            steps += 1;
            assert!(steps <= STEADY_MS as usize / 10, "never went back to the setting");
        }
        assert_eq!(jitter.bytes.len(), 290 * MS, "still the grown delay");

        // From here, a little goes with each packet: never more than half a
        // millisecond of a 10 ms one, so no jump is heard.
        let mut queued = jitter.bytes.len();
        let mut steps = 0;
        while jitter.bytes.len() > 200 * MS {
            jitter.push(&vec![1; 10 * MS]);
            jitter.fill(&mut out);
            let now = jitter.bytes.len();
            assert!(queued.saturating_sub(now) <= MS / 2, "dropped {} bytes at once", queued - now);
            assert!(out.iter().all(|&b| b == 1), "no gap while catching up");
            queued = now;
            steps += 1;
            assert!(steps < 1_000, "stuck at {} ms", now / MS);
        }
        assert!(steps > 100, "gradual: {steps} packets");

        // And it stays there.
        play_steady(&mut jitter, 2_000);
        let ms = jitter.bytes.len() / MS;
        assert!((190..=210).contains(&ms), "{ms} ms");
        assert!(jitter.catch_up_to.is_none());
    }

    #[test]
    fn catching_up_cuts_where_it_is_quietest() {
        let mut jitter = Jitter::new(48_000, 2, Sizes::for_buffer(40));
        jitter.push(&vec![1; 100 * MS]);
        jitter.fill(&mut [0u8; 10 * MS]);
        jitter.catch_up_to = Some(40 * MS);
        // A 20 ms packet: loud, with a short quiet stretch in the middle.
        let mut packet = vec![0x40u8; 20 * MS];
        packet[8 * MS..10 * MS].fill(0);
        let before = jitter.bytes.len();
        jitter.push(&packet);
        let dropped = before + packet.len() - jitter.bytes.len();
        assert_eq!(dropped, MS, "a twentieth of the packet");
        let tail: Vec<u8> = jitter.bytes.iter().rev().take(packet.len() - dropped).rev().copied().collect();
        assert_eq!(tail.iter().filter(|&&b| b == 0).count(), MS, "the cut came out of the quiet part");
        assert_eq!(tail.iter().filter(|&&b| b == 0x40).count(), 18 * MS, "the sound is all there");
    }

    #[test]
    fn a_stall_ends_catching_up() {
        let mut jitter = Jitter::new(48_000, 2, Sizes::for_buffer(40));
        jitter.push(&vec![1; 100 * MS]);
        jitter.fill(&mut [0u8; 10 * MS]);
        jitter.catch_up_to = Some(40 * MS);
        let mut drain = vec![0u8; 200 * MS];
        jitter.fill(&mut drain);
        assert!(jitter.waiting);
        assert!(jitter.catch_up_to.is_none());
    }

    #[test]
    fn a_setting_above_the_limit_never_grows() {
        let mut jitter = Jitter::new(48_000, 2, Sizes::for_buffer(400));
        for _ in 0..3 {
            stall(&mut jitter);
        }
        assert_eq!(jitter.sizes.start_ms, 400);
    }

    #[test]
    fn a_big_buffer_waits_survives_a_burst_runs_dry_and_refills() {
        let sizes = Sizes::for_buffer(200);
        let mut jitter = Jitter::new(48_000, 2, sizes);
        let mut out = vec![9u8; 10 * MS];
        // Waiting: not enough yet, silence.
        jitter.push(&vec![1; 150 * MS]);
        jitter.fill(&mut out);
        assert!(out.iter().all(|&b| b == 0), "still gathering");
        // A burst over the limit: cut back, and still enough to start.
        jitter.push(&vec![2; (sizes.most_ms as usize + 50) * MS]);
        assert_eq!(jitter.bytes.len(), sizes.trim_to_ms as usize * MS);
        jitter.fill(&mut out);
        assert!(out.iter().all(|&b| b == 2), "plays right after the cut");
        // Runs dry: silence, then gathers the whole start again.
        let mut drain = vec![9u8; sizes.most_ms as usize * MS];
        jitter.fill(&mut drain);
        assert!(jitter.waiting);
        jitter.push(&vec![3; (sizes.start_ms as usize - 10) * MS]);
        jitter.fill(&mut out);
        assert!(out.iter().all(|&b| b == 0), "not yet");
        jitter.push(&vec![3; 10 * MS]);
        jitter.fill(&mut out);
        assert!(out.iter().all(|&b| b == 3), "refilled");
    }
}
