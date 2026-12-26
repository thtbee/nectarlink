// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The PC's microphone as 16-bit mono PCM at a rate the caller picks, from
//! the default communications microphone (WASAPI shared capture, converted
//! by Windows): for a phone call's sound on this PC (`call.audio`). When
//! the microphone goes away, or another is the one to use, it goes on with
//! that.

#![allow(unsafe_code)]

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::Duration,
};

use windows::Win32::{
    Media::Audio::{
        AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, DEVICE_STATE_ACTIVE,
        IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
        WAVE_FORMAT_PCM, WAVEFORMATEX, eCapture, eCommunications, eConsole,
    },
    System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
};

/// Why the microphone can't be recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MicError {
    /// Windows' privacy settings keep desktop apps off the microphone.
    Denied,
    /// No microphone is plugged in or turned on.
    Missing,
    /// Something else, as Windows said it.
    Other(String),
}

impl std::fmt::Display for MicError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MicError::Denied => f.write_str("access to the microphone is off in Windows' privacy settings"),
            MicError::Missing => f.write_str("no microphone"),
            MicError::Other(e) => f.write_str(e),
        }
    }
}

impl From<windows::core::Error> for MicError {
    fn from(e: windows::core::Error) -> Self {
        mic_error(e.code())
    }
}

/// What an HRESULT from opening the microphone means.
fn mic_error(code: windows::core::HRESULT) -> MicError {
    use windows::Win32::{
        Foundation::{E_ACCESSDENIED, ERROR_NOT_FOUND},
        Media::Audio::{AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_E_ENDPOINT_CREATE_FAILED},
    };
    if code == E_ACCESSDENIED {
        MicError::Denied
    } else if code == ERROR_NOT_FOUND.to_hresult()
        || code == AUDCLNT_E_DEVICE_INVALIDATED
        || code == AUDCLNT_E_ENDPOINT_CREATE_FAILED
    {
        MicError::Missing
    } else {
        MicError::Other(windows::core::Error::from(code).to_string())
    }
}

/// Windows has no prompt to wait for: a refusal shows when recording starts.
pub fn request_access() -> Result<(), MicError> {
    Ok(())
}

/// Records until dropped.
pub struct Recorder {
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Recorder {
    /// Starts recording from `device` (an endpoint ID from
    /// [`super::audio::input_devices`]; the default communications microphone
    /// when `None` or, for as long as it is, gone); `on_pcm` gets each piece of sound as it comes, on
    /// the recorder's thread. An error if there's no microphone to record.
    pub fn start(
        device: Option<String>,
        rate: u32,
        mut on_pcm: impl FnMut(Vec<u8>) + Send + 'static,
    ) -> Result<Recorder, MicError> {
        let running = Arc::new(AtomicBool::new(true));
        let (ready, started) = mpsc::channel();
        let keep = running.clone();
        let thread = std::thread::Builder::new()
            .name("pc-mic".into())
            .spawn(move || {
                // SAFETY: COM for this thread only, undone below.
                let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                match open(device.as_deref(), rate) {
                    Ok(first) => {
                        let _ = ready.send(Ok(()));
                        record(&keep, first, || open(device.as_deref(), rate), &mut on_pcm);
                    }
                    Err(e) => {
                        let _ = ready.send(Err(e));
                    }
                }
                if com {
                    // SAFETY: balances the CoInitializeEx above.
                    unsafe { CoUninitialize() };
                }
            })
            .map_err(|e| MicError::Other(e.to_string()))?;
        match started.recv().unwrap_or_else(|_| Err(MicError::Other("the microphone thread ended".into()))) {
            Ok(()) => Ok(Recorder { running, thread: Some(thread) }),
            Err(e) => {
                let _ = thread.join();
                Err(e)
            }
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A microphone being recorded.
trait Source {
    /// Hands on the sound that's ready. An error once the microphone is gone.
    fn drain(&mut self, on_pcm: &mut dyn FnMut(Vec<u8>)) -> Result<(), MicError>;
    /// Whether another microphone is the one to record now.
    fn outdated(&mut self) -> bool;
}

/// How often the sound that's ready is picked up.
const PICK_UP: Duration = Duration::from_millis(10);

/// Records `source` until `keep` is off, and then whatever `open` gives, each
/// time the microphone goes away or another should be used.
fn record<S: Source>(
    keep: &AtomicBool,
    source: S,
    mut open: impl FnMut() -> Result<S, MicError>,
    on_pcm: &mut dyn FnMut(Vec<u8>),
) {
    let mut current = Some(source);
    let mut failures = 0;
    while keep.load(Ordering::Acquire) {
        std::thread::sleep(PICK_UP);
        let Some(source) = current.as_mut() else {
            match open() {
                Ok(next) => {
                    tracing::info!("recording a microphone again");
                    current = Some(next);
                    failures = 0;
                }
                Err(e) => {
                    failures += 1;
                    if failures == 1 {
                        tracing::warn!(error = %e, "no microphone to go on with; looking for one");
                    }
                    wait(keep, retry_after(failures));
                }
            }
            continue;
        };
        if let Err(e) = source.drain(on_pcm) {
            tracing::warn!(error = %e, "the microphone stopped; opening it, or the next one, again");
            current = None;
        } else if source.outdated() {
            tracing::info!("the microphone to record changed");
            current = None;
        }
    }
}

/// How long until a microphone is looked for again, after this many tries in
/// a row that found none.
fn retry_after(failures: u32) -> Duration {
    Duration::from_millis(200 << failures.saturating_sub(1).min(4)).min(Duration::from_secs(2))
}

/// Waits, but not longer than the recorder lives.
fn wait(keep: &AtomicBool, most: Duration) {
    let until = std::time::Instant::now() + most;
    while keep.load(Ordering::Acquire) && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A microphone Windows records for us.
struct Mic {
    enumerator: IMMDeviceEnumerator,
    client: IAudioClient,
    capture: IAudioCaptureClient,
    /// The microphone chosen in Settings.
    chosen: Option<String>,
    /// The one that was first choice when this opened (it may be another
    /// that's recorded, when the first wouldn't).
    first: Option<String>,
    /// [`super::audio::device_changes`] when `first` was last looked up.
    changes: u64,
    /// Times Windows said sound was lost because it wasn't picked up in time.
    lost: u32,
}

impl Source for Mic {
    fn drain(&mut self, on_pcm: &mut dyn FnMut(Vec<u8>)) -> Result<(), MicError> {
        // SAFETY: each buffer is read before it's released, in the format `start_on` set (2 bytes a frame).
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let mut data: *mut u8 = std::ptr::null_mut();
                let (mut frames, mut flags) = (0u32, 0u32);
                self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0 {
                    self.lost += 1;
                }
                let bytes = frames as usize * 2;
                let pcm = if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    vec![0u8; bytes]
                } else {
                    std::slice::from_raw_parts(data, bytes).to_vec()
                };
                self.capture.ReleaseBuffer(frames)?;
                if !pcm.is_empty() {
                    on_pcm(pcm);
                }
            }
        }
        Ok(())
    }

    fn outdated(&mut self) -> bool {
        let now = super::audio::device_changes();
        if now == self.changes {
            return false;
        }
        self.changes = now;
        let first = candidates(&self.enumerator, self.chosen.as_deref()).0;
        // With none left, this one says so itself.
        first.first().is_some_and(|(_, id)| Some(id) != self.first.as_ref())
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        // SAFETY: the client this started.
        let _ = unsafe { self.client.Stop() };
        // The first packet always says so.
        if self.lost > 1 {
            tracing::info!(times = self.lost - 1, "some of the microphone's sound was lost");
        }
    }
}

/// The microphones to try, with their IDs: the chosen one while it's plugged
/// in and on, then Windows' default communications one, then its default one,
/// as a PC whose communications default is a turned-off or virtual device
/// still talks. And why there was no default, if there wasn't.
fn candidates(
    enumerator: &IMMDeviceEnumerator,
    chosen: Option<&str>,
) -> (Vec<(IMMDevice, String)>, Option<MicError>) {
    let mut missing = None;
    let mut found: Vec<(IMMDevice, String)> = Vec::new();
    // SAFETY: an endpoint ID from input_devices, and plain enumerator calls.
    let chosen =
        chosen.and_then(|id| unsafe { enumerator.GetDevice(&windows::core::HSTRING::from(id)) }.ok());
    let defaults = [eCommunications, eConsole].map(|role| {
        // SAFETY: as above.
        unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, role) }
            .inspect_err(|e| {
                missing.get_or_insert_with(|| mic_error(e.code()));
            })
            .ok()
    });
    for device in std::iter::once(chosen).chain(defaults).flatten() {
        // SAFETY: a plain endpoint call.
        let active = unsafe { device.GetState() }.is_ok_and(|s| s == DEVICE_STATE_ACTIVE);
        let id = super::audio::device_id_string(&device).unwrap_or_default();
        if active && !found.iter().any(|(_, known)| *known == id) {
            found.push((device, id));
        }
    }
    (found, missing)
}

fn open(device: Option<&str>, rate: u32) -> Result<Mic, MicError> {
    // SAFETY: COM on this thread (the recorder's).
    let enumerator: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }?;
    let changes = super::audio::device_changes();
    let (found, missing) = candidates(&enumerator, device);
    let first = found.first().map(|(_, id)| id.clone());
    let mut last = missing.unwrap_or(MicError::Missing);
    for (candidate, _) in &found {
        match start_on(candidate, rate) {
            Ok((client, capture)) => {
                return Ok(Mic {
                    enumerator,
                    client,
                    capture,
                    chosen: device.map(str::to_owned),
                    first,
                    changes,
                    lost: 0,
                });
            }
            Err(e) => {
                tracing::info!(error = %e, "can't record this microphone, trying the next");
                // Denied says the most: the others would be denied too.
                if last != MicError::Denied {
                    last = e;
                }
            }
        }
    }
    Err(last)
}

/// Starts shared capture on `device` in 16-bit mono at `rate`.
fn start_on(device: &IMMDevice, rate: u32) -> Result<(IAudioClient, IAudioCaptureClient), MicError> {
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: rate,
        nAvgBytesPerSec: rate * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    // SAFETY: WASAPI shared capture in a format we own; Windows converts the
    // microphone's own to it.
    unsafe {
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        // Room for 200 ms, in 100-ns units: what's ready is picked up every
        // 10 ms, so this adds no delay, and a busy PC loses nothing.
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            2_000_000,
            0,
            &format,
            None,
        )?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        Ok((client, capture))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{
        Foundation::{E_ACCESSDENIED, E_FAIL, ERROR_NOT_FOUND},
        Media::Audio::AUDCLNT_E_DEVICE_INVALIDATED,
    };

    #[test]
    fn privacy_block_and_missing_microphone_are_told_apart() {
        assert_eq!(mic_error(E_ACCESSDENIED), MicError::Denied);
        assert_eq!(mic_error(ERROR_NOT_FOUND.to_hresult()), MicError::Missing);
        assert_eq!(mic_error(AUDCLNT_E_DEVICE_INVALIDATED), MicError::Missing);
        assert!(matches!(mic_error(E_FAIL), MicError::Other(_)));
    }

    /// A microphone that gives its number once and is then unplugged, or
    /// replaced by another.
    struct Fake {
        number: u8,
        given: bool,
        replaced: bool,
    }

    impl Fake {
        fn new(number: u8) -> Fake {
            Fake { number, given: false, replaced: false }
        }
    }

    impl Source for Fake {
        fn drain(&mut self, on_pcm: &mut dyn FnMut(Vec<u8>)) -> Result<(), MicError> {
            if self.given {
                return Err(MicError::Missing);
            }
            on_pcm(vec![self.number]);
            // The replaced one would go on giving sound.
            self.given = !self.replaced;
            Ok(())
        }

        fn outdated(&mut self) -> bool {
            self.replaced
        }
    }

    #[test]
    fn a_microphone_that_goes_away_is_followed_by_the_next() {
        let keep = AtomicBool::new(true);
        let (mut heard, mut opened) = (Vec::new(), 0u8);
        record(
            &keep,
            Fake::new(0),
            || {
                opened += 1;
                match opened {
                    // Nothing plugged in for a moment.
                    1 | 2 => Err(MicError::Missing),
                    3 => Ok(Fake { replaced: true, ..Fake::new(1) }),
                    n => Ok(Fake::new(n)),
                }
            },
            &mut |pcm| {
                heard.extend(pcm);
                keep.store(heard.len() < 3, Ordering::Release);
            },
        );
        assert_eq!(heard, [0, 1, 4]);
    }

    #[test]
    fn a_microphone_is_looked_for_less_and_less_often() {
        assert_eq!(retry_after(1), Duration::from_millis(200));
        assert_eq!(retry_after(3), Duration::from_millis(800));
        assert_eq!(retry_after(u32::MAX), Duration::from_secs(2));
    }

    /// Opens whatever microphone this PC has; skipped on one without any.
    #[test]
    fn records_the_default_microphone_when_there_is_one() {
        let (tx, rx) = mpsc::channel();
        match Recorder::start(Some("not-a-real-endpoint".into()), 16_000, move |pcm| {
            let _ = tx.send(pcm.len());
        }) {
            Ok(recorder) => {
                let got = rx.recv_timeout(Duration::from_secs(3));
                drop(recorder);
                assert!(got.is_ok_and(|n| n % 2 == 0), "no sound came from the microphone");
            }
            Err(MicError::Missing) | Err(MicError::Denied) => {}
            Err(e) => panic!("{e}"),
        }
    }
}
