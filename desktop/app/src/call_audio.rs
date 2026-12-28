// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A phone call's sound on this PC (docs/protocol/calls.md §2.6): the other
//! party plays from the speakers and the PC's microphone goes into the call,
//! while the phone shows that its call sounds here. Windows and macOS;
//! Linux carries calls over Bluetooth (`linux::bt_hfp`).

use std::sync::{Arc, Mutex};

use nectarlink_core::{DeviceId, FeatureState, MicSink, MirrorAudioConfig, features::UnsupportedReason};

use crate::{
    bridge::app::{describe, show_message},
    core_host,
    i18n::tr,
    state::Changes,
};

/// Where the call's sound is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Off,
    /// Asked the phone; waiting for it.
    Starting(DeviceId),
    /// The call sounds here.
    Live(DeviceId),
}

impl Phase {
    pub fn device(self) -> Option<DeviceId> {
        match self {
            Phase::Off => None,
            Phase::Starting(d) | Phase::Live(d) => Some(d),
        }
    }
}

/// Whose sound is on its way here, or here.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    /// The phone call with this ID.
    Call(String),
    /// The app call with this ID.
    AppCall(String),
    /// A voice chat picked from the phone's list (`call.audio.apps`).
    Chat { package: String, name: String },
}

#[derive(Default)]
struct State {
    phase: Phase,
    /// Counts the starts, so what's left of an older one can't finish or end
    /// the one going on.
    attempt: u64,
    source: Option<Source>,
    /// It plays on the default output, whatever is chosen: the person pressed
    /// Play here.
    anywhere: bool,
    /// Whose sound stays on the phone because the device chosen for calls
    /// isn't there, until it is or the person says where to play.
    waiting: Option<(DeviceId, Source)>,
    /// The PC's microphone, going into the call.
    #[cfg(any(windows, target_os = "macos"))]
    recorder: Option<crate::platform::audio_in::Recorder>,
    uplink: Option<Arc<nectarlink_core::MirrorStream>>,
}

impl Source {
    /// Whether it's the call `id`, the phone's or an app's.
    fn is_call(&self, id: &str) -> bool {
        matches!(self, Source::Call(from) | Source::AppCall(from) if from == id)
    }
}

impl State {
    /// Takes the sound for `device`, unless it's taken: the new start's number.
    fn claim(&mut self, device: DeviceId, source: Source) -> Option<u64> {
        if self.phase != Phase::Off {
            return None;
        }
        self.source = Some(source);
        self.anywhere = false;
        self.waiting = None;
        self.phase = Phase::Starting(device);
        self.attempt += 1;
        Some(self.attempt)
    }

    /// Whether the sound here, or on its way, is `device`'s call `id`.
    fn is_from_call(&self, device: DeviceId, id: &str) -> bool {
        self.phase.device() == Some(device) && self.source.as_ref().is_some_and(|s| s.is_call(id))
    }

    /// The device chosen for calls isn't there for start number `attempt`: its
    /// sound waits, on the phone. That phone, if it was the one going on.
    fn wait(&mut self, attempt: u64) -> Option<DeviceId> {
        if !self.is_current(attempt) {
            return None;
        }
        let device = self.phase.device()?;
        self.waiting = self.source.clone().map(|source| (device, source));
        Some(device)
    }

    /// Nothing of `device`'s waits any more: its call `id`, or anything.
    fn done_waiting(&mut self, device: DeviceId, id: Option<&str>) {
        self.waiting.take_if(|(d, source)| *d == device && id.is_none_or(|id| source.is_call(id)));
    }

    /// Whether start number `attempt` is the one going on.
    fn is_current(&self, attempt: u64) -> bool {
        self.phase != Phase::Off && self.attempt == attempt
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

pub fn phase() -> Phase {
    state(|s| s.phase)
}

/// Where `feature` stands with the phone; `None` where calls don't sound on the PC this way.
fn feature_state(device: DeviceId, feature: &str) -> Option<FeatureState> {
    if !cfg!(any(windows, target_os = "macos")) {
        return None;
    }
    core_host::host().hub.read(|s| s.matrices.get(&device).and_then(|m| m.state(feature)))
}

/// Whether the phone says `feature` is there to use.
fn offers(device: DeviceId, feature: &str) -> bool {
    feature_state(device, feature) == Some(FeatureState::Available)
}

/// Where taking `device`'s call in progress stands.
fn call_state(device: DeviceId) -> Option<FeatureState> {
    let call = crate::calls::active(device)?;
    feature_state(device, if call.app.is_some() { "calls.audio_app" } else { "calls.audio" })
}

/// Whether this PC can take `device`'s call in progress.
pub fn available(device: DeviceId) -> bool {
    call_state(device) == Some(FeatureState::Available)
}

/// Whether `device`'s call can never sound here: with all it needs in place,
/// the phone still doesn't let apps reach a call's sound (#1431).
pub fn kept_by_phone(device: DeviceId) -> bool {
    is_kept(call_state(device))
}

fn is_kept(state: Option<FeatureState>) -> bool {
    matches!(state, Some(FeatureState::Unsupported { reason: UnsupportedReason::NotOnThisDevice }))
}

/// Whether `device`'s call in progress (not a picked voice chat) is here.
pub fn call_here(device: DeviceId) -> bool {
    state(|s| s.phase.device() == Some(device) && !matches!(s.source, Some(Source::Chat { .. })))
}

/// The name of the voice chat picked from `device`'s list that's here or on
/// its way, and whether it's still on its way.
pub fn chat_here(device: DeviceId) -> Option<(String, bool)> {
    state(|s| match &s.source {
        Some(Source::Chat { name, .. }) if s.phase.device() == Some(device) => {
            Some((name.clone(), matches!(s.phase, Phase::Starting(_))))
        }
        _ => None,
    })
}

/// `device`'s call `id` is over: its sound ends. Another call's, or a picked
/// voice chat's, goes on.
pub fn call_over(device: DeviceId, id: &str) {
    state(|s| s.done_waiting(device, Some(id)));
    if state(|s| s.is_from_call(device, id)) {
        end(device);
    }
}

/// `device` went offline or was removed: nothing of it sounds here any more,
/// a picked voice chat included, and its voice chats as last asked are stale.
pub fn gone(device: DeviceId) {
    state(|s| s.done_waiting(device, None));
    end(device);
    let mut chats = CHATS.lock().unwrap_or_else(|e| e.into_inner());
    if chats.as_ref().is_some_and(|(d, _)| *d == device) {
        *chats = None;
    }
}

/// Moves `device`'s call in progress here.
pub fn start(device: DeviceId) {
    let Some(call) = crate::calls::active(device) else { return };
    if !available(device) {
        return;
    }
    begin(device, if call.app.is_some() { Source::AppCall(call.id) } else { Source::Call(call.id) }, false);
}

/// Whether `device`'s call in progress stays on the phone because the device
/// chosen for calls isn't there.
pub fn call_waiting(device: DeviceId) -> bool {
    let Some(call) = crate::calls::active(device) else { return false };
    state(|s| s.waiting.as_ref().is_some_and(|(d, source)| *d == device && source.is_call(&call.id)))
}

/// Whether a voice chat picked from `device`'s list does.
pub fn chat_waiting(device: DeviceId) -> bool {
    state(|s| matches!(&s.waiting, Some((d, Source::Chat { .. })) if *d == device))
}

/// Play here: the sound that waits for the device chosen for calls comes to
/// the default output, this once.
pub fn play_here(device: DeviceId) {
    let waiting = state(|s| s.waiting.clone().filter(|(d, _)| *d == device));
    if let Some((_, source)) = waiting {
        begin(device, source, true);
    }
}

/// This PC's outputs may have changed. Costs nothing unless a call's sound is
/// here or waits. Blocks a moment.
pub fn outputs_changed() {
    let (waiting, playing) =
        state(|s| (s.waiting.is_some(), (s.phase != Phase::Off && !s.anywhere).then_some(s.attempt)));
    if !waiting && playing.is_none() {
        return;
    }
    if crate::call_output::missing() {
        // The player says so too, but may take longer.
        if let Some(attempt) = playing {
            output_gone(attempt, true);
        }
    } else if state(|s| s.waiting.take()).is_some() {
        // It's back, or another one is chosen. The call stays on the phone:
        // whoever talks into it now keeps it until they press On PC.
        core_host::host().hub.changed(Changes::CALLS);
    }
}

/// Another output was chosen: it counts for the call here now too.
pub fn output_chosen() {
    state(|s| s.anywhere = false);
}

/// The device chosen for calls isn't there: the sound of start number
/// `attempt` stays on the phone, or goes back to it when it was `asked` for.
fn output_gone(attempt: u64, asked: bool) {
    let Some(device) = state(|s| s.wait(attempt)) else { return };
    tracing::info!("the device chosen for calls isn't there; the sound is on the phone");
    let ended = if asked { stop_attempt(device, Some(attempt)) } else { end_attempt(device, Some(attempt)) };
    if ended {
        show_message(waiting_message());
    }
}

/// What the call's card, Nectar Island and the message say meanwhile.
pub fn waiting_message() -> String {
    tr!("Calls", "Your headset isn't there. The sound is on the phone.")
}

/// The phone's voice chats as last asked, for one phone at a time.
static CHATS: Mutex<Option<(DeviceId, Chats)>> = Mutex::new(None);

#[derive(Clone)]
enum Chats {
    Loading,
    Ready(Vec<nectarlink_core::CallAudioApp>),
    Failed,
}

/// Counts the asks for the list, so a slow answer to an older one is dropped.
static CHATS_ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn set_chats(device: DeviceId, chats: Chats) {
    *CHATS.lock().unwrap_or_else(|e| e.into_inner()) = Some((device, chats));
    core_host::host().hub.changed(Changes::CALLS);
}

/// Asks `device` which apps are in a voice chat.
pub fn find_chats(device: DeviceId) {
    use std::sync::atomic::Ordering;
    let Some(node) = core_host::node() else { return };
    if !offers(device, "calls.audio_app") {
        return;
    }
    state(|s| s.waiting.take_if(|(d, source)| *d == device && matches!(source, Source::Chat { .. })));
    let asked = CHATS_ASKED.fetch_add(1, Ordering::Relaxed) + 1;
    set_chats(device, Chats::Loading);
    core_host::spawn(async move {
        let found = node.call_audio_apps(device).await;
        if CHATS_ASKED.load(Ordering::Relaxed) != asked {
            return;
        }
        match found {
            Ok(found) => set_chats(device, Chats::Ready(found.apps)),
            Err(e) => {
                tracing::info!(error = %e, "can't list the phone's voice chats");
                set_chats(device, Chats::Failed);
            }
        }
    });
}

/// For the Calls page: the list's status (`off` when the phone can't, `idle`,
/// `loading`, `ready` or `failed`) and the chats as JSON.
pub fn chats_view(device: DeviceId) -> (&'static str, String) {
    if !offers(device, "calls.audio_app") {
        return ("off", "[]".into());
    }
    let chats = CHATS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match chats.filter(|(d, _)| *d == device).map(|(_, chats)| chats) {
        None => ("idle", "[]".into()),
        Some(Chats::Loading) => ("loading", "[]".into()),
        Some(Chats::Failed) => ("failed", "[]".into()),
        Some(Chats::Ready(apps)) => {
            let list: Vec<_> =
                apps.iter().map(|a| serde_json::json!({ "package": a.package, "name": a.name })).collect();
            ("ready", serde_json::Value::Array(list).to_string())
        }
    }
}

/// Moves the listed voice chat of the app `package` here.
pub fn start_chat(device: DeviceId, package: &str) {
    if !offers(device, "calls.audio_app") {
        return;
    }
    let chats = CHATS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some((_, Chats::Ready(apps))) = chats.filter(|(d, _)| *d == device) else { return };
    let Some(app) = apps.into_iter().find(|a| a.package == package) else { return };
    begin(device, Source::Chat { package: app.package, name: app.name }, false);
}

/// Moves `source`'s sound here: to the output chosen for calls, or `anywhere`
/// (the default one).
fn begin(device: DeviceId, source: Source, anywhere: bool) {
    let Some(node) = core_host::node() else { return };
    if phase() != Phase::Off {
        return;
    }
    // A call's sound comes first: the test in Settings ends.
    crate::call_audio_test::stop();
    let app = !matches!(source, Source::Call(_));
    // Taken in one go, so two asks at once can't both start.
    let claimed = state(|s| {
        let attempt = s.claim(device, source.clone())?;
        s.anywhere = anywhere;
        Some(attempt)
    });
    let Some(attempt) = claimed else { return };
    core_host::host().hub.changed(Changes::CALLS);
    core_host::spawn(async move {
        // Before the phone is asked: a call for a headset that isn't there stays on it.
        if !anywhere && tokio::task::spawn_blocking(crate::call_output::missing).await.unwrap_or(false) {
            return output_gone(attempt, false);
        }
        // Ask for the microphone before the call's sound moves here: macOS asks the first time
        // and waits, and the other party would hear nothing meanwhile.
        if let Some(e) = microphone_refused().await {
            tracing::info!(error = %e, "the PC's microphone isn't allowed");
            if end_attempt(device, Some(attempt)) {
                show_message(mic_message(&e));
            }
            return;
        }
        if !state(|s| s.is_current(attempt)) {
            return;
        }
        let asked = match source {
            Source::Call(id) => node.call_audio_start(device, id).await,
            Source::AppCall(id) => node.call_audio_app_start(device, None, Some(id)).await,
            Source::Chat { package, .. } => node.call_audio_app_start(device, Some(package), None).await,
        };
        if let Err(e) = asked {
            tracing::info!(error = %e, "the phone didn't move the call's sound");
            if !end_attempt(device, Some(attempt)) {
                return;
            }
            show_message(match e {
                nectarlink_core::Error::Unsupported if app => {
                    tr!("Calls", "The phone couldn't move that app's sound here.")
                }
                nectarlink_core::Error::Unsupported => {
                    tr!("Calls", "This phone doesn't let NectarLink reach its calls' sound.")
                }
                nectarlink_core::Error::NotFound => tr!("Calls", "That call is over."),
                e => describe(&e),
            });
            return;
        }
        if !state(|s| s.is_current(attempt)) {
            return;
        }
        // The call plays from these speakers now: not at a volume lowered for it (#1090).
        crate::calls::call_sound_here();
        let uplink = match node.call_audio_open(device, true).await {
            Ok(stream) => Arc::new(stream),
            Err(e) => {
                tracing::warn!(error = %e, "can't send the PC's microphone into the call");
                if stop_attempt(device, Some(attempt)) {
                    show_message(describe(&e));
                }
                return;
            }
        };
        // Sending on a MirrorStream and starting the recorder block: off the runtime's threads.
        let recording = uplink.clone();
        let recorded = tokio::task::spawn_blocking(move || record_into(&recording, device, attempt))
            .await
            .unwrap_or_else(|e| Err(MicError::Other(e.to_string())));
        if let Err(e) = recorded {
            tracing::warn!(error = %e, "can't record the PC's microphone");
            uplink.close();
            if stop_attempt(device, Some(attempt)) {
                show_message(mic_message(&e));
            }
            return;
        }
        let live = state(|s| {
            let current = s.is_current(attempt);
            if current {
                s.uplink = Some(uplink.clone());
                s.phase = Phase::Live(device);
            }
            current
        });
        if !live {
            // Stopped meanwhile.
            uplink.close();
        }
        core_host::host().hub.changed(Changes::CALLS);
    });
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) use crate::platform::audio_in::MicError;

/// Why the PC's microphone can't be used, asking for access first (macOS asks the first
/// time); None when it can, and off Windows and macOS, where the sound never moves here.
async fn microphone_refused() -> Option<MicError> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        tokio::task::spawn_blocking(crate::platform::audio_in::request_access).await.ok()?.err()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

/// Why the microphone can't be recorded, off Windows and macOS.
#[cfg(not(any(windows, target_os = "macos")))]
#[derive(Debug)]
pub enum MicError {
    Other(String),
}

#[cfg(not(any(windows, target_os = "macos")))]
impl std::fmt::Display for MicError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let MicError::Other(e) = self;
        f.write_str(e)
    }
}

/// What to tell the person when the microphone can't be recorded.
pub(crate) fn mic_message(e: &MicError) -> String {
    match e {
        #[cfg(windows)]
        MicError::Denied => tr!(
            "Calls",
            "Windows keeps NectarLink off the microphone. Turn on Settings › Privacy & security › Microphone › Let desktop apps access your microphone, then try again."
        ),
        #[cfg(target_os = "macos")]
        MicError::Denied => tr!(
            "Calls",
            "macOS keeps NectarLink off the microphone. Turn on System Settings › Privacy & Security › Microphone › NectarLink, then try again."
        ),
        #[cfg(any(windows, target_os = "macos"))]
        MicError::Missing => tr!("Calls", "No microphone on this PC to talk with."),
        MicError::Other(_) => tr!(
            "Calls",
            "The PC's microphone couldn't be started. Pick another one in Settings › Calls › Microphone for calls, or try again."
        ),
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn record_into(
    uplink: &Arc<nectarlink_core::MirrorStream>,
    device: DeviceId,
    attempt: u64,
) -> Result<(), MicError> {
    let rate = nectarlink_core::CALLS_AUDIO_RATE;
    let config = MirrorAudioConfig { codec: nectarlink_core::MIRROR_PCM.into(), rate, channels: 1 };
    uplink.send(nectarlink_core::PacketKind::Config, 0, config.to_cbor());
    let recorder = recorder(uplink, device, attempt)?;
    state(|s| {
        if s.is_current(attempt) {
            s.recorder = Some(recorder);
        }
    });
    Ok(())
}

/// Records the chosen microphone into `uplink`. Blocks a moment.
#[cfg(any(windows, target_os = "macos"))]
fn recorder(
    uplink: &Arc<nectarlink_core::MirrorStream>,
    device: DeviceId,
    attempt: u64,
) -> Result<crate::platform::audio_in::Recorder, MicError> {
    let stream = uplink.clone();
    let mut told = false;
    recorder_with(move |time_us, pcm| {
        let sent = stream.send(nectarlink_core::PacketKind::Frame, time_us, pcm);
        if matches!(sent, nectarlink_core::MirrorSend::Closed) && !std::mem::replace(&mut told, true) {
            // Not here: ending the sound waits for this thread.
            core_host::spawn(async move { line_closed(device, attempt) });
        }
    })
}

/// The line that carries the microphone to the phone closed. If the sound is
/// still here, the other party has stopped hearing this PC: it goes back.
#[cfg(any(windows, target_os = "macos"))]
fn line_closed(device: DeviceId, attempt: u64) {
    if !state(|s| s.is_current(attempt)) {
        return;
    }
    tracing::info!("the line for the PC's microphone closed during the call");
    lost(device);
    if let Some(node) = core_host::node() {
        core_host::spawn(async move { node.call_audio_stop(device).await });
    }
}

/// Records the chosen microphone as a call does: 16 kHz mono 16-bit, each
/// piece handed to `on_pcm` with the time, in microseconds, its sound starts
/// at (counted in samples from the first). The call audio test records
/// through this too. Blocks a moment.
#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn recorder_with(
    mut on_pcm: impl FnMut(u64, Vec<u8>) + Send + 'static,
) -> Result<crate::platform::audio_in::Recorder, MicError> {
    let rate = nectarlink_core::CALLS_AUDIO_RATE;
    let mut samples = 0u64;
    crate::platform::audio_in::Recorder::start(chosen_mic(), rate, move |pcm| {
        let time_us = samples * 1_000_000 / u64::from(rate);
        samples += pcm.len() as u64 / 2;
        on_pcm(time_us, pcm);
    })
}

/// What stands for a recording off Windows and macOS: never made, but it has a
/// type of its own (not `()`) and a drop, like a real recorder.
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) struct NoRecorder;

#[cfg(not(any(windows, target_os = "macos")))]
impl Drop for NoRecorder {
    fn drop(&mut self) {}
}

/// There's no recording off Windows and macOS.
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn recorder_with(
    _on_pcm: impl FnMut(u64, Vec<u8>) + Send + 'static,
) -> Result<NoRecorder, MicError> {
    Err(MicError::Other("not on this system".into()))
}

/// The microphone chosen in Settings, if any (kept when other settings save).
static MIC: Mutex<Option<String>> = Mutex::new(None);

pub fn init(settings: &crate::settings::Settings) {
    *MIC.lock().unwrap_or_else(|e| e.into_inner()) = settings.call_mic.clone();
}

pub fn chosen_mic() -> Option<String> {
    MIC.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The PC's microphones, and the one calls record: the chosen one while
/// it's there, else Windows' default communications microphone.
pub fn mics() -> (Vec<nectarlink_core::AudioOutputDevice>, Option<String>) {
    #[cfg(any(windows, target_os = "macos"))]
    let devices = crate::platform::audio::input_devices();
    #[cfg(not(any(windows, target_os = "macos")))]
    let devices: Vec<nectarlink_core::AudioOutputDevice> = Vec::new();
    let chosen = chosen_mic().filter(|id| devices.iter().any(|d| &d.id == id));
    let current = chosen.or_else(|| devices.iter().find(|d| d.is_default).map(|d| d.id.clone()));
    (devices, current)
}

/// Calls record this microphone from now on, the one in progress too.
pub fn set_mic(id: String) {
    {
        let mut current = MIC.lock().unwrap_or_else(|e| e.into_inner());
        if current.as_deref() == Some(id.as_str()) {
            return;
        }
        *current = Some(id.clone());
    }
    // Picking a microphone is when macOS may ask for it, not in the middle of a call.
    core_host::spawn(async {
        if let Some(e) = microphone_refused().await {
            show_message(mic_message(&e));
        }
    });
    let saved = crate::settings::Settings::update(&core_host::host().data_dir, |s| s.call_mic = Some(id));
    if let Err(e) = saved {
        tracing::warn!(error = %e, "can't save the call microphone");
    }
    // Closing one microphone and opening another takes a moment.
    #[cfg(any(windows, target_os = "macos"))]
    nectarlink_core::threads::spawn("call-mic-switch", switch_mic);
    core_host::host().hub.changed(Changes::CALLS);
}

/// A call sounding here moves to the microphone just chosen.
#[cfg(any(windows, target_os = "macos"))]
fn switch_mic() {
    // One at a time: the last one chosen is the one that stays.
    static SWITCHING: Mutex<()> = Mutex::new(());
    let _switching = SWITCHING.lock().unwrap_or_else(|e| e.into_inner());
    let (old, live) = state(|s| match s.phase {
        Phase::Live(device) => (s.recorder.take(), s.uplink.clone().map(|u| (u, device, s.attempt))),
        _ => (None, None),
    });
    let Some((uplink, device, attempt)) = live else { return };
    drop(old);
    match recorder(&uplink, device, attempt) {
        Ok(recorder) => state(|s| {
            if s.is_current(attempt) && s.recorder.is_none() {
                s.recorder = Some(recorder);
            }
        }),
        Err(e) => {
            tracing::warn!(error = %e, "can't record the chosen microphone");
            show_message(mic_message(&e));
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn record_into(
    _uplink: &Arc<nectarlink_core::MirrorStream>,
    _device: DeviceId,
    _attempt: u64,
) -> Result<(), MicError> {
    Err(MicError::Other("not on this system".into()))
}

/// Gives the call's sound back to `device` and tells it.
pub fn stop(device: DeviceId) {
    stop_attempt(device, None);
}

/// As [`stop`], only for start number `attempt` when given. Whether it was going on.
fn stop_attempt(device: DeviceId, attempt: Option<u64>) -> bool {
    if !end_attempt(device, attempt) {
        return false;
    }
    if let Some(node) = core_host::node() {
        core_host::spawn(async move { node.call_audio_stop(device).await });
    }
    true
}

/// Ends the call's sound here (the call ended, the phone took it back or
/// went away); whether it was `device`'s.
pub fn end(device: DeviceId) -> bool {
    end_attempt(device, None)
}

/// As [`end`], only for start number `attempt` when given.
fn end_attempt(device: DeviceId, attempt: Option<u64>) -> bool {
    // The recorder stops when `_recorder` goes, at the end: outside the lock,
    // which its thread may be waiting on.
    let (_recorder, uplink) = {
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let s = guard.get_or_insert_default();
        if s.phase.device() != Some(device) || attempt.is_some_and(|a| !s.is_current(a)) {
            return false;
        }
        s.phase = Phase::Off;
        s.source = None;
        #[cfg(any(windows, target_os = "macos"))]
        let recorder = s.recorder.take();
        #[cfg(not(any(windows, target_os = "macos")))]
        let recorder = ();
        (recorder, s.uplink.take())
    };
    if let Some(uplink) = uplink {
        uplink.close();
    }
    core_host::host().hub.changed(Changes::CALLS);
    true
}

/// The phone stopped carrying the call's sound by itself while the call went
/// on (#1183): its system stopped letting NectarLink reach the sound. The
/// sound is back on the phone, and the person hears why instead of seeing it
/// flip back with no word.
pub fn lost(device: DeviceId) {
    let app =
        state(|s| s.phase.device() == Some(device) && !matches!(s.source, None | Some(Source::Call(_))));
    end(device);
    if app {
        show_message(tr!(
            "Calls",
            "The voice chat's sound went back to the phone: the app left the chat, or the phone stopped sending it."
        ));
    } else if crate::calls::active(device).is_some() {
        show_message(tr!(
            "Calls",
            "The call's sound went back to the phone because the phone stopped sending it. Some phones don't let apps keep a call's sound."
        ));
    }
}

/// Where the other party plays: only while this PC asked `peer` for the call.
pub fn sink(peer: &DeviceId) -> Option<Arc<dyn MicSink>> {
    let (attempt, anywhere) =
        state(|s| (s.phase.device() == Some(*peer)).then_some((s.attempt, s.anywhere)))?;
    let speaker = crate::call_output::Speaker::open(anywhere, move || {
        // Not here: giving the sound back stops the player that says so.
        core_host::spawn(async move { output_gone(attempt, true) });
    });
    Some(Arc::new(Sink { peer: *peer, speaker }))
}

struct Sink {
    peer: DeviceId,
    speaker: Arc<crate::call_output::Speaker>,
}

impl MicSink for Sink {
    fn config(&self, config: MirrorAudioConfig) {
        // On speakers the microphone hears the other party too (no echo
        // cancelling), so headphones work best.
        if let Err(e) = self.speaker.start(config.rate, u16::from(config.channels)) {
            tracing::warn!(error = %e, "can't play the call");
        }
    }

    fn audio(&self, _time_us: u64, data: Vec<u8>) {
        self.speaker.push(data);
    }

    /// The phone stopped sending: the call ended or it took the sound back.
    fn ended(&self) {
        self.speaker.stop();
        end(self.peer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_phone_that_cant_share_the_sound_keeps_it() {
        assert!(is_kept(Some(FeatureState::Unsupported { reason: UnsupportedReason::NotOnThisDevice })));
        // Too old an Android, or not known yet, isn't the phone's audio system saying no.
        let old = UnsupportedReason::AndroidTooOld { needs: 13 };
        assert!(!is_kept(Some(FeatureState::Unsupported { reason: old })));
        assert!(!is_kept(Some(FeatureState::Available)));
        assert!(!is_kept(None));
    }

    #[test]
    fn a_calls_sound_ends_only_with_that_call() {
        let (phone, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let mut s = State::default();
        assert!(!s.is_from_call(phone, "1"));
        s.claim(phone, Source::AppCall("app:1".into())).unwrap();
        assert!(s.is_from_call(phone, "app:1"));
        assert!(!s.is_from_call(phone, "1"), "a phone call declined meanwhile");
        assert!(!s.is_from_call(other, "app:1"));
        s.phase = Phase::Off;
        s.claim(phone, Source::Chat { package: "chat".into(), name: "Chat".into() }).unwrap();
        assert!(!s.is_from_call(phone, "app:1"), "a picked voice chat isn't a call");
    }

    #[test]
    fn an_older_start_isnt_taken_for_the_one_going_on() {
        let device = DeviceId([1; 32]);
        let mut s = State::default();
        let first = s.claim(device, Source::Call("1".into())).unwrap();
        assert!(s.is_current(first));
        assert_eq!(s.claim(device, Source::Call("1".into())), None, "one at a time");
        // Stopped and started again for the same phone while the first still waits.
        s.phase = Phase::Off;
        assert!(!s.is_current(first));
        let second = s.claim(device, Source::Call("1".into())).unwrap();
        assert!(!s.is_current(first), "same phone, same state, another start");
        assert!(s.is_current(second));
        s.phase = Phase::Live(device);
        assert!(s.is_current(second));
    }

    #[test]
    fn a_missing_device_leaves_the_sound_on_the_phone_until_that_call_is_over() {
        let (phone, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let mut s = State::default();
        let attempt = s.claim(phone, Source::Call("1".into())).unwrap();
        assert_eq!(s.wait(attempt + 1), None, "another start's");
        assert_eq!(s.wait(attempt), Some(phone));
        s.phase = Phase::Off;
        assert_eq!(s.wait(attempt), None, "told once more by the player");
        assert_eq!(s.waiting, Some((phone, Source::Call("1".into()))));
        s.done_waiting(phone, Some("2"));
        s.done_waiting(other, None);
        assert!(s.waiting.is_some(), "another call, another phone");
        s.done_waiting(phone, Some("1"));
        assert!(s.waiting.is_none());
    }

    #[test]
    fn a_device_gone_during_a_call_waits_until_the_sound_is_taken_again() {
        let phone = DeviceId([1; 32]);
        let mut s = State::default();
        let first = s.claim(phone, Source::Chat { package: "chat".into(), name: "Chat".into() }).unwrap();
        s.phase = Phase::Live(phone);
        s.anywhere = true;
        assert_eq!(s.wait(first), Some(phone));
        s.phase = Phase::Off;
        // On PC again, with the device back: nothing waits, and the chosen one counts.
        let second = s.claim(phone, Source::Call("1".into())).unwrap();
        assert!(s.waiting.is_none() && !s.anywhere);
        assert_eq!(s.wait(first), None, "the player from before");
        assert!(s.waiting.is_none());
        assert_eq!(s.wait(second), Some(phone));
        // The phone goes away: nothing is left to say.
        s.done_waiting(phone, None);
        assert!(s.waiting.is_none());
    }
}
