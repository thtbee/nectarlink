// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(super) fn run_loopback_worker() {
    // SAFETY: Initialize COM and elevate thread priority for low-latency audio capture.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }

    // However the sound stops going to a phone, a panic included, this
    // PC's speakers come back (#1082).
    let _unmute = Unmute;
    let mut tries = 0;
    while is_enabled() {
        if let Err(e) = capture_and_stream_once(&mut tries) {
            tracing::debug!(error = %e, "PC audio loopback stream cycle ended");
            crate::pc_mute::release();
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

/// Gives this PC's speakers back when dropped (#1082).
#[cfg(windows)]
struct Unmute;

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

/// Room for 100 ms of sound, in 100-ns units: it's picked up as soon as it's
/// there, so this adds no delay, and a busy PC loses nothing.
#[cfg(windows)]
const CAPTURE_BUFFER: i64 = 1_000_000;

/// Starts `client` capturing what's played, in `format`. With an `event`,
/// Windows sets it whenever there's sound to pick up.
///
/// # Safety
/// `format` points to a valid format.
#[cfg(windows)]
unsafe fn start_loopback(
    client: &IAudioClient,
    flags: u32,
    format: *const WAVEFORMATEX,
    event: Option<&Event>,
) -> windows::core::Result<IAudioCaptureClient> {
    let by_event = if event.is_some() { AUDCLNT_STREAMFLAGS_EVENTCALLBACK } else { 0 };
    let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | flags | by_event;
    // SAFETY: shared-mode capture on a live client, in the caller's format;
    // the event outlives the client (`CaptureStream`).
    unsafe {
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, CAPTURE_BUFFER, 0, format, None)?;
        if let Some(event) = event {
            client.SetEventHandle(event.0)?;
        }
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        Ok(capture)
    }
}

#[cfg(windows)]
fn start_process_loopback(
    pid: u32,
    exclude: bool,
    allow_i16_fallback: bool,
    event: Option<&Event>,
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
        // SAFETY: a format we own, on a client of its own.
        match unsafe { start_loopback(&client, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, &format, event) } {
            Ok(capture) => return Ok((client, capture, bits)),
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(last_err)
}

#[cfg(windows)]
pub(super) struct CaptureStream {
    pub(super) client: IAudioClient,
    pub(super) capture: IAudioCaptureClient,
    pub(super) rate: u32,
    pub(super) channels: usize,
    pub(super) bits_per_sample: u16,
    pub(super) is_process_loopback: bool,
    /// The output captured, by its ID; not for every program's sound, which
    /// isn't tied to one.
    device: Option<String>,
    /// Set when there's sound to pick up.
    event: Event,
}

#[cfg(windows)]
impl CaptureStream {
    /// Waits for sound, but only a moment: there's more to look after.
    fn wait(&self) {
        // SAFETY: an event that lives as long as this.
        let _ = unsafe { WaitForSingleObject(self.event.0, 10) };
    }

    /// Whether another output than the captured one is the default now.
    fn outdated(&self) -> bool {
        !self.is_process_loopback && crate::platform::audio::default_output_id() != self.device
    }
}

/// The capture client, its rate, channels and bits per sample. Normally what
/// the default output plays. With `without_own`, every program's sound but
/// NectarLink's (Windows version 2004 and later), for while it plays a phone's
/// sound here: that would go back to the phone and loop (#281). Any virtual
/// mixer rendering on another endpoint is subtracted separately in float mode.
#[cfg(windows)]
pub(super) fn open_capture(without_own: bool) -> Result<CaptureStream, String> {
    let event = Event::new().map_err(|e| e.to_string())?;
    if without_own {
        let started = start_process_loopback(std::process::id(), true, true, Some(&event));
        match started {
            Ok((client, capture, bits_per_sample)) => {
                return Ok(CaptureStream {
                    client,
                    capture,
                    rate: 48_000,
                    channels: 2,
                    bits_per_sample,
                    is_process_loopback: true,
                    device: None,
                    event,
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
        let id = device_id_string(&device);
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(|e| e.to_string())?;
        let mix_ptr: *mut WAVEFORMATEX = client.GetMixFormat().map_err(|e| e.to_string())?;
        if mix_ptr.is_null() {
            return Err("GetMixFormat returned null".into());
        }
        let mix = *mix_ptr;
        // The phone plays up to 96 kHz, and the samples go as captured: a
        // faster output (a 192 kHz DAC) would play slow and low there. And of
        // surround sound only Windows' own mix to stereo has the voices, which
        // are in the centre. Ask Windows to convert; as before if it can't.
        if converts_to_48k_stereo(mix.nSamplesPerSec, mix.nChannels) {
            match loopback_48k_float(&device, &event) {
                Ok((client, capture)) => {
                    CoTaskMemFree(Some(mix_ptr.cast()));
                    return Ok(CaptureStream {
                        client,
                        capture,
                        rate: 48_000,
                        channels: 2,
                        bits_per_sample: 32,
                        is_process_loopback: false,
                        device: id,
                        event,
                    });
                }
                Err(e) => tracing::info!(error = %e, "can't capture the output at 48 kHz"),
            }
        }
        let rate = mix.nSamplesPerSec.clamp(8_000, 96_000);
        let channels = mix.nChannels.max(1) as usize;
        let bits_per_sample = mix.wBitsPerSample;
        let started = start_loopback(&client, 0, mix_ptr, Some(&event));
        CoTaskMemFree(Some(mix_ptr.cast()));
        let capture = started.map_err(|e| e.to_string())?;
        Ok(CaptureStream {
            client,
            capture,
            rate,
            channels,
            bits_per_sample,
            is_process_loopback: false,
            device: id,
            event,
        })
    }
}

/// A loopback capture of `device` that Windows converts to 48 kHz float stereo.
#[cfg(windows)]
fn loopback_48k_float(
    device: &windows::Win32::Media::Audio::IMMDevice,
    event: &Event,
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
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        let capture = start_loopback(&client, flags, &format, Some(event))?;
        Ok((client, capture))
    }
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
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        },
    };
    let mut map = std::collections::HashMap::new();
    // SAFETY: ToolHelp snapshot enumeration and CloseHandle on exit.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return map;
        };
        let mut entry =
            PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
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
pub(super) struct Subtractor {
    pub(super) client: IAudioClient,
    pub(super) capture: IAudioCaptureClient,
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

/// Finds the programs that play on another output than the default one, on a
/// thread of its own: asking Windows for every output's sessions takes a while.
#[cfg(windows)]
struct SessionScan {
    enumerator: IMMDeviceEnumerator,
    default_id: Option<String>,
    managers: std::collections::HashMap<String, windows::Win32::Media::Audio::IAudioSessionManager2>,
    devices_read: Option<std::time::Instant>,
}

#[cfg(windows)]
impl SessionScan {
    /// Looks until `stop`, and tells `found` which programs' sound to take out
    /// each time that changes.
    fn run(stop: &AtomicBool, found: &std::sync::mpsc::Sender<Vec<u32>>) {
        let _com = crate::platform::audio::ComGuard::new();
        // SAFETY: a COM object for this thread.
        let created =
            unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) };
        let Ok(enumerator) = created else {
            return;
        };
        let mut scan = SessionScan {
            enumerator,
            default_id: None,
            managers: std::collections::HashMap::new(),
            devices_read: None,
        };
        let mut known = Vec::new();
        while !stop.load(Ordering::Acquire) {
            let others = scan.others();
            if others != known {
                let targets = if others.is_empty() {
                    Vec::new()
                } else {
                    let parents = snapshot_process_parents();
                    super::mixer::select_subtraction_pids(std::process::id(), &others, &parents)
                };
                known = others;
                if found.send(targets).is_err() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn read_devices(&mut self) {
        use windows::Win32::Media::Audio::{DEVICE_STATE_ACTIVE, IAudioSessionManager2};
        self.devices_read = Some(std::time::Instant::now());
        // SAFETY: Enumerates active render endpoints and caches IAudioSessionManager2 handles.
        unsafe {
            self.default_id = self
                .enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()
                .and_then(|d| device_id_string(&d));
            let Ok(collection) = self.enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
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

    /// The programs playing on another output than the default one, sorted.
    fn others(&mut self) -> Vec<u32> {
        use windows::Win32::{
            Foundation::S_OK,
            Media::Audio::{AudioSessionStateActive, AudioSessionStateInactive, IAudioSessionControl2},
        };
        use windows::core::Interface;

        // SAFETY: a plain enumerator call.
        let default_id = unsafe { self.enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
            .ok()
            .and_then(|d| device_id_string(&d));
        if default_id != self.default_id
            || self.devices_read.is_none_or(|at| at.elapsed() >= Duration::from_millis(500))
        {
            self.read_devices();
        }
        let mut other_active = Vec::new();
        let Some(default_id) = self.default_id.as_deref() else { return other_active };
        // SAFETY: Queries cached session managers on this COM thread.
        unsafe {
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
        other_active.sort_unstable();
        other_active
    }
}

/// Takes the sound programs play on another output out of the capture.
#[cfg(windows)]
pub(super) struct SessionWatcher {
    /// Which programs [`SessionScan`] found.
    found: std::sync::mpsc::Receiver<Vec<u32>>,
    stop: std::sync::Arc<AtomicBool>,
    subtractors: std::collections::HashMap<u32, Subtractor>,
    failed_pids: std::collections::HashSet<u32>,
    pub(super) mixer: super::mixer::QuantumMixer,
}

#[cfg(windows)]
impl Drop for SessionWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[cfg(windows)]
impl SessionWatcher {
    pub(super) fn new() -> Self {
        let (tell, found) = std::sync::mpsc::channel();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        nectarlink_core::threads::spawn("pc-audio-sessions", move || SessionScan::run(&stopped, &tell));
        Self {
            found,
            stop,
            subtractors: std::collections::HashMap::new(),
            failed_pids: std::collections::HashSet::new(),
            mixer: super::mixer::QuantumMixer::new(),
        }
    }

    /// Starts and ends what's taken out, if that changed.
    fn refresh(&mut self) {
        let Some(target_pids) = self.found.try_iter().last() else { return };
        let wanted: std::collections::HashSet<u32> = target_pids.iter().copied().collect();
        self.failed_pids.retain(|pid| wanted.contains(pid));
        self.subtractors.retain(|pid, _| wanted.contains(pid));
        for pid in target_pids {
            if self.subtractors.contains_key(&pid) || self.failed_pids.contains(&pid) {
                continue;
            }
            match start_process_loopback(pid, false, false, None) {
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
            // One that fails just isn't taken out any more: its program is gone.
            for (qpc, samples) in drain_f32_packets(&sub.capture, 2).unwrap_or_default() {
                self.mixer.push_ref(pid, qpc, samples, now);
            }
        }
    }
}

#[cfg(windows)]
type Packets = Vec<(u64, Vec<f32>)>;

/// The sound that's ready, each piece with its time. An error once the
/// device is gone.
#[cfg(windows)]
fn drain_f32_packets(capture: &IAudioCaptureClient, channels: usize) -> windows::core::Result<Packets> {
    let mut out = Vec::new();
    // SAFETY: Reads available WASAPI capture packets and releases each buffer immediately.
    unsafe {
        while capture.GetNextPacketSize()? > 0 {
            let mut data_ptr: *mut u8 = std::ptr::null_mut();
            let mut frames_to_read: u32 = 0;
            let mut flags: u32 = 0;
            let mut qpc_pos: u64 = 0;
            capture.GetBuffer(&mut data_ptr, &mut frames_to_read, &mut flags, None, Some(&mut qpc_pos))?;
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
    Ok(out)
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

/// How often in a row, and how long after the last time, the capture that lets
/// this PC go quiet is tried again when Windows didn't give it: right after the
/// PC wakes it may not be ready, and an old Windows never has it.
#[cfg(windows)]
const QUIET_TRIES: u32 = 3;
#[cfg(windows)]
const QUIET_AGAIN: Duration = Duration::from_secs(10);

/// `tries` counts the tries so far for a capture that lets this PC go quiet.
#[cfg(windows)]
fn capture_and_stream_once(tries: &mut u32) -> Result<(), String> {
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

    // Read first: a change while the capture opens is seen below.
    let mut changes = crate::platform::audio::device_changes();
    let without_own = crate::platform::audio_out::playing();
    // This PC goes quiet while the phone plays its sound (#1082), except
    // while a phone's sound or a call is heard here. Muting the
    // speakers can silence a capture of what they play: Windows taps it
    // before their volume and mute by default, but some drivers only after.
    // So it captures every program's sound instead (Windows 10 version 2004
    // and later), which never passes through the speakers' mute. Without
    // that capture, the speakers stay as they are.
    let mute_wanted = crate::pc_mute::wanted();
    let stream = open_capture(without_own || mute_wanted)?;
    let mute = mute_wanted && stream.is_process_loopback;
    let mut heard = crate::pc_mute::heard_here();
    if mute {
        *tries = 0;
        crate::speakers::set_audible(heard);
        crate::pc_mute::hold();
    } else {
        crate::pc_mute::release();
    }
    let opened = std::time::Instant::now();
    let rate = stream.rate;
    let channels = stream.channels;
    let bits_per_sample = stream.bits_per_sample;
    let use_mixer = stream.is_process_loopback && bits_per_sample == 32;
    let mut watcher = use_mixer.then(SessionWatcher::new);

    let mut enhancer = SpeakerEnhancer::new(rate);
    let (tx, sent) = send_to(&node, peer);

    // Keep sending zero-filled PCM for ~500 ms after audible audio stops so brief
    // pauses between words or beats never starve the phone's AudioTrack ringbuffer.
    let mut silence_tail_packets: u32 = 0;
    let mut link_checked = std::time::Instant::now();

    // Ends with an error when the capture itself failed.
    let ended = 'capture: loop {
        stream.wait();
        if !is_enabled() {
            break 'capture Ok(());
        }
        // Another phone asked for the sound (it watches the PC's playback):
        // start over for that one once it is online.
        if target_watch.should_switch(&node) {
            break 'capture Ok(());
        }
        // NectarLink started or stopped playing a phone's sound here: capture
        // the other way from now on, unless its own sound is left out anyway.
        if !stream.is_process_loopback && crate::platform::audio_out::playing() != without_own {
            break 'capture Ok(());
        }
        // Mute this PC changed: capture for that from now on.
        if crate::pc_mute::wanted() != mute_wanted {
            break 'capture Ok(());
        }
        // A phone's sound is heard here now, or isn't any more.
        if mute && crate::pc_mute::heard_here() != heard {
            heard = !heard;
            crate::speakers::set_audible(heard);
        }
        if mute_wanted && !mute && *tries < QUIET_TRIES && opened.elapsed() >= QUIET_AGAIN {
            *tries += 1;
            break 'capture Ok(());
        }
        // The PC plays on another output now (headphones plugged in): capture
        // that one.
        let now = crate::platform::audio::device_changes();
        if now != changes {
            changes = now;
            if stream.outdated() {
                break 'capture Ok(());
            }
        }
        // The phone went away: start over, which gives the speakers back
        // now rather than at the next sound that fails to send (#1082).
        if link_checked.elapsed() >= Duration::from_secs(1) {
            link_checked = std::time::Instant::now();
            if !online(&peer) {
                break 'capture Ok(());
            }
            if mute {
                // Tries again what failed, with an output that wasn't ready.
                crate::pc_mute::hold();
            }
        }

        if let Some(w) = watcher.as_mut() {
            let now = std::time::Instant::now();
            w.refresh();
            let packets = match drain_f32_packets(&stream.capture, channels) {
                Ok(packets) => packets,
                Err(e) => break 'capture Err(e.to_string()),
            };
            for (qpc, samples) in packets {
                w.mixer.push_main(qpc, samples, now);
            }
            w.drain_subtractors(now);
            while let Some(mixed) = w.mixer.pop_ready(now) {
                let pcm_bytes = encode_f32_gated(&mixed, channels, &mut enhancer, &mut silence_tail_packets);
                if !pcm_bytes.is_empty()
                    && matches!(
                        tx.try_send((rate, 2, pcm_bytes)),
                        Err(tokio::sync::mpsc::error::TrySendError::Closed(_))
                    )
                {
                    break 'capture Ok(());
                }
            }
            continue;
        }

        // SAFETY: Drain available capture packets from `IAudioCaptureClient`.
        unsafe {
            loop {
                match stream.capture.GetNextPacketSize() {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(e) => break 'capture Err(e.to_string()),
                }
                let mut data_ptr: *mut u8 = std::ptr::null_mut();
                let mut frames_to_read: u32 = 0;
                let mut flags: u32 = 0;
                if let Err(e) =
                    stream.capture.GetBuffer(&mut data_ptr, &mut frames_to_read, &mut flags, None, None)
                {
                    break 'capture Err(e.to_string());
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
                    break 'capture Ok(());
                }
            }
        }
    };

    drop(watcher);
    // SAFETY: Stop the WASAPI client before dropping.
    unsafe {
        let _ = stream.client.Stop();
    }
    match sent.why() {
        Some(nectarlink_core::Error::Denied) => {
            refused(peer);
            Ok(())
        }
        // An error, so there's a pause before the next try.
        Some(e) => Err(e.to_string()),
        None => ended,
    }
}
